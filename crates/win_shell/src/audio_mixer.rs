use crate::com_guard::ComApartmentGuard;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::{IUnknown, Interface, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Media::Audio::{
    SetDefaultSpatialAudioFormatStatus, SpatialAudioDeviceConfiguration, SpatialAudioFormatSubtype,
};
use windows::Media::Devices::{AudioDeviceRole, MediaDevice};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateActive,
    AudioSessionStateExpired, ERole, IAudioSessionControl2, IAudioSessionManager2,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    KEY_READ,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

#[derive(Debug, Clone)]
pub struct AppAudioSession {
    pub key: String,
    pub name: String,
    pub exe_path: String,
    pub volume: f32,
    pub muted: bool,
    pub is_active: bool,
    pub peak: f32,
    pub is_system_sounds: bool,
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

/// Enumerates per-application Windows Core Audio sessions on the current default output device,
/// grouped cleanly by application (so multi-tab browsers show as a single mixer slider).
pub fn list_app_audio_sessions() -> Vec<AppAudioSession> {
    let Ok(_com) = ComApartmentGuard::ensure_any() else {
        return Vec::new();
    };
    let mut grouped: HashMap<String, AppAudioSession> = HashMap::new();
    let my_pid = std::process::id();

    'com_scope: {
        unsafe {
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                break 'com_scope;
            };
            let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
                break 'com_scope;
            };
            let Ok(mgr): Result<IAudioSessionManager2, _> = device.Activate(CLSCTX_ALL, None)
            else {
                break 'com_scope;
            };
            let Ok(session_enum) = mgr.GetSessionEnumerator() else {
                break 'com_scope;
            };
            let Ok(count) = session_enum.GetCount() else {
                break 'com_scope;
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
                    query_pid_exe_path(pid).unwrap_or_default()
                };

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
                    })
                    .or_insert(AppAudioSession {
                        key,
                        name,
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
    let my_pid = std::process::id();

    'com_scope: {
        unsafe {
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                break 'com_scope;
            };
            let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
                break 'com_scope;
            };
            let Ok(mgr): Result<IAudioSessionManager2, _> = device.Activate(CLSCTX_ALL, None)
            else {
                break 'com_scope;
            };
            let Ok(session_enum) = mgr.GetSessionEnumerator() else {
                break 'com_scope;
            };
            let Ok(count) = session_enum.GetCount() else {
                break 'com_scope;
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
                    query_pid_exe_path(pid).unwrap_or_default()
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
    out
}

fn for_each_app_audio_volume(app_key: &str, mut f: impl FnMut(&ISimpleAudioVolume)) {
    let Ok(_com) = ComApartmentGuard::ensure_any() else {
        return;
    };
    let wanted_inst = app_key.strip_prefix("inst:");
    'com_scope: {
        unsafe {
            let Ok(enumerator): Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                break 'com_scope;
            };
            let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
                break 'com_scope;
            };
            let Ok(mgr): Result<IAudioSessionManager2, _> = device.Activate(CLSCTX_ALL, None)
            else {
                break 'com_scope;
            };
            let Ok(session_enum) = mgr.GetSessionEnumerator() else {
                break 'com_scope;
            };
            let Ok(count) = session_enum.GetCount() else {
                break 'com_scope;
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
                        query_pid_exe_path(pid).unwrap_or_default()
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
}
