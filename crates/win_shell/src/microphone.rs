use crate::audio_mixer::pretty_app_audio_name;
use crate::com_guard::ComApartmentGuard;
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_NO_MORE_ITEMS, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, AudioSessionStateActive, IAudioSessionControl2,
    IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegNotifyChangeKeyValue, RegOpenKeyExW, RegQueryValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_NOTIFY, KEY_READ, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
    REG_QWORD, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{
    CreateEventW, OpenProcess, QueryFullProcessImageNameW, SetEvent, WaitForMultipleObjects,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

const CONSENT_MIC_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
const CONSENT_MIC_NONPACKAGED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\NonPackaged";
const CONSENT_CAM_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam";
const CONSENT_CAM_NONPACKAGED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam\NonPackaged";

/// Returns `true` when any packaged or desktop app currently holds an active webcam ConsentStore session.
pub fn is_camera_in_use() -> bool {
    let now_ft = now_windows_filetime();
    !scan_consent_subkey(CONSENT_CAM_KEY, true, now_ft).is_empty()
        || !scan_consent_subkey(CONSENT_CAM_NONPACKAGED_KEY, false, now_ft).is_empty()
}

/// 24 hours in 100-nanosecond Windows FILETIME ticks (guards stale crash remnants).
const MAX_ACTIVE_RECORD_AGE_100NS: u64 = 24 * 60 * 60 * 10_000_000;
/// Records older than 12 hours require WASAPI capture corroboration when available.
const CORROBORATE_AGE_100NS: u64 = 12 * 60 * 60 * 10_000_000;
const EPOCH_DIFF_SECS: u64 = 11_644_473_600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveMicApp {
    pub display_name: String,
    pub is_packaged: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MicrophoneUsageState {
    pub active: bool,
    pub apps: Vec<ActiveMicApp>,
    pub unknown_active: bool,
}

impl MicrophoneUsageState {
    pub fn primary_app_names(&self) -> String {
        self.apps
            .iter()
            .map(|a| a.display_name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub trait MicrophoneActivityProvider: Send + Sync {
    fn query_usage(&self) -> MicrophoneUsageState;
}

pub struct MockMicrophoneProvider {
    pub state: MicrophoneUsageState,
}

impl MicrophoneActivityProvider for MockMicrophoneProvider {
    fn query_usage(&self) -> MicrophoneUsageState {
        self.state.clone()
    }
}

pub struct WindowsMicrophoneProvider;

impl MicrophoneActivityProvider for WindowsMicrophoneProvider {
    fn query_usage(&self) -> MicrophoneUsageState {
        query_microphone_usage_now()
    }
}

pub fn now_windows_filetime() -> u64 {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    secs.saturating_add(EPOCH_DIFF_SECS)
        .saturating_mul(10_000_000)
}

/// Evaluates whether a `ConsentStore\microphone` entry represents active usage without trusting stale crashes.
pub fn is_recent_active_record(start_ft: u64, stop_ft: u64, now_ft: u64) -> bool {
    if start_ft == 0 || stop_ft != 0 {
        return false;
    }
    if now_ft > start_ft && now_ft - start_ft > MAX_ACTIVE_RECORD_AGE_100NS {
        return false;
    }
    true
}

/// Extracts a clean user-facing application name from a NonPackaged ConsentStore subkey
/// without exposing personal folder paths (`C:\Users\<name>\...`).
pub fn parse_nonpackaged_mic_app_name(subkey: &str) -> Option<String> {
    let tail = subkey.rsplit('#').next()?.trim();
    if tail.is_empty() {
        return None;
    }
    let stem = Path::new(tail)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(tail)
        .trim();
    if stem.is_empty() {
        return None;
    }
    Some(pretty_app_audio_name(stem, ""))
}

/// Extracts a clean display name from a Packaged AppUserModelId/FamilyName subkey.
pub fn parse_packaged_mic_app_name(subkey: &str) -> Option<String> {
    let trimmed = subkey.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("NonPackaged") {
        return None;
    }
    // Strip trailing `_<publisher_hash>` if present
    let base = trimmed
        .rsplit_once('_')
        .map(|(prefix, suffix)| {
            if suffix.len() >= 11 && suffix.chars().all(|c| c.is_ascii_alphanumeric()) {
                prefix
            } else {
                trimmed
            }
        })
        .unwrap_or(trimmed);

    // Common Microsoft store prefix cleanup
    let cleaned = base
        .strip_prefix("Microsoft.")
        .or_else(|| base.strip_prefix("Windows."))
        .unwrap_or(base)
        .split('.')
        .next_back()
        .unwrap_or(base)
        .trim();
    if cleaned.is_empty() {
        return None;
    }
    Some(pretty_app_audio_name(cleaned, ""))
}

#[derive(Debug, Clone)]
struct RegConsentEntry {
    app: ActiveMicApp,
    start_ft: u64,
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

unsafe fn read_reg_u64(hkey: HKEY, name: &str) -> Option<u64> {
    let name_w = to_wide_null(name);
    let mut val_type = REG_VALUE_TYPE(0);
    let mut buf = [0u8; 8];
    let mut len = buf.len() as u32;
    let err = RegQueryValueExW(
        hkey,
        PCWSTR(name_w.as_ptr()),
        None,
        Some(&mut val_type),
        Some(buf.as_mut_ptr()),
        Some(&mut len),
    );
    if err.0 != 0 || val_type != REG_QWORD || len != 8 {
        return None;
    }
    Some(u64::from_le_bytes(buf))
}

fn scan_consent_subkey(path: &str, packaged: bool, now_ft: u64) -> Vec<RegConsentEntry> {
    let mut out = Vec::new();
    let path_w = to_wide_null(path);
    unsafe {
        let mut root = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path_w.as_ptr()),
            0,
            KEY_READ,
            &mut root,
        )
        .0 != 0
        {
            return out;
        }

        let mut idx = 0u32;
        let mut name_buf = [0u16; 512];
        loop {
            let mut name_len = name_buf.len() as u32;
            let err = RegEnumKeyExW(
                root,
                idx,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            );
            idx += 1;
            if err == ERROR_NO_MORE_ITEMS {
                break;
            }
            if err.0 != 0 || name_len == 0 {
                continue;
            }
            let sub_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            if packaged && sub_name.eq_ignore_ascii_case("NonPackaged") {
                continue;
            }

            let sub_w = to_wide_null(&sub_name);
            let mut sub_key = HKEY::default();
            if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut sub_key).0 != 0 {
                continue;
            }
            let start_ft = read_reg_u64(sub_key, "LastUsedTimeStart").unwrap_or(0);
            let stop_ft = read_reg_u64(sub_key, "LastUsedTimeStop").unwrap_or(u64::MAX);
            let _ = RegCloseKey(sub_key);

            if is_recent_active_record(start_ft, stop_ft, now_ft) {
                let display = if packaged {
                    parse_packaged_mic_app_name(&sub_name)
                } else {
                    parse_nonpackaged_mic_app_name(&sub_name)
                };
                if let Some(display_name) = display {
                    out.push(RegConsentEntry {
                        app: ActiveMicApp {
                            display_name,
                            is_packaged: packaged,
                        },
                        start_ft,
                    });
                }
            }
        }
        let _ = RegCloseKey(root);
    }
    out
}

fn query_pid_exe_stem(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 512];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(handle);
        if ok.is_ok() && size > 0 {
            let full = String::from_utf16_lossy(&buf[..size as usize]);
            return Some(pretty_app_audio_name(&full, ""));
        }
    }
    None
}

/// Non-intrusive read-only Core Audio capture-session inspection using a caller-owned
/// `IMMDeviceEnumerator` (zero per-tick COM / enumerator recreation).
/// Returns `Ok((active_capture_app_names, had_unidentified_active_capture))` or `Err(())`
/// if the enumerator should be recreated (e.g. after audio service restart).
fn query_wasapi_active_capture_apps_with(
    enumerator: &IMMDeviceEnumerator,
) -> Result<(Vec<String>, bool), ()> {
    let mut names = Vec::new();
    let mut unknown = false;
    let my_pid = std::process::id();
    let mut any_endpoint_ok = false;

    unsafe {
        for role in [eCommunications, eConsole] {
            let Ok(dev) = enumerator.GetDefaultAudioEndpoint(eCapture, role) else {
                continue;
            };
            any_endpoint_ok = true;
            let Ok(mgr): Result<IAudioSessionManager2, _> = dev.Activate(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(en) = mgr.GetSessionEnumerator() else {
                continue;
            };
            let Ok(count) = en.GetCount() else {
                continue;
            };
            for i in 0..count {
                let Ok(ctrl) = en.GetSession(i) else {
                    continue;
                };
                if ctrl.GetState().ok() != Some(AudioSessionStateActive) {
                    continue;
                }
                let Ok(ctrl2): Result<IAudioSessionControl2, _> = ctrl.cast() else {
                    unknown = true;
                    continue;
                };
                let pid = ctrl2.GetProcessId().unwrap_or(0);
                if pid == my_pid {
                    continue;
                }
                if let Some(stem) = query_pid_exe_stem(pid) {
                    names.push(stem);
                } else {
                    unknown = true;
                }
            }
        }
    }

    if !any_endpoint_ok && names.is_empty() {
        return Ok((names, unknown));
    }
    Ok((names, unknown))
}

/// Non-intrusive read-only Core Audio capture-session inspection (zero audio recording).
/// Returns `(active_capture_app_names, had_unidentified_active_capture)`.
fn query_wasapi_active_capture_apps() -> (Vec<String>, bool) {
    let Ok(_com) = ComApartmentGuard::init_mta() else {
        return (Vec::new(), false);
    };
    let enumerator: Result<IMMDeviceEnumerator, _> =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) };
    let Ok(enumerator) = enumerator else {
        return (Vec::new(), false);
    };
    query_wasapi_active_capture_apps_with(&enumerator).unwrap_or_default()
}

pub fn merge_mic_sources(
    reg_entries: Vec<(ActiveMicApp, u64)>,
    wasapi_apps: Vec<String>,
    wasapi_unknown: bool,
    now_ft: u64,
) -> MicrophoneUsageState {
    let has_any_wasapi = !wasapi_apps.is_empty() || wasapi_unknown;
    let mut apps = Vec::new();
    let mut seen = HashSet::new();

    for (app, start_ft) in reg_entries {
        let too_old_without_corroboration =
            !has_any_wasapi && now_ft > start_ft && (now_ft - start_ft > CORROBORATE_AGE_100NS);
        if too_old_without_corroboration {
            continue;
        }
        let key = app.display_name.to_ascii_lowercase();
        if seen.insert(key) {
            apps.push(app);
        }
    }

    for name in wasapi_apps {
        let key = name.to_ascii_lowercase();
        if seen.insert(key) {
            apps.push(ActiveMicApp {
                display_name: name,
                is_packaged: false,
            });
        }
    }

    let unknown_active = apps.is_empty() && wasapi_unknown;
    let active = !apps.is_empty() || unknown_active;
    MicrophoneUsageState {
        active,
        apps,
        unknown_active,
    }
}

pub fn query_microphone_usage_now() -> MicrophoneUsageState {
    let now_ft = now_windows_filetime();
    let mut reg_entries = Vec::new();
    for entry in scan_consent_subkey(CONSENT_MIC_KEY, true, now_ft) {
        reg_entries.push((entry.app, entry.start_ft));
    }
    for entry in scan_consent_subkey(CONSENT_MIC_NONPACKAGED_KEY, false, now_ft) {
        reg_entries.push((entry.app, entry.start_ft));
    }
    let (wasapi_apps, wasapi_unknown) = query_wasapi_active_capture_apps();
    merge_mic_sources(reg_entries, wasapi_apps, wasapi_unknown, now_ft)
}

/// Pure backoff policy for the microphone monitor wait timeout.
/// When idle and registry change notifications (`RegNotifyChangeKeyValue`) are armed,
/// backs off to 30s (ConsentStore apps wake in <1ms via the registry event).
pub const fn compute_mic_poll_timeout_ms(mic_active: bool, reg_watch_armed: bool) -> u32 {
    if mic_active {
        2_500
    } else if reg_watch_armed {
        30_000
    } else {
        5_000
    }
}

fn query_microphone_usage_with_enumerator(
    enumerator: &mut Option<IMMDeviceEnumerator>,
) -> MicrophoneUsageState {
    let now_ft = now_windows_filetime();
    let mut reg_entries = Vec::new();
    for entry in scan_consent_subkey(CONSENT_MIC_KEY, true, now_ft) {
        reg_entries.push((entry.app, entry.start_ft));
    }
    for entry in scan_consent_subkey(CONSENT_MIC_NONPACKAGED_KEY, false, now_ft) {
        reg_entries.push((entry.app, entry.start_ft));
    }
    if enumerator.is_none() {
        *enumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() };
    }
    let (wasapi_apps, wasapi_unknown) = if let Some(ref en) = enumerator {
        match query_wasapi_active_capture_apps_with(en) {
            Ok(res) => res,
            Err(()) => {
                *enumerator = None;
                (Vec::new(), false)
            }
        }
    } else {
        (Vec::new(), false)
    };
    merge_mic_sources(reg_entries, wasapi_apps, wasapi_unknown, now_ft)
}

struct OwnedRegKey(HKEY);
impl Drop for OwnedRegKey {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

struct OwnedEventHandle(HANDLE);
// SAFETY: Win32 event HANDLEs are kernel objects safe to signal (`SetEvent`) and wait on across threads.
unsafe impl Send for OwnedEventHandle {}
unsafe impl Sync for OwnedEventHandle {}

impl OwnedEventHandle {
    fn create(manual_reset: bool) -> Option<Self> {
        // SAFETY: Creating an unnamed Win32 event with default security attributes.
        unsafe {
            CreateEventW(None, manual_reset, false, PCWSTR::null())
                .ok()
                .map(Self)
        }
    }

    fn signal(&self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = SetEvent(self.0);
            }
        }
    }

    fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedEventHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Event-driven Windows Microphone activity watcher.
/// Initializes COM + `IMMDeviceEnumerator` ONCE per worker lifetime and uses
/// `RegNotifyChangeKeyValue` on the ConsentStore subtree for near-zero idle wakeups.
pub struct MicrophoneActivityService {
    current: Arc<Mutex<MicrophoneUsageState>>,
    stop_flag: Arc<AtomicBool>,
    stop_event: Option<Arc<OwnedEventHandle>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MicrophoneActivityService {
    pub fn start(notify_hwnd: isize, notify_msg: u32) -> Self {
        let current = Arc::new(Mutex::new(MicrophoneUsageState::default()));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_event = OwnedEventHandle::create(true).map(Arc::new);
        let cur_bg = Arc::clone(&current);
        let stop_bg = Arc::clone(&stop_flag);
        let stop_ev_bg = stop_event.clone();

        let handle = thread::Builder::new()
            .name("glass-mic-monitor".into())
            .spawn(move || {
                // Initialize COM MTA and IMMDeviceEnumerator ONCE for the worker's lifetime.
                let _com = ComApartmentGuard::init_mta().ok();
                let mut enumerator: Option<IMMDeviceEnumerator> =
                    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() };

                let reg_key = {
                    let path_w = to_wide_null(CONSENT_MIC_KEY);
                    let mut hkey = HKEY::default();
                    let ok = unsafe {
                        RegOpenKeyExW(
                            HKEY_CURRENT_USER,
                            PCWSTR(path_w.as_ptr()),
                            0,
                            KEY_READ | KEY_NOTIFY,
                            &mut hkey,
                        )
                        .0 == 0
                    };
                    if ok {
                        Some(OwnedRegKey(hkey))
                    } else {
                        None
                    }
                };
                let reg_event = OwnedEventHandle::create(false);
                let mut reg_armed = false;

                let mut last = MicrophoneUsageState::default();
                while !stop_bg.load(Ordering::Acquire) {
                    let next = query_microphone_usage_with_enumerator(&mut enumerator);
                    if next != last {
                        last = next.clone();
                        if let Ok(mut g) = cur_bg.lock() {
                            *g = next;
                        }
                        if notify_hwnd != 0 && notify_msg != 0 {
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(notify_hwnd as *mut _),
                                    notify_msg,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    }

                    if stop_bg.load(Ordering::Acquire) {
                        break;
                    }

                    if !reg_armed {
                        if let (Some(ref rk), Some(ref re)) = (&reg_key, &reg_event) {
                            let err = unsafe {
                                RegNotifyChangeKeyValue(
                                    rk.0,
                                    true,
                                    REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET,
                                    re.raw(),
                                    true,
                                )
                            };
                            reg_armed = err.0 == 0;
                        }
                    }

                    let timeout_ms = compute_mic_poll_timeout_ms(last.active, reg_armed);
                    if let Some(ref se) = stop_ev_bg {
                        let wait_res = if reg_armed {
                            if let Some(ref re) = reg_event {
                                let handles = [se.raw(), re.raw()];
                                unsafe { WaitForMultipleObjects(&handles, false, timeout_ms) }
                            } else {
                                let handles = [se.raw()];
                                unsafe { WaitForMultipleObjects(&handles, false, timeout_ms) }
                            }
                        } else {
                            let handles = [se.raw()];
                            unsafe { WaitForMultipleObjects(&handles, false, timeout_ms) }
                        };
                        if wait_res == WAIT_OBJECT_0 {
                            break;
                        }
                        if wait_res.0 == WAIT_OBJECT_0.0 + 1 {
                            reg_armed = false;
                        }
                    } else {
                        thread::sleep(std::time::Duration::from_millis(timeout_ms as u64));
                    }
                }
                drop(enumerator);
            })
            .ok();

        Self {
            current,
            stop_flag,
            stop_event,
            handle,
        }
    }

    pub fn current(&self) -> MicrophoneUsageState {
        self.current.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

impl Drop for MicrophoneActivityService {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(ref ev) = self.stop_event {
            ev.signal();
        }
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nonpackaged_subkey_sanitizes_personal_user_paths() {
        let raw = r"C:#Users#Alice#AppData#Local#Discord#app-1.0.9163#Discord.exe";
        let name = parse_nonpackaged_mic_app_name(raw).unwrap();
        assert_eq!(name, "Discord");
        assert!(!name.contains("Alice"));
    }

    #[test]
    fn packaged_subkey_strips_store_publisher_suffix() {
        let raw = "Microsoft.WindowsSoundRecorder_8wekyb3d8bbwe";
        let name = parse_packaged_mic_app_name(raw).unwrap();
        assert_eq!(name, "WindowsSoundRecorder");
    }

    #[test]
    fn active_record_filter_rejects_stopped_zero_and_stale_crash_records() {
        let now = 200_000_000_000_000u64;
        assert!(is_recent_active_record(now - 5_000_000, 0, now));
        assert!(!is_recent_active_record(
            now - 5_000_000,
            now - 1_000_000,
            now
        ));
        assert!(!is_recent_active_record(0, 0, now));
        assert!(!is_recent_active_record(
            now - MAX_ACTIVE_RECORD_AGE_100NS - 10,
            0,
            now
        ));
    }

    #[test]
    fn merge_deduplicates_apps_and_handles_mock_and_unknown_states() {
        let now = 200_000_000_000_000u64;
        let reg = vec![(
            ActiveMicApp {
                display_name: "Discord".to_string(),
                is_packaged: false,
            },
            now - 10_000_000,
        )];
        let merged = merge_mic_sources(
            reg,
            vec!["Discord".to_string(), "OBS".to_string()],
            false,
            now,
        );
        assert!(merged.active);
        assert_eq!(merged.apps.len(), 2);
        assert!(!merged.unknown_active);

        let unk = merge_mic_sources(Vec::new(), Vec::new(), true, now);
        assert!(unk.active);
        assert!(unk.unknown_active);

        let mock = MockMicrophoneProvider {
            state: merged.clone(),
        };
        assert_eq!(mock.query_usage().primary_app_names(), "Discord, OBS");
    }

    #[test]
    fn mic_poll_timeout_backs_off_when_idle_and_reg_watch_armed() {
        assert_eq!(compute_mic_poll_timeout_ms(true, true), 2_500);
        assert_eq!(compute_mic_poll_timeout_ms(true, false), 2_500);
        assert_eq!(compute_mic_poll_timeout_ms(false, true), 30_000);
        assert_eq!(compute_mic_poll_timeout_ms(false, false), 5_000);
    }
}
