use glass_core::logging::log_msg;
use glass_core::LogLevel;
use std::sync::atomic::{AtomicBool, AtomicI8, AtomicIsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateRectRgn, DeleteObject, GetWindowRgnBox, SetWindowRgn, GDI_REGION_TYPE, HRGN, NULLREGION,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE,
};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ShellExecuteW, ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetClassNameW, GetSystemMetrics, GetWindowRect, GetWindowThreadProcessId,
    IsWindow, IsWindowVisible, PostMessageW, PostQuitMessage, SendMessageTimeoutW, ShowWindow,
    ShowWindowAsync, SystemParametersInfoW, HWND_BROADCAST, SC_TASKLIST, SMTO_ABORTIFHUNG,
    SM_CXSCREEN, SM_CYSCREEN, SPIF_SENDCHANGE, SPI_GETWORKAREA, SPI_SETWORKAREA, SW_HIDE,
    SW_SHOWNA, SW_SHOWNORMAL, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WM_ENDSESSION,
    WM_QUERYENDSESSION, WM_SETTINGCHANGE, WM_SYSCOMMAND,
};

const NORMAL_ENFORCE_COOLDOWN_MS: u64 = 16;
const BACKOFF_ENFORCE_COOLDOWN_MS: u64 = 150;
const ENFORCE_BURST_WINDOW_MS: u64 = 1000;
const ENFORCE_BURST_THRESHOLD: u32 = 12;

#[derive(Debug, Clone, Copy)]
struct OriginalShellState {
    work_area: Option<RECT>,
    screen_w: i32,
    screen_h: i32,
    taskbar_was_visible: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskbarRestorePlan {
    pub clear_window_rgn: bool,
    pub show_window: bool,
}

/// Always clears the empty window region and shows Explorer taskbars, even if the taskbar
/// was already left hidden on startup (e.g. after a prior abnormal termination).
pub fn compute_taskbar_restore_plan(_was_visible_at_start: Option<bool>) -> TaskbarRestorePlan {
    TaskbarRestorePlan {
        clear_window_rgn: true,
        show_window: true,
    }
}

/// Only trust the startup primary WorkArea snapshot when the taskbar was visible and unclipped.
pub fn should_capture_original_work_area(taskbar_was_visible: bool, has_empty_rgn: bool) -> bool {
    taskbar_was_visible && !has_empty_rgn
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndSessionAction {
    AllowShutdown,
    RestoreAndQuit,
    IgnoreCancelled,
    NotEndSession,
}

pub fn classify_end_session_message(msg: u32, wparam: usize) -> EndSessionAction {
    if msg == WM_QUERYENDSESSION {
        EndSessionAction::AllowShutdown
    } else if msg == WM_ENDSESSION {
        if wparam != 0 {
            EndSessionAction::RestoreAndQuit
        } else {
            EndSessionAction::IgnoreCancelled
        }
    } else {
        EndSessionAction::NotEndSession
    }
}

#[derive(Debug, Clone, Copy)]
struct EnforceThrottleState {
    last_enforce_ms: u64,
    window_start_ms: u64,
    burst_count: u32,
    cooldown_ms: u64,
}

impl EnforceThrottleState {
    const fn new() -> Self {
        Self {
            last_enforce_ms: 0,
            window_start_ms: 0,
            burst_count: 0,
            cooldown_ms: NORMAL_ENFORCE_COOLDOWN_MS,
        }
    }

    fn reset(&mut self) {
        *self = Self::new();
    }

    fn allow(&mut self, now_ms: u64) -> bool {
        if self.last_enforce_ms != 0
            && now_ms.saturating_sub(self.last_enforce_ms) < self.cooldown_ms
        {
            return false;
        }
        if self.window_start_ms == 0
            || now_ms.saturating_sub(self.window_start_ms) >= ENFORCE_BURST_WINDOW_MS
        {
            self.window_start_ms = now_ms;
            self.burst_count = 0;
            self.cooldown_ms = NORMAL_ENFORCE_COOLDOWN_MS;
        }
        self.burst_count = self.burst_count.saturating_add(1);
        if self.burst_count >= ENFORCE_BURST_THRESHOLD {
            self.cooldown_ms = BACKOFF_ENFORCE_COOLDOWN_MS;
        }
        self.last_enforce_ms = now_ms;
        true
    }
}

static TASKBAR_HIDDEN: AtomicBool = AtomicBool::new(false);
static SESSION_END_RESTORED: AtomicBool = AtomicBool::new(false);
static CACHED_PRIMARY_TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
/// Original Explorer `ABS_AUTOHIDE` state before GlassShell hid the taskbar:
/// `-1` = not captured yet, `0` = was NOT auto-hidden, `1` = was already auto-hidden.
static ORIGINAL_TASKBAR_AUTOHIDE: AtomicI8 = AtomicI8::new(-1);
static ORIGINAL_SHELL_STATE: OnceLock<Mutex<Option<OriginalShellState>>> = OnceLock::new();
static ENFORCE_THROTTLE: OnceLock<Mutex<EnforceThrottleState>> = OnceLock::new();

/// Computes the next `SHAppBarMessage(ABM_SETSTATE)` bitfield toggling only `ABS_AUTOHIDE`.
pub fn compute_taskbar_autohide_state(current_state: usize, enable_autohide: bool) -> usize {
    if enable_autohide {
        current_state | (ABS_AUTOHIDE as usize)
    } else {
        current_state & !(ABS_AUTOHIDE as usize)
    }
}

fn get_explorer_taskbar_autohide_state() -> (usize, bool) {
    let tray_hwnd = find_real_explorer_tray_hwnd().unwrap_or_default();
    unsafe {
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: tray_hwnd,
            ..Default::default()
        };
        let state = SHAppBarMessage(ABM_GETSTATE, &mut abd);
        (state, (state & (ABS_AUTOHIDE as usize)) != 0)
    }
}

fn set_explorer_taskbar_autohide(enable: bool) {
    let tray_hwnd = find_real_explorer_tray_hwnd().unwrap_or_default();
    let (cur, is_on) = get_explorer_taskbar_autohide_state();
    if is_on == enable {
        return;
    }
    let next = compute_taskbar_autohide_state(cur, enable);
    unsafe {
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: tray_hwnd,
            lParam: LPARAM(next as isize),
            ..Default::default()
        };
        SHAppBarMessage(ABM_SETSTATE, &mut abd);
    }
}

/// Restores Explorer's `ABS_AUTOHIDE` bit explicitly (used by `--watchdog` and `force_restore_taskbar`).
pub fn restore_taskbar_autohide(was_autohide: bool) {
    set_explorer_taskbar_autohide(was_autohide);
    ORIGINAL_TASKBAR_AUTOHIDE.store(-1, Ordering::SeqCst);
}

fn capture_and_enable_taskbar_autohide() -> Option<bool> {
    let (_, cur_autohide) = get_explorer_taskbar_autohide_state();
    let prev = ORIGINAL_TASKBAR_AUTOHIDE.compare_exchange(
        -1,
        if cur_autohide { 1 } else { 0 },
        Ordering::SeqCst,
        Ordering::SeqCst,
    );
    let orig = match prev {
        Ok(_) => cur_autohide,
        Err(v) => v == 1,
    };
    crate::watchdog::update_recovery_taskbar_autohide(orig);
    if !cur_autohide {
        set_explorer_taskbar_autohide(true);
    }
    Some(orig)
}

/// Turns auto-hide back on when something else (Windows Settings, another program) turned it off
/// while the taskbar is hidden. Without it Explorer keeps reserving its strip and answers every
/// work area we set with its own. The outside choice is what gets restored on exit.
pub(crate) fn keep_taskbar_autohide() {
    if !is_taskbar_hidden() || ORIGINAL_TASKBAR_AUTOHIDE.load(Ordering::SeqCst) == -1 {
        return;
    }
    let (_, is_on) = get_explorer_taskbar_autohide_state();
    if is_on {
        return;
    }
    log_msg(
        LogLevel::Info,
        "taskbar",
        "Taskbar auto-hide was turned off from outside, turning it on until GlassShell exits",
    );
    ORIGINAL_TASKBAR_AUTOHIDE.store(0, Ordering::SeqCst);
    crate::watchdog::update_recovery_taskbar_autohide(false);
    set_explorer_taskbar_autohide(true);
}

fn restore_captured_taskbar_autohide() {
    let prev = ORIGINAL_TASKBAR_AUTOHIDE.swap(-1, Ordering::SeqCst);
    if prev == 0 {
        set_explorer_taskbar_autohide(false);
    } else if prev == 1 {
        set_explorer_taskbar_autohide(true);
    }
}

fn lock_recover_try<T>(m: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    match m.try_lock() {
        Ok(g) => Some(g),
        Err(TryLockError::Poisoned(p)) => Some(p.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

fn shell_state_store() -> &'static Mutex<Option<OriginalShellState>> {
    ORIGINAL_SHELL_STATE.get_or_init(|| Mutex::new(None))
}

fn enforce_throttle_store() -> &'static Mutex<EnforceThrottleState> {
    ENFORCE_THROTTLE.get_or_init(|| Mutex::new(EnforceThrottleState::new()))
}

fn reset_enforce_throttle() {
    if let Some(mut guard) = lock_recover_try(enforce_throttle_store()) {
        guard.reset();
    }
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn capture_original_shell_state(tray_hwnd: HWND) {
    let store = shell_state_store();
    let Ok(mut guard) = store.lock() else {
        return;
    };
    if guard.is_some() {
        return;
    }
    unsafe {
        let mut work_area = RECT::default();
        if SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work_area as *const _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let screen_h = GetSystemMetrics(SM_CYSCREEN);
            let taskbar_was_visible = IsWindowVisible(tray_hwnd).as_bool();
            let empty_rgn = has_empty_window_rgn(tray_hwnd);
            let captured_work = should_capture_original_work_area(taskbar_was_visible, empty_rgn)
                .then_some(work_area);
            *guard = Some(OriginalShellState {
                work_area: captured_work,
                screen_w,
                screen_h,
                taskbar_was_visible,
            });
            if let Some(wa) = captured_work {
                let (_, was_ah) = get_explorer_taskbar_autohide_state();
                crate::watchdog::update_recovery_shell_state(
                    [wa.left, wa.top, wa.right, wa.bottom],
                    [screen_w, screen_h],
                    taskbar_was_visible,
                    Some(was_ah),
                );
            }
        }
    }
}

/// Validates a work area rectangle against an arbitrary monitor's virtual-screen bounds
/// (supporting negative coordinates on monitors left of or above the primary display).
pub fn is_valid_monitor_work_area(work: RECT, monitor: RECT) -> bool {
    work.left >= monitor.left
        && work.top >= monitor.top
        && work.right <= monitor.right
        && work.bottom <= monitor.bottom
        && (work.right - work.left) >= 200
        && (work.bottom - work.top) >= 120
}

/// Validates a work area rectangle against primary screen dimensions.
pub fn is_valid_work_area(rect: RECT, screen_w: i32, screen_h: i32) -> bool {
    is_valid_monitor_work_area(
        rect,
        RECT {
            left: 0,
            top: 0,
            right: screen_w,
            bottom: screen_h,
        },
    )
}

/// Checks whether a UTF-16 class name slice matches Explorer's primary or secondary taskbar.
pub fn is_explorer_taskbar_class_name(name: &[u16]) -> bool {
    const PRIMARY: &[u16] = &[
        b'S' as u16,
        b'h' as u16,
        b'e' as u16,
        b'l' as u16,
        b'l' as u16,
        b'_' as u16,
        b'T' as u16,
        b'r' as u16,
        b'a' as u16,
        b'y' as u16,
        b'W' as u16,
        b'n' as u16,
        b'd' as u16,
    ];
    const SECONDARY: &[u16] = &[
        b'S' as u16,
        b'h' as u16,
        b'e' as u16,
        b'l' as u16,
        b'l' as u16,
        b'_' as u16,
        b'S' as u16,
        b'e' as u16,
        b'c' as u16,
        b'o' as u16,
        b'n' as u16,
        b'd' as u16,
        b'a' as u16,
        b'r' as u16,
        b'y' as u16,
        b'T' as u16,
        b'r' as u16,
        b'a' as u16,
        b'y' as u16,
        b'W' as u16,
        b'n' as u16,
        b'd' as u16,
    ];
    name == PRIMARY || name == SECONDARY
}

/// Returns true while GlassShell is actively keeping the Windows taskbar hidden.
pub fn is_taskbar_hidden() -> bool {
    TASKBAR_HIDDEN.load(Ordering::Relaxed)
}

/// Waits for Windows Explorer's real `Shell_TrayWnd` to appear during early logon startup
/// so `TrayReader`, `TopAppBarGuard`, and taskbar hiding never race ahead of `explorer.exe`.
/// Returns immediately (<0.1 ms) when Explorer is already running.
pub fn wait_for_explorer_shell_ready(timeout_ms: u32) -> bool {
    if find_real_explorer_tray_hwnd().is_some() {
        return true;
    }
    let start = std::time::Instant::now();
    let deadline = std::time::Duration::from_millis(timeout_ms as u64);
    while start.elapsed() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(200));
        if find_real_explorer_tray_hwnd().is_some() {
            // Give Explorer a short window to finish registering its AppBar & tray subsystems.
            std::thread::sleep(std::time::Duration::from_millis(350));
            return true;
        }
    }
    false
}

/// Finds Windows Explorer's real `Shell_TrayWnd`, skipping any in-process proxy window
/// created by GlassShell's native system tray host.
pub fn find_real_explorer_tray_hwnd() -> Option<HWND> {
    unsafe {
        let mut prev = HWND::default();
        loop {
            match FindWindowExW(HWND::default(), prev, w!("Shell_TrayWnd"), PCWSTR::null()) {
                Ok(hwnd) if !hwnd.0.is_null() => {
                    if is_real_explorer_taskbar_hwnd(hwnd) {
                        CACHED_PRIMARY_TRAY_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
                        return Some(hwnd);
                    }
                    prev = hwnd;
                }
                _ => return None,
            }
        }
    }
}

/// Returns true if `hwnd` belongs to Explorer's real `Shell_TrayWnd` or `Shell_SecondaryTrayWnd`
/// (and never GlassShell's own in-process proxy `Shell_TrayWnd`).
pub fn is_real_explorer_taskbar_hwnd(hwnd: HWND) -> bool {
    if hwnd.0.is_null() || !unsafe { IsWindow(hwnd).as_bool() } {
        return false;
    }
    let mut buf = [0u16; 32];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    if len != 13 && len != 22 {
        return false;
    }
    if !is_explorer_taskbar_class_name(&buf[..len]) {
        return false;
    }
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    if len == 13 {
        CACHED_PRIMARY_TRAY_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
    }
    true
}

fn for_each_real_explorer_taskbar_hwnd(mut f: impl FnMut(HWND)) {
    if let Some(hwnd) = find_real_explorer_tray_hwnd() {
        f(hwnd);
    }
    unsafe {
        let mut sec = HWND::default();
        loop {
            match FindWindowExW(
                HWND::default(),
                sec,
                w!("Shell_SecondaryTrayWnd"),
                PCWSTR::null(),
            ) {
                Ok(hwnd) if !hwnd.0.is_null() => {
                    if is_real_explorer_taskbar_hwnd(hwnd) {
                        f(hwnd);
                    }
                    sec = hwnd;
                }
                _ => break,
            }
        }
    }
}

fn has_empty_window_rgn(hwnd: HWND) -> bool {
    unsafe {
        let mut rc = RECT::default();
        let region_type = GetWindowRgnBox(hwnd, &mut rc);
        region_type != GDI_REGION_TYPE(0)
            && (region_type == NULLREGION || rc.right <= rc.left || rc.bottom <= rc.top)
    }
}

fn apply_empty_window_rgn(hwnd: HWND) {
    unsafe {
        let rgn = CreateRectRgn(0, 0, 0, 0);
        if !rgn.0.is_null() && SetWindowRgn(hwnd, rgn, true) == 0 {
            let _ = DeleteObject(rgn);
        }
    }
}

fn hide_single_taskbar_hwnd(hwnd: HWND, async_hide: bool) {
    if !has_empty_window_rgn(hwnd) {
        apply_empty_window_rgn(hwnd);
    }
    unsafe {
        if async_hide {
            let _ = ShowWindowAsync(hwnd, SW_HIDE);
        } else {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
    }
}

/// RAII guard that hides the Windows taskbar and guarantees restoration on drop or panic.
pub struct TaskbarGuard {
    active: bool,
}

impl TaskbarGuard {
    pub fn new(hide: bool) -> Self {
        if hide {
            hide_taskbar();
        }
        Self { active: hide }
    }

    pub fn set_hidden(&mut self, hide: bool) {
        if hide == self.active {
            return;
        }
        if hide {
            hide_taskbar();
        } else {
            restore_taskbar();
        }
        self.active = hide;
    }

    pub fn is_hidden(&self) -> bool {
        self.active
    }
}

impl Drop for TaskbarGuard {
    fn drop(&mut self) {
        if self.active {
            restore_taskbar();
        }
    }
}

pub fn hide_taskbar() {
    if crate::watchdog::watchdog_spawn_failed() {
        return;
    }
    reset_enforce_throttle();
    // Capture original multi-monitor WorkAreas BEFORE enabling ABS_AUTOHIDE or hiding taskbars.
    crate::appbar::capture_all_original_monitor_work_areas();
    if let Some(hwnd) = find_real_explorer_tray_hwnd() {
        capture_original_shell_state(hwnd);
    }
    // After a crash nothing could bring the taskbar back.
    if crate::watchdog::recovery_state_unsaved() {
        return;
    }
    TASKBAR_HIDDEN.store(true, Ordering::SeqCst);
    // Switch Explorer taskbar to ABS_AUTOHIDE and immediately sync managed WorkAreas so Windows 10/11
    // releases the dead 40-48 px bottom strip across all monitors when Dock is Auto-Hide.
    let _ = capture_and_enable_taskbar_autohide();
    for_each_real_explorer_taskbar_hwnd(|hwnd| hide_single_taskbar_hwnd(hwnd, false));
    crate::appbar::sync_managed_monitor_work_areas();
}

/// Re-applies empty region clipping and async hiding if Explorer re-shows or unclips
/// any primary or secondary Windows taskbar while GlassShell has hiding enabled.
pub fn enforce_taskbar_hidden() {
    if !is_taskbar_hidden() {
        return;
    }
    for_each_real_explorer_taskbar_hwnd(|hwnd| unsafe {
        if IsWindowVisible(hwnd).as_bool() || !has_empty_window_rgn(hwnd) {
            hide_single_taskbar_hwnd(hwnd, true);
        }
    });
}

/// Event-driven enforcement for a specific Explorer taskbar HWND with burst-backoff throttling.
pub fn enforce_taskbar_hidden_for_hwnd(hwnd: HWND) {
    if !is_taskbar_hidden() || hwnd.0.is_null() {
        return;
    }
    let exposed = unsafe { IsWindowVisible(hwnd).as_bool() } || !has_empty_window_rgn(hwnd);
    if !exposed {
        return;
    }
    let wait_ms = enforce_throttle_store()
        .lock()
        .ok()
        .and_then(|mut g| (!g.allow(now_millis())).then_some(g.cooldown_ms));
    if let Some(ms) = wait_ms {
        // Explorer may not touch this taskbar again: without a later look it stays on screen.
        crate::appbar::schedule_settle_check(ms as u32);
        return;
    }
    hide_single_taskbar_hwnd(hwnd, true);
}

/// Safe to call from panic hooks, signal handlers, or shutdown paths.
pub fn restore_taskbar() {
    if !TASKBAR_HIDDEN.swap(false, Ordering::SeqCst) {
        return;
    }
    force_restore_taskbar();
}

/// Unconditionally restores primary and secondary Windows taskbars.
/// Used by the external crash/Task Manager watchdog, panic hook, session-end handler,
/// and clean uninstaller. Never suppresses restoration even if `taskbar_was_visible` was false.
pub fn force_restore_taskbar() {
    TASKBAR_HIDDEN.store(false, Ordering::SeqCst);
    CACHED_PRIMARY_TRAY_HWND.store(0, Ordering::Relaxed);
    reset_enforce_throttle();
    let was_visible =
        lock_recover_try(shell_state_store()).and_then(|g| g.map(|s| s.taskbar_was_visible));
    let plan = compute_taskbar_restore_plan(was_visible);
    for_each_real_explorer_taskbar_hwnd(|hwnd| {
        if !is_real_explorer_taskbar_hwnd(hwnd) {
            return;
        }
        unsafe {
            if plan.clear_window_rgn {
                let _ = SetWindowRgn(hwnd, HRGN::default(), true);
            }
            if plan.show_window {
                let _ = ShowWindow(hwnd, SW_SHOWNA);
            }
        }
    });
    restore_captured_taskbar_autohide();
}

/// Restores all hidden tray windows, Windows taskbars, and all monitor WorkAreas,
/// isolating each step in its own `catch_unwind` so a panic in one step never blocks the others.
pub fn emergency_restore_shell() {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::windows_tracker::restore_all_hidden_tray_windows();
    }));
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        force_restore_taskbar();
    }));
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::appbar::restore_all_monitor_work_areas();
    }));
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::system_ops::restore_all_display_gamma_ramps();
    }));
}

/// Handles `WM_QUERYENDSESSION` and `WM_ENDSESSION` on top-level windows.
/// Restores hidden windows, taskbar, and all monitor WorkAreas immediately (at most once)
/// and posts `WM_QUIT` when the Windows session is ending.
pub fn handle_end_session_window_msg(msg: u32, wparam: usize) -> Option<isize> {
    match classify_end_session_message(msg, wparam) {
        EndSessionAction::AllowShutdown => Some(1),
        EndSessionAction::RestoreAndQuit => {
            if !SESSION_END_RESTORED.swap(true, Ordering::SeqCst) {
                emergency_restore_shell();
            }
            unsafe {
                PostQuitMessage(0);
            }
            Some(0)
        }
        EndSessionAction::IgnoreCancelled => Some(0),
        EndSessionAction::NotEndSession => None,
    }
}

/// Resets the primary monitor's desktop work area so maximized windows never remain shifted
/// after an abnormal exit or uninstall, restoring the pre-hide WorkArea when captured or
/// respecting a non-auto-hidden `Shell_TrayWnd` edge.
pub fn reset_primary_work_area() {
    unsafe {
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);

        if let Some(orig) = lock_recover_try(shell_state_store()).and_then(|mut g| g.take()) {
            if let Some(mut rect) = orig.work_area {
                if orig.screen_w == screen_w
                    && orig.screen_h == screen_h
                    && is_valid_work_area(rect, screen_w, screen_h)
                {
                    let _ = SystemParametersInfoW(
                        SPI_SETWORKAREA,
                        0,
                        Some(&mut rect as *mut _ as *mut _),
                        SPIF_SENDCHANGE,
                    );
                    return;
                }
            }
        }

        let mut work = RECT {
            left: 0,
            top: 0,
            right: screen_w,
            bottom: screen_h,
        };

        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            ..Default::default()
        };
        let state = SHAppBarMessage(ABM_GETSTATE, &mut abd);
        let taskbar_autohide = (state & ABS_AUTOHIDE as usize) != 0;

        if !taskbar_autohide {
            if let Some(tb) = find_real_explorer_tray_hwnd() {
                let mut tb_rect = RECT::default();
                if GetWindowRect(tb, &mut tb_rect).is_ok() {
                    let tw = tb_rect.right - tb_rect.left;
                    let th = tb_rect.bottom - tb_rect.top;
                    if tw >= screen_w - 8 && th > 0 && th < screen_h / 3 {
                        if tb_rect.top >= screen_h / 2 {
                            work.bottom = tb_rect.top.max(100);
                        } else if tb_rect.bottom <= screen_h / 3 {
                            work.top = tb_rect.bottom.max(0);
                        }
                    } else if th >= screen_h - 8 && tw > 0 && tw < screen_w / 3 {
                        if tb_rect.left >= screen_w / 2 {
                            work.right = tb_rect.left.max(200);
                        } else if tb_rect.right <= screen_w / 3 {
                            work.left = tb_rect.right.max(0);
                        }
                    }
                }
            }
        }

        let _ = SystemParametersInfoW(
            SPI_SETWORKAREA,
            0,
            Some(&work as *const _ as *mut _),
            SPIF_SENDCHANGE,
        );
    }
}

pub fn open_start_menu() {
    unsafe {
        if let Some(hwnd) = find_real_explorer_tray_hwnd() {
            let _ = PostMessageW(hwnd, WM_SYSCOMMAND, WPARAM(SC_TASKLIST as usize), LPARAM(0));
        }
    }
}

pub fn open_recycle_bin() {
    unsafe {
        ShellExecuteW(
            HWND::default(),
            w!("open"),
            w!("shell:RecycleBinFolder"),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

const EXPLORER_ADVANCED_SUBKEY: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced");
const EXPLORER_SEARCH_SUBKEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Search");

/// Build-aware feature matrix for native Windows 10 & Windows 11 Taskbar controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowsTaskbarCapabilities {
    pub os_build: u32,
    pub is_win11: bool,
    pub supports_alignment: bool,
    pub supports_widgets: bool,
    pub supports_small_icons: bool,
    pub max_search_mode: u32,
}

impl WindowsTaskbarCapabilities {
    pub fn for_build(os_build: u32) -> Self {
        let is_win11 = os_build >= 22000;
        Self {
            os_build,
            is_win11,
            supports_alignment: is_win11,
            supports_widgets: is_win11,
            supports_small_icons: os_build > 0 && os_build < 22000,
            max_search_mode: if os_build >= 22621 { 3 } else { 2 },
        }
    }
}

/// Snapshot of user-facing native Windows Taskbar settings (per-user HKCU + Explorer AppBar state).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowsTaskbarSettings {
    pub os_build: u32,
    pub auto_hide: bool,
    pub alignment_center: bool,
    /// `0` = Hidden, `1` = Search icon, `2` = Search box.
    pub search_mode: u32,
    pub show_task_view: bool,
    pub show_widgets: bool,
    pub small_icons: bool,
    pub show_badges: bool,
}

impl Default for WindowsTaskbarSettings {
    fn default() -> Self {
        let os_build = crate::get_windows_build_number();
        let caps = WindowsTaskbarCapabilities::for_build(os_build);
        Self {
            os_build,
            auto_hide: false,
            alignment_center: caps.is_win11,
            search_mode: 1,
            show_task_view: true,
            show_widgets: caps.is_win11,
            small_icons: false,
            show_badges: true,
        }
    }
}

struct TaskbarRegKey(HKEY);
impl Drop for TaskbarRegKey {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Key was opened/created by RegOpenKeyExW/RegCreateKeyExW and owned by this guard.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

fn read_hkcu_dword(subkey: PCWSTR, value_name: PCWSTR) -> Option<u32> {
    // SAFETY: Stack-allocated `u32` buffer matches `sz = 4`; key closed via `TaskbarRegKey`.
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let _guard = TaskbarRegKey(hkey);
        let mut data: u32 = 0;
        let mut sz: u32 = std::mem::size_of::<u32>() as u32;
        let mut ty = REG_DWORD;
        let ok = RegQueryValueExW(
            hkey,
            value_name,
            None,
            Some(&mut ty),
            Some((&mut data as *mut u32).cast::<u8>()),
            Some(&mut sz),
        )
        .is_ok();
        if ok && ty == REG_DWORD && sz == 4 {
            Some(data)
        } else {
            None
        }
    }
}

fn write_hkcu_dword(subkey: PCWSTR, value_name: PCWSTR, val: u32) -> Result<(), String> {
    // SAFETY: Writes a 4-byte `REG_DWORD` value; key closed via `TaskbarRegKey`.
    unsafe {
        let mut hkey = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .ok()
        .map_err(|e| format!("RegCreateKeyExW failed: {e}"))?;
        let _guard = TaskbarRegKey(hkey);
        let bytes = val.to_ne_bytes();
        RegSetValueExW(hkey, value_name, 0, REG_DWORD, Some(&bytes))
            .ok()
            .map_err(|e| format!("RegSetValueExW failed: {e}"))
    }
}

/// Reads the user's current native Windows Taskbar preferences without mutating OS state.
pub fn read_windows_taskbar_settings() -> WindowsTaskbarSettings {
    let os_build = crate::get_windows_build_number();
    let caps = WindowsTaskbarCapabilities::for_build(os_build);
    let auto_hide = if TASKBAR_HIDDEN.load(Ordering::Relaxed) {
        ORIGINAL_TASKBAR_AUTOHIDE.load(Ordering::Relaxed) == 1
    } else {
        get_explorer_taskbar_autohide_state().1
    };
    let alignment_center = if caps.supports_alignment {
        read_hkcu_dword(EXPLORER_ADVANCED_SUBKEY, w!("TaskbarAl")).unwrap_or(1) != 0
    } else {
        false
    };
    let search_mode = read_hkcu_dword(EXPLORER_SEARCH_SUBKEY, w!("SearchboxTaskbarMode"))
        .unwrap_or(1)
        .min(2);
    let show_task_view =
        read_hkcu_dword(EXPLORER_ADVANCED_SUBKEY, w!("ShowTaskViewButton")).unwrap_or(1) != 0;
    let show_widgets = if caps.supports_widgets {
        read_hkcu_dword(EXPLORER_ADVANCED_SUBKEY, w!("TaskbarDa")).unwrap_or(1) != 0
    } else {
        false
    };
    let small_icons = if caps.supports_small_icons {
        read_hkcu_dword(EXPLORER_ADVANCED_SUBKEY, w!("TaskbarSmallIcons")).unwrap_or(0) != 0
    } else {
        false
    };
    let show_badges =
        read_hkcu_dword(EXPLORER_ADVANCED_SUBKEY, w!("TaskbarBadges")).unwrap_or(1) != 0;

    WindowsTaskbarSettings {
        os_build,
        auto_hide,
        alignment_center,
        search_mode,
        show_task_view,
        show_widgets,
        small_icons,
        show_badges,
    }
}

/// Applies only the changed native Windows Taskbar settings and notifies Explorer non-blockingly.
pub fn apply_windows_taskbar_settings(
    prev: &WindowsTaskbarSettings,
    next: &WindowsTaskbarSettings,
) -> Result<(), String> {
    // The package cannot write where Explorer reads. Auto-hide is a shell call, so it still works.
    let auto_hide_only;
    let next = if crate::package::is_packaged() {
        auto_hide_only = WindowsTaskbarSettings {
            auto_hide: next.auto_hide,
            ..*prev
        };
        &auto_hide_only
    } else {
        next
    };
    let caps = WindowsTaskbarCapabilities::for_build(next.os_build);
    let mut notify_tray = false;

    if prev.auto_hide != next.auto_hide {
        if TASKBAR_HIDDEN.load(Ordering::Relaxed) {
            ORIGINAL_TASKBAR_AUTOHIDE.store(if next.auto_hide { 1 } else { 0 }, Ordering::SeqCst);
            crate::watchdog::update_recovery_taskbar_autohide(next.auto_hide);
        } else {
            set_explorer_taskbar_autohide(next.auto_hide);
        }
        notify_tray = true;
    }
    if caps.supports_alignment && prev.alignment_center != next.alignment_center {
        write_hkcu_dword(
            EXPLORER_ADVANCED_SUBKEY,
            w!("TaskbarAl"),
            u32::from(next.alignment_center),
        )?;
        notify_tray = true;
    }
    if prev.search_mode != next.search_mode {
        let clamped = next.search_mode.min(2);
        write_hkcu_dword(EXPLORER_SEARCH_SUBKEY, w!("SearchboxTaskbarMode"), clamped)?;
        notify_tray = true;
    }
    if prev.show_task_view != next.show_task_view {
        write_hkcu_dword(
            EXPLORER_ADVANCED_SUBKEY,
            w!("ShowTaskViewButton"),
            u32::from(next.show_task_view),
        )?;
        notify_tray = true;
    }
    if caps.supports_widgets && prev.show_widgets != next.show_widgets {
        write_hkcu_dword(
            EXPLORER_ADVANCED_SUBKEY,
            w!("TaskbarDa"),
            u32::from(next.show_widgets),
        )?;
        notify_tray = true;
    }
    if caps.supports_small_icons && prev.small_icons != next.small_icons {
        write_hkcu_dword(
            EXPLORER_ADVANCED_SUBKEY,
            w!("TaskbarSmallIcons"),
            u32::from(next.small_icons),
        )?;
        notify_tray = true;
    }
    if prev.show_badges != next.show_badges {
        write_hkcu_dword(
            EXPLORER_ADVANCED_SUBKEY,
            w!("TaskbarBadges"),
            u32::from(next.show_badges),
        )?;
        notify_tray = true;
    }

    if notify_tray {
        let param: Vec<u16> = "TraySettings\0".encode_utf16().collect();
        // SAFETY: Null-terminated UTF-16 string lives across the synchronous timeout broadcast.
        unsafe {
            let mut result: usize = 0;
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(param.as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                150,
                Some(&mut result),
            );
        }
    }
    Ok(())
}

/// Opens the native Windows Taskbar Settings page (`ms-settings:taskbar`).
pub fn open_windows_taskbar_settings() {
    // SAFETY: Static null-terminated URI strings passed to ShellExecuteW.
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            w!("ms-settings:taskbar"),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_work_area_bounds_safely() {
        assert!(is_valid_work_area(
            RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1032
            },
            1920,
            1080
        ));
        assert!(!is_valid_work_area(
            RECT {
                left: -10,
                top: 0,
                right: 1920,
                bottom: 1080
            },
            1920,
            1080
        ));
        assert!(!is_valid_work_area(
            RECT {
                left: 0,
                top: 0,
                right: 100,
                bottom: 50
            },
            1920,
            1080
        ));
    }

    #[test]
    fn taskbar_autohide_state_toggles_only_autohide_bit() {
        assert_eq!(
            compute_taskbar_autohide_state(0, true),
            ABS_AUTOHIDE as usize
        );
        assert_eq!(
            compute_taskbar_autohide_state(0x02 | (ABS_AUTOHIDE as usize), false),
            0x02
        );
        assert_eq!(compute_taskbar_autohide_state(0x02, false), 0x02);
    }

    #[test]
    fn explorer_taskbar_class_matching_is_exact() {
        let primary: Vec<u16> = "Shell_TrayWnd".encode_utf16().collect();
        let secondary: Vec<u16> = "Shell_SecondaryTrayWnd".encode_utf16().collect();
        let other: Vec<u16> = "Shell_TrayWndExtra".encode_utf16().collect();
        let notify: Vec<u16> = "TrayNotifyWnd".encode_utf16().collect();

        assert!(is_explorer_taskbar_class_name(&primary));
        assert!(is_explorer_taskbar_class_name(&secondary));
        assert!(!is_explorer_taskbar_class_name(&other));
        assert!(!is_explorer_taskbar_class_name(&notify));
        assert!(!is_explorer_taskbar_class_name(&[]));
    }

    #[test]
    fn enforce_throttle_coalesces_duplicates_and_backs_off_on_burst() {
        let mut throttle = EnforceThrottleState::new();

        // First call at t=1000 succeeds; same-frame duplicate at t=1005 is coalesced.
        assert!(throttle.allow(1000));
        assert!(!throttle.allow(1005));

        // Calls spaced by >= 16ms succeed until burst threshold (12) is reached.
        let mut t = 1020;
        for _ in 1..ENFORCE_BURST_THRESHOLD {
            assert!(throttle.allow(t));
            t += 20;
        }
        // Now at 12th call (t=1220), cooldown should have backed off to 150ms.
        assert!(!throttle.allow(t + 10));
        assert!(!throttle.allow(t + 100));
        assert!(throttle.allow(t + BACKOFF_ENFORCE_COOLDOWN_MS));

        // Once the 1000ms burst window rolls over, normal 16ms cooldown resumes.
        assert!(throttle.allow(2050));
        assert!(!throttle.allow(2055));
        assert!(throttle.allow(2070));
    }

    #[test]
    fn restore_plan_always_clears_rgn_and_shows_even_when_started_hidden() {
        let started_hidden = compute_taskbar_restore_plan(Some(false));
        let started_visible = compute_taskbar_restore_plan(Some(true));
        let unknown = compute_taskbar_restore_plan(None);

        for plan in [started_hidden, started_visible, unknown] {
            assert!(plan.clear_window_rgn);
            assert!(plan.show_window);
        }
    }

    #[test]
    fn captures_original_work_area_only_when_taskbar_intact() {
        assert!(should_capture_original_work_area(true, false));
        assert!(!should_capture_original_work_area(false, false));
        assert!(!should_capture_original_work_area(true, true));
        assert!(!should_capture_original_work_area(false, true));
    }

    #[test]
    fn validates_monitor_work_area_including_negative_coordinates() {
        let left_monitor = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        assert!(is_valid_monitor_work_area(
            RECT {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1032,
            },
            left_monitor
        ));
        assert!(!is_valid_monitor_work_area(
            RECT {
                left: -2000,
                top: 0,
                right: 0,
                bottom: 1032,
            },
            left_monitor
        ));
        assert!(!is_valid_monitor_work_area(
            RECT {
                left: -1920,
                top: 0,
                right: -1800,
                bottom: 100,
            },
            left_monitor
        ));
    }

    #[test]
    fn classifies_end_session_messages_accurately() {
        assert_eq!(
            classify_end_session_message(WM_QUERYENDSESSION, 0),
            EndSessionAction::AllowShutdown
        );
        assert_eq!(
            classify_end_session_message(WM_ENDSESSION, 1),
            EndSessionAction::RestoreAndQuit
        );
        assert_eq!(
            classify_end_session_message(WM_ENDSESSION, 0),
            EndSessionAction::IgnoreCancelled
        );
        assert_eq!(
            classify_end_session_message(WM_SYSCOMMAND, 0),
            EndSessionAction::NotEndSession
        );
    }

    #[test]
    fn windows_taskbar_capabilities_adapt_across_win10_and_win11_builds() {
        let w10_1809 = WindowsTaskbarCapabilities::for_build(17763);
        assert!(!w10_1809.is_win11);
        assert!(!w10_1809.supports_alignment);
        assert!(!w10_1809.supports_widgets);
        assert!(w10_1809.supports_small_icons);
        assert_eq!(w10_1809.max_search_mode, 2);

        let w10_22h2 = WindowsTaskbarCapabilities::for_build(19045);
        assert!(!w10_22h2.is_win11);
        assert!(w10_22h2.supports_small_icons);

        let w11_21h2 = WindowsTaskbarCapabilities::for_build(22000);
        assert!(w11_21h2.is_win11);
        assert!(w11_21h2.supports_alignment);
        assert!(w11_21h2.supports_widgets);
        assert!(!w11_21h2.supports_small_icons);
        assert_eq!(w11_21h2.max_search_mode, 2);

        let w11_22h2 = WindowsTaskbarCapabilities::for_build(22621);
        assert!(w11_22h2.is_win11);
        assert_eq!(w11_22h2.max_search_mode, 3);

        let w11_24h2 = WindowsTaskbarCapabilities::for_build(26100);
        assert!(w11_24h2.is_win11);
        assert!(w11_24h2.supports_alignment);
        assert!(w11_24h2.supports_widgets);
        assert!(!w11_24h2.supports_small_icons);
        assert_eq!(w11_24h2.max_search_mode, 3);

        // Read-only probe must succeed without mutating registry or panicking.
        let cur = read_windows_taskbar_settings();
        assert!(cur.search_mode <= 2);
    }
}
