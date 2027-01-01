use crate::audio_mixer::pretty_app_audio_name;
use crate::com_guard::ComApartmentGuard;
use std::collections::HashSet;
use std::ffi::c_void;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::{implement, s, Interface, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_NO_MORE_ITEMS, HANDLE, HMODULE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, AudioSessionStateActive, IAudioSessionControl2,
    IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::Media::MediaFoundation::{
    IMFSensorActivitiesReport, IMFSensorActivitiesReportCallback,
    IMFSensorActivitiesReportCallback_Impl, IMFSensorActivityMonitor, MFSTARTUP_NOSOCKET,
    MF_VERSION,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegNotifyChangeKeyValue, RegOpenKeyExW, RegQueryValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_NOTIFY, KEY_READ, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
    REG_QWORD, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{
    CreateEventW, OpenProcess, QueryFullProcessImageNameW, ResetEvent, SetEvent,
    WaitForMultipleObjects, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

const CONSENT_MIC_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";
const CONSENT_MIC_NONPACKAGED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone\NonPackaged";
const CONSENT_CAM_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam";
const CONSENT_CAM_NONPACKAGED_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\webcam\NonPackaged";

static ACTIVE_MF_CAMERA_MONITORS: AtomicUsize = AtomicUsize::new(0);
static CAMERA_MF_LIVE: AtomicBool = AtomicBool::new(false);
static CAMERA_MF_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Returns `true` when an event-driven `IMFSensorActivityMonitor` camera watcher is currently live.
pub fn is_camera_event_driven_live() -> bool {
    CAMERA_MF_LIVE.load(Ordering::Acquire)
}

/// Fallback registry query against `ConsentStore\webcam` (used when Media Foundation sensor
/// activity monitoring is unavailable, e.g. Windows 10 N/KN or builds without `mfsensorgroup.dll`).
pub fn query_camera_consent_apps() -> Vec<ActiveMicApp> {
    let now_ft = now_windows_filetime();
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for entry in scan_consent_subkey(CONSENT_CAM_KEY, true, now_ft)
        .into_iter()
        .chain(scan_consent_subkey(
            CONSENT_CAM_NONPACKAGED_KEY,
            false,
            now_ft,
        ))
    {
        let key = entry.app.display_name.to_ascii_lowercase();
        if seen.insert(key) {
            apps.push(entry.app);
        }
    }
    apps
}

fn is_camera_in_use_consent_store() -> bool {
    let now_ft = now_windows_filetime();
    !scan_consent_subkey(CONSENT_CAM_KEY, true, now_ft).is_empty()
        || !scan_consent_subkey(CONSENT_CAM_NONPACKAGED_KEY, false, now_ft).is_empty()
}

/// Returns `true` when any packaged or desktop app currently streams from a webcam.
/// Uses O(1) push-updated Media Foundation `IMFSensorActivityMonitor` state when active,
/// falling back transparently to `ConsentStore\webcam` on unsupported Windows builds.
pub fn is_camera_in_use() -> bool {
    if CAMERA_MF_LIVE.load(Ordering::Acquire) {
        return CAMERA_MF_ACTIVE.load(Ordering::Acquire);
    }
    is_camera_in_use_consent_store()
}

/// Source currently driving [`CameraUsageState`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CameraActivitySource {
    MediaFoundation,
    #[default]
    ConsentStoreFallback,
}

/// Snapshot of current webcam activity across desktop and packaged apps.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CameraUsageState {
    pub active: bool,
    pub streaming_pids: Vec<u32>,
    pub apps: Vec<ActiveMicApp>,
    pub source: CameraActivitySource,
}

impl CameraUsageState {
    pub fn primary_app_names(&self) -> String {
        self.apps
            .iter()
            .map(|a| a.display_name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// Single process sample extracted from an `IMFSensorActivitiesReport`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CameraProcessSample {
    pub pid: u32,
    pub streaming: bool,
}

/// Pure, unit-testable state machine for event-driven Media Foundation camera activity
/// with graceful fallback to `ConsentStore\webcam`.
#[derive(Debug, Clone)]
pub struct CameraActivityStateMachine {
    self_pid: u32,
    mf_available: bool,
    has_mf_report: bool,
    state: CameraUsageState,
}

impl CameraActivityStateMachine {
    pub fn new(self_pid: u32) -> Self {
        Self {
            self_pid,
            mf_available: false,
            has_mf_report: false,
            state: CameraUsageState::default(),
        }
    }

    pub fn set_mf_available(&mut self, available: bool) {
        self.mf_available = available;
        if available {
            self.state.source = CameraActivitySource::MediaFoundation;
        } else {
            self.has_mf_report = false;
            self.state.source = CameraActivitySource::ConsentStoreFallback;
        }
    }

    pub fn is_mf_available(&self) -> bool {
        self.mf_available
    }

    pub fn mark_mf_failed(&mut self) {
        self.mf_available = false;
        self.has_mf_report = false;
        self.state.source = CameraActivitySource::ConsentStoreFallback;
    }

    /// Applies an event-driven `IMFSensorActivitiesReport` sample set.
    /// Returns `true` iff the observable [`CameraUsageState`] changed.
    pub fn apply_mf_report<F>(
        &mut self,
        samples: &[CameraProcessSample],
        mut resolve_name: F,
    ) -> bool
    where
        F: FnMut(u32) -> Option<String>,
    {
        self.mf_available = true;
        self.has_mf_report = true;

        let mut streaming_pids: Vec<u32> = samples
            .iter()
            .filter(|s| s.streaming && s.pid != 0 && s.pid != self.self_pid)
            .map(|s| s.pid)
            .collect();
        streaming_pids.sort_unstable();
        streaming_pids.dedup();

        let mut seen_names = HashSet::new();
        let mut apps = Vec::new();
        for &pid in &streaming_pids {
            if let Some(name) = resolve_name(pid) {
                let trimmed = name.trim();
                if !trimmed.is_empty() && seen_names.insert(trimmed.to_ascii_lowercase()) {
                    apps.push(ActiveMicApp {
                        display_name: trimmed.to_string(),
                        is_packaged: false,
                    });
                }
            }
        }

        let next = CameraUsageState {
            active: !streaming_pids.is_empty(),
            streaming_pids,
            apps,
            source: CameraActivitySource::MediaFoundation,
        };
        if next != self.state {
            self.state = next;
            true
        } else {
            false
        }
    }

    /// Applies a `ConsentStore\webcam` fallback snapshot.
    /// Ignored once authoritative Media Foundation reports have been received (unless MF fails).
    /// Returns `true` iff the observable [`CameraUsageState`] changed.
    pub fn apply_consent_fallback(&mut self, entries: Vec<ActiveMicApp>) -> bool {
        if self.mf_available && self.has_mf_report {
            return false;
        }
        let mut seen = HashSet::new();
        let mut apps = Vec::new();
        for entry in entries {
            let trimmed = entry.display_name.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_ascii_lowercase()) {
                apps.push(ActiveMicApp {
                    display_name: trimmed.to_string(),
                    is_packaged: entry.is_packaged,
                });
            }
        }
        let next = CameraUsageState {
            active: !apps.is_empty(),
            streaming_pids: Vec::new(),
            apps,
            source: if self.mf_available {
                CameraActivitySource::MediaFoundation
            } else {
                CameraActivitySource::ConsentStoreFallback
            },
        };
        if next != self.state {
            self.state = next;
            true
        } else {
            false
        }
    }

    pub fn current(&self) -> CameraUsageState {
        self.state.clone()
    }
}

type FnMfStartup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type FnMfShutdown = unsafe extern "system" fn() -> HRESULT;
type FnMfCreateSensorActivityMonitor =
    unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT;

struct MfSensorApi {
    _mfplat: HMODULE,
    _mfsensorgroup: HMODULE,
    mf_startup: FnMfStartup,
    mf_shutdown: FnMfShutdown,
    mf_create_monitor: FnMfCreateSensorActivityMonitor,
}

// SAFETY: Loaded System32 DLL handles and exported Media Foundation entry-point function pointers
// live for the duration of the process (`OnceLock`) and are thread-safe to invoke from MTA COM threads.
unsafe impl Send for MfSensorApi {}
unsafe impl Sync for MfSensorApi {}

static MF_SENSOR_API: OnceLock<Option<MfSensorApi>> = OnceLock::new();

fn load_mf_sensor_api() -> Option<&'static MfSensorApi> {
    MF_SENSOR_API
        .get_or_init(|| {
            let mfplat_w = to_wide_null("mfplat.dll");
            let sensorgroup_w = to_wide_null("mfsensorgroup.dll");
            // SAFETY: Loading system DLLs exclusively from System32 (`LOAD_LIBRARY_SEARCH_SYSTEM32`)
            // with NUL-terminated UTF-16 names; handles stay resident for process lifetime inside `OnceLock`.
            let mfplat = unsafe {
                LoadLibraryExW(
                    PCWSTR(mfplat_w.as_ptr()),
                    None,
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
                .ok()?
            };
            // SAFETY: Same System32-restricted DLL load for `mfsensorgroup.dll`; missing DLL on
            // Win10 N/KN or pre-1809 builds simply returns `None` for graceful ConsentStore fallback.
            let mfsensorgroup = unsafe {
                LoadLibraryExW(
                    PCWSTR(sensorgroup_w.as_ptr()),
                    None,
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
                .ok()?
            };

            // SAFETY: `mfplat` and `mfsensorgroup` are valid loaded HMODULEs and symbol names are
            // NUL-terminated ASCII C strings matching the official Media Foundation exports.
            let (p_startup, p_shutdown, p_create) = unsafe {
                (
                    GetProcAddress(mfplat, s!("MFStartup"))?,
                    GetProcAddress(mfplat, s!("MFShutdown"))?,
                    GetProcAddress(mfsensorgroup, s!("MFCreateSensorActivityMonitor"))?,
                )
            };

            // SAFETY: Each FARPROC was resolved by exact export name from the official System32
            // DLL and matches the exact `extern "system"` ABI declared by `windows = "0.58"`.
            let (mf_startup, mf_shutdown, mf_create_monitor) = unsafe {
                (
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, FnMfStartup>(
                        p_startup,
                    ),
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, FnMfShutdown>(
                        p_shutdown,
                    ),
                    std::mem::transmute::<
                        unsafe extern "system" fn() -> isize,
                        FnMfCreateSensorActivityMonitor,
                    >(p_create),
                )
            };

            Some(MfSensorApi {
                _mfplat: mfplat,
                _mfsensorgroup: mfsensorgroup,
                mf_startup,
                mf_shutdown,
                mf_create_monitor,
            })
        })
        .as_ref()
}

struct MfStartupGuard {
    api: &'static MfSensorApi,
}

impl MfStartupGuard {
    fn start(api: &'static MfSensorApi) -> Option<Self> {
        // SAFETY: `api.mf_startup` is a valid `MFStartup` function pointer; paired with
        // `MFShutdown` in `Drop` iff `S_OK` / non-negative HRESULT is returned.
        let hr = unsafe { (api.mf_startup)(MF_VERSION, MFSTARTUP_NOSOCKET) };
        if hr.is_ok() {
            Some(Self { api })
        } else {
            None
        }
    }
}

impl Drop for MfStartupGuard {
    fn drop(&mut self) {
        // SAFETY: Balances the exact `MFStartup` call made in `MfStartupGuard::start`.
        unsafe {
            let _ = (self.api.mf_shutdown)();
        }
    }
}

#[implement(IMFSensorActivitiesReportCallback)]
struct SensorActivityCallback {
    state: Arc<Mutex<CameraActivityStateMachine>>,
    active_flag: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    notify_hwnd: isize,
    notify_msg: u32,
    update_global: bool,
}

impl IMFSensorActivitiesReportCallback_Impl for SensorActivityCallback_Impl {
    fn OnActivitiesReport(
        &self,
        sensoractivitiesreport: Option<&IMFSensorActivitiesReport>,
    ) -> windows::core::Result<()> {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            if self.stop_flag.load(Ordering::Acquire) {
                return;
            }
            let Some(report) = sensoractivitiesreport else {
                return;
            };

            // 1. Extract raw PID/streaming samples from COM report without holding any Mutex.
            let mut samples = Vec::new();
            // SAFETY: `report` is a valid borrowed COM interface pointer passed by Media Foundation
            // for the duration of this callback. Counts are bounded to prevent pathological loops.
            unsafe {
                let dev_count = report.GetCount().unwrap_or(0).min(1024);
                for dev_idx in 0..dev_count {
                    let Ok(dev_report) = report.GetActivityReport(dev_idx) else {
                        continue;
                    };
                    let proc_count = dev_report.GetProcessCount().unwrap_or(0).min(4096);
                    for proc_idx in 0..proc_count {
                        let Ok(proc_act) = dev_report.GetProcessActivity(proc_idx) else {
                            continue;
                        };
                        let streaming = proc_act
                            .GetStreamingState()
                            .map(|b| b.as_bool())
                            .unwrap_or(false);
                        if let Ok(pid) = proc_act.GetProcessId() {
                            samples.push(CameraProcessSample { pid, streaming });
                        }
                    }
                }
            }

            // 2. Resolve process display names outside the Mutex lock (never invoke OpenProcess under lock).
            let mut resolved_names: std::collections::HashMap<u32, String> =
                std::collections::HashMap::new();
            let my_pid = std::process::id();
            for s in &samples {
                if s.streaming
                    && s.pid != 0
                    && s.pid != my_pid
                    && !resolved_names.contains_key(&s.pid)
                {
                    if let Some(name) = query_pid_exe_stem(s.pid) {
                        resolved_names.insert(s.pid, name);
                    }
                }
            }

            // 3. Briefly acquire the Mutex ONLY to update the state machine, then drop the guard
            // BEFORE calling PostMessageW (prevents deadlock and re-entrancy).
            let (changed, now_active) = {
                let Ok(mut machine) = self.state.lock() else {
                    return;
                };
                let changed =
                    machine.apply_mf_report(&samples, |pid| resolved_names.get(&pid).cloned());
                let active = machine.current().active;
                (changed, active)
            };

            self.active_flag.store(now_active, Ordering::Release);
            if self.update_global {
                CAMERA_MF_ACTIVE.store(now_active, Ordering::Release);
            }

            if changed
                && !self.stop_flag.load(Ordering::Acquire)
                && self.notify_hwnd != 0
                && self.notify_msg != 0
            {
                // SAFETY: `PostMessageW` is asynchronous and safe from any thread; no Mutex is held.
                unsafe {
                    let _ = PostMessageW(
                        HWND(self.notify_hwnd as *mut _),
                        self.notify_msg,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }));
        Ok(())
    }
}

/// RAII owner of a running `IMFSensorActivityMonitor` session.
/// Guarantees `Stop()` -> release `IMFSensorActivityMonitor` -> release callback -> `MFShutdown()`
/// ordering on drop.
struct MfSensorMonitorGuard {
    stop_flag: Arc<AtomicBool>,
    monitor: Option<IMFSensorActivityMonitor>,
    _callback: IMFSensorActivitiesReportCallback,
    _mf_guard: MfStartupGuard,
    registered_global: bool,
}

impl MfSensorMonitorGuard {
    fn try_start(
        state: Arc<Mutex<CameraActivityStateMachine>>,
        active_flag: Arc<AtomicBool>,
        stop_flag: Arc<AtomicBool>,
        notify_hwnd: isize,
        notify_msg: u32,
        register_global: bool,
    ) -> Option<Self> {
        let api = load_mf_sensor_api()?;
        let mf_guard = MfStartupGuard::start(api)?;

        let callback: IMFSensorActivitiesReportCallback = SensorActivityCallback {
            state: Arc::clone(&state),
            active_flag: Arc::clone(&active_flag),
            stop_flag: Arc::clone(&stop_flag),
            notify_hwnd,
            notify_msg,
            update_global: register_global,
        }
        .into();

        let mut raw_monitor: *mut c_void = std::ptr::null_mut();
        // SAFETY: `callback.as_raw()` is a valid `IMFSensorActivitiesReportCallback` COM pointer
        // and `raw_monitor` is a valid out-pointer; on `hr.is_ok()` and non-null, ownership of the
        // returned COM reference is immediately transferred to `IMFSensorActivityMonitor::from_raw`.
        let hr = unsafe { (api.mf_create_monitor)(callback.as_raw(), &mut raw_monitor) };
        if hr.is_err() || raw_monitor.is_null() {
            return None;
        }
        // SAFETY: `MFCreateSensorActivityMonitor` succeeded and populated `raw_monitor` with an
        // owned `IMFSensorActivityMonitor` COM reference.
        let monitor = unsafe { IMFSensorActivityMonitor::from_raw(raw_monitor) };

        // Seed initial state once from ConsentStore before activating push events so there is no
        // blind window between `Start()` and the first Media Foundation report.
        let initial_apps = query_camera_consent_apps();
        let initial_active = !initial_apps.is_empty();
        if let Ok(mut machine) = state.lock() {
            machine.set_mf_available(true);
            let _ = machine.apply_consent_fallback(initial_apps);
        }
        active_flag.store(initial_active, Ordering::Release);

        // SAFETY: `monitor` is a valid `IMFSensorActivityMonitor` initialized on an active COM/MF thread.
        if unsafe { monitor.Start() }.is_err() {
            if let Ok(mut machine) = state.lock() {
                machine.mark_mf_failed();
            }
            drop(monitor);
            return None;
        }

        if register_global {
            CAMERA_MF_ACTIVE.store(initial_active, Ordering::Release);
            ACTIVE_MF_CAMERA_MONITORS.fetch_add(1, Ordering::AcqRel);
            CAMERA_MF_LIVE.store(true, Ordering::Release);
        }

        Some(Self {
            stop_flag,
            monitor: Some(monitor),
            _callback: callback,
            _mf_guard: mf_guard,
            registered_global: register_global,
        })
    }
}

impl Drop for MfSensorMonitorGuard {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if self.registered_global {
            let prev = ACTIVE_MF_CAMERA_MONITORS.fetch_sub(1, Ordering::AcqRel);
            if prev <= 1 {
                CAMERA_MF_LIVE.store(false, Ordering::Release);
                CAMERA_MF_ACTIVE.store(false, Ordering::Release);
            }
        }
        if let Some(monitor) = self.monitor.take() {
            // SAFETY: Stops Media Foundation push notifications before releasing the monitor,
            // callback, and calling `MFShutdown` via `_mf_guard`.
            unsafe {
                let _ = monitor.Stop();
            }
            drop(monitor);
        }
    }
}

/// Standalone event-driven Windows camera activity watcher powered by `IMFSensorActivityMonitor`,
/// with silent fallback to `ConsentStore\webcam` when Media Foundation monitoring is unavailable.
pub struct CameraActivityService {
    state: Arc<Mutex<CameraActivityStateMachine>>,
    active_flag: Arc<AtomicBool>,
    event_driven: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    stop_event: Option<Arc<OwnedEventHandle>>,
    handle: Option<thread::JoinHandle<()>>,
}

impl CameraActivityService {
    pub fn start(notify_hwnd: isize, notify_msg: u32) -> Self {
        let state = Arc::new(Mutex::new(CameraActivityStateMachine::new(
            std::process::id(),
        )));
        let active_flag = Arc::new(AtomicBool::new(false));
        let event_driven = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_event = OwnedEventHandle::create(true).map(Arc::new);

        let st_bg = Arc::clone(&state);
        let act_bg = Arc::clone(&active_flag);
        let ed_bg = Arc::clone(&event_driven);
        let stop_bg = Arc::clone(&stop_flag);
        let stop_ev_bg = stop_event.clone();

        let handle = thread::Builder::new()
            .name("glass-cam-monitor".into())
            .spawn(move || {
                let _com = ComApartmentGuard::init_mta().ok();
                let mf_guard = MfSensorMonitorGuard::try_start(
                    Arc::clone(&st_bg),
                    Arc::clone(&act_bg),
                    Arc::clone(&stop_bg),
                    notify_hwnd,
                    notify_msg,
                    true,
                );
                if mf_guard.is_some() {
                    ed_bg.store(true, Ordering::Release);
                    // Pure zero-CPU sleep until stop_event is signaled; reports arrive on MF threads.
                    while !stop_bg.load(Ordering::Acquire) {
                        if let Some(ref se) = stop_ev_bg {
                            let handles = [se.raw()];
                            // SAFETY: `se.raw()` is a valid owned Win32 event handle.
                            let wait_res =
                                unsafe { WaitForMultipleObjects(&handles, false, u32::MAX) };
                            if wait_res == WAIT_OBJECT_0 {
                                break;
                            }
                        } else {
                            thread::sleep(std::time::Duration::from_millis(500));
                        }
                    }
                    drop(mf_guard);
                    return;
                }

                // Graceful fallback on older Windows / N-editions: RegNotifyChangeKeyValue on ConsentStore\webcam.
                let reg_key = {
                    let path_w = to_wide_null(CONSENT_CAM_KEY);
                    let mut hkey = HKEY::default();
                    // SAFETY: Opening HKCU webcam ConsentStore subkey with read + notify access.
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

                while !stop_bg.load(Ordering::Acquire) {
                    let entries = query_camera_consent_apps();
                    let (changed, now_active) = {
                        if let Ok(mut machine) = st_bg.lock() {
                            let changed = machine.apply_consent_fallback(entries);
                            (changed, machine.current().active)
                        } else {
                            (false, false)
                        }
                    };
                    act_bg.store(now_active, Ordering::Release);
                    if changed
                        && !stop_bg.load(Ordering::Acquire)
                        && notify_hwnd != 0
                        && notify_msg != 0
                    {
                        // SAFETY: Asynchronous `PostMessageW` invoked after releasing `st_bg` lock.
                        unsafe {
                            let _ = PostMessageW(
                                HWND(notify_hwnd as *mut _),
                                notify_msg,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }

                    if stop_bg.load(Ordering::Acquire) {
                        break;
                    }
                    if !reg_armed {
                        if let (Some(ref rk), Some(ref re)) = (&reg_key, &reg_event) {
                            // SAFETY: Both `rk.0` and `re.raw()` are valid open Win32 handles.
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
                    let timeout_ms = compute_mic_poll_timeout_ms(now_active, reg_armed);
                    if let Some(ref se) = stop_ev_bg {
                        let wait_res = if reg_armed {
                            if let Some(ref re) = reg_event {
                                let handles = [se.raw(), re.raw()];
                                // SAFETY: Both handles are valid owned Win32 event handles.
                                unsafe { WaitForMultipleObjects(&handles, false, timeout_ms) }
                            } else {
                                let handles = [se.raw()];
                                // SAFETY: `se.raw()` is a valid owned Win32 event handle.
                                unsafe { WaitForMultipleObjects(&handles, false, timeout_ms) }
                            }
                        } else {
                            let handles = [se.raw()];
                            // SAFETY: `se.raw()` is a valid owned Win32 event handle.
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
            })
            .ok();

        Self {
            state,
            active_flag,
            event_driven,
            stop_flag,
            stop_event,
            handle,
        }
    }

    pub fn current(&self) -> CameraUsageState {
        self.state.lock().map(|g| g.current()).unwrap_or_default()
    }

    pub fn is_active(&self) -> bool {
        self.active_flag.load(Ordering::Acquire)
    }

    pub fn is_event_driven(&self) -> bool {
        self.event_driven.load(Ordering::Acquire)
    }
}

impl Drop for CameraActivityService {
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

/// Extended backoff gating the 2.5s timer when an active session stays unchanged while
/// `RegNotifyChangeKeyValue` is armed. Once idle is confirmed (`unchanged_streak >= 1`) with
/// `reg_watch_armed`, sleeps `u32::MAX` (`INFINITE`) in kernel until a registry or wake event fires.
pub const fn compute_mic_poll_timeout_gated_ms(
    mic_active: bool,
    reg_watch_armed: bool,
    unchanged_streak: u32,
) -> u32 {
    if !mic_active {
        if reg_watch_armed && unchanged_streak >= 1 {
            u32::MAX
        } else {
            compute_mic_poll_timeout_ms(false, reg_watch_armed)
        }
    } else if reg_watch_armed && unchanged_streak >= 3 {
        10_000
    } else {
        2_500
    }
}

static MIC_MONITOR_SUSPENDED: AtomicBool = AtomicBool::new(false);
static MIC_WAKE_EVENT: std::sync::OnceLock<Option<OwnedEventHandle>> = std::sync::OnceLock::new();

fn mic_wake_event() -> Option<&'static OwnedEventHandle> {
    MIC_WAKE_EVENT
        .get_or_init(|| OwnedEventHandle::create(false))
        .as_ref()
}

/// Suspends or resumes background microphone registry/WASAPI checks (used during session lock,
/// display-off, and fullscreen games for strictly 0% background CPU/COM load).
pub fn set_mic_monitor_suspended(suspended: bool) {
    let prev = MIC_MONITOR_SUSPENDED.swap(suspended, Ordering::AcqRel);
    if prev != suspended {
        if let Some(ev) = mic_wake_event() {
            ev.signal();
        }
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

pub(crate) struct OwnedRegKey(pub(crate) HKEY);
impl Drop for OwnedRegKey {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

pub(crate) struct OwnedEventHandle(HANDLE);
// SAFETY: Win32 event HANDLEs are kernel objects safe to signal (`SetEvent`) and wait on across threads.
unsafe impl Send for OwnedEventHandle {}
unsafe impl Sync for OwnedEventHandle {}

impl OwnedEventHandle {
    pub(crate) fn create(manual_reset: bool) -> Option<Self> {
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

    pub(crate) fn raw(&self) -> HANDLE {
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

/// Event-driven Windows Microphone & Camera activity watcher.
/// Initializes COM + `IMMDeviceEnumerator` + `IMFSensorActivityMonitor` ONCE per worker lifetime
/// and uses `RegNotifyChangeKeyValue` on the ConsentStore subtree for near-zero idle wakeups.
pub struct MicrophoneActivityService {
    current: Arc<Mutex<MicrophoneUsageState>>,
    camera_state: Arc<Mutex<CameraActivityStateMachine>>,
    camera_active: Arc<AtomicBool>,
    camera_event_driven: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    stop_event: Option<Arc<OwnedEventHandle>>,
    handle: std::sync::Mutex<Option<thread::JoinHandle<()>>>,
    notify_hwnd: isize,
    notify_msg: u32,
    suspended: AtomicBool,
}

fn spawn_mic_monitor(
    current: &Arc<Mutex<MicrophoneUsageState>>,
    camera_state: &Arc<Mutex<CameraActivityStateMachine>>,
    camera_active: &Arc<AtomicBool>,
    camera_event_driven: &Arc<AtomicBool>,
    stop_flag: &Arc<AtomicBool>,
    stop_event: &Option<Arc<OwnedEventHandle>>,
    notify_hwnd: isize,
    notify_msg: u32,
) -> Option<thread::JoinHandle<()>> {
    let cur_bg = Arc::clone(current);
    let cam_st_bg = Arc::clone(camera_state);
    let cam_act_bg = Arc::clone(camera_active);
    let cam_ed_bg = Arc::clone(camera_event_driven);
    let stop_bg = Arc::clone(stop_flag);
    let stop_ev_bg = stop_event.clone();

    thread::Builder::new()
        .name("glass-mic-monitor".into())
        .spawn(move || {
            // Initialize COM MTA and IMMDeviceEnumerator ONCE for the worker's lifetime.
            let _com = ComApartmentGuard::init_mta().ok();
            let mut enumerator: Option<IMMDeviceEnumerator> =
                unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() };
            // Attach event-driven Media Foundation camera sensor monitor on this same MTA thread
            // (zero extra threads; falls back silently to ConsentStore when unsupported).
            let camera_mf_guard = MfSensorMonitorGuard::try_start(
                Arc::clone(&cam_st_bg),
                Arc::clone(&cam_act_bg),
                Arc::clone(&stop_bg),
                notify_hwnd,
                notify_msg,
                true,
            );
            if camera_mf_guard.is_some() {
                cam_ed_bg.store(true, Ordering::Release);
            }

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
            let mut unchanged_streak: u32 = 0;
            let wake_ev = mic_wake_event();
            while !stop_bg.load(Ordering::Acquire) {
                if MIC_MONITOR_SUSPENDED.load(Ordering::Acquire) {
                    if let Some(ref se) = stop_ev_bg {
                        let wait_res = if let Some(we) = wake_ev {
                            let handles = [se.raw(), we.raw()];
                            // SAFETY: Both handles are valid owned Win32 event handles.
                            unsafe { WaitForMultipleObjects(&handles, false, u32::MAX) }
                        } else {
                            let handles = [se.raw()];
                            // SAFETY: `se.raw()` is a valid owned Win32 event handle.
                            unsafe { WaitForMultipleObjects(&handles, false, 60_000) }
                        };
                        if wait_res == WAIT_OBJECT_0 {
                            break;
                        }
                    } else {
                        thread::sleep(std::time::Duration::from_millis(1_000));
                    }
                    unchanged_streak = 0;
                    continue;
                }

                let next = query_microphone_usage_with_enumerator(&mut enumerator);
                if next != last {
                    unchanged_streak = 0;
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
                } else {
                    unchanged_streak = unchanged_streak.saturating_add(1);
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

                let timeout_ms =
                    compute_mic_poll_timeout_gated_ms(last.active, reg_armed, unchanged_streak);
                if let Some(ref se) = stop_ev_bg {
                    let mut handles = [HANDLE::default(); 3];
                    handles[0] = se.raw();
                    let mut count = 1usize;
                    let reg_slot = if reg_armed {
                        if let Some(ref re) = reg_event {
                            let idx = count;
                            handles[count] = re.raw();
                            count += 1;
                            Some(idx as u32)
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if let Some(we) = wake_ev {
                        handles[count] = we.raw();
                        count += 1;
                    }
                    // SAFETY: `handles[..count]` holds valid open Win32 event handles.
                    let wait_res =
                        unsafe { WaitForMultipleObjects(&handles[..count], false, timeout_ms) };
                    if wait_res == WAIT_OBJECT_0 {
                        break;
                    }
                    if Some(wait_res.0 - WAIT_OBJECT_0.0) == reg_slot {
                        reg_armed = false;
                        unchanged_streak = 0;
                    }
                } else {
                    let fallback_ms = timeout_ms.min(60_000) as u64;
                    thread::sleep(std::time::Duration::from_millis(fallback_ms));
                }
            }
            drop(camera_mf_guard);
            drop(enumerator);
        })
        .map_err(|e| {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Warn,
                "microphone",
                &format!("microphone monitor worker could not start: {e}"),
            );
            e
        })
        .ok()
}

impl MicrophoneActivityService {
    pub fn start(notify_hwnd: isize, notify_msg: u32) -> Self {
        let current = Arc::new(Mutex::new(MicrophoneUsageState::default()));
        let camera_state = Arc::new(Mutex::new(CameraActivityStateMachine::new(
            std::process::id(),
        )));
        let camera_active = Arc::new(AtomicBool::new(false));
        let camera_event_driven = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_event = OwnedEventHandle::create(true).map(Arc::new);
        let handle = spawn_mic_monitor(
            &current,
            &camera_state,
            &camera_active,
            &camera_event_driven,
            &stop_flag,
            &stop_event,
            notify_hwnd,
            notify_msg,
        );

        Self {
            current,
            camera_state,
            camera_active,
            camera_event_driven,
            stop_flag,
            stop_event,
            handle: std::sync::Mutex::new(handle),
            notify_hwnd,
            notify_msg,
            suspended: AtomicBool::new(false),
        }
    }

    /// Stops and joins the microphone/camera monitor worker. Idempotent; shared through `Rc`.
    pub fn suspend(&self) {
        if self.suspended.swap(true, Ordering::AcqRel) {
            return;
        }
        self.stop_flag.store(true, Ordering::Release);
        if let Some(ref ev) = self.stop_event {
            ev.signal();
        }
        let mut handle = match self.handle.lock() {
            Ok(h) => h,
            Err(_) => {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "microphone",
                    "microphone monitor handle lock is poisoned",
                );
                return;
            }
        };
        if let Some(join) = handle.take() {
            if join.join().is_err() {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "microphone",
                    "microphone monitor worker panicked",
                );
            }
        }
    }

    /// Starts a fresh microphone/camera monitor worker after a suspend. Idempotent. It still
    /// respects the global `MIC_MONITOR_SUSPENDED` flag while the app keeps background work off.
    pub fn resume(&self) {
        if !self.suspended.swap(false, Ordering::AcqRel) {
            return;
        }
        let mut handle = match self.handle.lock() {
            Ok(h) => h,
            Err(_) => {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "microphone",
                    "microphone monitor handle lock is poisoned",
                );
                return;
            }
        };
        if handle.is_some() {
            return;
        }
        self.stop_flag.store(false, Ordering::Release);
        if let Some(ref ev) = self.stop_event {
            // Reset the manual-reset event: start the next worker with no stale stop pending.
            if let Err(e) = unsafe { ResetEvent(ev.raw()) } {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "microphone",
                    &format!("microphone stop event did not reset: {e}"),
                );
            }
        }
        *handle = spawn_mic_monitor(
            &self.current,
            &self.camera_state,
            &self.camera_active,
            &self.camera_event_driven,
            &self.stop_flag,
            &self.stop_event,
            self.notify_hwnd,
            self.notify_msg,
        );
    }

    pub fn current(&self) -> MicrophoneUsageState {
        self.current.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn camera_state(&self) -> CameraUsageState {
        self.camera_state
            .lock()
            .map(|g| g.current())
            .unwrap_or_default()
    }

    pub fn is_camera_active(&self) -> bool {
        if self.camera_event_driven.load(Ordering::Acquire) {
            self.camera_active.load(Ordering::Acquire)
        } else {
            is_camera_in_use_consent_store()
        }
    }

    pub fn is_camera_event_driven(&self) -> bool {
        self.camera_event_driven.load(Ordering::Acquire)
    }
}

impl Drop for MicrophoneActivityService {
    fn drop(&mut self) {
        self.suspend();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn microphone_suspend_and_resume_are_idempotent() {
        let svc = MicrophoneActivityService::start(0, 0);
        svc.suspend();
        svc.suspend();
        assert!(svc.handle.lock().unwrap().is_none());
        svc.resume();
        assert!(svc.handle.lock().unwrap().is_some());
        svc.resume();
        svc.suspend();
        assert!(svc.handle.lock().unwrap().is_none());
        drop(svc);
    }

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
        assert_eq!(compute_mic_poll_timeout_gated_ms(true, true, 0), 2_500);
        assert_eq!(compute_mic_poll_timeout_gated_ms(true, true, 2), 2_500);
        assert_eq!(compute_mic_poll_timeout_gated_ms(true, true, 3), 10_000);
        assert_eq!(compute_mic_poll_timeout_gated_ms(true, false, 10), 2_500);
        assert_eq!(compute_mic_poll_timeout_gated_ms(false, true, 0), 30_000);
        assert_eq!(compute_mic_poll_timeout_gated_ms(false, true, 1), u32::MAX);
        assert_eq!(compute_mic_poll_timeout_gated_ms(false, false, 5), 5_000);
    }

    #[test]
    fn camera_state_machine_tracks_mf_reports_dedups_and_excludes_self() {
        let mut sm = CameraActivityStateMachine::new(999);
        assert!(!sm.current().active);
        assert_eq!(
            sm.current().source,
            CameraActivitySource::ConsentStoreFallback
        );

        let samples = [
            CameraProcessSample {
                pid: 0,
                streaming: true,
            },
            CameraProcessSample {
                pid: 999,
                streaming: true,
            },
            CameraProcessSample {
                pid: 4200,
                streaming: false,
            },
            CameraProcessSample {
                pid: 3001,
                streaming: true,
            },
            CameraProcessSample {
                pid: 1002,
                streaming: true,
            },
            CameraProcessSample {
                pid: 3001,
                streaming: true,
            },
        ];

        let changed = sm.apply_mf_report(&samples, |pid| match pid {
            1002 => Some("OBS".to_string()),
            3001 => Some("Discord".to_string()),
            _ => None,
        });
        assert!(changed);
        let st = sm.current();
        assert!(st.active);
        assert_eq!(st.source, CameraActivitySource::MediaFoundation);
        assert_eq!(st.streaming_pids, vec![1002, 3001]);
        assert_eq!(st.primary_app_names(), "OBS, Discord");

        // Identical subsequent MF report must NOT claim a state change (no spurious PostMessageW).
        let changed_again = sm.apply_mf_report(&samples, |pid| match pid {
            1002 => Some("OBS".to_string()),
            3001 => Some("Discord".to_string()),
            _ => None,
        });
        assert!(!changed_again);

        // Unresolved PID still keeps `active = true` (no false negative on protected processes).
        let changed_unknown = sm.apply_mf_report(
            &[CameraProcessSample {
                pid: 7777,
                streaming: true,
            }],
            |_| None,
        );
        assert!(changed_unknown);
        assert!(sm.current().active);
        assert_eq!(sm.current().streaming_pids, vec![7777]);
        assert!(sm.current().apps.is_empty());

        // All streams stop -> transitions back to inactive.
        let changed_stop = sm.apply_mf_report(
            &[CameraProcessSample {
                pid: 7777,
                streaming: false,
            }],
            |_| Some("Zoom".to_string()),
        );
        assert!(changed_stop);
        assert!(!sm.current().active);
        assert!(sm.current().streaming_pids.is_empty());
    }

    #[test]
    fn camera_state_machine_respects_mf_authority_and_falls_back_gracefully() {
        let mut sm = CameraActivityStateMachine::new(100);

        // Before MF is available, ConsentStore fallback drives state.
        let c1 = sm.apply_consent_fallback(vec![
            ActiveMicApp {
                display_name: "Zoom".to_string(),
                is_packaged: false,
            },
            ActiveMicApp {
                display_name: "zoom".to_string(),
                is_packaged: false,
            },
        ]);
        assert!(c1);
        assert!(sm.current().active);
        assert_eq!(sm.current().apps.len(), 1);
        assert_eq!(
            sm.current().source,
            CameraActivitySource::ConsentStoreFallback
        );

        // Once an authoritative MF report arrives, ConsentStore fallback does not clobber it.
        assert!(sm.apply_mf_report(&[], |_| None));
        assert!(!sm.current().active);
        assert_eq!(sm.current().source, CameraActivitySource::MediaFoundation);
        let ignored = sm.apply_consent_fallback(vec![ActiveMicApp {
            display_name: "StaleConsentApp".to_string(),
            is_packaged: false,
        }]);
        assert!(!ignored);
        assert!(!sm.current().active);

        // If MF fails/stops, marking MF failed seamlessly re-enables ConsentStore fallback.
        sm.mark_mf_failed();
        assert!(!sm.is_mf_available());
        let recovered = sm.apply_consent_fallback(vec![ActiveMicApp {
            display_name: "Teams".to_string(),
            is_packaged: true,
        }]);
        assert!(recovered);
        assert!(sm.current().active);
        assert_eq!(
            sm.current().source,
            CameraActivitySource::ConsentStoreFallback
        );
        assert_eq!(sm.current().primary_app_names(), "Teams");
    }

    #[test]
    fn camera_activity_service_starts_and_drops_cleanly_without_webcam() {
        // Exercises real COM MTA + MFCreateSensorActivityMonitor / Start / Stop / Drop
        // (or silent ConsentStore fallback if unsupported on the host) with zero hangs/leaks.
        let svc = CameraActivityService::start(0, 0);
        let _ = svc.current();
        let _ = svc.is_active();
        drop(svc);
        assert!(!is_camera_event_driven_live());
    }
}
