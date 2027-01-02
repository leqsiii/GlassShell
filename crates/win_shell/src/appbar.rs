use glass_core::logging::log_msg;
use glass_core::{LogLevel, TopBarConfig, TopBarMonitorMode};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromRect, HDC, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_TOP, ABM_NEW, ABM_REMOVE, ABM_SETPOS, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetSystemMetrics, GetWindowThreadProcessId, KillTimer,
    SendNotifyMessageW, SetTimer, SystemParametersInfoW, MONITORINFOF_PRIMARY, SM_CXSCREEN,
    SM_CYSCREEN, SPIF_SENDCHANGE, SPI_SETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    WM_SETTINGCHANGE,
};

/// Physical display descriptor used for multi-monitor TopBar orchestration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorDescriptor {
    pub hmonitor: isize,
    pub rect: RECT,
    pub work_rect: RECT,
    pub is_primary: bool,
    pub dpi: u32,
}

/// Snapshot of a monitor's full virtual-screen bounds and its pre-AppBar WorkArea.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonitorWorkAreaSnapshot {
    pub monitor_rect: [i32; 4],
    pub work_area: [i32; 4],
}

pub fn rect_to_array(r: RECT) -> [i32; 4] {
    [r.left, r.top, r.right, r.bottom]
}

pub fn array_to_rect(a: [i32; 4]) -> RECT {
    RECT {
        left: a[0],
        top: a[1],
        right: a[2],
        bottom: a[3],
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ManagedAppBarEntry {
    hwnd: isize,
    edge: u32,
    monitor_rect: [i32; 4],
    height_px: i32,
}

static MONITOR_WORK_AREA_SNAPSHOTS: OnceLock<Mutex<Vec<MonitorWorkAreaSnapshot>>> = OnceLock::new();
static REGISTERED_APPBAR_HWNDS: OnceLock<Mutex<Vec<isize>>> = OnceLock::new();
static MANAGED_APPBAR_ENTRIES: OnceLock<Mutex<Vec<ManagedAppBarEntry>>> = OnceLock::new();
static APPLYING_MANAGED_WORK_AREA: AtomicBool = AtomicBool::new(false);
static WORK_AREA_BURST: Mutex<WorkAreaBurst> = Mutex::new(WorkAreaBurst::new());

const WORK_AREA_BURST_MS: u64 = 10_000;
/// More corrections than a start, a monitor change or a Dock mode change needs.
const WORK_AREA_BURST_LIMIT: u32 = 12;

/// First wait before a paused correction is tried again. Every further wait is twice as long.
const WORK_AREA_RETRY_MS: u32 = 1_500;
/// Retries before the exchange is left alone until the next quiet period.
const WORK_AREA_RETRY_LIMIT: u32 = 5;

#[derive(Debug, PartialEq, Eq)]
enum BurstStep {
    Go,
    /// Too many corrections: try once more after this many milliseconds.
    Wait(u32),
    /// The retries are used up. Said once.
    GiveUp,
    Skip,
}

/// Counts work area corrections. Each one is answered by a `WM_SETTINGCHANGE`, so a program that
/// keeps setting its own work area would otherwise hold the UI thread in an endless exchange.
///
/// Explorer alone can use up the limit while it settles after a start or a scale change, and its
/// last change may come during the pause. So a pause always ends with a retry, otherwise the
/// space of the Dock stays lost.
struct WorkAreaBurst {
    start: Option<Instant>,
    last: Option<Instant>,
    count: u32,
    retries: u32,
}

impl WorkAreaBurst {
    const fn new() -> Self {
        Self {
            start: None,
            last: None,
            count: 0,
            retries: 0,
        }
    }

    /// A correction is needed. `retry` is true when the timer of a `Wait` asks.
    fn step(&mut self, now: Instant, retry: bool) -> BurstStep {
        let window = Duration::from_millis(WORK_AREA_BURST_MS);
        let paused = self.count > WORK_AREA_BURST_LIMIT;
        // A pause ends after a quiet period, not with the window: a program that answers every
        // retry must not get a new set of corrections.
        let since = if paused { self.last } else { self.start };
        if !retry && since.is_none_or(|s| now.duration_since(s) >= window) {
            *self = Self::new();
            self.start = Some(now);
        }
        self.last = Some(now);
        if retry {
            self.retries = self.retries.saturating_add(1);
            return BurstStep::Go;
        }
        self.count = self.count.saturating_add(1);
        if self.count <= WORK_AREA_BURST_LIMIT {
            return BurstStep::Go;
        }
        match self.retries {
            n if n < WORK_AREA_RETRY_LIMIT => BurstStep::Wait(WORK_AREA_RETRY_MS << n),
            WORK_AREA_RETRY_LIMIT => {
                self.retries += 1;
                BurstStep::GiveUp
            }
            _ => BurstStep::Skip,
        }
    }
}

/// Id of the running retry timer, 0 when there is none.
static WORK_AREA_RETRY_TIMER: AtomicUsize = AtomicUsize::new(0);

/// Starts the one-shot retry timer of the UI thread. A running one is kept, so a steady stream of
/// changes cannot push the retry away for ever.
fn schedule_work_area_retry(ms: u32) {
    if WORK_AREA_RETRY_TIMER.load(Ordering::Acquire) != 0 {
        return;
    }
    log_msg(
        LogLevel::Info,
        "appbar",
        &format!("The work area keeps changing, next correction in {ms} ms"),
    );
    // SAFETY: a thread timer without a window; the callback is a plain function of this module.
    let id = unsafe { SetTimer(None, 0, ms, Some(work_area_retry)) };
    if id == 0 {
        log_msg(
            LogLevel::Warn,
            "appbar",
            &format!(
                "No timer for the work area retry: {}",
                windows::core::Error::from_win32()
            ),
        );
    }
    WORK_AREA_RETRY_TIMER.store(id, Ordering::Release);
}

unsafe extern "system" fn work_area_retry(_: HWND, _: u32, id: usize, _: u32) {
    let done = std::panic::catch_unwind(|| {
        if let Err(e) = KillTimer(None, id) {
            log_msg(
                LogLevel::Warn,
                "appbar",
                &format!("The work area retry timer was not stopped: {e}"),
            );
        }
        WORK_AREA_RETRY_TIMER.store(0, Ordering::Release);
        correct_work_areas(true);
    });
    if done.is_err() {
        log_msg(LogLevel::Error, "appbar", "The work area retry failed");
    }
}

/// Wait before the check that follows a correction.
const SETTLE_CHECK_MS: u32 = 150;

/// Id of the running settle timer, 0 when there is none.
static SETTLE_TIMER: AtomicUsize = AtomicUsize::new(0);

/// Looks at the taskbars and the work areas once more after `ms`. A change Explorer makes while
/// ours is being applied, or while the taskbar throttle waits, is not reported a second time.
/// UI thread only.
pub(crate) fn schedule_settle_check(ms: u32) {
    if SETTLE_TIMER.load(Ordering::Acquire) != 0 {
        return;
    }
    // SAFETY: a thread timer without a window; the callback is a plain function of this module.
    let id = unsafe { SetTimer(None, 0, ms, Some(settle_check)) };
    if id == 0 {
        log_msg(
            LogLevel::Warn,
            "appbar",
            &format!(
                "No timer for the settle check: {}",
                windows::core::Error::from_win32()
            ),
        );
    }
    SETTLE_TIMER.store(id, Ordering::Release);
}

unsafe extern "system" fn settle_check(_: HWND, _: u32, id: usize, _: u32) {
    let done = std::panic::catch_unwind(|| {
        if let Err(e) = KillTimer(None, id) {
            log_msg(
                LogLevel::Warn,
                "appbar",
                &format!("The settle timer was not stopped: {e}"),
            );
        }
        SETTLE_TIMER.store(0, Ordering::Release);
        crate::taskbar::enforce_taskbar_hidden();
        correct_work_areas(false);
    });
    if done.is_err() {
        log_msg(LogLevel::Error, "appbar", "The settle check failed");
    }
}

fn snapshot_store() -> &'static Mutex<Vec<MonitorWorkAreaSnapshot>> {
    MONITOR_WORK_AREA_SNAPSHOTS.get_or_init(|| Mutex::new(Vec::new()))
}

fn appbar_hwnd_store() -> &'static Mutex<Vec<isize>> {
    REGISTERED_APPBAR_HWNDS.get_or_init(|| Mutex::new(Vec::new()))
}

fn managed_entries_store() -> &'static Mutex<Vec<ManagedAppBarEntry>> {
    MANAGED_APPBAR_ENTRIES.get_or_init(|| Mutex::new(Vec::new()))
}

/// Returns `true` while GlassShell itself is updating `SPI_SETWORKAREA` so `WM_SETTINGCHANGE`
/// listeners do not re-enter redundant full-shell config syncs.
pub fn is_applying_managed_work_area() -> bool {
    APPLYING_MANAGED_WORK_AREA.load(Ordering::Acquire)
}

fn lock_recover_try<T>(m: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    match m.try_lock() {
        Ok(g) => Some(g),
        Err(TryLockError::Poisoned(p)) => Some(p.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// Inserts a monitor's pre-AppBar WorkArea snapshot if valid and not already recorded
/// for that monitor's bounds (so post-AppBar shrunk work areas never overwrite originals).
pub fn record_snapshot_into(
    snapshots: &mut Vec<MonitorWorkAreaSnapshot>,
    snapshot: MonitorWorkAreaSnapshot,
) -> bool {
    if !crate::taskbar::is_valid_monitor_work_area(
        array_to_rect(snapshot.work_area),
        array_to_rect(snapshot.monitor_rect),
    ) {
        return false;
    }
    if snapshots
        .iter()
        .any(|s| s.monitor_rect == snapshot.monitor_rect)
    {
        return false;
    }
    snapshots.push(snapshot);
    true
}

/// Matches saved multi-monitor WorkArea snapshots against currently attached monitors
/// `(monitor_rect, is_primary)`. Returns `(work_areas_to_restore, primary_restored)`.
pub fn resolve_restorable_monitor_work_areas(
    saved: &[MonitorWorkAreaSnapshot],
    current_monitors: &[([i32; 4], bool)],
) -> (Vec<[i32; 4]>, bool) {
    let mut restored_monitors: Vec<[i32; 4]> = Vec::new();
    let mut work_areas: Vec<[i32; 4]> = Vec::new();
    let mut primary_restored = false;

    for snap in saved {
        if restored_monitors.contains(&snap.monitor_rect) {
            continue;
        }
        let Some(&(_, is_primary)) = current_monitors
            .iter()
            .find(|&&(mon_rect, _)| mon_rect == snap.monitor_rect)
        else {
            continue;
        };
        if !crate::taskbar::is_valid_monitor_work_area(
            array_to_rect(snap.work_area),
            array_to_rect(snap.monitor_rect),
        ) {
            continue;
        }
        restored_monitors.push(snap.monitor_rect);
        work_areas.push(snap.work_area);
        if is_primary {
            primary_restored = true;
        }
    }

    (work_areas, primary_restored)
}

/// Captures original pre-GlassShell WorkArea snapshots across ALL attached monitors before
/// taskbar hiding or AppBar registration modifies any monitor's `rcWork`.
pub fn capture_all_original_monitor_work_areas() {
    let monitors = enumerate_monitors();
    if monitors.is_empty() {
        return;
    }
    let updated: Option<Vec<MonitorWorkAreaSnapshot>> =
        snapshot_store().lock().ok().and_then(|mut g| {
            let mut any = false;
            for mon in &monitors {
                let snap = MonitorWorkAreaSnapshot {
                    monitor_rect: rect_to_array(mon.rect),
                    work_area: rect_to_array(mon.work_rect),
                };
                if record_snapshot_into(&mut g, snap) {
                    any = true;
                }
            }
            if any {
                Some(g.clone())
            } else {
                None
            }
        });
    if let Some(all) = updated {
        crate::watchdog::update_recovery_monitor_work_areas(&all);
    }
}

/// Computes the exact expected WorkArea for a monitor when Explorer's taskbar is hidden by GlassShell:
/// - `top_reserved_px`: height of pinned TopBar on this monitor (`0` if disabled or non-reserving).
/// - `bottom_reserved_px`: exact resting height of pinned Dock on this monitor (`0` when Dock is
///   Auto-Hide, Hide-over-Maximized, disabled, or placed on another monitor).
pub fn compute_expected_monitor_work_area(
    monitor_rect: RECT,
    top_reserved_px: i32,
    bottom_reserved_px: i32,
) -> RECT {
    let mon_h = (monitor_rect.bottom - monitor_rect.top).max(120);
    let max_total_reserve = (mon_h - 120).max(0);
    let top_px = top_reserved_px.max(0).min(max_total_reserve);
    let bot_px = bottom_reserved_px
        .max(0)
        .min((max_total_reserve - top_px).max(0));
    RECT {
        left: monitor_rect.left,
        top: monitor_rect.top + top_px,
        right: monitor_rect.right,
        bottom: monitor_rect.bottom - bot_px,
    }
}

/// Claims the edge for a guard and remembers the claim.
fn first_claim(entry: ManagedAppBarEntry, registered: &mut bool) {
    let new = entry.claim();
    if !*registered {
        *registered = true;
        track_registered_appbar_hwnd(HWND(entry.hwnd as *mut _));
        if !new {
            log_msg(
                LogLevel::Warn,
                "appbar",
                "Explorer did not take the space of a bar, it is asked again later",
            );
        }
    }
    upsert_managed_appbar_entry(entry);
}

fn upsert_managed_appbar_entry(entry: ManagedAppBarEntry) {
    if entry.hwnd == 0 {
        return;
    }
    if let Ok(mut g) = managed_entries_store().lock() {
        if let Some(existing) = g.iter_mut().find(|e| e.hwnd == entry.hwnd) {
            *existing = entry;
        } else {
            g.push(entry);
        }
    }
}

fn remove_managed_appbar_entry(hwnd: HWND) {
    let raw = hwnd.0 as isize;
    if raw == 0 {
        return;
    }
    if let Some(mut g) = lock_recover_try(managed_entries_store()) {
        g.retain(|e| e.hwnd != raw);
    }
}

/// Synchronizes OS WorkAreas (`SPI_SETWORKAREA`) across all attached monitors whenever GlassShell
/// hides the Windows taskbar. Reclaims Windows 11's ghost 48 px bottom strip when Dock is
/// Auto-Hide / Hide-over-Maximized (`bottom_reserved == 0`) and reserves the exact Dock bar height
/// (never `48 + dock_h`) when Dock is pinned (`Always Show`).
pub fn sync_managed_monitor_work_areas() {
    correct_work_areas(false);
}

fn correct_work_areas(retry: bool) {
    if !crate::taskbar::is_taskbar_hidden() {
        return;
    }
    if APPLYING_MANAGED_WORK_AREA.swap(true, Ordering::AcqRel) {
        return;
    }
    struct ResetFlag;
    impl Drop for ResetFlag {
        fn drop(&mut self) {
            APPLYING_MANAGED_WORK_AREA.store(false, Ordering::Release);
        }
    }
    let _guard = ResetFlag;

    let entries: Vec<ManagedAppBarEntry> = managed_entries_store()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let monitors = enumerate_monitors();
    let mut corrections = Vec::new();
    let mut unknown: Vec<&ManagedAppBarEntry> = Vec::new();
    for mon in monitors {
        let mr = rect_to_array(mon.rect);
        let mut top_px = 0i32;
        let mut bot_px = 0i32;
        for e in &entries {
            if e.monitor_rect == mr {
                if e.edge == ABE_TOP {
                    top_px = top_px.max(e.height_px);
                } else if e.edge == ABE_BOTTOM {
                    bot_px = bot_px.max(e.height_px);
                }
            }
        }
        let expected = compute_expected_monitor_work_area(mon.rect, top_px, bot_px);
        if mon.work_rect != expected
            && crate::taskbar::is_valid_monitor_work_area(expected, mon.rect)
        {
            corrections.push(expected);
            unknown.extend(entries.iter().filter(|e| e.monitor_rect == mr));
        }
    }
    if corrections.is_empty() {
        return;
    }
    let step = WORK_AREA_BURST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .step(Instant::now(), retry);
    match step {
        BurstStep::Go => {}
        BurstStep::Wait(ms) => {
            schedule_work_area_retry(ms);
            return;
        }
        BurstStep::GiveUp => {
            log_msg(
                LogLevel::Warn,
                "appbar",
                "Another program keeps changing the work area, corrections are paused",
            );
            return;
        }
        BurstStep::Skip => return,
    }
    crate::taskbar::keep_taskbar_autohide();
    // Explorer takes the space of a bar it does not know back at every change, so setting the work
    // area alone would never end.
    for entry in unknown {
        if entry.claim() {
            log_msg(
                LogLevel::Info,
                "appbar",
                &format!(
                    "Explorer did not know the bar at {:?}, claimed again",
                    entry.strip()
                ),
            );
        }
    }
    for mut expected in corrections {
        // SAFETY: `expected` is a validated stack `RECT` inside its monitor.
        let set = unsafe {
            SystemParametersInfoW(
                SPI_SETWORKAREA,
                0,
                Some(&mut expected as *mut _ as *mut _),
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
            )
        };
        if let Err(e) = set {
            log_msg(
                LogLevel::Warn,
                "appbar",
                &format!("Work area was not set: {e}"),
            );
        }
    }
    announce_work_area();
    schedule_settle_check(SETTLE_CHECK_MS);
}

/// Tells the other programs about the new work area, as `SPIF_SENDCHANGE` would, with two
/// differences. The Explorer taskbar is left out: it answers with its own work area, which does
/// not count our bars, and the two would correct each other for ever. And nothing waits: the
/// broadcast of Windows holds the UI thread until every window has answered, for half a second.
fn announce_work_area() {
    unsafe extern "system" fn tell(hwnd: HWND, _: LPARAM) -> BOOL {
        // A panic skips this window only, and never unwinds into Windows.
        let _ = std::panic::catch_unwind(|| {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            let mut class = [0u16; 64];
            let len = GetClassNameW(hwnd, &mut class).max(0) as usize;
            if pid != std::process::id()
                && !crate::taskbar::is_explorer_taskbar_class_name(&class[..len])
            {
                // A window may be gone by now or belong to an elevated program: not an error.
                let _ = SendNotifyMessageW(
                    hwnd,
                    WM_SETTINGCHANGE,
                    WPARAM(SPI_SETWORKAREA.0 as usize),
                    LPARAM(0),
                );
            }
        });
        BOOL(1)
    }
    // SAFETY: the callback uses only the handle it gets and its own stack, and cannot unwind.
    if let Err(e) = unsafe { EnumWindows(Some(tell), LPARAM(0)) } {
        log_msg(
            LogLevel::Warn,
            "appbar",
            &format!("New work area was not announced: {e}"),
        );
    }
}

fn capture_monitor_work_area_for_rect(target_rect: RECT) {
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let ok = unsafe {
        let hmon = MonitorFromRect(&target_rect, MONITOR_DEFAULTTONEAREST);
        !hmon.is_invalid() && GetMonitorInfoW(hmon, &mut mi).as_bool()
    };
    if !ok {
        return;
    }
    let snap = MonitorWorkAreaSnapshot {
        monitor_rect: rect_to_array(mi.rcMonitor),
        work_area: rect_to_array(mi.rcWork),
    };
    let updated: Option<Vec<MonitorWorkAreaSnapshot>> =
        snapshot_store().lock().ok().and_then(|mut g| {
            if record_snapshot_into(&mut g, snap) {
                Some(g.clone())
            } else {
                None
            }
        });
    if let Some(all) = updated {
        crate::watchdog::update_recovery_monitor_work_areas(&all);
    }
}

impl ManagedAppBarEntry {
    /// The strip along its edge. The taskbar is hidden, so its thickness is never added.
    fn strip(&self) -> RECT {
        let [left, top, right, bottom] = self.monitor_rect;
        let mut strip = RECT {
            left,
            top,
            right,
            bottom,
        };
        if self.edge == ABE_TOP {
            strip.bottom = top + self.height_px;
        } else {
            strip.top = bottom - self.height_px;
        }
        strip
    }

    /// Tells Explorer that the window holds its edge. Repeating it is harmless, and needed: while
    /// Explorer is busy the first request can get lost, and a new Explorer knows none of them.
    /// Returns `true` when Explorer did not know the window before.
    fn claim(&self) -> bool {
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: HWND(self.hwnd as *mut _),
            uEdge: self.edge,
            rc: self.strip(),
            ..Default::default()
        };
        // SAFETY: `abd` lives on the stack for both calls; a stale window is refused.
        unsafe {
            let new = SHAppBarMessage(ABM_NEW, &mut abd) != 0;
            abd.rc = self.strip();
            SHAppBarMessage(ABM_SETPOS, &mut abd);
            new
        }
    }
}

fn track_registered_appbar_hwnd(hwnd: HWND) {
    let raw = hwnd.0 as isize;
    if raw == 0 {
        return;
    }
    if let Ok(mut g) = appbar_hwnd_store().lock() {
        if !g.contains(&raw) {
            g.push(raw);
        }
    }
}

fn untrack_registered_appbar_hwnd(hwnd: HWND) {
    let raw = hwnd.0 as isize;
    if raw == 0 {
        return;
    }
    if let Some(mut g) = lock_recover_try(appbar_hwnd_store()) {
        g.retain(|&h| h != raw);
    }
}

/// Unregisters all tracked GlassShell AppBars immediately (safe in panic hooks and session end).
pub fn unregister_all_appbars() {
    if let Some(mut entries) = lock_recover_try(managed_entries_store()) {
        entries.clear();
    }
    let hwnds: Vec<isize> = lock_recover_try(appbar_hwnd_store())
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default();
    unsafe {
        for raw in hwnds {
            if raw != 0 {
                let mut abd = APPBARDATA {
                    cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                    hWnd: HWND(raw as *mut _),
                    ..Default::default()
                };
                SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
        }
    }
}

/// Applies saved multi-monitor WorkArea snapshots to matching currently attached monitors.
/// Returns `true` if the primary monitor's WorkArea was restored from the snapshots.
pub fn restore_work_areas_from_snapshots(snapshots: &[MonitorWorkAreaSnapshot]) -> bool {
    if snapshots.is_empty() {
        return false;
    }
    let current: Vec<([i32; 4], bool)> = enumerate_monitors()
        .into_iter()
        .map(|m| (rect_to_array(m.rect), m.is_primary))
        .collect();
    let (work_areas, primary_restored) = resolve_restorable_monitor_work_areas(snapshots, &current);
    unsafe {
        for wa in work_areas {
            let mut rect = array_to_rect(wa);
            let _ = SystemParametersInfoW(
                SPI_SETWORKAREA,
                0,
                Some(&mut rect as *mut _ as *mut _),
                SPIF_SENDCHANGE,
            );
        }
    }
    primary_restored
}

/// Unregisters all active AppBars and restores WorkAreas across ALL monitors where AppBars
/// were registered, falling back to `reset_primary_work_area()` if primary was not snapshotted
/// or if Explorer's primary taskbar is currently visible and non-auto-hidden (so a snapshot taken
/// while GlassShell temporarily enabled `ABS_AUTOHIDE` never covers the restored taskbar).
pub fn restore_all_monitor_work_areas() {
    unregister_all_appbars();
    let snapshots: Vec<MonitorWorkAreaSnapshot> = lock_recover_try(snapshot_store())
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default();
    let primary_restored = restore_work_areas_from_snapshots(&snapshots);
    if !primary_restored || !crate::taskbar::is_taskbar_hidden() {
        crate::taskbar::reset_primary_work_area();
    }
}

impl MonitorDescriptor {
    pub fn width(&self) -> i32 {
        (self.rect.right - self.rect.left).max(1)
    }

    pub fn height(&self) -> i32 {
        (self.rect.bottom - self.rect.top).max(1)
    }
}

unsafe extern "system" fn collect_monitor_cb(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _lprect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if lparam.0 == 0 {
            return BOOL(0);
        }
        let out = &mut *(lparam.0 as *mut Vec<MonitorDescriptor>);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmonitor, &mut mi).as_bool() {
            let mut dpi_x: u32 = 96;
            let mut dpi_y: u32 = 96;
            let _ = GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
            out.push(MonitorDescriptor {
                hmonitor: hmonitor.0 as isize,
                rect: mi.rcMonitor,
                work_rect: mi.rcWork,
                is_primary: (mi.dwFlags & MONITORINFOF_PRIMARY) != 0,
                dpi: dpi_x.max(96),
            });
        }
        BOOL(1)
    }))
    .unwrap_or(BOOL(0))
}

/// Enumerates all currently attached physical monitors (primary monitor first, then left-to-right).
pub fn enumerate_monitors() -> Vec<MonitorDescriptor> {
    let mut list: Vec<MonitorDescriptor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(collect_monitor_cb),
            LPARAM(&mut list as *mut Vec<MonitorDescriptor> as isize),
        );
    }
    list.sort_by(|a, b| {
        b.is_primary
            .cmp(&a.is_primary)
            .then_with(|| a.rect.left.cmp(&b.rect.left))
            .then_with(|| a.rect.top.cmp(&b.rect.top))
    });
    list
}

/// The screens of a split bar as `(left, right)`, only while there are two to split over.
pub fn topbar_split_monitors(
    cfg: &TopBarConfig,
    monitors: &[MonitorDescriptor],
) -> Option<(usize, usize)> {
    if cfg.monitor_mode != TopBarMonitorMode::Split || monitors.len() < 2 {
        return None;
    }
    let xs: Vec<i32> = monitors.iter().map(|m| m.rect.left).collect();
    Some(glass_core::topbar_split_screens(
        &xs,
        cfg.split_left,
        cfg.split_right,
    ))
}

/// The screen the main Top Bar is on. Settings edits the width of this screen.
pub fn main_topbar_monitor(cfg: &TopBarConfig) -> MonitorDescriptor {
    let monitors = enumerate_monitors();
    // The full bar sits where the right part goes: that is where the status icons are.
    if let Some((_, right)) = topbar_split_monitors(cfg, &monitors) {
        return monitors[right];
    }
    if monitors.is_empty() {
        return MonitorDescriptor {
            hmonitor: 0,
            rect: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            work_rect: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            dpi: 96,
            is_primary: true,
        };
    }
    let idx = glass_core::resolve_topbar_primary_index(
        cfg.monitor_mode,
        cfg.monitor_index,
        monitors.len(),
    );
    if matches!(
        cfg.monitor_mode,
        TopBarMonitorMode::Primary | TopBarMonitorMode::All
    ) {
        return monitors
            .iter()
            .copied()
            .find(|m| m.is_primary)
            .unwrap_or(monitors[0]);
    }
    monitors[idx.min(monitors.len() - 1)]
}

/// Reserves the top edge of a monitor for the macOS-style Finder Bar
/// so maximized windows sit cleanly underneath it (matching macOS behavior).
pub struct TopAppBarGuard {
    hwnd: HWND,
    registered: bool,
    last_monitor_rect: Option<RECT>,
}

impl TopAppBarGuard {
    pub fn register(hwnd: HWND, height_px: i32) -> Self {
        let mut guard = Self {
            hwnd,
            registered: false,
            last_monitor_rect: None,
        };
        guard.update_height(height_px);
        guard
    }

    pub fn register_on_rect(hwnd: HWND, monitor_rect: RECT, height_px: i32) -> Self {
        let mut guard = Self {
            hwnd,
            registered: false,
            last_monitor_rect: None,
        };
        guard.update_rect(monitor_rect, height_px);
        guard
    }

    pub fn update_height(&mut self, height_px: i32) {
        let primary_rect = enumerate_monitors()
            .into_iter()
            .find(|m| m.is_primary)
            .map(|m| m.rect)
            .unwrap_or_else(|| unsafe {
                RECT {
                    left: 0,
                    top: 0,
                    right: GetSystemMetrics(SM_CXSCREEN).max(320),
                    bottom: GetSystemMetrics(SM_CYSCREEN).max(200),
                }
            });
        self.update_rect(primary_rect, height_px);
    }

    pub fn update_rect(&mut self, monitor_rect: RECT, height_px: i32) {
        if !self.registered || self.last_monitor_rect != Some(monitor_rect) {
            capture_monitor_work_area_for_rect(monitor_rect);
        }
        let entry = ManagedAppBarEntry {
            hwnd: self.hwnd.0 as isize,
            edge: ABE_TOP,
            monitor_rect: rect_to_array(monitor_rect),
            height_px: height_px.max(20),
        };
        first_claim(entry, &mut self.registered);
        self.last_monitor_rect = Some(monitor_rect);
        crate::taskbar::enforce_taskbar_hidden();
        sync_managed_monitor_work_areas();
    }

    pub fn unregister(&mut self) {
        if self.registered {
            remove_managed_appbar_entry(self.hwnd);
            unsafe {
                let mut abd = APPBARDATA {
                    cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                    hWnd: self.hwnd,
                    ..Default::default()
                };
                SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
            untrack_registered_appbar_hwnd(self.hwnd);
            self.registered = false;
            self.last_monitor_rect = None;
            sync_managed_monitor_work_areas();
        }
    }
}

impl Drop for TopAppBarGuard {
    fn drop(&mut self) {
        self.unregister();
    }
}

/// Reserves the bottom edge of a monitor for a pinned (non-auto-hiding) GlassShell Dock
/// so maximized windows sit cleanly above it without overlap.
pub struct BottomAppBarGuard {
    hwnd: HWND,
    registered: bool,
    last_monitor_rect: Option<RECT>,
    last_height_px: i32,
}

impl BottomAppBarGuard {
    pub fn register_on_rect(hwnd: HWND, monitor_rect: RECT, height_px: i32) -> Self {
        let mut guard = Self {
            hwnd,
            registered: false,
            last_monitor_rect: None,
            last_height_px: 0,
        };
        guard.update_rect(monitor_rect, height_px);
        guard
    }

    pub fn update_rect(&mut self, monitor_rect: RECT, height_px: i32) {
        let h = height_px.max(24);
        if self.registered
            && self.last_monitor_rect == Some(monitor_rect)
            && self.last_height_px == h
        {
            return;
        }
        if !self.registered || self.last_monitor_rect != Some(monitor_rect) {
            capture_monitor_work_area_for_rect(monitor_rect);
        }
        let entry = ManagedAppBarEntry {
            hwnd: self.hwnd.0 as isize,
            edge: ABE_BOTTOM,
            monitor_rect: rect_to_array(monitor_rect),
            height_px: h,
        };
        first_claim(entry, &mut self.registered);
        self.last_monitor_rect = Some(monitor_rect);
        self.last_height_px = h;
        crate::taskbar::enforce_taskbar_hidden();
        sync_managed_monitor_work_areas();
    }

    pub fn unregister(&mut self) {
        if self.registered {
            remove_managed_appbar_entry(self.hwnd);
            unsafe {
                let mut abd = APPBARDATA {
                    cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                    hWnd: self.hwnd,
                    ..Default::default()
                };
                SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
            untrack_registered_appbar_hwnd(self.hwnd);
            self.registered = false;
            self.last_monitor_rect = None;
            self.last_height_px = 0;
            sync_managed_monitor_work_areas();
        }
    }
}

impl Drop for BottomAppBarGuard {
    fn drop(&mut self) {
        self.unregister();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_claims_only_its_own_edge_of_its_own_screen() {
        let bar = |edge| ManagedAppBarEntry {
            hwnd: 1,
            edge,
            monitor_rect: [2560, -160, 5120, 1440],
            height_px: 35,
        };
        assert_eq!(
            rect_to_array(bar(ABE_TOP).strip()),
            [2560, -160, 5120, -125]
        );
        assert_eq!(
            rect_to_array(bar(ABE_BOTTOM).strip()),
            [2560, 1405, 5120, 1440]
        );
    }

    #[test]
    fn enumerates_at_least_one_valid_primary_monitor() {
        let monitors = enumerate_monitors();
        assert!(!monitors.is_empty(), "Expected at least one monitor");
        assert!(monitors[0].width() >= 320);
        assert!(monitors[0].height() >= 200);
        assert!(monitors[0].dpi >= 96);
    }

    #[test]
    fn a_settle_check_runs_once_and_frees_its_timer() {
        use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, GetMessageW, MSG};
        schedule_settle_check(10);
        let first = SETTLE_TIMER.load(Ordering::Acquire);
        assert_ne!(first, 0);
        schedule_settle_check(10);
        assert_eq!(SETTLE_TIMER.load(Ordering::Acquire), first);
        let mut msg = MSG::default();
        // SAFETY: the timer above belongs to this thread and posts the message.
        unsafe {
            assert!(GetMessageW(&mut msg, None, 0, 0).as_bool());
            DispatchMessageW(&msg);
        }
        assert_eq!(SETTLE_TIMER.load(Ordering::Acquire), 0);
    }

    /// Uses up the limit at one moment.
    fn full_burst(t: Instant) -> WorkAreaBurst {
        let mut burst = WorkAreaBurst::new();
        for _ in 0..WORK_AREA_BURST_LIMIT {
            assert_eq!(burst.step(t, false), BurstStep::Go);
        }
        burst
    }

    #[test]
    fn a_paused_work_area_correction_is_tried_again() {
        let t = Instant::now();
        let mut burst = full_burst(t);
        // The last change of Explorer comes during the pause and nothing follows it.
        assert_eq!(burst.step(t, false), BurstStep::Wait(WORK_AREA_RETRY_MS));
        let later = t + Duration::from_millis(WORK_AREA_RETRY_MS.into());
        assert_eq!(burst.step(later, true), BurstStep::Go);
    }

    #[test]
    fn work_area_corrections_stop_in_an_endless_exchange_and_resume_later() {
        let mut t = Instant::now();
        let mut burst = full_burst(t);
        // The other program answers every correction at once.
        for n in 0..WORK_AREA_RETRY_LIMIT {
            let ms = WORK_AREA_RETRY_MS << n;
            assert_eq!(burst.step(t, false), BurstStep::Wait(ms));
            t += Duration::from_millis(ms.into());
            assert_eq!(burst.step(t, true), BurstStep::Go);
        }
        assert_eq!(burst.step(t, false), BurstStep::GiveUp, "logged once");
        assert_eq!(burst.step(t, false), BurstStep::Skip);
        let later = t + Duration::from_millis(WORK_AREA_BURST_MS);
        assert_eq!(burst.step(later, false), BurstStep::Go);
    }

    #[test]
    fn records_multimonitor_work_area_snapshots_without_overwriting_originals() {
        let mut list = Vec::new();
        let primary = MonitorWorkAreaSnapshot {
            monitor_rect: [0, 0, 2560, 1440],
            work_area: [0, 0, 2560, 1392],
        };
        let left_secondary = MonitorWorkAreaSnapshot {
            monitor_rect: [-1920, 0, 0, 1080],
            work_area: [-1920, 0, 0, 1040],
        };
        let shrunk_primary = MonitorWorkAreaSnapshot {
            monitor_rect: [0, 0, 2560, 1440],
            work_area: [0, 28, 2560, 1392],
        };
        let invalid_bounds = MonitorWorkAreaSnapshot {
            monitor_rect: [0, 0, 1920, 1080],
            work_area: [-100, 0, 1920, 1080],
        };

        assert!(record_snapshot_into(&mut list, primary));
        assert!(record_snapshot_into(&mut list, left_secondary));
        // Re-recording the same monitor must NOT overwrite the pre-AppBar original snapshot.
        assert!(!record_snapshot_into(&mut list, shrunk_primary));
        // Out-of-bounds snapshot must be rejected.
        assert!(!record_snapshot_into(&mut list, invalid_bounds));

        assert_eq!(list, vec![primary, left_secondary]);
    }

    #[test]
    fn resolves_restorable_work_areas_across_multiple_monitors_and_topology_changes() {
        let saved = vec![
            MonitorWorkAreaSnapshot {
                monitor_rect: [0, 0, 2560, 1440],
                work_area: [0, 0, 2560, 1392],
            },
            MonitorWorkAreaSnapshot {
                monitor_rect: [-1920, 0, 0, 1080],
                work_area: [-1920, 0, 0, 1040],
            },
            MonitorWorkAreaSnapshot {
                monitor_rect: [2560, 0, 4480, 1080],
                work_area: [2560, 0, 4480, 1032],
            },
            // Duplicate primary entry should be deduplicated
            MonitorWorkAreaSnapshot {
                monitor_rect: [0, 0, 2560, 1440],
                work_area: [0, 28, 2560, 1392],
            },
        ];

        // All 3 monitors attached -> all 3 restored, primary_restored == true
        let attached_all = vec![
            ([0, 0, 2560, 1440], true),
            ([-1920, 0, 0, 1080], false),
            ([2560, 0, 4480, 1080], false),
        ];
        let (rects, primary_ok) = resolve_restorable_monitor_work_areas(&saved, &attached_all);
        assert!(primary_ok);
        assert_eq!(
            rects,
            vec![
                [0, 0, 2560, 1392],
                [-1920, 0, 0, 1040],
                [2560, 0, 4480, 1032],
            ]
        );

        // Primary resolution changed & right monitor disconnected -> only left secondary restored
        let changed_topology = vec![([0, 0, 1920, 1080], true), ([-1920, 0, 0, 1080], false)];
        let (rects2, primary_ok2) =
            resolve_restorable_monitor_work_areas(&saved, &changed_topology);
        assert!(!primary_ok2);
        assert_eq!(rects2, vec![[-1920, 0, 0, 1040]]);
    }

    #[test]
    fn expected_work_area_reclaims_bottom_strip_on_autohide_and_reserves_exact_bar_when_pinned() {
        let mon = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        // Auto-hide Dock (`bottom_reserved_px = 0`) + 28 px TopBar -> zero reserved space at bottom!
        let autohide_wa = compute_expected_monitor_work_area(mon, 28, 0);
        assert_eq!(
            autohide_wa,
            RECT {
                left: 0,
                top: 28,
                right: 1920,
                bottom: 1080
            }
        );

        // Pinned Dock (`bottom_reserved_px = 70`) + 28 px TopBar -> reserves exact 70 px (never 48 + 70)!
        let pinned_wa = compute_expected_monitor_work_area(mon, 28, 70);
        assert_eq!(
            pinned_wa,
            RECT {
                left: 0,
                top: 28,
                right: 1920,
                bottom: 1010
            }
        );
    }
}
