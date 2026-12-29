use crate::com_guard::ComApartmentGuard;
use std::collections::{HashMap, HashSet};
use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;
use windows::core::{s, w, IUnknown, Interface, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Media::Audio::{
    SetDefaultSpatialAudioFormatStatus, SpatialAudioDeviceConfiguration, SpatialAudioFormatSubtype,
};
use windows::Media::Devices::{AudioDeviceRole, MediaDevice};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, HWND};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateActive,
    AudioSessionStateExpired, ERole, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    KEY_READ,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

#[derive(Debug, Clone, PartialEq)]
pub struct AppAudioSession {
    pub key: String,
    pub name: String,
    pub exe_path: String,
    pub volume: f32,
    pub muted: bool,
    pub is_active: bool,
    pub peak: f32,
    pub is_system_sounds: bool,
    /// Deduplicated active process IDs grouped into this mixer entry (empty for System Sounds).
    pub pids: Vec<u32>,
    /// Canonical endpoint ID if explicitly routed via `AudioPolicyConfig` (`None` = System Default).
    pub routed_device_id: Option<String>,
}

fn query_pid_exe_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(handle);
        if ok.is_ok() && size > 0 {
            Some(String::from_utf16_lossy(&buf[..size as usize]))
        } else {
            None
        }
    }
}

pub fn pretty_app_audio_name(exe_path: &str, raw_display: &str) -> String {
    if !exe_path.is_empty() {
        if let Some(stem) = Path::new(exe_path).file_stem().and_then(|s| s.to_str()) {
            let lower = stem.to_ascii_lowercase();
            let mapped = match lower.as_str() {
                "steam" | "steamwebhelper" => Some("Steam"),
                "vlc" => Some("VLC Media Player"),
                "code" => Some("VS Code"),
                "obs64" | "obs32" => Some("OBS Studio"),
                "explorer" => Some("File Explorer"),
                "cs2" => Some("Counter-Strike 2"),
                "dota2" => Some("Dota 2"),
                _ => {
                    crate::media_session::find_media_app_by_exe_stem(&lower).map(|p| p.display_name)
                }
            };
            if let Some(name) = mapped {
                return name.to_string();
            }
            if !raw_display.is_empty() && !raw_display.starts_with('@') {
                return raw_display.to_string();
            }
            let mut chars = stem.chars();
            if let Some(first) = chars.next() {
                return format!("{}{}", first.to_uppercase(), chars.as_str());
            }
            return stem.to_string();
        }
    }
    if !raw_display.is_empty() && !raw_display.starts_with('@') {
        raw_display.to_string()
    } else {
        "App".to_string()
    }
}

const MAX_WEBVIEW2_PARENT_WALK_DEPTH: usize = 16;

struct SnapshotHandleGuard(HANDLE);

impl Drop for SnapshotHandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            // SAFETY: `self.0` is an owned snapshot HANDLE returned by `CreateToolhelp32Snapshot`.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Captures a single process-parent table `(pid -> (parent_pid, lowercase_exe_name))`
/// via `CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)`.
fn capture_process_tree_snapshot() -> HashMap<u32, (u32, String)> {
    let mut tree: HashMap<u32, (u32, String)> = HashMap::with_capacity(256);
    // SAFETY: `CreateToolhelp32Snapshot` handle is immediately wrapped in `SnapshotHandleGuard`
    // and `PROCESSENTRY32W.dwSize` is initialized before calling `Process32FirstW`/`Process32NextW`.
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return tree;
        };
        if snap.is_invalid() || snap.0.is_null() {
            return tree;
        }
        let _guard = SnapshotHandleGuard(snap);
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let nul_pos = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe_lower =
                    String::from_utf16_lossy(&entry.szExeFile[..nul_pos]).to_ascii_lowercase();
                tree.insert(entry.th32ProcessID, (entry.th32ParentProcessID, exe_lower));
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
    }
    tree
}

fn is_generic_webview2_non_app_host(exe_lower: &str) -> bool {
    matches!(
        exe_lower,
        "explorer.exe"
            | "svchost.exe"
            | "services.exe"
            | "wininit.exe"
            | "smss.exe"
            | "csrss.exe"
            | "runtimebroker.exe"
            | "sihost.exe"
            | "applicationframehost.exe"
            | "system"
    )
}

/// Pure, cycle-safe parent-process walk (max depth 16) resolving an `msedgewebview2.exe` PID
/// back to its real host application PID (e.g., WhatsApp, Teams, Outlook) while guarding against
/// PID reuse cycles and generic Windows shell hosts.
pub(crate) fn walk_webview2_host_pid(
    start_pid: u32,
    tree: &HashMap<u32, (u32, String)>,
) -> Option<u32> {
    if start_pid == 0 {
        return None;
    }
    let mut visited = HashSet::with_capacity(MAX_WEBVIEW2_PARENT_WALK_DEPTH + 1);
    visited.insert(start_pid);

    let mut curr = start_pid;
    for _ in 0..MAX_WEBVIEW2_PARENT_WALK_DEPTH {
        let &(parent_pid, _) = tree.get(&curr)?;
        if parent_pid == 0 || !visited.insert(parent_pid) {
            return None;
        }
        let (_, parent_exe) = tree.get(&parent_pid)?;
        if parent_exe != "msedgewebview2.exe" {
            if is_generic_webview2_non_app_host(parent_exe) {
                return None;
            }
            return Some(parent_pid);
        }
        curr = parent_pid;
    }
    None
}

fn is_webview2_exe_path(exe_path: &str) -> bool {
    Path::new(exe_path)
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("msedgewebview2.exe"))
        .unwrap_or(false)
}

/// Resolves the effective application exe path for an audio session PID, lazily walking the
/// process tree when `pid` is an `msedgewebview2.exe` subprocess so WebView2 apps (WhatsApp,
/// Teams, Outlook, etc.) merge seamlessly with their host app alongside `steamwebhelper.exe`.
fn resolve_effective_session_exe_path(
    pid: u32,
    raw_exe_path: String,
    lazy_tree: &mut Option<HashMap<u32, (u32, String)>>,
) -> String {
    if !is_webview2_exe_path(&raw_exe_path) {
        return raw_exe_path;
    }
    let tree = lazy_tree.get_or_insert_with(capture_process_tree_snapshot);
    if let Some(host_pid) = walk_webview2_host_pid(pid, tree) {
        if let Some(host_exe) = query_pid_exe_path(host_pid) {
            if !host_exe.is_empty() {
                return host_exe;
            }
        }
    }
    raw_exe_path
}

fn session_group_key(is_system: bool, exe_path: &str, pid: u32) -> String {
    if is_system {
        return "sys:sounds".to_string();
    }
    if !exe_path.is_empty() {
        if let Some(name) = Path::new(exe_path).file_name().and_then(|s| s.to_str()) {
            let lower = name.to_ascii_lowercase();
            // Group Steam helper with Steam
            if lower == "steamwebhelper.exe" {
                return "exe:steam.exe".to_string();
            }
            return format!("exe:{lower}");
        }
    }
    format!("pid:{pid}")
}

/// Enumerates all active audio render endpoints with the system default Multimedia endpoint first
/// so sessions routed onto secondary output devices remain visible and controllable.
unsafe fn enumerate_active_render_devices(enumerator: &IMMDeviceEnumerator) -> Vec<IMMDevice> {
    let mut devices: Vec<IMMDevice> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();

    let mut push_unique = |dev: IMMDevice| {
        let id = dev
            .GetId()
            .ok()
            .and_then(|pw| {
                let s = pw.to_string().ok();
                CoTaskMemFree(Some(pw.0 as *const _));
                s
            })
            .unwrap_or_default();
        if id.is_empty() || seen_ids.insert(id) {
            devices.push(dev);
        }
    };

    if let Ok(def) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) {
        push_unique(def);
    }
    if let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
        let count = collection.GetCount().unwrap_or(0).min(64);
        for idx in 0..count {
            if let Ok(dev) = collection.Item(idx) {
                push_unique(dev);
            }
        }
    }
    devices
}

/// Enumerates per-application Windows Core Audio sessions across active output devices,
/// grouped cleanly by application (merging multi-tab browsers, `steamwebhelper.exe`, and
/// `msedgewebview2.exe` subprocesses with their host apps).
pub fn list_app_audio_sessions() -> Vec<AppAudioSession> {
    let Ok(_com) = ComApartmentGuard::ensure_any() else {
        return Vec::new();
    };
    let mut grouped: HashMap<String, AppAudioSession> = HashMap::new();
    let mut lazy_proc_tree: Option<HashMap<u32, (u32, String)>> = None;
    let my_pid = std::process::id();
    let routing_supported = is_per_app_audio_routing_supported();

    'com_scope: {
        // SAFETY: COM apartment is guaranteed by `_com`; every returned COM interface and
        // `CoTaskMemFree` string pointer is checked before use.
        unsafe {
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                break 'com_scope;
            };
            let devices = enumerate_active_render_devices(&enumerator);
            for device in devices {
                let Ok(mgr): Result<IAudioSessionManager2, _> = device.Activate(CLSCTX_ALL, None)
                else {
                    continue;
                };
                let Ok(session_enum) = mgr.GetSessionEnumerator() else {
                    continue;
                };
                let Ok(count) = session_enum.GetCount() else {
                    continue;
                };

                for i in 0..count {
                    let Ok(ctrl) = session_enum.GetSession(i) else {
                        continue;
                    };
                    let Ok(state) = ctrl.GetState() else {
                        continue;
                    };
                    if state == AudioSessionStateExpired {
                        continue;
                    }
                    let Ok(ctrl2): Result<IAudioSessionControl2, _> = ctrl.cast() else {
                        continue;
                    };
                    let Ok(vol_iface): Result<ISimpleAudioVolume, _> = ctrl.cast() else {
                        continue;
                    };

                    let is_system = ctrl2.IsSystemSoundsSession() == HRESULT(0);
                    let pid = ctrl2.GetProcessId().unwrap_or(0);
                    if !is_system && pid == my_pid {
                        continue;
                    }

                    let raw_display = ctrl
                        .GetDisplayName()
                        .ok()
                        .and_then(|pw| {
                            let s = pw.to_string().ok();
                            CoTaskMemFree(Some(pw.0 as *const _));
                            s
                        })
                        .unwrap_or_default();

                    let exe_path = if is_system {
                        String::new()
                    } else {
                        let raw_exe = query_pid_exe_path(pid).unwrap_or_default();
                        resolve_effective_session_exe_path(pid, raw_exe, &mut lazy_proc_tree)
                    };

                    // The audio engine of Windows holds a session of its own; it is not an app.
                    if !is_system && exe_path.to_ascii_lowercase().ends_with("audiodg.exe") {
                        continue;
                    }
                    let key = session_group_key(is_system, &exe_path, pid);
                    let name = if is_system {
                        "System Sounds".to_string()
                    } else {
                        pretty_app_audio_name(&exe_path, &raw_display)
                    };

                    let volume = vol_iface.GetMasterVolume().unwrap_or(1.0).clamp(0.0, 1.0);
                    let muted = vol_iface.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    let is_active = state == AudioSessionStateActive;
                    let peak = ctrl
                        .cast::<IAudioMeterInformation>()
                        .ok()
                        .and_then(|m| m.GetPeakValue().ok())
                        .unwrap_or(0.0)
                        .clamp(0.0, 1.0);

                    grouped
                        .entry(key.clone())
                        .and_modify(|existing| {
                            if is_active {
                                existing.is_active = true;
                                existing.volume = volume;
                                existing.muted = muted;
                            }
                            existing.peak = existing.peak.max(peak);
                            if existing.exe_path.is_empty() && !exe_path.is_empty() {
                                existing.exe_path = exe_path.clone();
                            }
                            if !is_system && pid != 0 && !existing.pids.contains(&pid) {
                                existing.pids.push(pid);
                            }
                        })
                        .or_insert_with(|| {
                            let mut pids = Vec::new();
                            if !is_system && pid != 0 {
                                pids.push(pid);
                            }
                            AppAudioSession {
                                key,
                                name,
                                exe_path,
                                volume,
                                muted,
                                is_active,
                                peak,
                                is_system_sounds: is_system,
                                pids,
                                routed_device_id: None,
                            }
                        });
                }
            }
        }
    }

    if routing_supported {
        for sess in grouped.values_mut() {
            if sess.is_system_sounds {
                continue;
            }
            for &pid in &sess.pids {
                if let Some(dev_id) = get_pid_audio_output_device(pid) {
                    if !dev_id.is_empty() {
                        sess.routed_device_id = Some(dev_id);
                        break;
                    }
                }
            }
        }
    }

    let mut list: Vec<AppAudioSession> = grouped.into_values().collect();
    list.sort_by(|a, b| {
        // Active non-system apps first, then active/inactive System Sounds, then inactive apps alphabetically
        let rank = |s: &AppAudioSession| -> u8 {
            if s.is_active && !s.is_system_sounds {
                0
            } else if s.is_system_sounds {
                1
            } else {
                2
            }
        };
        rank(a)
            .cmp(&rank(b))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    list
}

#[derive(Debug, Clone, PartialEq)]
pub struct MediaAudioBinding {
    /// Target key accepted by `set_app_audio_volume` / `set_app_audio_mute`:
    /// either `"inst:<session_instance_id>"` (specific active browser tab/stream)
    /// or `"exe:<app.exe>"` / `"pid:<pid>"` (matched app session).
    pub target_key: String,
    /// Human-readable source label (e.g. `"Spotify"`, `"Google Chrome • Stream"`).
    pub display_label: String,
    pub volume: f32,
    pub muted: bool,
    pub is_specific_stream: bool,
}

#[derive(Debug, Clone)]
struct RawAudioSession {
    instance_id: String,
    group_key: String,
    name: String,
    raw_display: String,
    exe_path: String,
    volume: f32,
    muted: bool,
    is_active: bool,
    peak: f32,
    is_system_sounds: bool,
}

fn list_raw_audio_sessions() -> Vec<RawAudioSession> {
    let Ok(_com) = ComApartmentGuard::ensure_any() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut lazy_proc_tree: Option<HashMap<u32, (u32, String)>> = None;
    let my_pid = std::process::id();

    'com_scope: {
        unsafe {
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                break 'com_scope;
            };
            let devices = enumerate_active_render_devices(&enumerator);
            for device in devices {
                let Ok(mgr): Result<IAudioSessionManager2, _> = device.Activate(CLSCTX_ALL, None)
                else {
                    continue;
                };
                let Ok(session_enum) = mgr.GetSessionEnumerator() else {
                    continue;
                };
                let Ok(count) = session_enum.GetCount() else {
                    continue;
                };

                for i in 0..count {
                    let Ok(ctrl) = session_enum.GetSession(i) else {
                        continue;
                    };
                    let Ok(state) = ctrl.GetState() else {
                        continue;
                    };
                    if state == AudioSessionStateExpired {
                        continue;
                    }
                    let Ok(ctrl2): Result<IAudioSessionControl2, _> = ctrl.cast() else {
                        continue;
                    };
                    let Ok(vol_iface): Result<ISimpleAudioVolume, _> = ctrl.cast() else {
                        continue;
                    };

                    let is_system = ctrl2.IsSystemSoundsSession() == HRESULT(0);
                    let pid = ctrl2.GetProcessId().unwrap_or(0);
                    if !is_system && pid == my_pid {
                        continue;
                    }

                    let instance_id = ctrl2
                        .GetSessionInstanceIdentifier()
                        .ok()
                        .and_then(|pw| {
                            let s = pw.to_string().ok();
                            CoTaskMemFree(Some(pw.0 as *const _));
                            s
                        })
                        .unwrap_or_default();

                    let raw_display = ctrl
                        .GetDisplayName()
                        .ok()
                        .and_then(|pw| {
                            let s = pw.to_string().ok();
                            CoTaskMemFree(Some(pw.0 as *const _));
                            s
                        })
                        .unwrap_or_default();

                    let exe_path = if is_system {
                        String::new()
                    } else {
                        let raw_exe = query_pid_exe_path(pid).unwrap_or_default();
                        resolve_effective_session_exe_path(pid, raw_exe, &mut lazy_proc_tree)
                    };

                    let group_key = session_group_key(is_system, &exe_path, pid);
                    let name = if is_system {
                        "System Sounds".to_string()
                    } else {
                        pretty_app_audio_name(&exe_path, &raw_display)
                    };

                    let volume = vol_iface.GetMasterVolume().unwrap_or(1.0).clamp(0.0, 1.0);
                    let muted = vol_iface.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    let is_active = state == AudioSessionStateActive;
                    let peak = ctrl
                        .cast::<IAudioMeterInformation>()
                        .ok()
                        .and_then(|m| m.GetPeakValue().ok())
                        .unwrap_or(0.0)
                        .clamp(0.0, 1.0);

                    out.push(RawAudioSession {
                        instance_id,
                        group_key,
                        name,
                        raw_display,
                        exe_path,
                        volume,
                        muted,
                        is_active,
                        peak,
                        is_system_sounds: is_system,
                    });
                }
            }
        }
    }
    out
}

fn for_each_app_audio_volume(app_key: &str, mut f: impl FnMut(&ISimpleAudioVolume)) {
    let Ok(_com) = ComApartmentGuard::ensure_any() else {
        return;
    };
    let wanted_inst = app_key.strip_prefix("inst:");
    let mut lazy_proc_tree: Option<HashMap<u32, (u32, String)>> = None;
    'com_scope: {
        unsafe {
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                break 'com_scope;
            };
            let devices = enumerate_active_render_devices(&enumerator);
            for device in devices {
                let Ok(mgr): Result<IAudioSessionManager2, _> = device.Activate(CLSCTX_ALL, None)
                else {
                    continue;
                };
                let Ok(session_enum) = mgr.GetSessionEnumerator() else {
                    continue;
                };
                let Ok(count) = session_enum.GetCount() else {
                    continue;
                };

                for i in 0..count {
                    let Ok(ctrl) = session_enum.GetSession(i) else {
                        continue;
                    };
                    let Ok(ctrl2): Result<IAudioSessionControl2, _> = ctrl.cast() else {
                        continue;
                    };
                    let matched = if let Some(target_id) = wanted_inst {
                        ctrl2
                            .GetSessionInstanceIdentifier()
                            .ok()
                            .and_then(|pw| {
                                let s = pw.to_string().ok();
                                CoTaskMemFree(Some(pw.0 as *const _));
                                s
                            })
                            .map(|id| id == target_id)
                            .unwrap_or(false)
                    } else {
                        let is_system = ctrl2.IsSystemSoundsSession() == HRESULT(0);
                        let pid = ctrl2.GetProcessId().unwrap_or(0);
                        let exe_path = if is_system {
                            String::new()
                        } else {
                            let raw_exe = query_pid_exe_path(pid).unwrap_or_default();
                            resolve_effective_session_exe_path(pid, raw_exe, &mut lazy_proc_tree)
                        };
                        session_group_key(is_system, &exe_path, pid) == app_key
                    };
                    if matched {
                        if let Ok(vol_iface) = ctrl.cast::<ISimpleAudioVolume>() {
                            f(&vol_iface);
                        }
                    }
                }
            }
        }
    }
}

/// Applies volume (`0.0..=1.0`) to all Core Audio sessions matching `app_key` on the default output device.
pub fn set_app_audio_volume(app_key: &str, volume: f32) {
    if !volume.is_finite() {
        return;
    }
    let clamped = volume.clamp(0.0, 1.0);
    for_each_app_audio_volume(app_key, |vol_iface| unsafe {
        let _ = vol_iface.SetMasterVolume(clamped, std::ptr::null());
        if clamped > 0.001 {
            let _ = vol_iface.SetMute(false, std::ptr::null());
        }
    });
}

/// Whether the mixer entry belongs to the app that owns these processes or executables.
fn session_belongs_to(session: &AppAudioSession, pids: &[u32], exe_paths: &[String]) -> bool {
    !session.is_system_sounds
        && (session.pids.iter().any(|pid| pids.contains(pid))
            || exe_paths
                .iter()
                .any(|path| path.eq_ignore_ascii_case(&session.exe_path)))
}

/// Moves the volume of one app by `delta` and returns the new level, `None` if it has no audio
/// session. Enumerates every session: call it off the UI thread.
pub fn step_app_audio_volume(hwnds: &[isize], exe_paths: &[String], delta: f32) -> Option<f32> {
    let pids: Vec<u32> = hwnds
        .iter()
        .filter_map(|&hwnd| {
            let mut pid = 0;
            // SAFETY: a stale handle only leaves `pid` at zero.
            unsafe {
                GetWindowThreadProcessId(HWND(hwnd as *mut _), Some(&mut pid));
            }
            (pid != 0).then_some(pid)
        })
        .collect();
    let matched: Vec<AppAudioSession> = list_app_audio_sessions()
        .into_iter()
        .filter(|s| session_belongs_to(s, &pids, exe_paths))
        .collect();
    let level = (matched.first()?.volume + delta).clamp(0.0, 1.0);
    for session in &matched {
        set_app_audio_volume(&session.key, level);
    }
    Some(level)
}

/// Toggles/sets mute state on all Core Audio sessions matching `app_key`.
pub fn set_app_audio_mute(app_key: &str, muted: bool) {
    for_each_app_audio_volume(app_key, |vol_iface| unsafe {
        let _ = vol_iface.SetMute(muted, std::ptr::null());
    });
}

/// Switches the active Windows default playback device across Console, Multimedia & Communications roles
/// via the standard `IPolicyConfig` COM interface (same mechanism used by MyDockFinder & EarTrumpet).
pub fn set_default_audio_output_device(device_id: &str) -> bool {
    if device_id.is_empty() {
        return false;
    }

    let Ok(_com) = ComApartmentGuard::ensure_any() else {
        return false;
    };

    const CLSID_POLICY_CONFIG_CLIENT: GUID =
        GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

    let wide: Vec<u16> = OsStr::new(device_id).encode_wide().chain(Some(0)).collect();

    {
        unsafe {
            let Ok(unk): Result<IUnknown, _> =
                CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)
            else {
                return false;
            };

            let mut iface_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
            let hr = unk.query(&IID_POLICY_CONFIG, &mut iface_ptr);
            if hr.is_err() || iface_ptr.is_null() {
                return false;
            }

            // IPolicyConfig vtable:
            // 0: QueryInterface, 1: AddRef, 2: Release,
            // 3..=12: GetMixFormat..SetPropertyValue (10 methods),
            // 13: SetDefaultEndpoint(PCWSTR wszDeviceId, ERole eRole) -> HRESULT
            type ReleaseFn = unsafe extern "system" fn(*mut std::ffi::c_void) -> u32;
            type SetDefaultEndpointFn =
                unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR, ERole) -> HRESULT;

            struct RawComReleaseGuard {
                ptr: *mut std::ffi::c_void,
                release: ReleaseFn,
            }
            impl Drop for RawComReleaseGuard {
                fn drop(&mut self) {
                    // SAFETY: `ptr` is a non-null COM interface and `release` is its verified non-null
                    // `IUnknown::Release` slot (vtable index 2).
                    unsafe {
                        (self.release)(self.ptr);
                    }
                }
            }

            // SAFETY: `CoCreateInstance` succeeded with a non-null COM `IPolicyConfig` pointer.
            // On Windows 10/11, vtable slot 2 is `IUnknown::Release` and slot 13 is
            // `IPolicyConfig::SetDefaultEndpoint(PCWSTR, ERole) -> HRESULT`. We explicitly check
            // both the vtable pointer and each function slot for null before transmuting.
            let vtable = *(iface_ptr as *const *const *const std::ffi::c_void);
            if vtable.is_null() {
                return false;
            }
            let raw_release = *vtable.add(2);
            if raw_release.is_null() {
                return false;
            }
            let release: ReleaseFn = std::mem::transmute(raw_release);
            let _release_guard = RawComReleaseGuard {
                ptr: iface_ptr,
                release,
            };
            let raw_set = *vtable.add(13);
            if raw_set.is_null() {
                return false;
            }
            let set_default: SetDefaultEndpointFn = std::mem::transmute(raw_set);

            let mut ok = true;
            for role in [eConsole, eMultimedia, eCommunications] {
                let res = set_default(iface_ptr, PCWSTR(wide.as_ptr()), role);
                if res.is_err() {
                    ok = false;
                }
            }
            ok
        }
    }
}

/// Switches the active Windows default audio input (microphone) device across all roles.
pub fn set_default_audio_input_device(device_id: &str) -> bool {
    set_default_audio_output_device(device_id)
}

// ---------------------------------------------------------------------------
// HI-4: Safe Per-App Audio Output Routing (`Windows.Media.Internal.AudioPolicyConfig`)
// ---------------------------------------------------------------------------

/// Minimum Windows 10 build (1809 / RS5) supporting `AudioPolicyConfig` per-app routing.
pub const MIN_PER_APP_AUDIO_BUILD: u32 = 17_763;
/// First Windows 11 build (21H2) that introduced the updated `IAudioPolicyConfigFactory` IID.
pub const WIN11_AUDIO_POLICY_BUILD: u32 = 22_000;

/// Windows 10 (1809–22H2) `IAudioPolicyConfigFactory` IID.
pub const IID_AUDIO_POLICY_CONFIG_WIN10: GUID =
    GUID::from_u128(0x2a59116d_6c4f_45e0_a74f_707e3fef9258);
/// Windows 11 (21H2+) `IAudioPolicyConfigFactory` IID.
pub const IID_AUDIO_POLICY_CONFIG_WIN11: GUID =
    GUID::from_u128(0xab3d4648_e242_459f_b02f_541c70306324);

const MMDEVAPI_PNP_PREFIX: &str = r"\\?\SWD#MMDEVAPI#";
const DEVINTERFACE_AUDIO_RENDER_SUFFIX: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";
const DEVINTERFACE_AUDIO_CAPTURE_SUFFIX: &str = "#{2eef81be-33fa-4800-9670-1cd474972c3f}";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioRoutingError {
    UnsupportedOsBuild(u32),
    ComApartmentUnavailable,
    CombaseUnavailable,
    FactoryUnavailable(i32),
    InvalidVTable,
    InvalidInput,
    HResult(i32),
    NoMatchingSession,
}

impl std::fmt::Display for AudioRoutingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnsupportedOsBuild(b) => {
                write!(f, "per-app audio routing requires Windows build >= {MIN_PER_APP_AUDIO_BUILD} (found {b})")
            }
            Self::ComApartmentUnavailable => write!(f, "COM apartment initialization failed"),
            Self::CombaseUnavailable => write!(f, "combase.dll WinRT exports unavailable"),
            Self::FactoryUnavailable(hr) => {
                write!(
                    f,
                    "AudioPolicyConfig factory unavailable (0x{:08X})",
                    *hr as u32
                )
            }
            Self::InvalidVTable => {
                write!(f, "AudioPolicyConfig returned a null vtable or method slot")
            }
            Self::InvalidInput => write!(f, "invalid PID or audio device identifier"),
            Self::HResult(hr) => {
                write!(f, "AudioPolicyConfig returned HRESULT 0x{:08X}", *hr as u32)
            }
            Self::NoMatchingSession => write!(f, "no active audio sessions found for application"),
        }
    }
}

impl std::error::Error for AudioRoutingError {}

/// Selects the ordered pair of `IAudioPolicyConfigFactory` IIDs to probe for a given Windows build.
/// Returns `None` on builds older than Windows 10 1809 (`17763`).
pub const fn preferred_audio_policy_iids_for_build(build: u32) -> Option<[GUID; 2]> {
    if build < MIN_PER_APP_AUDIO_BUILD {
        return None;
    }
    if build >= WIN11_AUDIO_POLICY_BUILD {
        Some([IID_AUDIO_POLICY_CONFIG_WIN11, IID_AUDIO_POLICY_CONFIG_WIN10])
    } else {
        Some([IID_AUDIO_POLICY_CONFIG_WIN10, IID_AUDIO_POLICY_CONFIG_WIN11])
    }
}

/// Formats a canonical Core Audio endpoint ID (`{0.0.0.00000000}.{...}`) into the full PnP device
/// interface path expected by `Windows.Media.Internal.AudioPolicyConfig`.
/// Returns an empty string unchanged so callers can reset an app back to System Default.
pub fn pack_audio_policy_device_id(device_id: &str, is_capture: bool) -> String {
    let trimmed = device_id.trim();
    if trimmed.is_empty() || trimmed.starts_with(r"\\?\") {
        return trimmed.to_string();
    }
    let suffix = if is_capture {
        DEVINTERFACE_AUDIO_CAPTURE_SUFFIX
    } else {
        DEVINTERFACE_AUDIO_RENDER_SUFFIX
    };
    format!("{MMDEVAPI_PNP_PREFIX}{trimmed}{suffix}")
}

/// Unpacks a full `SWD#MMDEVAPI` PnP device interface path back to the canonical Core Audio
/// endpoint ID (case-insensitive prefix/suffix stripping).
pub fn unpack_audio_policy_device_id(raw: &str) -> String {
    let mut s = raw.trim();
    if s.len() >= MMDEVAPI_PNP_PREFIX.len()
        && s[..MMDEVAPI_PNP_PREFIX.len()].eq_ignore_ascii_case(MMDEVAPI_PNP_PREFIX)
    {
        s = &s[MMDEVAPI_PNP_PREFIX.len()..];
    }
    for suffix in [
        DEVINTERFACE_AUDIO_RENDER_SUFFIX,
        DEVINTERFACE_AUDIO_CAPTURE_SUFFIX,
    ] {
        if s.len() >= suffix.len() && s[s.len() - suffix.len()..].eq_ignore_ascii_case(suffix) {
            s = &s[..s.len() - suffix.len()];
            break;
        }
    }
    s.to_string()
}

type FnWindowsCreateString =
    unsafe extern "system" fn(*const u16, u32, *mut *mut c_void) -> HRESULT;
type FnWindowsDeleteString = unsafe extern "system" fn(*mut c_void) -> HRESULT;
type FnWindowsGetStringRawBuffer = unsafe extern "system" fn(*mut c_void, *mut u32) -> *const u16;
type FnRoGetActivationFactory =
    unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;

type FnComRelease = unsafe extern "system" fn(*mut c_void) -> u32;
type FnSetPersistedDefaultAudioEndpoint =
    unsafe extern "system" fn(*mut c_void, u32, i32, i32, *mut c_void) -> HRESULT;
type FnGetPersistedDefaultAudioEndpoint =
    unsafe extern "system" fn(*mut c_void, u32, i32, i32, *mut *mut c_void) -> HRESULT;

struct CombaseApi {
    _module: HMODULE,
    create_string: FnWindowsCreateString,
    delete_string: FnWindowsDeleteString,
    get_string_raw_buffer: FnWindowsGetStringRawBuffer,
    get_activation_factory: FnRoGetActivationFactory,
}

// SAFETY: `combase.dll` module handle and its exported WinRT C entry points live for the entire
// process lifetime (`OnceLock`) and are thread-safe to invoke from any COM-initialized thread.
unsafe impl Send for CombaseApi {}
unsafe impl Sync for CombaseApi {}

static COMBASE_API: OnceLock<Option<CombaseApi>> = OnceLock::new();
static PER_APP_ROUTING_SUPPORTED: OnceLock<bool> = OnceLock::new();

fn load_combase_api() -> Option<&'static CombaseApi> {
    COMBASE_API
        .get_or_init(|| {
            // SAFETY: Prefers already-loaded `combase.dll` via `GetModuleHandleW`, falling back
            // strictly to System32 via `LoadLibraryExW(..., LOAD_LIBRARY_SEARCH_SYSTEM32)`.
            let hmod = unsafe {
                GetModuleHandleW(w!("combase.dll")).ok().or_else(|| {
                    LoadLibraryExW(w!("combase.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()
                })?
            };
            if hmod.0.is_null() {
                return None;
            }
            // SAFETY: `hmod` is a valid loaded `combase.dll` module and all export names are
            // NUL-terminated ASCII C strings matching documented WinRT combase.dll exports.
            let (p_create, p_delete, p_buf, p_factory) = unsafe {
                (
                    GetProcAddress(hmod, s!("WindowsCreateString"))?,
                    GetProcAddress(hmod, s!("WindowsDeleteString"))?,
                    GetProcAddress(hmod, s!("WindowsGetStringRawBuffer"))?,
                    GetProcAddress(hmod, s!("RoGetActivationFactory"))?,
                )
            };
            // SAFETY: Function pointer signatures match the exact Windows SDK `combase.dll` ABI.
            let (create_string, delete_string, get_string_raw_buffer, get_activation_factory) =
                unsafe {
                    (
                        std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnWindowsCreateString,
                        >(p_create),
                        std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnWindowsDeleteString,
                        >(p_delete),
                        std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnWindowsGetStringRawBuffer,
                        >(p_buf),
                        std::mem::transmute::<
                            unsafe extern "system" fn() -> isize,
                            FnRoGetActivationFactory,
                        >(p_factory),
                    )
                };
            Some(CombaseApi {
                _module: hmod,
                create_string,
                delete_string,
                get_string_raw_buffer,
                get_activation_factory,
            })
        })
        .as_ref()
}

struct HStringGuard {
    api: &'static CombaseApi,
    raw: *mut c_void,
}

impl HStringGuard {
    fn from_str(api: &'static CombaseApi, s: &str) -> Result<Self, AudioRoutingError> {
        if s.is_empty() {
            // In WinRT, a null HSTRING represents the empty string (used to reset a PID to Default).
            return Ok(Self {
                api,
                raw: std::ptr::null_mut(),
            });
        }
        let wide: Vec<u16> = s.encode_utf16().collect();
        let len_u32 = u32::try_from(wide.len()).map_err(|_| AudioRoutingError::InvalidInput)?;
        let mut raw: *mut c_void = std::ptr::null_mut();
        // SAFETY: `wide` lives across `WindowsCreateString` and `raw` is a valid out-pointer.
        let hr = unsafe { (api.create_string)(wide.as_ptr(), len_u32, &mut raw) };
        if hr.is_err() {
            return Err(AudioRoutingError::HResult(hr.0));
        }
        Ok(Self { api, raw })
    }

    fn from_owned_raw(api: &'static CombaseApi, raw: *mut c_void) -> Self {
        Self { api, raw }
    }

    fn raw(&self) -> *mut c_void {
        self.raw
    }

    fn to_string_lossy(&self) -> Option<String> {
        if self.raw.is_null() {
            return None;
        }
        let mut len: u32 = 0;
        // SAFETY: `self.raw` is a valid owned HSTRING and `len` is a valid out-pointer.
        let buf = unsafe { (self.api.get_string_raw_buffer)(self.raw, &mut len) };
        if buf.is_null() || len == 0 {
            return None;
        }
        // SAFETY: `WindowsGetStringRawBuffer` guarantees `buf` points to `len` valid UTF-16 code units
        // for the lifetime of `self.raw`.
        let slice = unsafe { std::slice::from_raw_parts(buf, len as usize) };
        Some(String::from_utf16_lossy(slice))
    }
}

impl Drop for HStringGuard {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            // SAFETY: `self.raw` is an owned HSTRING created by `WindowsCreateString` or returned
            // by `GetPersistedDefaultAudioEndpoint`, freed exactly once on drop.
            unsafe {
                let _ = (self.api.delete_string)(self.raw);
            }
            self.raw = std::ptr::null_mut();
        }
    }
}

/// RAII wrapper for a raw COM interface pointer that releases via verified `IUnknown::Release`
/// (vtable slot 2) on every exit path, guaranteeing zero leaks on early returns.
struct RawComPtrGuard {
    ptr: *mut c_void,
    release: FnComRelease,
}

impl Drop for RawComPtrGuard {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: `self.ptr` is an owned COM interface pointer and `self.release` was validated
            // non-null from its vtable slot 2 (`IUnknown::Release`).
            unsafe {
                (self.release)(self.ptr);
            }
            self.ptr = std::ptr::null_mut();
        }
    }
}

struct AudioPolicyFactoryGuard {
    api: &'static CombaseApi,
    com_ptr: RawComPtrGuard,
    set_persisted: FnSetPersistedDefaultAudioEndpoint,
    get_persisted: FnGetPersistedDefaultAudioEndpoint,
}

impl AudioPolicyFactoryGuard {
    fn acquire() -> Result<Self, AudioRoutingError> {
        let build = crate::system_ops::get_windows_build_number();
        let iids = preferred_audio_policy_iids_for_build(build)
            .ok_or(AudioRoutingError::UnsupportedOsBuild(build))?;
        let api = load_combase_api().ok_or(AudioRoutingError::CombaseUnavailable)?;
        let class_hstr = HStringGuard::from_str(api, "Windows.Media.Internal.AudioPolicyConfig")?;

        let mut factory_ptr: *mut c_void = std::ptr::null_mut();
        let mut last_hr = HRESULT(-1);
        for iid in &iids {
            factory_ptr = std::ptr::null_mut();
            // SAFETY: `class_hstr.raw()` is a valid non-null WinRT HSTRING, `iid` is a valid GUID,
            // and `factory_ptr` receives an owned COM reference on `hr.is_ok()`.
            let hr =
                unsafe { (api.get_activation_factory)(class_hstr.raw(), iid, &mut factory_ptr) };
            last_hr = hr;
            if hr.is_ok() && !factory_ptr.is_null() {
                break;
            }
            factory_ptr = std::ptr::null_mut();
        }
        if factory_ptr.is_null() {
            return Err(AudioRoutingError::FactoryUnavailable(last_hr.0));
        }

        // SAFETY: `RoGetActivationFactory` succeeded for a known build-guarded
        // `IAudioPolicyConfigFactory` IID (`Win10 1809+` / `Win11 21H2+`) and returned a non-null
        // COM object pointer. We validate the vtable pointer and slot 2 (`IUnknown::Release`) FIRST
        // and wrap ownership in `RawComPtrGuard` before reading slots 25/26 so no early return can leak.
        unsafe {
            let vtable_ptr = *(factory_ptr as *const *const *const c_void);
            if vtable_ptr.is_null() {
                return Err(AudioRoutingError::InvalidVTable);
            }
            let raw_release = *vtable_ptr.add(2);
            if raw_release.is_null() {
                return Err(AudioRoutingError::InvalidVTable);
            }
            let release: FnComRelease = std::mem::transmute(raw_release);
            let com_ptr = RawComPtrGuard {
                ptr: factory_ptr,
                release,
            };

            // On Windows 10 (1809+, IID 2a59116d-...) and Windows 11 (21H2+, IID ab3d4648-...):
            // slot 25 = SetPersistedDefaultAudioEndpoint(pid, flow, role, hstring_device_id)
            // slot 26 = GetPersistedDefaultAudioEndpoint(pid, flow, role, *mut hstring_device_id)
            let raw_set = *vtable_ptr.add(25);
            let raw_get = *vtable_ptr.add(26);
            if raw_set.is_null() || raw_get.is_null() {
                return Err(AudioRoutingError::InvalidVTable);
            }
            let set_persisted: FnSetPersistedDefaultAudioEndpoint = std::mem::transmute(raw_set);
            let get_persisted: FnGetPersistedDefaultAudioEndpoint = std::mem::transmute(raw_get);

            Ok(Self {
                api,
                com_ptr,
                set_persisted,
                get_persisted,
            })
        }
    }

    fn set_persisted_render(&self, pid: u32, device_id: &str) -> Result<(), AudioRoutingError> {
        let packed = pack_audio_policy_device_id(device_id, false);
        let h_dev = HStringGuard::from_str(self.api, &packed)?;
        let mut any_ok = false;
        let mut last_err = HRESULT(-1);
        for role in 0..=2i32 {
            // SAFETY: `self.com_ptr.ptr` is an owned live `IAudioPolicyConfigFactory` instance,
            // `self.set_persisted` is verified non-null slot 25, and `h_dev.raw()` is a valid
            // HSTRING (or null HSTRING for empty/default reset) alive across the call.
            let hr = unsafe { (self.set_persisted)(self.com_ptr.ptr, pid, 0, role, h_dev.raw()) };
            if hr.is_ok() {
                any_ok = true;
            } else {
                last_err = hr;
            }
        }
        if any_ok {
            Ok(())
        } else {
            Err(AudioRoutingError::HResult(last_err.0))
        }
    }

    fn get_persisted_render(&self, pid: u32) -> Option<String> {
        let mut out_raw: *mut c_void = std::ptr::null_mut();
        // SAFETY: `self.com_ptr.ptr` is an owned live `IAudioPolicyConfigFactory` instance and
        // `self.get_persisted` is verified non-null slot 26; `out_raw` is wrapped in `HStringGuard`
        // immediately on success.
        let hr = unsafe { (self.get_persisted)(self.com_ptr.ptr, pid, 0, 0, &mut out_raw) };
        if hr.is_err() || out_raw.is_null() {
            return None;
        }
        let guard = HStringGuard::from_owned_raw(self.api, out_raw);
        let unpacked = unpack_audio_policy_device_id(&guard.to_string_lossy()?);
        if unpacked.is_empty() {
            None
        } else {
            Some(unpacked)
        }
    }
}

/// Returns `true` when Windows supports safe per-app output device routing via
/// `Windows.Media.Internal.AudioPolicyConfig` on the current OS build (cached once).
/// When `false`, UI callers should hide the per-app device selector gracefully.
pub fn is_per_app_audio_routing_supported() -> bool {
    *PER_APP_ROUTING_SUPPORTED.get_or_init(|| {
        let Ok(_com) = ComApartmentGuard::ensure_any() else {
            return false;
        };
        // `AudioPolicyFactoryGuard` must drop and call `IUnknown::Release` STRICTLY BEFORE
        // `_com` runs `CoUninitialize()` (in Rust 2021, tail-expression temporaries drop after
        // local `let` bindings, which would unload `AudioSes.dll` before `Release`).
        let ok = AudioPolicyFactoryGuard::acquire().is_ok();
        drop(_com);
        ok
    })
}

/// Routes a single process ID's audio output across Console, Multimedia, and Communications roles.
/// Pass an empty `device_id` (`""`) to reset the process back to the Windows System Default device.
pub fn set_pid_audio_output_device(pid: u32, device_id: &str) -> Result<(), AudioRoutingError> {
    if pid == 0 || device_id.contains('\0') {
        return Err(AudioRoutingError::InvalidInput);
    }
    let _com =
        ComApartmentGuard::ensure_any().map_err(|_| AudioRoutingError::ComApartmentUnavailable)?;
    let factory = AudioPolicyFactoryGuard::acquire()?;
    factory.set_persisted_render(pid, device_id)
}

/// Queries the persisted per-app render device ID for `pid`, returning `None` when the app uses
/// the Windows System Default device or when `AudioPolicyConfig` is unsupported.
pub fn get_pid_audio_output_device(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let Ok(_com) = ComApartmentGuard::ensure_any() else {
        return None;
    };
    let factory = AudioPolicyFactoryGuard::acquire().ok()?;
    factory.get_persisted_render(pid)
}

/// Routes every active audio session PID belonging to `app_key` (including grouped WebView2 and
/// Steam helper subprocesses across all active render endpoints) to `device_id`.
/// Pass `device_id = ""` (or call [`reset_app_audio_output_device`]) to restore System Default.
pub fn set_app_audio_output_device(
    app_key: &str,
    device_id: &str,
) -> Result<usize, AudioRoutingError> {
    if app_key.trim().is_empty() || app_key == "sys:sounds" || device_id.contains('\0') {
        return Err(AudioRoutingError::InvalidInput);
    }
    let _com =
        ComApartmentGuard::ensure_any().map_err(|_| AudioRoutingError::ComApartmentUnavailable)?;
    let factory = AudioPolicyFactoryGuard::acquire()?;
    let sessions = list_app_audio_sessions();
    let Some(target) = sessions
        .into_iter()
        .find(|s| !s.is_system_sounds && s.key == app_key)
    else {
        return Err(AudioRoutingError::NoMatchingSession);
    };
    if target.pids.is_empty() {
        return Err(AudioRoutingError::NoMatchingSession);
    }

    let mut routed = 0usize;
    let mut last_err = None;
    for pid in target.pids {
        match factory.set_persisted_render(pid, device_id) {
            Ok(()) => routed += 1,
            Err(e) => last_err = Some(e),
        }
    }
    if routed > 0 {
        Ok(routed)
    } else {
        Err(last_err.unwrap_or(AudioRoutingError::NoMatchingSession))
    }
}

/// Resets every active audio session PID belonging to `app_key` back to Windows System Default.
pub fn reset_app_audio_output_device(app_key: &str) -> Result<usize, AudioRoutingError> {
    set_app_audio_output_device(app_key, "")
}

fn canonical_media_source_aliases(raw: &str) -> &'static [&'static str] {
    let l = raw.to_ascii_lowercase();
    if l.contains("msedge") || l.contains("edge") {
        &["msedge", "microsoft edge"]
    } else if l.contains("chrome") {
        &["chrome", "google chrome"]
    } else if l.contains("firefox")
        || l.contains("308046b0af4a39cb")
        || l.contains("e7cf176e110c211b")
    {
        &["firefox", "mozilla firefox"]
    } else if l.contains("brave") {
        &["brave"]
    } else if l.contains("opera") {
        &["opera"]
    } else if l.contains("vivaldi") {
        &["vivaldi"]
    } else if l.contains("arc") {
        &["arc"]
    } else if l.contains("zen") {
        &["zen"]
    } else if l.contains("spotify") {
        &["spotify"]
    } else if l.contains("vlc") {
        &["vlc"]
    } else if l.contains("aimp") {
        &["aimp"]
    } else if l.contains("foobar") {
        &["foobar2000", "foobar"]
    } else if l.contains("mpv") {
        &["mpv"]
    } else if l.contains("telegram") {
        &["telegram"]
    } else if l.contains("discord") {
        &["discord"]
    } else if l.contains("applemusic") || l.contains("apple music") || l.contains("itunes") {
        &["applemusic", "itunes", "apple music"]
    } else if l.contains("musicbee") {
        &["musicbee"]
    } else if l.contains("potplayer") {
        &["potplayermini64", "potplayermini", "potplayer"]
    } else if l.contains("yandexmusic") {
        &["yandexmusic", "яндекс музыка"]
    } else if l.contains("yandex") {
        &["yandex", "browser", "yandex browser"]
    } else {
        &[]
    }
}

fn extract_source_stem(source_app: &str) -> String {
    let after_bang = source_app.rsplit('!').next().unwrap_or(source_app);
    let base = after_bang.rsplit(['\\', '/']).next().unwrap_or(after_bang);
    let before_pkg = base.split('_').next().unwrap_or(base);
    let trimmed = before_pkg
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE")
        .trim();
    if trimmed.is_empty() {
        source_app
            .split('_')
            .next()
            .unwrap_or(source_app)
            .trim_end_matches(".exe")
            .trim_end_matches(".EXE")
            .to_ascii_lowercase()
    } else {
        trimmed.to_ascii_lowercase()
    }
}

/// Finds the per-application Windows Core Audio session matching an SMTC `source_app` AUMID/exe name.
/// Returns `None` when no session matches so callers never accidentally adjust an unrelated app.
pub fn find_audio_session_for_media_source<'a>(
    source_app: &str,
    sessions: &'a [AppAudioSession],
) -> Option<&'a AppAudioSession> {
    let clean = source_app.trim();
    if clean.is_empty() {
        return None;
    }

    let aliases = canonical_media_source_aliases(clean);
    let profile = crate::media_session::find_media_app_by_source(clean);
    let profile_name_l = profile.map(|p| p.display_name.to_lowercase());
    let src_stem = extract_source_stem(clean);
    let src_lower = clean.to_ascii_lowercase();

    let mut best: Option<(i32, &'a AppAudioSession)> = None;
    for sess in sessions {
        if sess.is_system_sounds {
            continue;
        }
        let key_stem = sess
            .key
            .strip_prefix("exe:")
            .unwrap_or(&sess.key)
            .trim_end_matches(".exe")
            .to_ascii_lowercase();
        let exe_stem = Path::new(&sess.exe_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let name_l = sess.name.to_lowercase();

        let profile_match = profile
            .map(|p| {
                p.exe_stems.iter().any(|&s| s == key_stem || s == exe_stem)
                    || profile_name_l
                        .as_deref()
                        .map(|pn| pn == name_l)
                        .unwrap_or(false)
            })
            .unwrap_or(false);

        let mut score = 0i32;
        if !src_stem.is_empty()
            && (src_stem == key_stem || src_stem == exe_stem || src_stem == name_l)
        {
            score = 100;
        } else if profile_match
            || aliases
                .iter()
                .any(|a| *a == key_stem || *a == exe_stem || *a == name_l)
        {
            score = 90;
        } else if (!src_stem.is_empty()
            && src_stem.len() >= 3
            && (key_stem.contains(&src_stem)
                || exe_stem.contains(&src_stem)
                || name_l.contains(&src_stem)
                || (!key_stem.is_empty() && key_stem.len() >= 3 && src_lower.contains(&key_stem))
                || (!exe_stem.is_empty() && exe_stem.len() >= 3 && src_lower.contains(&exe_stem))))
            || aliases
                .iter()
                .any(|a| key_stem.contains(a) || exe_stem.contains(a) || name_l.contains(a))
        {
            score = 60;
        }

        if score < 60 {
            continue;
        }
        if sess.is_active {
            score += 15;
        }
        if sess.peak > 0.001 {
            score += 5;
        }
        if best.map(|(bs, _)| score > bs).unwrap_or(true) {
            best = Some((score, sess));
        }
    }

    best.map(|(_, s)| s)
}

/// Resolves the live Core Audio mixer session for a specific SMTC `source_app` (e.g. Spotify or Edge).
/// Returns `None` when no session matches so callers never accidentally adjust an unrelated app.
pub fn resolve_media_source_audio(source_app: &str) -> Option<AppAudioSession> {
    if source_app.trim().is_empty() {
        return None;
    }
    let sessions = list_app_audio_sessions();
    find_audio_session_for_media_source(source_app, &sessions).cloned()
}

fn score_raw_session_for_source(
    source_app: &str,
    track_title: &str,
    sess: &RawAudioSession,
) -> i32 {
    if sess.is_system_sounds {
        return 0;
    }
    let clean = source_app.trim();
    let aliases = canonical_media_source_aliases(clean);
    let src_stem = extract_source_stem(clean);
    let src_lower = clean.to_ascii_lowercase();

    let key_stem = sess
        .group_key
        .strip_prefix("exe:")
        .unwrap_or(&sess.group_key)
        .trim_end_matches(".exe")
        .to_ascii_lowercase();
    let exe_stem = Path::new(&sess.exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let name_l = sess.name.to_lowercase();

    let mut score = 0i32;
    if !src_stem.is_empty() && (src_stem == key_stem || src_stem == exe_stem || src_stem == name_l)
    {
        score = 100;
    } else if aliases
        .iter()
        .any(|a| *a == key_stem || *a == exe_stem || *a == name_l)
    {
        score = 90;
    } else if (!src_stem.is_empty()
        && src_stem.len() >= 3
        && (key_stem.contains(&src_stem)
            || exe_stem.contains(&src_stem)
            || name_l.contains(&src_stem)
            || (!key_stem.is_empty() && key_stem.len() >= 3 && src_lower.contains(&key_stem))
            || (!exe_stem.is_empty() && exe_stem.len() >= 3 && src_lower.contains(&exe_stem))))
        || aliases
            .iter()
            .any(|a| key_stem.contains(a) || exe_stem.contains(a) || name_l.contains(a))
    {
        score = 60;
    }

    if score < 60 {
        return 0;
    }
    if sess.is_active {
        score += 20;
    }
    if sess.peak > 0.0005 {
        score += 18;
    }
    let title_l = track_title.trim().to_lowercase();
    if title_l.len() >= 4 && !sess.raw_display.is_empty() && !sess.raw_display.starts_with('@') {
        let disp_l = sess.raw_display.to_lowercase();
        if disp_l.contains(&title_l) || title_l.contains(&disp_l) {
            score += 35;
        }
    }
    score
}

fn select_media_audio_binding_from_raw(
    source_app: &str,
    track_title: &str,
    is_playing: bool,
    raw: &[RawAudioSession],
) -> Option<MediaAudioBinding> {
    let mut matched: Vec<(i32, &RawAudioSession)> = raw
        .iter()
        .filter_map(|s| {
            let sc = score_raw_session_for_source(source_app, track_title, s);
            if sc >= 60 {
                Some((sc, s))
            } else {
                None
            }
        })
        .collect();

    if matched.is_empty() && is_playing {
        // Fallback for unrecognized PWA/UWP AUMIDs ONLY when there is a single unambiguous
        // actively audible non-system stream — never touches Master System Volume.
        let audible: Vec<&RawAudioSession> = raw
            .iter()
            .filter(|s| !s.is_system_sounds && s.is_active && s.peak > 0.001)
            .collect();
        if audible.len() == 1 {
            let s = audible[0];
            let target_key = if !s.instance_id.is_empty() {
                format!("inst:{}", s.instance_id)
            } else {
                s.group_key.clone()
            };
            return Some(MediaAudioBinding {
                target_key,
                display_label: s.name.clone(),
                volume: s.volume.clamp(0.0, 1.0),
                muted: s.muted,
                is_specific_stream: !s.instance_id.is_empty(),
            });
        }
        return None;
    }

    if matched.is_empty() {
        return None;
    }

    matched.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| {
                b.1.peak
                    .partial_cmp(&a.1.peak)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| b.1.is_active.cmp(&a.1.is_active))
    });

    let best = matched[0].1;
    let same_app_count = matched
        .iter()
        .filter(|(_, s)| s.group_key == best.group_key)
        .count();

    // When a browser or app exposes multiple distinct audio sessions (e.g. separate tabs/streams),
    // bind directly to the specific active/audible session instance instead of mutating all tabs!
    let use_instance = same_app_count > 1
        && !best.instance_id.is_empty()
        && (best.peak > 0.0005 || matched[0].0 > matched.get(1).map(|m| m.0).unwrap_or(0));

    let (target_key, display_label, is_specific_stream) = if use_instance {
        (
            format!("inst:{}", best.instance_id),
            format!("{} • Stream", best.name),
            true,
        )
    } else {
        (best.group_key.clone(), best.name.clone(), false)
    };

    Some(MediaAudioBinding {
        target_key,
        display_label,
        volume: best.volume.clamp(0.0, 1.0),
        muted: best.muted,
        is_specific_stream,
    })
}

/// Resolves the per-app or per-stream Core Audio target for an SMTC media session.
/// Never falls back to Master System Volume.
pub fn resolve_media_source_audio_binding(
    source_app: &str,
    track_title: &str,
    is_playing: bool,
) -> Option<MediaAudioBinding> {
    let raw = list_raw_audio_sessions();
    select_media_audio_binding_from_raw(source_app, track_title, is_playing, &raw)
}

/// Spatial Audio encoder option for the default Windows audio output endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpatialAudioOption {
    /// Empty string for "Off", otherwise the WinRT `SpatialAudioFormatSubtype` GUID string.
    pub id: String,
    pub name: String,
    pub is_active: bool,
}

fn run_audio_mta<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    if let Ok(guard) = ComApartmentGuard::init_mta() {
        let res = f();
        drop(guard);
        return Some(res);
    }
    std::thread::Builder::new()
        .name("glass-spatial-audio".into())
        .spawn(move || {
            let Ok(guard) = ComApartmentGuard::init_mta() else {
                return None;
            };
            let res = f();
            drop(guard);
            Some(res)
        })
        .ok()?
        .join()
        .ok()
        .flatten()
}

fn has_installed_package_prefix(prefixes: &[&str]) -> bool {
    let roots = [
        (
            HKEY_LOCAL_MACHINE,
            windows::core::w!(r"SOFTWARE\Classes\ActivatableClasses\Package"),
        ),
        (
            HKEY_CURRENT_USER,
            windows::core::w!(
                r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages"
            ),
        ),
    ];
    for (root, subkey) in roots {
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(root, subkey, 0, KEY_READ, &mut hkey).is_err() {
                continue;
            }
            let mut idx = 0u32;
            let mut buf = [0u16; 260];
            loop {
                let mut len = buf.len() as u32;
                let res = RegEnumKeyExW(
                    hkey,
                    idx,
                    windows::core::PWSTR(buf.as_mut_ptr()),
                    &mut len,
                    None,
                    windows::core::PWSTR::null(),
                    None,
                    None,
                );
                if res.is_err() {
                    break;
                }
                let name = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
                if prefixes.iter().any(|p| name.starts_with(p)) {
                    let _ = RegCloseKey(hkey);
                    return true;
                }
                idx += 1;
            }
            let _ = RegCloseKey(hkey);
        }
    }
    false
}

/// Enumerates available Windows Spatial Audio formats on the current default playback endpoint
/// (`Off`, `Windows Sonic for Headphones`, `DTS Headphone:X`, `DTS:X Ultra`, `Dolby Atmos`, etc.).
pub fn list_spatial_audio_options(off_label: &str) -> Vec<SpatialAudioOption> {
    let off_text = off_label.to_string();
    run_audio_mta(move || {
        let Ok(dev_id) = MediaDevice::GetDefaultAudioRenderId(AudioDeviceRole::Default) else {
            return Vec::new();
        };
        let Ok(cfg) = SpatialAudioDeviceConfiguration::GetForDeviceId(&dev_id) else {
            return Vec::new();
        };
        if !cfg.IsSpatialAudioSupported().unwrap_or(false) {
            return Vec::new();
        }
        let active_raw = cfg
            .ActiveSpatialAudioFormat()
            .map(|h| h.to_string())
            .unwrap_or_default();
        let active_norm = active_raw.trim().to_ascii_uppercase();

        let mut opts = vec![SpatialAudioOption {
            id: String::new(),
            name: off_text,
            is_active: active_norm.is_empty(),
        }];

        let has_dts = has_installed_package_prefix(&["dtsinc."]);
        let has_dolby = has_installed_package_prefix(&["dolbylaboratories."]);

        let candidates: Vec<(Option<HSTRING>, &str, bool)> = vec![
            (
                SpatialAudioFormatSubtype::WindowsSonic().ok(),
                "Windows Sonic for Headphones",
                true,
            ),
            (
                SpatialAudioFormatSubtype::DTSHeadphoneX().ok(),
                "DTS Headphone:X",
                has_dts,
            ),
            (
                SpatialAudioFormatSubtype::DTSXUltra().ok(),
                "DTS:X Ultra",
                has_dts,
            ),
            (
                SpatialAudioFormatSubtype::DTSXForHomeTheater().ok(),
                "DTS:X for Home Theater",
                has_dts,
            ),
            (
                SpatialAudioFormatSubtype::DolbyAtmosForHeadphones().ok(),
                "Dolby Atmos for Headphones",
                has_dolby,
            ),
            (
                SpatialAudioFormatSubtype::DolbyAtmosForSpeakers().ok(),
                "Dolby Atmos for Built-in Speakers",
                has_dolby,
            ),
            (
                SpatialAudioFormatSubtype::DolbyAtmosForHomeTheater().ok(),
                "Dolby Atmos for Home Theater",
                has_dolby,
            ),
        ];

        for (guid_opt, label, pkg_installed) in candidates {
            let Some(guid_h) = guid_opt else {
                continue;
            };
            let guid_s = guid_h.to_string();
            let guid_norm = guid_s.trim().to_ascii_uppercase();
            let is_active = !active_norm.is_empty() && active_norm == guid_norm;
            let supported = cfg.IsSpatialAudioFormatSupported(&guid_h).unwrap_or(false);
            if is_active || (supported && pkg_installed) {
                opts.push(SpatialAudioOption {
                    id: guid_s,
                    name: label.to_string(),
                    is_active,
                });
            }
        }
        opts
    })
    .unwrap_or_default()
}

/// Switches the active Windows Spatial Audio format on the default playback device (`""` = Off).
pub fn set_spatial_audio_format(format_id: &str) -> bool {
    let target = format_id.to_string();
    run_audio_mta(move || {
        let Ok(dev_id) = MediaDevice::GetDefaultAudioRenderId(AudioDeviceRole::Default) else {
            return false;
        };
        let Ok(cfg) = SpatialAudioDeviceConfiguration::GetForDeviceId(&dev_id) else {
            return false;
        };
        let h = HSTRING::from(target.as_str());
        let Ok(op) = cfg.SetDefaultSpatialAudioFormatAsync(&h) else {
            return false;
        };
        let Ok(res) = op.get() else {
            return false;
        };
        res.Status().ok() == Some(SetDefaultSpatialAudioFormatStatus::Succeeded)
    })
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_and_formats_app_audio_names_cleanly() {
        assert_eq!(
            pretty_app_audio_name(r"C:\Program Files\Google\Chrome\Application\chrome.exe", ""),
            "Google Chrome"
        );
        assert_eq!(
            pretty_app_audio_name(r"C:\Users\User\AppData\Local\Discord\app\Discord.exe", ""),
            "Discord"
        );
        assert_eq!(pretty_app_audio_name(r"C:\Games\mygame.exe", ""), "Mygame");
        assert_eq!(
            session_group_key(
                false,
                r"C:\Program Files (x86)\Steam\bin\cef\steamwebhelper.exe",
                42
            ),
            "exe:steam.exe"
        );
        assert_eq!(session_group_key(true, "", 0), "sys:sounds");
    }

    #[test]
    fn matches_smtc_source_app_to_per_app_audio_session() {
        let sessions = vec![
            AppAudioSession {
                key: "sys:sounds".into(),
                name: "System Sounds".into(),
                exe_path: String::new(),
                volume: 1.0,
                muted: false,
                is_active: true,
                peak: 0.0,
                is_system_sounds: true,
                pids: Vec::new(),
                routed_device_id: None,
            },
            AppAudioSession {
                key: "exe:spotify.exe".into(),
                name: "Spotify".into(),
                exe_path: r"C:\Users\User\AppData\Roaming\Spotify\Spotify.exe".into(),
                volume: 0.45,
                muted: false,
                is_active: true,
                peak: 0.25,
                is_system_sounds: false,
                pids: Vec::new(),
                routed_device_id: None,
            },
            AppAudioSession {
                key: "exe:msedge.exe".into(),
                name: "Microsoft Edge".into(),
                exe_path: r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".into(),
                volume: 0.80,
                muted: false,
                is_active: true,
                peak: 0.1,
                is_system_sounds: false,
                pids: Vec::new(),
                routed_device_id: None,
            },
            AppAudioSession {
                key: "exe:firefox.exe".into(),
                name: "Firefox".into(),
                exe_path: r"C:\Program Files\Mozilla Firefox\firefox.exe".into(),
                volume: 0.65,
                muted: false,
                is_active: false,
                peak: 0.0,
                is_system_sounds: false,
                pids: Vec::new(),
                routed_device_id: None,
            },
            AppAudioSession {
                key: "exe:chrome.exe".into(),
                name: "Google Chrome".into(),
                exe_path: r"C:\Program Files\Google\Chrome\Application\chrome.exe".into(),
                volume: 0.55,
                muted: true,
                is_active: false,
                peak: 0.0,
                is_system_sounds: false,
                pids: Vec::new(),
                routed_device_id: None,
            },
        ];

        assert_eq!(
            find_audio_session_for_media_source(
                "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify",
                &sessions
            )
            .map(|s| s.key.as_str()),
            Some("exe:spotify.exe")
        );
        assert_eq!(
            find_audio_session_for_media_source("MSEdge", &sessions).map(|s| s.key.as_str()),
            Some("exe:msedge.exe")
        );
        assert_eq!(
            find_audio_session_for_media_source("308046B0AF4A39CB", &sessions)
                .map(|s| s.key.as_str()),
            Some("exe:firefox.exe")
        );
        assert_eq!(
            find_audio_session_for_media_source("chrome.exe", &sessions).map(|s| s.key.as_str()),
            Some("exe:chrome.exe")
        );
        assert!(find_audio_session_for_media_source("UnknownPlayerApp", &sessions).is_none());

        let extra_players = vec![
            AppAudioSession {
                key: "exe:applemusic.exe".into(),
                name: "Apple Music".into(),
                exe_path: r"C:\Program Files\WindowsApps\AppleMusic\AppleMusic.exe".into(),
                volume: 0.7,
                muted: false,
                is_active: true,
                peak: 0.2,
                is_system_sounds: false,
                pids: Vec::new(),
                routed_device_id: None,
            },
            AppAudioSession {
                key: "exe:tidal.exe".into(),
                name: "TIDAL".into(),
                exe_path: r"C:\Users\User\AppData\Local\TIDAL\TIDAL.exe".into(),
                volume: 0.8,
                muted: false,
                is_active: true,
                peak: 0.3,
                is_system_sounds: false,
                pids: Vec::new(),
                routed_device_id: None,
            },
            AppAudioSession {
                key: "exe:potplayermini64.exe".into(),
                name: "PotPlayer".into(),
                exe_path: r"C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe".into(),
                volume: 0.9,
                muted: false,
                is_active: true,
                peak: 0.25,
                is_system_sounds: false,
                pids: Vec::new(),
                routed_device_id: None,
            },
            AppAudioSession {
                key: "exe:mpc-hc64.exe".into(),
                name: "MPC-HC".into(),
                exe_path: r"C:\Program Files\MPC-HC\mpc-hc64.exe".into(),
                volume: 0.65,
                muted: false,
                is_active: true,
                peak: 0.1,
                is_system_sounds: false,
                pids: Vec::new(),
                routed_device_id: None,
            },
            AppAudioSession {
                key: "exe:aimp.exe".into(),
                name: "AIMP".into(),
                exe_path: r"C:\Program Files\AIMP\AIMP.exe".into(),
                volume: 0.75,
                muted: false,
                is_active: true,
                peak: 0.2,
                is_system_sounds: false,
                pids: Vec::new(),
                routed_device_id: None,
            },
        ];
        assert_eq!(
            find_audio_session_for_media_source(
                "AppleInc.AppleMusicWin_nzyj5cx40ttqa!App",
                &extra_players
            )
            .map(|s| s.key.as_str()),
            Some("exe:applemusic.exe")
        );
        assert_eq!(
            find_audio_session_for_media_source("TIDALPlayer.exe", &extra_players)
                .map(|s| s.key.as_str()),
            Some("exe:tidal.exe")
        );
        assert_eq!(
            find_audio_session_for_media_source("PotPlayer", &extra_players)
                .map(|s| s.key.as_str()),
            Some("exe:potplayermini64.exe")
        );
        assert_eq!(
            find_audio_session_for_media_source("mpc-hc.exe", &extra_players)
                .map(|s| s.key.as_str()),
            Some("exe:mpc-hc64.exe")
        );
        assert_eq!(
            find_audio_session_for_media_source("AIMP5.exe", &extra_players)
                .map(|s| s.key.as_str()),
            Some("exe:aimp.exe")
        );
    }

    #[test]
    fn media_audio_binding_isolates_specific_browser_stream_and_never_falls_back_to_master() {
        let raw = vec![
            RawAudioSession {
                instance_id: "edge-tab-1".into(),
                group_key: "exe:msedge.exe".into(),
                name: "Microsoft Edge".into(),
                raw_display: "Idle Tab".into(),
                exe_path: r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".into(),
                volume: 0.90,
                muted: false,
                is_active: false,
                peak: 0.0,
                is_system_sounds: false,
            },
            RawAudioSession {
                instance_id: "edge-tab-2".into(),
                group_key: "exe:msedge.exe".into(),
                name: "Microsoft Edge".into(),
                raw_display: "Lofi Hip Hop Radio - YouTube".into(),
                exe_path: r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".into(),
                volume: 0.42,
                muted: false,
                is_active: true,
                peak: 0.35,
                is_system_sounds: false,
            },
            RawAudioSession {
                instance_id: "spotify-main".into(),
                group_key: "exe:spotify.exe".into(),
                name: "Spotify".into(),
                raw_display: "Spotify".into(),
                exe_path: r"C:\Users\User\AppData\Roaming\Spotify\Spotify.exe".into(),
                volume: 0.70,
                muted: false,
                is_active: true,
                peak: 0.15,
                is_system_sounds: false,
            },
        ];

        // Multi-stream browser -> targets exact stream instance ("inst:edge-tab-2")
        let edge_binding =
            select_media_audio_binding_from_raw("MSEdge", "Lofi Hip Hop Radio", true, &raw)
                .expect("expected specific Edge stream binding");
        assert_eq!(edge_binding.target_key, "inst:edge-tab-2");
        assert!(edge_binding.is_specific_stream);
        assert!((edge_binding.volume - 0.42).abs() < 0.01);

        // Single-stream standalone app -> targets Spotify session cleanly
        let spot_binding =
            select_media_audio_binding_from_raw("Spotify.exe", "Track Name", true, &raw)
                .expect("expected Spotify binding");
        assert!(
            spot_binding.target_key == "exe:spotify.exe"
                || spot_binding.target_key == "inst:spotify-main"
        );
        assert!((spot_binding.volume - 0.70).abs() < 0.01);

        // Unmatched player -> strictly None (NEVER master volume)
        assert!(
            select_media_audio_binding_from_raw("NonExistentPlayer.exe", "Song", true, &raw)
                .is_none()
        );
    }

    #[test]
    fn audio_policy_device_id_pack_unpack_and_build_guard_work_cleanly() {
        let endpoint = "{0.0.0.00000000}.{11111111-2222-3333-4444-555555555555}";
        let packed_render = pack_audio_policy_device_id(endpoint, false);
        assert_eq!(
            packed_render,
            r"\\?\SWD#MMDEVAPI#{0.0.0.00000000}.{11111111-2222-3333-4444-555555555555}#{e6327cad-dcec-4949-ae8a-991e976a79d2}"
        );
        assert_eq!(unpack_audio_policy_device_id(&packed_render), endpoint);
        // Case-insensitive unpack & idempotent pack
        assert_eq!(
            unpack_audio_policy_device_id(&packed_render.to_uppercase()),
            endpoint.to_uppercase()
        );
        assert_eq!(
            pack_audio_policy_device_id(&packed_render, false),
            packed_render
        );

        // Capture endpoint round-trip
        let packed_cap = pack_audio_policy_device_id(endpoint, true);
        assert!(packed_cap.ends_with(DEVINTERFACE_AUDIO_CAPTURE_SUFFIX));
        assert_eq!(unpack_audio_policy_device_id(&packed_cap), endpoint);

        // Empty string stays empty (resets app to Windows System Default)
        assert_eq!(pack_audio_policy_device_id("", false), "");
        assert_eq!(pack_audio_policy_device_id("   ", false), "");

        // OS build IID selection guard
        assert!(preferred_audio_policy_iids_for_build(17_134).is_none());
        assert_eq!(
            preferred_audio_policy_iids_for_build(17_763),
            Some([IID_AUDIO_POLICY_CONFIG_WIN10, IID_AUDIO_POLICY_CONFIG_WIN11])
        );
        assert_eq!(
            preferred_audio_policy_iids_for_build(19_045),
            Some([IID_AUDIO_POLICY_CONFIG_WIN10, IID_AUDIO_POLICY_CONFIG_WIN11])
        );
        assert_eq!(
            preferred_audio_policy_iids_for_build(22_000),
            Some([IID_AUDIO_POLICY_CONFIG_WIN11, IID_AUDIO_POLICY_CONFIG_WIN10])
        );
        assert_eq!(
            preferred_audio_policy_iids_for_build(26_300),
            Some([IID_AUDIO_POLICY_CONFIG_WIN11, IID_AUDIO_POLICY_CONFIG_WIN10])
        );
    }

    #[test]
    fn webview2_parent_walk_resolves_host_respects_depth_16_and_breaks_cycles() {
        let mut tree: HashMap<u32, (u32, String)> = HashMap::new();
        // Multi-hop WebView2 -> WebView2 -> WhatsApp.exe
        tree.insert(100, (1, "whatsapp.exe".into()));
        tree.insert(200, (100, "msedgewebview2.exe".into()));
        tree.insert(300, (200, "msedgewebview2.exe".into()));
        assert_eq!(walk_webview2_host_pid(300, &tree), Some(100));

        // Direct self-cycle (10 -> 10) must terminate safely
        tree.insert(10, (10, "msedgewebview2.exe".into()));
        assert_eq!(walk_webview2_host_pid(10, &tree), None);

        // Multi-node cycle (20 -> 21 -> 22 -> 20) must terminate safely
        tree.insert(20, (21, "msedgewebview2.exe".into()));
        tree.insert(21, (22, "msedgewebview2.exe".into()));
        tree.insert(22, (20, "msedgewebview2.exe".into()));
        assert_eq!(walk_webview2_host_pid(20, &tree), None);

        // Depth > 16 chain must stop at 16 without finding the host at hop 18
        tree.insert(1000, (1, "teams.exe".into()));
        for hop in 1..=18u32 {
            tree.insert(1000 + hop, (1000 + hop - 1, "msedgewebview2.exe".into()));
        }
        assert_eq!(walk_webview2_host_pid(1018, &tree), None);
        // Within depth 16 succeeds cleanly
        assert_eq!(walk_webview2_host_pid(1016, &tree), Some(1000));

        // Orphan WebView2 under explorer.exe / svchost.exe must NOT falsely attribute to Explorer
        tree.insert(500, (1, "explorer.exe".into()));
        tree.insert(501, (500, "msedgewebview2.exe".into()));
        assert_eq!(walk_webview2_host_pid(501, &tree), None);
    }

    #[test]
    fn per_app_audio_routing_probe_and_invalid_inputs_are_safe() {
        assert_eq!(
            set_pid_audio_output_device(0, "dev"),
            Err(AudioRoutingError::InvalidInput)
        );
        assert_eq!(
            set_pid_audio_output_device(1234, "bad\0id"),
            Err(AudioRoutingError::InvalidInput)
        );
        assert_eq!(
            set_app_audio_output_device("sys:sounds", "dev"),
            Err(AudioRoutingError::InvalidInput)
        );
        // Non-mutating live COM/WinRT factory probe on this host must never panic, leak, or AV.
        let _supported = is_per_app_audio_routing_supported();
        let _cur = get_pid_audio_output_device(std::process::id());
    }
}

#[cfg(test)]
mod belongs_tests {
    use super::*;

    #[test]
    fn a_session_belongs_to_its_app_by_process_or_path() {
        let session = AppAudioSession {
            key: "k".into(),
            name: "Player".into(),
            exe_path: r"C:\Apps\Player.exe".into(),
            volume: 0.5,
            muted: false,
            is_active: true,
            peak: 0.0,
            is_system_sounds: false,
            pids: vec![7],
            routed_device_id: None,
        };
        let path = [r"c:\apps\player.EXE".to_string()];
        assert!(session_belongs_to(&session, &[7], &[]));
        assert!(session_belongs_to(&session, &[], &path));
        assert!(!session_belongs_to(&session, &[8], &[]));
        let system = AppAudioSession {
            is_system_sounds: true,
            ..session
        };
        assert!(!session_belongs_to(&system, &[7], &path));
    }
}
