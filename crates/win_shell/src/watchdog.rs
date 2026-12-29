use crate::appbar::{
    record_snapshot_into, restore_work_areas_from_snapshots, MonitorWorkAreaSnapshot,
};
use crate::taskbar::{force_restore_taskbar, is_valid_work_area, reset_primary_work_area};
use glass_core::logging::log_msg;
use glass_core::LogLevel;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, RECT, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenProcess, ReleaseMutex, SetEvent, WaitForSingleObject,
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, INFINITE,
    PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, IsIconic, PeekMessageW, ShowWindowAsync, SystemParametersInfoW, MSG,
    PM_NOREMOVE, SM_CXSCREEN, SM_CYSCREEN, SPIF_SENDCHANGE, SPI_SETWORKAREA, SW_RESTORE, SW_SHOW,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HiddenWindowRecovery {
    pub hwnd: isize,
    pub pid: u32,
    pub class_name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CrashRecoveryState {
    pub work_area: Option<[i32; 4]>,
    pub screen: Option<[i32; 2]>,
    pub taskbar_visible: Option<bool>,
    pub taskbar_was_autohide: Option<bool>,
    pub monitor_work_areas: Vec<MonitorWorkAreaSnapshot>,
    pub hidden_windows: Vec<HiddenWindowRecovery>,
    /// Gamma ramps from before Night Light: device name and `3 * 256` values. Empty when off.
    pub gamma_ramps: Vec<(String, Vec<u16>)>,
}

static WATCHDOG_SPAWN_FAILED: AtomicBool = AtomicBool::new(false);
static RECOVERY_UNSAVED: AtomicBool = AtomicBool::new(false);
/// How long crash recovery waits for a restarting Explorer.
const EXPLORER_WAIT_MS: u32 = 15_000;
/// Held by a watchdog from its start to its end, whatever data folder its run used.
const WATCHDOG_MUTEX: &str = "Local\\GlassShellWatchdog";
static RECOVERY_STATE: OnceLock<Mutex<CrashRecoveryState>> = OnceLock::new();
static CLEAN_EXIT_EVENT_HANDLE: AtomicIsize = AtomicIsize::new(0);

/// An owned named mutex, released on drop. Stays on the thread that took it.
struct WatchdogLock(HANDLE);

impl WatchdogLock {
    /// `None` when it cannot be created or is still held after `timeout_ms`.
    fn take(name: &str, timeout_ms: u32) -> Option<Self> {
        let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        // SAFETY: `wide` is NUL-terminated and outlives the call; the handle is closed on every path.
        unsafe {
            let handle = CreateMutexW(None, false, PCWSTR(wide.as_ptr())).ok()?;
            let wait = WaitForSingleObject(handle, timeout_ms);
            // Abandoned: the watchdog was killed. Its recovery file is handled as a stale one.
            if wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED {
                return Some(Self(handle));
            }
            let _ = CloseHandle(handle);
        }
        None
    }
}

impl Drop for WatchdogLock {
    fn drop(&mut self) {
        // SAFETY: this thread owns the mutex, and the handle is closed once.
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

fn clean_exit_event_name_wide(pid: u32) -> Vec<u16> {
    format!("Local\\GlassShellCleanExit_{pid}\0")
        .encode_utf16()
        .collect()
}

fn open_or_create_clean_exit_event(pid: u32) -> Option<HANDLE> {
    let name = clean_exit_event_name_wide(pid);
    // SAFETY: `name` is NUL-terminated UTF-16 valid for the duration of `CreateEventW`.
    unsafe { CreateEventW(None, true, false, PCWSTR(name.as_ptr())).ok() }
}

fn is_clean_exit_signaled(event: HANDLE) -> bool {
    if event.is_invalid() {
        return false;
    }
    // SAFETY: Zero-timeout poll on a valid manual-reset event handle.
    unsafe { WaitForSingleObject(event, 0) == WAIT_OBJECT_0 }
}

/// Signals the kernel manual-reset event `Local\GlassShellCleanExit_<pid>` so the detached
/// `--watchdog <pid>` process skips crash recovery on intentional shutdown/restart.
pub fn signal_clean_exit_event(pid: u32) {
    let is_self = pid == std::process::id();
    let existing = if is_self {
        let raw = CLEAN_EXIT_EVENT_HANDLE.load(Ordering::Acquire);
        (raw != 0).then_some(HANDLE(raw as *mut _))
    } else {
        None
    };
    let handle = if let Some(h) = existing {
        h
    } else {
        let Some(h) = open_or_create_clean_exit_event(pid) else {
            return;
        };
        if is_self {
            let prev = CLEAN_EXIT_EVENT_HANDLE.compare_exchange(
                0,
                h.0 as isize,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
            if prev.is_err() {
                // Another caller stored a handle first; signal and close our duplicate.
                unsafe {
                    let _ = SetEvent(h);
                    let _ = CloseHandle(h);
                }
                let raw = CLEAN_EXIT_EVENT_HANDLE.load(Ordering::Acquire);
                if raw != 0 {
                    unsafe {
                        let _ = SetEvent(HANDLE(raw as *mut _));
                    }
                }
                return;
            }
        }
        h
    };
    unsafe {
        let _ = SetEvent(handle);
        if !is_self {
            let _ = CloseHandle(handle);
        }
    }
}

fn recovery_filename(pid: u32) -> String {
    format!("glass_shell_recovery_{pid}.txt")
}

fn recovery_file_candidates(data_dir: &Path, temp_dir: &Path, pid: u32) -> [PathBuf; 2] {
    let name = recovery_filename(pid);
    [data_dir.join(&name), temp_dir.join(name)]
}

fn remove_recovery_files_for_pid(target_pid: u32) {
    let data_dir = glass_core::paths::current_paths().data_dir;
    let temp_dir = std::env::temp_dir();
    for path in recovery_file_candidates(&data_dir, &temp_dir, target_pid) {
        let _ = fs::remove_file(&path);
        let _ = fs::remove_file(path.with_extension("tmp"));
    }
}

fn recovery_store() -> &'static Mutex<CrashRecoveryState> {
    RECOVERY_STATE.get_or_init(|| Mutex::new(CrashRecoveryState::default()))
}

fn try_write_atomic(path: &Path, body: &str) -> bool {
    if let Some(parent) = path.parent() {
        if fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    let tmp = path.with_extension("tmp");
    if fs::write(&tmp, body).is_err() {
        return false;
    }
    if fs::rename(&tmp, path).is_ok() {
        true
    } else {
        let _ = fs::remove_file(&tmp);
        false
    }
}

/// Saves to the data folder, else to the temp folder. `None`: nothing was saved, and what an earlier
/// save has left stays as it is.
fn persist_recovery_snapshot_in(
    data_dir: &Path,
    temp_dir: &Path,
    pid: u32,
    body: &str,
) -> Option<PathBuf> {
    let [data_path, temp_path] = recovery_file_candidates(data_dir, temp_dir, pid);
    // The file times of a USB drive are only good to two seconds.
    let written = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let body = format!("{body}written={written}\n");
    if try_write_atomic(&data_path, &body) {
        if temp_path != data_path {
            let _ = fs::remove_file(&temp_path);
            let _ = fs::remove_file(temp_path.with_extension("tmp"));
        }
        return Some(data_path);
    }
    try_write_atomic(&temp_path, &body).then_some(temp_path)
}

/// The newest usable state in `paths`, the copies of one run. A copy in the data folder can be
/// older than the one in the temp folder: its replacement may have been refused.
fn newest_recovery_state(paths: &[PathBuf]) -> Option<CrashRecoveryState> {
    paths
        .iter()
        .filter_map(|path| {
            let text = fs::read_to_string(path).ok()?;
            let state = parse_recovery_state(&text);
            let written = text
                .lines()
                .find_map(|l| l.strip_prefix("written=")?.trim().parse::<u128>().ok())
                .unwrap_or(0);
            (state != CrashRecoveryState::default()).then_some((written, state))
        })
        // The first of equals wins: files of older versions have no time.
        .reduce(|best, next| if next.0 > best.0 { next } else { best })
        .map(|(_, state)| state)
}

fn read_recovery_state_in(
    data_dir: &Path,
    temp_dir: &Path,
    target_pid: u32,
) -> Option<CrashRecoveryState> {
    newest_recovery_state(&recovery_file_candidates(data_dir, temp_dir, target_pid))
}

pub fn serialize_recovery_state(state: &CrashRecoveryState) -> String {
    let mut out = String::new();
    if let Some([l, t, r, b]) = state.work_area {
        out.push_str(&format!("work_area={l},{t},{r},{b}\n"));
    }
    if let Some([w, h]) = state.screen {
        out.push_str(&format!("screen={w},{h}\n"));
    }
    if let Some(vis) = state.taskbar_visible {
        out.push_str(&format!("taskbar_visible={}\n", if vis { 1 } else { 0 }));
    }
    if let Some(ah) = state.taskbar_was_autohide {
        out.push_str(&format!("taskbar_autohide={}\n", if ah { 1 } else { 0 }));
    }
    for snap in &state.monitor_work_areas {
        let [ml, mt, mr, mb] = snap.monitor_rect;
        let [wl, wt, wr, wb] = snap.work_area;
        out.push_str(&format!(
            "monitor_work_area={ml},{mt},{mr},{mb}|{wl},{wt},{wr},{wb}\n"
        ));
    }
    for win in &state.hidden_windows {
        let clean_class: String = win
            .class_name
            .chars()
            .filter(|c| *c != '\r' && *c != '\n')
            .collect();
        if win.hwnd != 0 && win.pid != 0 && !clean_class.is_empty() {
            out.push_str(&format!(
                "hidden_window={}|{}|{clean_class}\n",
                win.hwnd, win.pid
            ));
        }
    }
    for (device, ramp) in &state.gamma_ramps {
        let hex: String = ramp.iter().map(|v| format!("{v:04x}")).collect();
        out.push_str(&format!("gamma={device}|{hex}\n"));
    }
    out
}

fn parse_gamma_ramp(raw: &str) -> Option<(String, Vec<u16>)> {
    let (device, hex) = raw.trim().split_once('|')?;
    if device.is_empty() || hex.len() != crate::system_ops::GAMMA_RAMP_LEN * 4 || !hex.is_ascii() {
        return None;
    }
    let ramp = (0..hex.len())
        .step_by(4)
        .map(|i| u16::from_str_radix(&hex[i..i + 4], 16).ok())
        .collect::<Option<Vec<u16>>>()?;
    Some((device.to_string(), ramp))
}

fn parse_rect4(raw: &str) -> Option<[i32; 4]> {
    let nums: Vec<i32> = raw
        .split(',')
        .filter_map(|p| p.trim().parse::<i32>().ok())
        .collect();
    if nums.len() == 4 {
        Some([nums[0], nums[1], nums[2], nums[3]])
    } else {
        None
    }
}

pub fn parse_recovery_state(text: &str) -> CrashRecoveryState {
    let mut st = CrashRecoveryState::default();
    for line in text.lines() {
        let trimmed = line.trim();
        let Some((k, v)) = trimmed.split_once('=') else {
            continue;
        };
        match k.trim() {
            "work_area" => {
                if let Some(r) = parse_rect4(v) {
                    st.work_area = Some(r);
                }
            }
            "screen" => {
                let nums: Vec<i32> = v
                    .split(',')
                    .filter_map(|p| p.trim().parse::<i32>().ok())
                    .collect();
                if nums.len() == 2 {
                    st.screen = Some([nums[0], nums[1]]);
                }
            }
            "taskbar_visible" => {
                st.taskbar_visible = match v.trim() {
                    "1" | "true" => Some(true),
                    "0" | "false" => Some(false),
                    _ => None,
                };
            }
            "taskbar_autohide" => {
                st.taskbar_was_autohide = match v.trim() {
                    "1" | "true" => Some(true),
                    "0" | "false" => Some(false),
                    _ => None,
                };
            }
            "monitor_work_area" => {
                if let Some((mon_s, work_s)) = v.split_once('|') {
                    if let (Some(monitor_rect), Some(work_area)) =
                        (parse_rect4(mon_s), parse_rect4(work_s))
                    {
                        let _ = record_snapshot_into(
                            &mut st.monitor_work_areas,
                            MonitorWorkAreaSnapshot {
                                monitor_rect,
                                work_area,
                            },
                        );
                    }
                }
            }
            "hidden_window" => {
                let mut parts = v.splitn(3, '|');
                let Some(hwnd_s) = parts.next() else {
                    continue;
                };
                let Some(pid_s) = parts.next() else {
                    continue;
                };
                let Some(class_s) = parts.next() else {
                    continue;
                };
                let class_name = class_s.trim();
                if let (Ok(hwnd), Ok(pid)) =
                    (hwnd_s.trim().parse::<isize>(), pid_s.trim().parse::<u32>())
                {
                    if hwnd != 0 && pid != 0 && !class_name.is_empty() {
                        let entry = HiddenWindowRecovery {
                            hwnd,
                            pid,
                            class_name: class_name.to_string(),
                        };
                        if !st.hidden_windows.contains(&entry) {
                            st.hidden_windows.push(entry);
                        }
                    }
                }
            }
            "gamma" => {
                if let Some(entry) = parse_gamma_ramp(v) {
                    st.gamma_ramps.push(entry);
                }
            }
            _ => {}
        }
    }
    st
}

fn persist_recovery_snapshot(state: &CrashRecoveryState) {
    let data_dir = glass_core::paths::current_paths().data_dir;
    let temp_dir = std::env::temp_dir();
    let body = serialize_recovery_state(state);
    let saved = persist_recovery_snapshot_in(&data_dir, &temp_dir, std::process::id(), &body);
    let failed_before = RECOVERY_UNSAVED.swap(saved.is_none(), Ordering::SeqCst);
    if saved.is_none() && !failed_before {
        log_msg(
            LogLevel::Error,
            "watchdog",
            "The state for crash recovery was not saved, neither in Data nor in Temp",
        );
    }
}

/// `true` when a crash now would leave nothing to restore the taskbar from.
pub(crate) fn recovery_state_unsaved() -> bool {
    RECOVERY_UNSAVED.load(Ordering::SeqCst)
}

pub fn update_recovery_shell_state(
    work_area: [i32; 4],
    screen: [i32; 2],
    taskbar_visible: bool,
    taskbar_was_autohide: Option<bool>,
) {
    if let Ok(mut guard) = recovery_store().lock() {
        guard.work_area = Some(work_area);
        guard.screen = Some(screen);
        guard.taskbar_visible = Some(taskbar_visible);
        if taskbar_was_autohide.is_some() {
            guard.taskbar_was_autohide = taskbar_was_autohide;
        }
        persist_recovery_snapshot(&guard);
    }
}

pub fn update_recovery_taskbar_autohide(was_autohide: bool) {
    if let Ok(mut guard) = recovery_store().lock() {
        if guard.taskbar_was_autohide != Some(was_autohide) {
            guard.taskbar_was_autohide = Some(was_autohide);
            persist_recovery_snapshot(&guard);
        }
    }
}

pub fn update_recovery_monitor_work_areas(snapshots: &[MonitorWorkAreaSnapshot]) {
    if let Ok(mut guard) = recovery_store().lock() {
        guard.monitor_work_areas = snapshots.to_vec();
        persist_recovery_snapshot(&guard);
    }
}

pub fn update_recovery_hidden_windows(windows: &[HiddenWindowRecovery]) {
    if let Ok(mut guard) = recovery_store().lock() {
        guard.hidden_windows = windows.to_vec();
        persist_recovery_snapshot(&guard);
    }
}

/// Saves the gamma ramps the watchdog has to put back, or clears them with an empty slice.
/// Never blocks: it also runs from the panic hook.
pub(crate) fn update_recovery_gamma_ramps(ramps: Vec<(String, Vec<u16>)>) {
    if let Ok(mut guard) = recovery_store().try_lock() {
        if guard.gamma_ramps != ramps {
            guard.gamma_ramps = ramps;
            persist_recovery_snapshot(&guard);
        }
    }
}

fn recovery_file_pid(name: &str) -> Option<u32> {
    name.strip_prefix("glass_shell_recovery_")?
        .strip_suffix(".txt")?
        .parse()
        .ok()
}

/// Recovery files whose process is gone, oldest first.
fn stale_recovery_files(
    dirs: &[&Path],
    is_running: impl Fn(u32) -> bool,
) -> Vec<(std::time::SystemTime, PathBuf, u32)> {
    let mut found: Vec<(std::time::SystemTime, PathBuf, u32)> = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(pid) = entry.file_name().to_str().and_then(recovery_file_pid) else {
                continue;
            };
            let Ok(modified) = entry.metadata().and_then(|m| m.modified()) else {
                continue;
            };
            if !is_running(pid) && !found.iter().any(|(_, p, _)| *p == path) {
                found.push((modified, path, pid));
            }
        }
    }
    found.sort_by_key(|(modified, _, _)| *modified);
    found
}

fn is_glass_shell_running(pid: u32) -> bool {
    pid == std::process::id()
        || crate::windows_tracker::get_pid_exe_path(pid).is_some_and(|exe| {
            Path::new(&exe)
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("glass_shell.exe"))
        })
}

fn windows_start_time() -> Option<std::time::SystemTime> {
    // SAFETY: `GetTickCount64` has no preconditions.
    let up = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
    std::time::SystemTime::now().checked_sub(std::time::Duration::from_millis(up))
}

/// The run that ended first among those with a usable file: later ones started from the already
/// changed taskbar. `stale` is sorted by time.
fn oldest_usable_run(
    stale: &[(std::time::SystemTime, PathBuf, u32)],
) -> Option<(u32, std::time::SystemTime, CrashRecoveryState)> {
    stale.iter().find_map(|(modified, _, pid)| {
        let copies: Vec<PathBuf> = stale
            .iter()
            .filter(|(_, _, other)| other == pid)
            .map(|(_, path, _)| path.clone())
            .collect();
        newest_recovery_state(&copies).map(|state| (*pid, *modified, state))
    })
}

/// Undoes what an earlier run left behind when its watchdog died too (power loss, both processes
/// killed). Call it before the taskbar is hidden: the state found then is saved as the user's own.
///
/// The oldest file wins. Later runs started from the already changed taskbar.
pub fn recover_stale_sessions() {
    // The watchdog of a run killed a moment ago may still be at work, and with another data folder
    // its recovery file is not visible here. Without the wait, the changed taskbar would be saved
    // as the user's own.
    if WatchdogLock::take(WATCHDOG_MUTEX, EXPLORER_WAIT_MS).is_none() {
        log_msg(
            LogLevel::Warn,
            "watchdog",
            "The watchdog of the earlier run is still busy, continuing without it",
        );
    }
    let data_dir = glass_core::paths::current_paths().data_dir;
    let temp_dir = std::env::temp_dir();
    let stale = stale_recovery_files(&[&data_dir, &temp_dir], is_glass_shell_running);
    let mut restored = true;
    if let Some((pid, modified, state)) = oldest_usable_run(&stale) {
        log_msg(
            LogLevel::Warn,
            "watchdog",
            &format!(
                "An earlier run ended without recovery, restoring the taskbar state of pid {pid}"
            ),
        );
        if windows_start_time().is_some_and(|start| modified < start) {
            // Windows was restarted: only auto-hide outlives that.
            restored = crate::taskbar::wait_for_explorer_shell_ready(EXPLORER_WAIT_MS);
            if let Some(was_autohide) = state.taskbar_was_autohide {
                crate::taskbar::restore_taskbar_autohide(was_autohide);
            }
        } else {
            restored = apply_crash_recovery(Some(&state));
        }
    }
    if !restored {
        log_msg(
            LogLevel::Warn,
            "watchdog",
            "Recovery files are kept: the next start tries again",
        );
        return;
    }
    for (_, path, pid) in &stale {
        // What cannot be read now may hold the state of the user: the next start tries again.
        let done = fs::read(path).and_then(|_| fs::remove_file(path));
        if let Err(e) = done {
            log_msg(
                LogLevel::Warn,
                "watchdog",
                &format!("Old recovery file of pid {pid} was left: {e}"),
            );
        }
    }
}

pub fn cleanup_recovery_state_for_current_process() {
    remove_recovery_files_for_pid(std::process::id());
}

fn perform_crash_recovery_for_pid(target_pid: u32) {
    let data_dir = glass_core::paths::current_paths().data_dir;
    let temp_dir = std::env::temp_dir();
    let saved = read_recovery_state_in(&data_dir, &temp_dir, target_pid);
    log_msg(
        LogLevel::Warn,
        "watchdog",
        &format!(
            "GlassShell {target_pid} ended without a clean exit, restoring the desktop (saved state: {})",
            saved.is_some()
        ),
    );
    // The taskbar first: every later step can wait for Explorer or for the window of another app.
    force_restore_taskbar();
    if apply_crash_recovery(saved.as_ref()) {
        log_msg(LogLevel::Info, "watchdog", "Desktop restored");
        remove_recovery_files_for_pid(target_pid);
    } else {
        log_msg(
            LogLevel::Warn,
            "watchdog",
            "The recovery file is kept: the next start of GlassShell tries again",
        );
    }
}

/// `false` when Explorer did not answer in time, so its part may be lost.
fn apply_crash_recovery(saved: Option<&CrashRecoveryState>) -> bool {
    if let Some(rec) = saved {
        crate::system_ops::write_display_gamma_ramps(&rec.gamma_ramps);
        unsafe {
            for win in &rec.hidden_windows {
                let hwnd = HWND(win.hwnd as *mut _);
                if crate::windows_tracker::matches_window_identity(hwnd, win.pid, &win.class_name) {
                    // Async: a hung app must not keep the taskbar from coming back.
                    let _ = ShowWindowAsync(hwnd, SW_SHOW);
                    if IsIconic(hwnd).as_bool() {
                        let _ = ShowWindowAsync(hwnd, SW_RESTORE);
                    }
                }
            }
        }
    }

    // Auto-hide is set through Explorer: if it is restarting too, the request would be lost.
    let explorer_ready = crate::taskbar::wait_for_explorer_shell_ready(EXPLORER_WAIT_MS);
    if !explorer_ready {
        log_msg(
            LogLevel::Warn,
            "watchdog",
            "Explorer is not running, the taskbar may not be fully restored",
        );
    }
    if let Some(rec) = saved {
        if let Some(was_ah) = rec.taskbar_was_autohide {
            crate::taskbar::restore_taskbar_autohide(was_ah);
        }
    }
    force_restore_taskbar();

    let mut primary_work_area_restored = false;
    if let Some(rec) = saved {
        if !rec.monitor_work_areas.is_empty() {
            primary_work_area_restored = restore_work_areas_from_snapshots(&rec.monitor_work_areas);
        }
        if !primary_work_area_restored {
            if let (Some([l, t, r, b]), Some([sw, sh])) = (rec.work_area, rec.screen) {
                unsafe {
                    let cur_w = GetSystemMetrics(SM_CXSCREEN);
                    let cur_h = GetSystemMetrics(SM_CYSCREEN);
                    let rect = RECT {
                        left: l,
                        top: t,
                        right: r,
                        bottom: b,
                    };
                    if sw == cur_w && sh == cur_h && is_valid_work_area(rect, cur_w, cur_h) {
                        let _ = SystemParametersInfoW(
                            SPI_SETWORKAREA,
                            0,
                            Some(&rect as *const _ as *mut _),
                            SPIF_SENDCHANGE,
                        );
                        primary_work_area_restored = true;
                    }
                }
            }
        }
    }
    if !primary_work_area_restored {
        reset_primary_work_area();
    }
    explorer_ready
}

/// Returns the ordered process creation flag attempts for spawning `--watchdog <pid>`:
/// 1) `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB`
/// 2) `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP` (safe fallback when Job disallows breakaway).
pub fn watchdog_creation_flag_attempts() -> [u32; 2] {
    [
        CREATE_NO_WINDOW.0 | CREATE_NEW_PROCESS_GROUP.0 | CREATE_BREAKAWAY_FROM_JOB.0,
        CREATE_NO_WINDOW.0 | CREATE_NEW_PROCESS_GROUP.0,
    ]
}

fn spawn_watchdog_with_fallback<F, T, E>(mut spawn_attempt: F) -> Result<T, E>
where
    F: FnMut(u32) -> Result<T, E>,
{
    let attempts = watchdog_creation_flag_attempts();
    match spawn_attempt(attempts[0]) {
        Ok(v) => Ok(v),
        Err(_) => spawn_attempt(attempts[1]),
    }
}

fn watchdog_args(pid: &str, custom_data_dir: Option<&Path>) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = vec!["--watchdog".into(), pid.into()];
    if let Some(dir) = custom_data_dir {
        args.push("--data-dir".into());
        args.push(dir.into());
    }
    args
}

/// Spawns a zero-CPU kernel-sleeping watchdog child process (`glass_shell.exe --watchdog <pid>`).
/// Tries `CREATE_BREAKAWAY_FROM_JOB` first so process-tree termination cannot silently kill recovery,
/// falling back cleanly if the parent Job object disallows breakaway.
///
/// If it cannot be started, the taskbar stays visible (`watchdog_spawn_failed`): nothing would
/// bring it back after a crash.
pub fn spawn_watchdog_for_current_process() {
    let mut result = try_spawn_watchdog();
    if result.is_err() {
        std::thread::sleep(std::time::Duration::from_millis(250));
        result = try_spawn_watchdog();
    }
    WATCHDOG_SPAWN_FAILED.store(result.is_err(), Ordering::SeqCst);
    if let Err(e) = result {
        log_msg(
            LogLevel::Error,
            "watchdog",
            &format!("Watchdog did not start, the Windows taskbar will not be hidden: {e}"),
        );
    }
}

/// `true` when crash recovery was requested but is not running.
pub(crate) fn watchdog_spawn_failed() -> bool {
    WATCHDOG_SPAWN_FAILED.load(Ordering::SeqCst)
}

fn try_spawn_watchdog() -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let pid = std::process::id().to_string();
    let paths = glass_core::paths::current_paths();
    let mut extra_data_dir: Option<PathBuf> = None;
    if let glass_core::paths::StorageMode::CustomDataDir { root } = paths.mode {
        extra_data_dir = Some(root);
    }
    spawn_watchdog_with_fallback(|flags| {
        let mut cmd = Command::new(&exe);
        cmd.args(watchdog_args(&pid, extra_data_dir.as_deref()));
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags)
            .spawn()
            .map(drop)
    })
}

/// Entry point when launched with `--watchdog <pid>`.
/// Blocks inside the Windows kernel (`WaitForSingleObject`) with 0.0% CPU usage until `target_pid` exits.
pub fn run_watchdog_loop(target_pid: u32) {
    // Only one run is alive at a time, so an earlier watchdog is finishing its recovery at most.
    let lock = WatchdogLock::take(WATCHDOG_MUTEX, EXPLORER_WAIT_MS);
    if lock.is_none() {
        log_msg(
            LogLevel::Warn,
            "watchdog",
            "Watchdog lock not taken, a run started right after a crash may not wait for this one",
        );
    }
    unsafe {
        // Signal Windows User32 immediately that GUI startup finished so IDC_APPSTARTING never shows.
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_NOREMOVE);

        // Create/open the named manual-reset clean-exit event BEFORE waiting on the process handle
        // so the kernel preserves its signaled state even after the main process terminates.
        let clean_exit_event = open_or_create_clean_exit_event(target_pid);

        let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, target_pid) else {
            let clean = clean_exit_event.is_some_and(is_clean_exit_signaled);
            if let Some(ev) = clean_exit_event {
                let _ = CloseHandle(ev);
            }
            if clean {
                remove_recovery_files_for_pid(target_pid);
            } else {
                perform_crash_recovery_for_pid(target_pid);
            }
            return;
        };

        let _ = WaitForSingleObject(handle, INFINITE);
        let _ = CloseHandle(handle);

        let clean = clean_exit_event.is_some_and(is_clean_exit_signaled);
        if let Some(ev) = clean_exit_event {
            let _ = CloseHandle(ev);
        }

        if clean {
            remove_recovery_files_for_pid(target_pid);
            return;
        }

        // Main process exited unexpectedly (crash / Task Manager kill): guarantee full Windows shell recovery
        perform_crash_recovery_for_pid(target_pid);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_state_roundtrip_and_malformed_lines() {
        let orig = CrashRecoveryState {
            work_area: Some([0, 0, 1920, 1032]),
            screen: Some([1920, 1080]),
            taskbar_visible: Some(true),
            taskbar_was_autohide: Some(false),
            monitor_work_areas: vec![
                MonitorWorkAreaSnapshot {
                    monitor_rect: [0, 0, 1920, 1080],
                    work_area: [0, 0, 1920, 1032],
                },
                MonitorWorkAreaSnapshot {
                    monitor_rect: [-1920, 0, 0, 1080],
                    work_area: [-1920, 0, 0, 1040],
                },
            ],
            hidden_windows: vec![
                HiddenWindowRecovery {
                    hwnd: 123456,
                    pid: 4200,
                    class_name: "Chrome_WidgetWin_1".into(),
                },
                HiddenWindowRecovery {
                    hwnd: 789012,
                    pid: 8800,
                    class_name: "Custom|Class Name".into(),
                },
            ],
            gamma_ramps: vec![(
                r"\\.\DISPLAY1".into(),
                (0..crate::system_ops::GAMMA_RAMP_LEN as u32)
                    .map(|i| (i * 85) as u16)
                    .collect(),
            )],
        };
        let serialized = serialize_recovery_state(&orig);
        let noisy = format!(
            "{serialized}\njunk_without_eq\nhidden_hwnd=999999\nhidden_window=notanumber|1|Cls\nhidden_window=123456|0|Cls\nhidden_window=123456|4200|\nhidden_window=123456|4200|Chrome_WidgetWin_1\nmonitor_work_area=0,0,1920,1080|0,28,1920,1032\nmonitor_work_area=bad|line\ngamma=x|12\ngamma=nopipe\n"
        );
        let parsed = parse_recovery_state(&noisy);
        assert_eq!(parsed, orig);
    }

    #[test]
    fn a_new_run_waits_for_the_watchdog_of_the_killed_one() {
        let name = format!("Local\\GlassShellWatchdogTest_{}", std::process::id());
        let (taken, wait_taken) = std::sync::mpsc::channel();
        let (finish, wait_finish) = std::sync::mpsc::channel::<()>();
        let other = name.clone();
        let watchdog = std::thread::spawn(move || {
            let lock = WatchdogLock::take(&other, 0);
            taken.send(lock.is_some()).unwrap();
            wait_finish.recv().unwrap();
        });
        assert!(wait_taken.recv().unwrap());
        assert!(WatchdogLock::take(&name, 0).is_none(), "still recovering");
        finish.send(()).unwrap();
        assert!(WatchdogLock::take(&name, 5_000).is_some());
        watchdog.join().unwrap();
    }

    #[test]
    fn stale_recovery_files_skip_live_runs_and_put_the_oldest_first() {
        let base = std::env::temp_dir().join(format!("glass_wd_stale_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).expect("test dir");
        let now = std::time::SystemTime::now();
        for (pid, age_s) in [(11u32, 10u64), (22, 500), (33, 900)] {
            let path = base.join(recovery_filename(pid));
            fs::write(&path, "taskbar_autohide=0\n").expect("write");
            let file = fs::File::options().write(true).open(&path).expect("open");
            file.set_modified(now - std::time::Duration::from_secs(age_s))
                .expect("set time");
        }
        fs::write(base.join("glass_shell_recovery_x.txt"), "").expect("write");
        fs::write(base.join("config.toml"), "").expect("write");

        // 33 is still running. The same folder given twice adds nothing.
        let found = stale_recovery_files(&[&base, &base], |pid| pid == 33);
        let pids: Vec<u32> = found.iter().map(|(_, _, pid)| *pid).collect();
        assert_eq!(pids, vec![22, 11]);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn watchdog_spawn_uses_breakaway_first_and_falls_back_on_error() {
        let attempts = watchdog_creation_flag_attempts();
        assert_ne!(attempts[0] & CREATE_BREAKAWAY_FROM_JOB.0, 0);
        assert_ne!(attempts[0] & CREATE_NO_WINDOW.0, 0);
        assert_ne!(attempts[0] & CREATE_NEW_PROCESS_GROUP.0, 0);
        assert_eq!(attempts[1] & CREATE_BREAKAWAY_FROM_JOB.0, 0);
        assert_ne!(attempts[1] & CREATE_NO_WINDOW.0, 0);

        // When breakaway succeeds, fallback is not invoked.
        let mut seen_ok = Vec::new();
        let res_ok: Result<&str, &str> = spawn_watchdog_with_fallback(|flags| {
            seen_ok.push(flags);
            Ok("spawned")
        });
        assert_eq!(res_ok, Ok("spawned"));
        assert_eq!(seen_ok, vec![attempts[0]]);

        // When Job denies breakaway, fallback without CREATE_BREAKAWAY_FROM_JOB runs.
        let mut seen_fb = Vec::new();
        let res_fb: Result<&str, &str> = spawn_watchdog_with_fallback(|flags| {
            seen_fb.push(flags);
            if flags & CREATE_BREAKAWAY_FROM_JOB.0 != 0 {
                Err("access_denied")
            } else {
                Ok("fallback_ok")
            }
        });
        assert_eq!(res_fb, Ok("fallback_ok"));
        assert_eq!(seen_fb, vec![attempts[0], attempts[1]]);
    }

    #[test]
    fn clean_exit_event_signals_watchdog_without_race() {
        let synthetic_pid = std::process::id().wrapping_add(0x4000_0001);
        let watcher_ev = open_or_create_clean_exit_event(synthetic_pid).expect("event created");
        assert!(!is_clean_exit_signaled(watcher_ev));
        signal_clean_exit_event(synthetic_pid);
        assert!(is_clean_exit_signaled(watcher_ev));
        unsafe {
            let _ = CloseHandle(watcher_ev);
        }
    }

    #[test]
    fn recovery_file_prefers_data_dir_and_falls_back_to_temp_when_unwritable() {
        let base = std::env::temp_dir().join(format!("glass_wd_path_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let data_dir = base.join("Data");
        let temp_dir = base.join("Temp");
        let pid = 42_042;
        let state = CrashRecoveryState {
            work_area: Some([0, 28, 1920, 1080]),
            ..Default::default()
        };
        let body = serialize_recovery_state(&state);

        let written = persist_recovery_snapshot_in(&data_dir, &temp_dir, pid, &body).unwrap();
        assert!(written.starts_with(&data_dir));
        assert!(written.exists());
        assert_eq!(
            read_recovery_state_in(&data_dir, &temp_dir, pid),
            Some(state.clone())
        );

        // Simulate unwritable `data_dir` by pointing it at an existing regular file.
        let blocked_file = base.join("not_a_dir");
        fs::write(&blocked_file, b"blocker").expect("create blocker");
        let fallback = persist_recovery_snapshot_in(&blocked_file, &temp_dir, pid, &body).unwrap();
        assert!(fallback.starts_with(&temp_dir));
        assert!(fallback.exists());
        assert_eq!(
            read_recovery_state_in(&blocked_file, &temp_dir, pid),
            Some(state)
        );
        assert!(
            persist_recovery_snapshot_in(&blocked_file, &blocked_file, pid, &body).is_none(),
            "a failed save is reported"
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn the_newest_usable_copy_of_a_run_wins() {
        use std::os::windows::fs::OpenOptionsExt;
        let base = std::env::temp_dir().join(format!("glass_wd_newest_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (data, temp) = (base.join("Data"), base.join("Temp"));
        let state = |left| CrashRecoveryState {
            work_area: Some([left, 28, 1920, 1080]),
            ..Default::default()
        };
        let save = |left| {
            persist_recovery_snapshot_in(&data, &temp, 7, &serialize_recovery_state(&state(left)))
                .unwrap()
        };
        let old = save(1);
        // The old copy can be read but not replaced.
        let held = fs::File::options()
            .read(true)
            .share_mode(0x1 | 0x2)
            .open(&old)
            .unwrap();
        assert!(save(2).starts_with(&temp));
        assert_eq!(read_recovery_state_in(&data, &temp, 7), Some(state(2)));

        // A damaged first copy does not hide the good one, and is not taken for an empty state.
        drop(held);
        fs::write(&old, "junk").unwrap();
        assert_eq!(read_recovery_state_in(&data, &temp, 7), Some(state(2)));
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn the_oldest_run_is_restored_and_unread_files_are_kept() {
        let base = std::env::temp_dir().join(format!("glass_wd_runs_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let time = |s| std::time::UNIX_EPOCH + std::time::Duration::from_secs(s);
        let mut stale = Vec::new();
        for (age, pid, body) in [
            (1, 5, "junk"),
            (2, 6, "taskbar_autohide=1\nwritten=10\n"),
            (3, 7, "taskbar_autohide=0\nwritten=30\n"),
            (4, 6, "taskbar_autohide=0\nwritten=20\n"),
        ] {
            let path = base.join(age.to_string()).join(recovery_filename(pid));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, body).unwrap();
            stale.push((time(age), path, pid));
        }
        // A folder in the place of a file: it cannot be read.
        stale.insert(0, (time(0), base.clone(), 4));

        let (pid, _, state) = oldest_usable_run(&stale).unwrap();
        assert_eq!(pid, 6);
        assert_eq!(state.taskbar_was_autohide, Some(false), "its newest copy");
        let readable = |path: &PathBuf| fs::read(path).is_ok();
        assert_eq!(stale.iter().filter(|(_, p, _)| readable(p)).count(), 4);
        fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn watchdog_args_forward_custom_data_dir() {
        assert_eq!(watchdog_args("42", None), ["--watchdog", "42"]);
        assert_eq!(
            watchdog_args("42", Some(Path::new(r"D:\My Data"))),
            ["--watchdog", "42", "--data-dir", r"D:\My Data"]
        );
    }
}
