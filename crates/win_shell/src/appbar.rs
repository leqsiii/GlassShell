use std::sync::{Mutex, MutexGuard, OnceLock, TryLockError};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromRect, HDC, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SystemParametersInfoW, MONITORINFOF_PRIMARY, SM_CXSCREEN, SM_CYSCREEN,
    SPIF_SENDCHANGE, SPI_SETWORKAREA,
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

static MONITOR_WORK_AREA_SNAPSHOTS: OnceLock<Mutex<Vec<MonitorWorkAreaSnapshot>>> = OnceLock::new();
static REGISTERED_APPBAR_HWNDS: OnceLock<Mutex<Vec<isize>>> = OnceLock::new();

fn snapshot_store() -> &'static Mutex<Vec<MonitorWorkAreaSnapshot>> {
    MONITOR_WORK_AREA_SNAPSHOTS.get_or_init(|| Mutex::new(Vec::new()))
}

fn appbar_hwnd_store() -> &'static Mutex<Vec<isize>> {
    REGISTERED_APPBAR_HWNDS.get_or_init(|| Mutex::new(Vec::new()))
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
        unsafe {
            let h = height_px.max(20);
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: self.hwnd,
                uEdge: ABE_TOP,
                rc: RECT {
                    left: monitor_rect.left,
                    top: monitor_rect.top,
                    right: monitor_rect.right,
                    bottom: monitor_rect.top + h,
                },
                ..Default::default()
            };

            if !self.registered {
                SHAppBarMessage(ABM_NEW, &mut abd);
                self.registered = true;
                track_registered_appbar_hwnd(self.hwnd);
            }
            SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            abd.rc.left = monitor_rect.left;
            abd.rc.right = monitor_rect.right;
            abd.rc.bottom = abd.rc.top + h;
            SHAppBarMessage(ABM_SETPOS, &mut abd);
            self.last_monitor_rect = Some(monitor_rect);
        }
        crate::taskbar::enforce_taskbar_hidden();
    }

    pub fn unregister(&mut self) {
        if self.registered {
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
        unsafe {
            let mut abd = APPBARDATA {
                cbSize: std::mem::size_of::<APPBARDATA>() as u32,
                hWnd: self.hwnd,
                uEdge: ABE_BOTTOM,
                rc: RECT {
                    left: monitor_rect.left,
                    top: monitor_rect.bottom - h,
                    right: monitor_rect.right,
                    bottom: monitor_rect.bottom,
                },
                ..Default::default()
            };

            if !self.registered {
                SHAppBarMessage(ABM_NEW, &mut abd);
                self.registered = true;
                track_registered_appbar_hwnd(self.hwnd);
            }
            SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            abd.rc.left = monitor_rect.left;
            abd.rc.right = monitor_rect.right;
            abd.rc.top = abd.rc.bottom - h;
            SHAppBarMessage(ABM_SETPOS, &mut abd);
            self.last_monitor_rect = Some(monitor_rect);
            self.last_height_px = h;
        }
        crate::taskbar::enforce_taskbar_hidden();
    }

    pub fn unregister(&mut self) {
        if self.registered {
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
    fn enumerates_at_least_one_valid_primary_monitor() {
        let monitors = enumerate_monitors();
        assert!(!monitors.is_empty(), "Expected at least one monitor");
        assert!(monitors[0].width() >= 320);
        assert!(monitors[0].height() >= 200);
        assert!(monitors[0].dpi >= 96);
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
}
