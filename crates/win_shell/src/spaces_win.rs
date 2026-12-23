//! Win32 capture & restore helpers for the lightweight Spaces app-grid layout manager.

use crate::com_guard::ComApartmentGuard;
use crate::{
    enumerate_app_windows, enumerate_monitors, is_protected_system_process, launch_app,
    MonitorDescriptor,
};
use glass_core::{SpaceProfile, SpaceWindowSlot, MAX_SLOTS_PER_SPACE};
use std::collections::HashSet;
use std::path::{Component, Path};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    GetLastError, ERROR_ACCESS_DENIED, ERROR_TIMEOUT, HWND, LPARAM, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassLongPtrW, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowPlacement,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    SendMessageTimeoutW, SetWindowPos, CS_SAVEBITS, GCL_STYLE, GWL_EXSTYLE, GWL_STYLE, GW_OWNER,
    SMTO_ABORTIFHUNG, SMTO_BLOCK, SMTO_NOTIMEOUTIFNOTHUNG, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE,
    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, WINDOWPLACEMENT, WM_NULL, WS_CAPTION, WS_CHILD,
    WS_EX_APPWINDOW, WS_EX_DLGMODALFRAME, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
    WS_THICKFRAME,
};

static RESTORE_GENERATION: AtomicU64 = AtomicU64::new(0);

const DEFAULT_PROBE_TIMEOUT_MS: u32 = 100;
const DEFAULT_CONFIRM_TIMEOUT_MS: u64 = 500;
const WINFORMS_CLASS_PREFIX: &str = "WindowsForms10.Window.";

/// Pure window metadata snapshot used for unified window-management eligibility filtering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowFilterFacts {
    pub visible: bool,
    pub is_child: bool,
    pub has_owner: bool,
    /// `Some(true)` = cloaked, `Some(false)` = confirmed uncloaked, `None` = DWM query failed.
    pub cloaked: Option<bool>,
    pub style: u32,
    pub ex_style: u32,
    pub class_style: u32,
    pub class_name: String,
    pub process_name: String,
}

/// Deterministic eligibility verdict for tiling, snapping, and Alt-drag window operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowFilterDecision {
    Eligible,
    NotVisible,
    ChildWindow,
    OwnedWindow,
    Cloaked,
    CloakUnknown,
    ToolWindow,
    NoActivate,
    StandardMenu,
    WinFormsDropDown,
    ShellClass,
    ShellProcess,
    DialogDisallowed,
}

/// Outcome of a verified, off-UI-thread cross-process window move/resize.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceWindowOutcome {
    Confirmed,
    AlreadyAtTarget,
    Unresponsive,
    AccessDeniedUipi,
    InvalidIdentity,
    Canceled,
    TimedOut,
    Failed(u32),
}

/// Returns `true` for reserved Windows desktop/shell chrome window classes (including Win11
/// XAML context-menu and popup hosts) that must never be tiled, snapped, auto-centered, or dragged.
pub fn is_shell_system_window_class(class_name: &str) -> bool {
    crate::windows_tracker::is_shell_system_class(class_name)
}

fn is_shell_system_process_name(process_name: &str) -> bool {
    let lower = exe_file_name_lower(process_name);
    matches!(
        lower.as_str(),
        "searchhost.exe"
            | "shellhost.exe"
            | "startmenuexperiencehost.exe"
            | "shellexperiencehost.exe"
            | "textinputhost.exe"
            | "dwm.exe"
    )
}

/// Byte-wise comparison: foreign class names may hold multi-byte text at the cut point.
fn has_winforms_prefix(class_name: &str) -> bool {
    class_name
        .as_bytes()
        .get(..WINFORMS_CLASS_PREFIX.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(WINFORMS_CLASS_PREFIX.as_bytes()))
}

fn is_winforms_dropdown(facts: &WindowFilterFacts) -> bool {
    let starts_winforms = has_winforms_prefix(&facts.class_name);
    let is_popup = (facts.style & WS_POPUP.0) != 0;
    let has_caption_or_frame = (facts.style & (WS_CAPTION.0 | WS_THICKFRAME.0)) != 0;
    let is_app_or_modal = (facts.ex_style & (WS_EX_APPWINDOW.0 | WS_EX_DLGMODALFRAME.0)) != 0;
    let has_savebits = (facts.class_style & CS_SAVEBITS.0) != 0;
    starts_winforms && is_popup && !has_caption_or_frame && !is_app_or_modal && has_savebits
}

/// Pure eligibility classifier enforcing strict window eligibility filter rules.
pub fn classify_window_eligibility(
    facts: &WindowFilterFacts,
    allow_dialogs: bool,
) -> WindowFilterDecision {
    if !facts.visible {
        return WindowFilterDecision::NotVisible;
    }
    if facts.is_child {
        return WindowFilterDecision::ChildWindow;
    }
    if facts.has_owner && (facts.ex_style & WS_EX_APPWINDOW.0) == 0 {
        return WindowFilterDecision::OwnedWindow;
    }
    match facts.cloaked {
        Some(true) => return WindowFilterDecision::Cloaked,
        None => return WindowFilterDecision::CloakUnknown,
        Some(false) => {}
    }
    if (facts.ex_style & WS_EX_TOOLWINDOW.0) != 0 {
        return WindowFilterDecision::ToolWindow;
    }
    if (facts.ex_style & WS_EX_NOACTIVATE.0) != 0 {
        return WindowFilterDecision::NoActivate;
    }
    if facts.class_name == "#32768" {
        return WindowFilterDecision::StandardMenu;
    }
    if is_winforms_dropdown(facts) {
        return WindowFilterDecision::WinFormsDropDown;
    }
    if is_shell_system_window_class(&facts.class_name) {
        return WindowFilterDecision::ShellClass;
    }
    if !facts.process_name.is_empty() && is_shell_system_process_name(&facts.process_name) {
        return WindowFilterDecision::ShellProcess;
    }
    let is_dialog = facts.class_name == "#32770" || (facts.ex_style & WS_EX_DLGMODALFRAME.0) != 0;
    if is_dialog && !allow_dialogs {
        return WindowFilterDecision::DialogDisallowed;
    }
    WindowFilterDecision::Eligible
}

/// Reads local Win32/DWM attributes (no cross-process `SendMessage` or disk I/O) and checks
/// whether `hwnd` is eligible for window placement / Alt-drag.
pub fn read_window_filter_facts(hwnd: HWND, process_name: &str) -> Option<WindowFilterFacts> {
    if hwnd.0.is_null() {
        return None;
    }
    // SAFETY: Local USER32/DWM read-only queries on a validated window handle; stack buffers only.
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return None;
        }
        let visible = IsWindowVisible(hwnd).as_bool();
        let class_name = window_class_name(hwnd);
        if class_name.is_empty() {
            return None;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
        let class_style = if has_winforms_prefix(&class_name) && (style & WS_POPUP.0) != 0 {
            GetClassLongPtrW(hwnd, GCL_STYLE) as u32
        } else {
            0
        };
        let mut cloaked_raw: u32 = 0;
        let cloaked = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked_raw as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
        .ok()
        .map(|()| cloaked_raw != 0);
        Some(WindowFilterFacts {
            visible,
            is_child: (style & WS_CHILD.0) != 0,
            has_owner: !owner.0.is_null(),
            cloaked,
            style,
            ex_style,
            class_style,
            class_name,
            process_name: process_name.to_string(),
        })
    }
}

/// Fast eligibility predicate safe to call from `WH_MOUSE_LL` or worker threads (zero IPC).
pub fn is_hwnd_eligible_for_placement(hwnd: HWND, allow_dialogs: bool) -> bool {
    read_window_filter_facts(hwnd, "")
        .map(|facts| {
            classify_window_eligibility(&facts, allow_dialogs) == WindowFilterDecision::Eligible
        })
        .unwrap_or(false)
}

#[inline]
pub(crate) fn rect_matches_target_within_tolerance(
    observed: (i32, i32, i32, i32),
    target_xywh: (i32, i32, i32, i32),
    check_size: bool,
    tolerance_px: i32,
) -> bool {
    let tol = tolerance_px.max(0);
    let obs_w = observed.2 - observed.0;
    let obs_h = observed.3 - observed.1;
    let pos_ok =
        (observed.0 - target_xywh.0).abs() <= tol && (observed.1 - target_xywh.1).abs() <= tol;
    if !pos_ok {
        return false;
    }
    if check_size {
        (obs_w - target_xywh.2).abs() <= tol && (obs_h - target_xywh.3).abs() <= tol
    } else {
        true
    }
}

fn query_window_identity(hwnd: HWND) -> Option<(u32, u32)> {
    // SAFETY: `GetWindowThreadProcessId` writes to valid stack `pid` and returns TID (`0` on invalid HWND).
    unsafe {
        let mut pid = 0u32;
        let tid = GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || tid == 0 {
            None
        } else {
            Some((pid, tid))
        }
    }
}

fn same_window_identity(hwnd: HWND, expected_pid: u32, expected_tid: u32) -> bool {
    query_window_identity(hwnd) == Some((expected_pid, expected_tid))
}

/// Probes window responsiveness (`WM_NULL` + `SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_NOTIMEOUTIFNOTHUNG`),
/// checks `(PID, TID)` identity against HWND recycling, posts `SetWindowPos(..., SWP_ASYNCWINDOWPOS)`,
/// and verifies the actual `GetWindowRect` within `1 px` tolerance up to `confirm_timeout_ms`.
///
/// MUST ONLY be called from a worker thread (never from the UI thread or `WH_MOUSE_LL`).
pub fn place_window_verified<F>(
    hwnd_val: isize,
    outer_target_xywh: (i32, i32, i32, i32),
    resize: bool,
    probe_timeout_ms: u32,
    confirm_timeout_ms: u64,
    is_canceled: F,
) -> PlaceWindowOutcome
where
    F: Fn() -> bool,
{
    let hwnd = HWND(hwnd_val as *mut _);
    if hwnd.0.is_null() || is_canceled() {
        return PlaceWindowOutcome::Canceled;
    }
    let Some((pid, tid)) = query_window_identity(hwnd) else {
        return PlaceWindowOutcome::InvalidIdentity;
    };

    // SAFETY: `WM_NULL` carries no borrowed pointers; `SendMessageTimeoutW` probes responsiveness
    // safely off the UI thread with bounded timeout.
    let probe_res = unsafe {
        let mut out_val: usize = 0;
        let ret = SendMessageTimeoutW(
            hwnd,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_NOTIMEOUTIFNOTHUNG,
            probe_timeout_ms.clamp(10, 1_000),
            Some(&mut out_val),
        );
        if ret.0 == 0 {
            Err(GetLastError())
        } else {
            Ok(())
        }
    };
    if is_canceled() {
        return PlaceWindowOutcome::Canceled;
    }
    if let Err(err) = probe_res {
        if err == ERROR_ACCESS_DENIED {
            return PlaceWindowOutcome::AccessDeniedUipi;
        }
        if err.0 == 0 || err == ERROR_TIMEOUT {
            return PlaceWindowOutcome::Unresponsive;
        }
        return PlaceWindowOutcome::Failed(err.0);
    }
    if !same_window_identity(hwnd, pid, tid) {
        return PlaceWindowOutcome::InvalidIdentity;
    }

    // SAFETY: `GetWindowRect` on validated HWND with stack-allocated `RECT`.
    let orig_rect = unsafe {
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() {
            return PlaceWindowOutcome::Failed(GetLastError().0);
        }
        r
    };
    if rect_matches_target_within_tolerance(
        (
            orig_rect.left,
            orig_rect.top,
            orig_rect.right,
            orig_rect.bottom,
        ),
        outer_target_xywh,
        resize,
        1,
    ) {
        return PlaceWindowOutcome::AlreadyAtTarget;
    }

    let mut flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS;
    if !resize {
        flags |= SWP_NOSIZE;
    }
    let (x, y, w, h) = outer_target_xywh;
    // SAFETY: Non-blocking `SWP_ASYNCWINDOWPOS` call on identity-verified HWND.
    let accepted = unsafe { SetWindowPos(hwnd, None, x, y, w, h, flags) };
    if accepted.is_err() {
        let err = unsafe { GetLastError() };
        if err == ERROR_ACCESS_DENIED {
            return PlaceWindowOutcome::AccessDeniedUipi;
        }
        return PlaceWindowOutcome::Failed(err.0);
    }

    let deadline = Instant::now() + Duration::from_millis(confirm_timeout_ms.clamp(50, 2_000));
    loop {
        if is_canceled() {
            return PlaceWindowOutcome::Canceled;
        }
        if !same_window_identity(hwnd, pid, tid) {
            return PlaceWindowOutcome::InvalidIdentity;
        }
        // SAFETY: `GetWindowRect` on identity-verified HWND.
        let mut obs = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut obs) }.is_err() {
            return PlaceWindowOutcome::Failed(unsafe { GetLastError().0 });
        }
        if rect_matches_target_within_tolerance(
            (obs.left, obs.top, obs.right, obs.bottom),
            outer_target_xywh,
            resize,
            1,
        ) {
            return PlaceWindowOutcome::Confirmed;
        }
        if Instant::now() >= deadline {
            return PlaceWindowOutcome::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Returns the visible bounding rect `(left, top, right, bottom)` for `hwnd`.
/// When `use_normal_if_zoomed` is `true` and the window is maximized, returns its restored
/// `rcNormalPosition` so centering un-maximizes to the window's natural size.
pub fn query_visible_window_rect(
    hwnd: HWND,
    use_normal_if_zoomed: bool,
) -> Option<(i32, i32, i32, i32)> {
    if hwnd.0.is_null() {
        return None;
    }
    // SAFETY: `IsWindow`, `IsZoomed`, and `GetWindowPlacement` operate on valid stack memory
    // with initialized `length`.
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return None;
        }
        if use_normal_if_zoomed && IsZoomed(hwnd).as_bool() {
            let mut wp = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            if GetWindowPlacement(hwnd, &mut wp).is_ok() {
                let r = wp.rcNormalPosition;
                if r.right > r.left && r.bottom > r.top {
                    return Some((r.left, r.top, r.right, r.bottom));
                }
            }
        }
    }
    visible_frame_and_insets(hwnd).map(|(r, _)| (r.left, r.top, r.right, r.bottom))
}

/// Un-maximizes / un-minimizes if needed (`restore_window`), computes DWM extended
/// frame border compensation, and runs [`place_window_verified`] off the UI thread.
pub fn place_visible_window_verified<F>(
    hwnd_val: isize,
    visible_target_xywh: (i32, i32, i32, i32),
    is_canceled: F,
) -> PlaceWindowOutcome
where
    F: Fn() -> bool,
{
    let hwnd = HWND(hwnd_val as *mut _);
    if hwnd.0.is_null() || is_canceled() {
        return PlaceWindowOutcome::Canceled;
    }
    let Some((pid, tid)) = query_window_identity(hwnd) else {
        return PlaceWindowOutcome::InvalidIdentity;
    };
    // SAFETY: Non-blocking `IsWindow`/`IsIconic`/`IsZoomed`/`ShowWindowAsync` on validated HWND.
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return PlaceWindowOutcome::InvalidIdentity;
        }
        if IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool() {
            crate::window_control::restore_window(hwnd);
            std::thread::sleep(Duration::from_millis(35));
            if is_canceled() {
                return PlaceWindowOutcome::Canceled;
            }
            if !same_window_identity(hwnd, pid, tid) {
                return PlaceWindowOutcome::InvalidIdentity;
            }
        }
    }
    let (li, ti, ri, bi) = visible_frame_and_insets(hwnd)
        .map(|(_, insets)| insets)
        .unwrap_or((0, 0, 0, 0));
    let (x, y, w, h) = visible_target_xywh;
    let outer_target = (x - li, y - ti, w + li + ri, h + ti + bi);
    place_window_verified(
        hwnd_val,
        outer_target,
        true,
        DEFAULT_PROBE_TIMEOUT_MS,
        DEFAULT_CONFIRM_TIMEOUT_MS,
        is_canceled,
    )
}

fn exe_file_name_lower(exe_path: &str) -> String {
    exe_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

fn is_explorer_exe(exe_path: &str) -> bool {
    exe_file_name_lower(exe_path) == "explorer.exe"
}

fn window_class_name(hwnd: HWND) -> String {
    // SAFETY: Stack-allocated UTF-16 buffer passed to `GetClassNameW`.
    unsafe {
        let mut buf = [0u16; 128];
        let len = GetClassNameW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

fn is_capturable_window(exe_path: &str, hwnd: HWND) -> bool {
    let fname = exe_file_name_lower(exe_path);
    if fname.is_empty() || fname == "applicationframehost.exe" {
        return false;
    }
    if fname == "explorer.exe" {
        // Allow real File Explorer folder windows (`CabinetWClass`) while excluding shell/desktop chrome.
        return window_class_name(hwnd) == "CabinetWClass"
            && is_hwnd_eligible_for_placement(hwnd, false);
    }
    if is_protected_system_process(exe_path) {
        return false;
    }
    read_window_filter_facts(hwnd, &fname)
        .map(|facts| classify_window_eligibility(&facts, false) == WindowFilterDecision::Eligible)
        .unwrap_or(false)
}

fn is_safe_launchable_exe(exe_path: &str) -> bool {
    let trimmed = exe_path.trim();
    if trimmed.is_empty() || trimmed.len() > 1024 || trimmed.chars().any(|c| c.is_control()) {
        return false;
    }
    let path = Path::new(trimmed);
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }
    let fname = exe_file_name_lower(trimmed);
    if !fname.ends_with(".exe") || fname == "applicationframehost.exe" {
        return false;
    }
    if is_protected_system_process(trimmed) && !is_explorer_exe(trimmed) {
        return false;
    }
    path.is_file()
}

/// Returns `(visible_frame_rect, (left_inset, top_inset, right_inset, bottom_inset))`
/// compensating for Windows 10/11 invisible DWM resize-border drop shadows so tiled
/// windows snap flush edge-to-edge without 14px double-shadow gaps.
fn visible_frame_and_insets(hwnd: HWND) -> Option<(RECT, (i32, i32, i32, i32))> {
    // SAFETY: `IsWindow`, `GetWindowRect`, and `DwmGetWindowAttribute` with exact `RECT` size.
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return None;
        }
        let mut win_rect = RECT::default();
        if GetWindowRect(hwnd, &mut win_rect).is_err() {
            return None;
        }
        let mut ext_rect = RECT::default();
        let dwm_ok = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut ext_rect as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok();
        if dwm_ok && ext_rect.right > ext_rect.left && ext_rect.bottom > ext_rect.top {
            let li = (ext_rect.left - win_rect.left).clamp(0, 40);
            let ti = (ext_rect.top - win_rect.top).clamp(0, 40);
            let ri = (win_rect.right - ext_rect.right).clamp(0, 40);
            let bi = (win_rect.bottom - ext_rect.bottom).clamp(0, 40);
            Some((ext_rect, (li, ti, ri, bi)))
        } else {
            Some((win_rect, (0, 0, 0, 0)))
        }
    }
}

fn pick_monitor_index_for_hwnd(monitors: &[MonitorDescriptor], hwnd: HWND, rect: RECT) -> usize {
    // SAFETY: `MonitorFromWindow` + `GetMonitorInfoW` on stack-initialized `MONITORINFO`.
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if !hmon.is_invalid() {
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                if let Some(idx) = monitors.iter().position(|m| {
                    m.rect.left == mi.rcMonitor.left
                        && m.rect.top == mi.rcMonitor.top
                        && m.rect.right == mi.rcMonitor.right
                        && m.rect.bottom == mi.rcMonitor.bottom
                }) {
                    return idx;
                }
            }
        }
    }
    let cx = (rect.left + rect.right) / 2;
    let cy = (rect.top + rect.bottom) / 2;
    monitors
        .iter()
        .position(|m| {
            cx >= m.rect.left && cx < m.rect.right && cy >= m.rect.top && cy < m.rect.bottom
        })
        .unwrap_or(0)
}

fn slot_to_screen_rect(mon: &MonitorDescriptor, slot: &SpaceWindowSlot) -> (i32, i32, i32, i32) {
    let work = mon.work_rect;
    let ww = (work.right - work.left).max(1) as f32;
    let wh = (work.bottom - work.top).max(1) as f32;
    let x = work.left + (slot.x * ww).round() as i32;
    let y = work.top + (slot.y * wh).round() as i32;
    let w = (slot.w * ww).round().max(120.0) as i32;
    let h = (slot.h * wh).round().max(100.0) as i32;
    (x, y, w, h)
}

fn apply_tiled_window_rect(
    hwnd_val: isize,
    mon: &MonitorDescriptor,
    slot: &SpaceWindowSlot,
    my_gen: u64,
) {
    let visible_target = slot_to_screen_rect(mon, slot);
    let _ = place_visible_window_verified(hwnd_val, visible_target, || {
        RESTORE_GENERATION.load(Ordering::Acquire) != my_gen
    });
}

/// Captures currently visible, non-minimized app windows as normalized monitor-work-area slots
/// using their visible DWM extended frame bounds.
pub fn capture_current_space(id: u64, name: String) -> SpaceProfile {
    let monitors = enumerate_monitors();
    let windows = enumerate_app_windows();
    let mut slots = Vec::new();

    for win in windows {
        if slots.len() >= MAX_SLOTS_PER_SPACE {
            break;
        }
        if win.is_minimized || win.exe_path.trim().is_empty() {
            continue;
        }
        let hwnd = HWND(win.hwnd as *mut _);
        if !is_capturable_window(&win.exe_path, hwnd) {
            continue;
        }
        let Some((rect, _)) = visible_frame_and_insets(hwnd) else {
            continue;
        };
        let rw = rect.right - rect.left;
        let rh = rect.bottom - rect.top;
        if rw < 120 || rh < 80 {
            continue;
        }
        let monitor_index = pick_monitor_index_for_hwnd(&monitors, hwnd, rect);
        let Some(mon) = monitors.get(monitor_index).or_else(|| monitors.first()) else {
            break;
        };
        let work = mon.work_rect;
        let ww = (work.right - work.left).max(1) as f32;
        let wh = (work.bottom - work.top).max(1) as f32;

        let mut slot = SpaceWindowSlot {
            exe_path: win.exe_path,
            title_hint: win.title.chars().take(40).collect(),
            monitor_index,
            x: (rect.left - work.left) as f32 / ww,
            y: (rect.top - work.top) as f32 / wh,
            w: rw as f32 / ww,
            h: rh as f32 / wh,
        };
        slot.clamp_normalized();
        slots.push(slot);
    }

    SpaceProfile { id, name, slots }
}

/// Restores a Space layout on a detached worker thread (never blocks the UI thread).
/// Single-flight guarded so rapid Space switches cleanly supersede any in-progress restore.
pub fn restore_space_layout_async(space: SpaceProfile) {
    if space.slots.is_empty() {
        return;
    }
    let my_gen = RESTORE_GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    let _ = std::thread::Builder::new()
        .name("glass-spaces-restore".into())
        .spawn(move || {
            let _com = ComApartmentGuard::ensure_sta();
            let monitors = enumerate_monitors();
            if monitors.is_empty() {
                return;
            }
            let live = enumerate_app_windows();
            let mut used_hwnds: HashSet<isize> = HashSet::new();
            let mut pending_launch: Vec<(usize, SpaceWindowSlot, HashSet<isize>)> = Vec::new();

            for (idx, mut slot) in space.slots.into_iter().enumerate() {
                if RESTORE_GENERATION.load(Ordering::Acquire) != my_gen {
                    return;
                }
                slot.clamp_normalized();
                let trimmed_exe = slot.exe_path.trim();
                if trimmed_exe.is_empty()
                    || (is_protected_system_process(trimmed_exe) && !is_explorer_exe(trimmed_exe))
                {
                    continue;
                }
                let exe_l = trimmed_exe.to_ascii_lowercase();
                let title_l = slot.title_hint.to_lowercase();
                let matched = live
                    .iter()
                    .find(|w| {
                        !used_hwnds.contains(&w.hwnd)
                            && w.exe_path.to_ascii_lowercase() == exe_l
                            && !title_l.is_empty()
                            && w.title.to_lowercase().contains(&title_l)
                    })
                    .or_else(|| {
                        live.iter().find(|w| {
                            !used_hwnds.contains(&w.hwnd)
                                && w.exe_path.to_ascii_lowercase() == exe_l
                        })
                    });

                if let Some(win) = matched {
                    used_hwnds.insert(win.hwnd);
                    let mon = monitors.get(slot.monitor_index).unwrap_or(&monitors[0]);
                    apply_tiled_window_rect(win.hwnd, mon, &slot, my_gen);
                } else if is_safe_launchable_exe(trimmed_exe) {
                    let before: HashSet<isize> = live
                        .iter()
                        .filter(|w| w.exe_path.to_ascii_lowercase() == exe_l)
                        .map(|w| w.hwnd)
                        .collect();
                    launch_app(trimmed_exe, "");
                    pending_launch.push((idx, slot, before));
                }
            }

            if !pending_launch.is_empty() {
                let deadline = Instant::now() + Duration::from_millis(2_400);
                while !pending_launch.is_empty() && Instant::now() < deadline {
                    if RESTORE_GENERATION.load(Ordering::Acquire) != my_gen {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(180));
                    if RESTORE_GENERATION.load(Ordering::Acquire) != my_gen {
                        return;
                    }
                    let refreshed = enumerate_app_windows();
                    pending_launch.retain(|(_, slot, before)| {
                        let exe_l = slot.exe_path.trim().to_ascii_lowercase();
                        if let Some(win) = refreshed.iter().find(|w| {
                            !before.contains(&w.hwnd)
                                && !used_hwnds.contains(&w.hwnd)
                                && w.exe_path.to_ascii_lowercase() == exe_l
                        }) {
                            used_hwnds.insert(win.hwnd);
                            let mon = monitors.get(slot.monitor_index).unwrap_or(&monitors[0]);
                            apply_tiled_window_rect(win.hwnd, mon, slot, my_gen);
                            false
                        } else {
                            true
                        }
                    });
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_eligible_facts() -> WindowFilterFacts {
        WindowFilterFacts {
            visible: true,
            is_child: false,
            has_owner: false,
            cloaked: Some(false),
            style: WS_CAPTION.0 | WS_THICKFRAME.0,
            ex_style: 0,
            class_style: 0,
            class_name: "Chrome_WidgetWin_1".to_string(),
            process_name: "chrome.exe".to_string(),
        }
    }

    #[test]
    fn window_eligibility_filter_rejects_cloaked_tool_menu_winforms_shell_and_dialogs() {
        let base = base_eligible_facts();
        assert_eq!(
            classify_window_eligibility(&base, false),
            WindowFilterDecision::Eligible
        );

        let mut cloaked = base.clone();
        cloaked.cloaked = Some(true);
        assert_eq!(
            classify_window_eligibility(&cloaked, true),
            WindowFilterDecision::Cloaked
        );

        let mut cloak_unknown = base.clone();
        cloak_unknown.cloaked = None;
        assert_eq!(
            classify_window_eligibility(&cloak_unknown, true),
            WindowFilterDecision::CloakUnknown
        );

        let mut tool = base.clone();
        tool.ex_style = WS_EX_TOOLWINDOW.0;
        assert_eq!(
            classify_window_eligibility(&tool, true),
            WindowFilterDecision::ToolWindow
        );

        let mut noact = base.clone();
        noact.ex_style = WS_EX_NOACTIVATE.0;
        assert_eq!(
            classify_window_eligibility(&noact, true),
            WindowFilterDecision::NoActivate
        );

        let mut menu = base.clone();
        menu.class_name = "#32768".into();
        assert_eq!(
            classify_window_eligibility(&menu, true),
            WindowFilterDecision::StandardMenu
        );

        let mut dialog = base.clone();
        dialog.class_name = "#32770".into();
        assert_eq!(
            classify_window_eligibility(&dialog, false),
            WindowFilterDecision::DialogDisallowed
        );
        assert_eq!(
            classify_window_eligibility(&dialog, true),
            WindowFilterDecision::Eligible
        );

        let mut winforms_dd = base.clone();
        winforms_dd.class_name = "WindowsForms10.Window.8.app.0.141b42a_r6_ad1".into();
        winforms_dd.style = WS_POPUP.0;
        winforms_dd.ex_style = 0;
        winforms_dd.class_style = CS_SAVEBITS.0;
        assert_eq!(
            classify_window_eligibility(&winforms_dd, true),
            WindowFilterDecision::WinFormsDropDown
        );

        // Ordinary WinForms window with caption stays eligible.
        let mut winforms_form = winforms_dd;
        winforms_form.style = WS_POPUP.0 | WS_CAPTION.0;
        assert_eq!(
            classify_window_eligibility(&winforms_form, true),
            WindowFilterDecision::Eligible
        );

        let mut shell_cls = base.clone();
        shell_cls.class_name = "XamlExplorerHostIslandWindow".into();
        assert_eq!(
            classify_window_eligibility(&shell_cls, true),
            WindowFilterDecision::ShellClass
        );

        let mut shell_proc = base.clone();
        shell_proc.process_name = r"C:\Windows\SystemApps\SearchHost.exe".into();
        assert_eq!(
            classify_window_eligibility(&shell_proc, true),
            WindowFilterDecision::ShellProcess
        );
    }

    #[test]
    fn placement_rect_tolerance_checks_1px_bounds_for_move_and_resize() {
        assert!(rect_matches_target_within_tolerance(
            (101, 49, 900, 649),
            (100, 50, 800, 600),
            true,
            1
        ));
        assert!(!rect_matches_target_within_tolerance(
            (102, 50, 902, 650),
            (100, 50, 800, 600),
            true,
            1
        ));
        assert!(!rect_matches_target_within_tolerance(
            (100, 50, 903, 650),
            (100, 50, 800, 600),
            true,
            1
        ));
        assert!(rect_matches_target_within_tolerance(
            (100, 50, 903, 650),
            (100, 50, 800, 600),
            false,
            1
        ));
    }

    #[test]
    fn winforms_prefix_check_survives_multibyte_class_names() {
        // Byte 22 falls inside a Cyrillic letter / emoji.
        assert!(!has_winforms_prefix("WindowsForms10.WindowЖ"));
        assert!(!has_winforms_prefix("aaaaaaaaaaaaaaaaaaaaa\u{1F600}"));
        assert!(!has_winforms_prefix("Окно"));
        assert!(has_winforms_prefix("windowsforms10.window.808.app"));
    }
}
