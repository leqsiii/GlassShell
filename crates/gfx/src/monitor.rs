//! Per-Monitor DPI, multi-monitor bounds resolution, and work-area clamping utilities.
//!
//! All UI overlays, popovers, flyouts, dialogs, and windows use this module instead of
//! primary-only `GetSystemMetrics(SM_CXSCREEN/SM_CYSCREEN)` or `SPI_GETWORKAREA`,
//! supporting negative virtual-screen coordinates and mixed-DPI monitors cleanly.

use std::cell::Cell;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowRect, SendMessageW, ShowWindow,
    MONITORINFOF_PRIMARY, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, WM_DPICHANGED,
};

/// Physical display geometry and effective DPI for a single monitor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorBounds {
    pub hmonitor: isize,
    pub rect: RECT,
    pub work_rect: RECT,
    pub dpi: f32,
    pub is_primary: bool,
}

impl MonitorBounds {
    pub fn width(&self) -> i32 {
        (self.rect.right - self.rect.left).max(1)
    }

    pub fn height(&self) -> i32 {
        (self.rect.bottom - self.rect.top).max(1)
    }

    pub fn work_width(&self) -> i32 {
        (self.work_rect.right - self.work_rect.left).max(1)
    }

    pub fn work_height(&self) -> i32 {
        (self.work_rect.bottom - self.work_rect.top).max(1)
    }
}

fn bounds_from_hmonitor(hmon: HMONITOR) -> Option<MonitorBounds> {
    if hmon.is_invalid() {
        return None;
    }
    unsafe {
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return None;
        }
        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        let _ = GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        Some(MonitorBounds {
            hmonitor: hmon.0 as isize,
            rect: mi.rcMonitor,
            work_rect: mi.rcWork,
            dpi: (dpi_x.max(96)) as f32,
            is_primary: (mi.dwFlags & MONITORINFOF_PRIMARY) != 0,
        })
    }
}

fn primary_fallback_bounds() -> MonitorBounds {
    let origin = POINT { x: 0, y: 0 };
    if let Some(b) =
        bounds_from_hmonitor(unsafe { MonitorFromPoint(origin, MONITOR_DEFAULTTONEAREST) })
    {
        return b;
    }
    let w = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(320);
    let h = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(240);
    let r = RECT {
        left: 0,
        top: 0,
        right: w,
        bottom: h,
    };
    MonitorBounds {
        hmonitor: 0,
        rect: r,
        work_rect: r,
        dpi: 96.0,
        is_primary: true,
    }
}

/// Resolves the monitor (rect, work_rect, DPI) containing or nearest to virtual-screen `pt`.
/// Supports negative coordinates on left/above secondary monitors.
pub fn monitor_from_point(pt: POINT) -> MonitorBounds {
    let hmon = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    bounds_from_hmonitor(hmon).unwrap_or_else(primary_fallback_bounds)
}

/// Resolves the monitor containing or nearest to `hwnd`.
pub fn monitor_from_window(hwnd: HWND) -> MonitorBounds {
    if hwnd.0.is_null() {
        return primary_fallback_bounds();
    }
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    bounds_from_hmonitor(hmon).unwrap_or_else(primary_fallback_bounds)
}

/// Resolves the monitor under the current mouse cursor, falling back to the foreground window's
/// monitor and then the primary monitor.
pub fn monitor_from_cursor() -> MonitorBounds {
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
        return monitor_from_point(pt);
    }
    let fg = unsafe { GetForegroundWindow() };
    if !fg.0.is_null() {
        return monitor_from_window(fg);
    }
    primary_fallback_bounds()
}

/// Free space kept between a dialog and the edges of the work area, in physical pixels.
const DIALOG_EDGE_PX: i32 = 16;

/// The DPI a `w_dip × h_dip` dialog is drawn at on a monitor: the monitor's own, lowered just
/// enough for the whole dialog to fit its work area. Everything is vector-drawn from this one
/// value, so a smaller screen gets a smaller dialog that stays sharp, never a clipped one.
pub fn fit_dpi(dpi: f32, w_dip: f32, h_dip: f32, work: RECT) -> f32 {
    let room = |from: i32, to: i32| (to - from - DIALOG_EDGE_PX * 2).max(1) as f32;
    let wide = room(work.left, work.right) * 96.0 / w_dip.max(1.0);
    let tall = room(work.top, work.bottom) * 96.0 / h_dip.max(1.0);
    dpi.min(wide).min(tall).max(48.0)
}

/// For `WM_DPICHANGED`: the fitted DPI and the window rect that goes with it, inside the work
/// area of the monitor the suggested rect is on.
pub fn fit_dpi_change(dpi: f32, suggested: RECT, w_dip: f32, h_dip: f32) -> (f32, RECT) {
    let work = monitor_from_point(POINT {
        x: (suggested.left + suggested.right) / 2,
        y: (suggested.top + suggested.bottom) / 2,
    })
    .work_rect;
    let dpi = fit_dpi(dpi, w_dip, h_dip, work);
    let w = (w_dip * dpi / 96.0).round().max(1.0) as i32;
    let h = (h_dip * dpi / 96.0).round().max(1.0) as i32;
    let left = suggested.left.min(work.right - w).max(work.left);
    let top = suggested.top.min(work.bottom - h).max(work.top);
    (
        dpi,
        RECT {
            left,
            top,
            right: left + w,
            bottom: top + h,
        },
    )
}

/// Takes a closing dialog off the screen in one step, before its surface and blur are released.
/// Releasing them first leaves the blur visible on its own for a few frames.
pub fn hide_before_teardown(hwnd: HWND) {
    // SAFETY: hiding is valid for any window handle, a destroyed one included.
    unsafe {
        // The return value is the previous visibility, not an error.
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

/// Re-fits an open dialog after it was dragged or the screens changed. A move between two
/// monitors of the same scale sends no `WM_DPICHANGED`, so this sends one when the fit differs.
///
/// # Safety
/// `hwnd` must be a window of the calling thread, and no dialog state may be borrowed: the
/// window procedure runs before this returns.
pub unsafe fn refit_dialog(hwnd: HWND, w_dip: f32, h_dip: f32, current_dpi: f32) {
    let mut rect = RECT::default();
    if GetWindowRect(hwnd, &mut rect).is_err() {
        return;
    }
    let mon = monitor_from_point(POINT {
        x: (rect.left + rect.right) / 2,
        y: (rect.top + rect.bottom) / 2,
    });
    if (fit_dpi(mon.dpi, w_dip, h_dip, mon.work_rect) - current_dpi).abs() < 0.5 {
        return;
    }
    let dpi = mon.dpi.round() as usize;
    SendMessageW(
        hwnd,
        WM_DPICHANGED,
        WPARAM(dpi | (dpi << 16)),
        LPARAM(std::ptr::addr_of!(rect) as isize),
    );
}

/// Extracts `(new_dpi, suggested_rect)` from a `WM_DPICHANGED` message.
///
/// # Safety
/// `lparam` must come directly from a Win32 `WM_DPICHANGED` callback (pointing to a valid `RECT`).
pub unsafe fn dpi_from_wm_dpichanged(wparam: WPARAM, lparam: LPARAM) -> Option<(f32, RECT)> {
    let dpi_y = ((wparam.0 >> 16) & 0xFFFF) as u32;
    let dpi_x = (wparam.0 & 0xFFFF) as u32;
    let dpi = dpi_y.max(dpi_x).max(96) as f32;
    if lparam.0 == 0 {
        return None;
    }
    // SAFETY: Win32 guarantees `lparam` in `WM_DPICHANGED` points to a valid `RECT`.
    let suggested = *(lparam.0 as *const RECT);
    Some((dpi, suggested))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupAlignX {
    /// Horizontally centered on `anchor_x`.
    CenterOnAnchor,
    /// Right edge aligned to `anchor_x` (e.g. Control Center anchored to right side of TopBar).
    AlignRightToAnchor,
    /// Left edge aligned to `anchor_x`.
    AlignLeftToAnchor,
    /// Horizontally centered in `work_rect` (ignores `anchor_x`).
    CenterInWorkArea,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PopupAlignY {
    /// Top edge starts at `anchor_y` and clamps so bottom never overflows `work_rect.bottom`.
    BelowAnchor,
    /// Bottom edge ends at `anchor_y` and clamps so top never overflows `work_rect.top`.
    AboveAnchor,
    /// Vertically centered in `work_rect` (ignores `anchor_y`).
    CenterInWorkArea,
    /// Positioned at a vertical fraction `0.0..=1.0` of `work_rect` height (e.g. Spotlight at 0.22).
    UpperFraction(f32),
}
thread_local! {
    static POPUP_X_BOUNDS: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
}
/// Scopes a horizontal X bound (screen px) for popups that hang below an anchor inside it.
/// A popup runs a modal loop, so Dock previews, banners and dialogs can open meanwhile: those have
/// their anchor elsewhere and keep the whole monitor.
/// Restores the previous bound on drop so nested popups behave predictably.
pub struct PopupBoundsGuard {
    prev: Option<(i32, i32)>,
}
impl PopupBoundsGuard {
    pub fn new(bounds: Option<(i32, i32)>) -> Self {
        let prev = POPUP_X_BOUNDS.with(|c| c.replace(bounds));
        Self { prev }
    }
}
impl Drop for PopupBoundsGuard {
    fn drop(&mut self) {
        POPUP_X_BOUNDS.with(|c| c.set(self.prev));
    }
}

/// Clamps a popup/flyout/dialog rectangle strictly within `work_rect` on BOTH X and Y axes,
/// supporting negative monitor coordinates and high-DPI / small-resolution screens (e.g. 768p @ 150-200% DPI).
///
/// Returns `(x_px, y_px, clamped_w_px, clamped_h_px)`.
pub fn clamp_popup_rect_in_work_area(
    anchor_x: i32,
    anchor_y: i32,
    w_px: i32,
    h_px: i32,
    work_rect: RECT,
    margin_px: i32,
    align_x: PopupAlignX,
    align_y: PopupAlignY,
) -> (i32, i32, i32, i32) {
    let mut work_rect = work_rect;
    let hangs_from_bar = |left: i32, right: i32| {
        align_y == PopupAlignY::BelowAnchor
            && align_x != PopupAlignX::CenterInWorkArea
            && (left..=right).contains(&anchor_x)
    };
    if let Some((left, right)) = POPUP_X_BOUNDS
        .get()
        .filter(|&(left, right)| hangs_from_bar(left, right))
    {
        let bounded_left = left.max(work_rect.left);
        let bounded_right = right.min(work_rect.right);
        if bounded_right > bounded_left {
            work_rect.left = bounded_left;
            work_rect.right = bounded_right;
        }
    }
    let margin = margin_px.max(0);
    let work_w = (work_rect.right - work_rect.left).max(1);
    let work_h = (work_rect.bottom - work_rect.top).max(1);

    let max_w = (work_w - margin * 2).max(1);
    let max_h = (work_h - margin * 2).max(1);
    let cw = w_px.max(1).min(max_w);
    let ch = h_px.max(1).min(max_h);

    let min_x = work_rect.left + margin;
    let max_x = (work_rect.right - cw - margin).max(min_x);
    let raw_x = match align_x {
        PopupAlignX::CenterOnAnchor => anchor_x - cw / 2,
        PopupAlignX::AlignRightToAnchor => anchor_x - cw,
        PopupAlignX::AlignLeftToAnchor => anchor_x,
        PopupAlignX::CenterInWorkArea => work_rect.left + (work_w - cw) / 2,
    };
    let x = raw_x.clamp(min_x, max_x);

    let min_y = work_rect.top + margin;
    let max_y = (work_rect.bottom - ch - margin).max(min_y);
    let raw_y = match align_y {
        PopupAlignY::BelowAnchor => anchor_y,
        PopupAlignY::AboveAnchor => anchor_y - ch,
        PopupAlignY::CenterInWorkArea => work_rect.top + (work_h - ch) / 2,
        PopupAlignY::UpperFraction(frac) => {
            let f = if frac.is_finite() {
                frac.clamp(0.0, 1.0)
            } else {
                0.35
            };
            work_rect.top + ((work_h - ch).max(0) as f32 * f).round() as i32
        }
    };
    let y = raw_y.clamp(min_y, max_y);

    (x, y, cw, ch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamps_flyout_on_left_secondary_monitor_with_negative_x_coordinates() {
        let left_work = RECT {
            left: -1920,
            top: 35,
            right: 0,
            bottom: 1080,
        };
        let margin = 10; // ~8 DIP at 125% DPI
        let w = 425; // 340 DIP * 1.25
        let h = 500; // 400 DIP * 1.25

        // Click near right edge of left monitor (x = -40)
        let (x, y, cw, ch) = clamp_popup_rect_in_work_area(
            -40,
            40,
            w,
            h,
            left_work,
            margin,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::BelowAnchor,
        );
        assert_eq!(cw, w);
        assert_eq!(ch, h);
        assert!(x >= left_work.left + margin, "x={x} out of left bound");
        assert!(
            x + cw <= left_work.right - margin,
            "right={} out of right bound",
            x + cw
        );
        assert!(y >= left_work.top + margin);
        assert!(y + ch <= left_work.bottom - margin);

        // Click near left edge of left monitor (x = -1910)
        let (x2, _, _, _) = clamp_popup_rect_in_work_area(
            -1910,
            40,
            w,
            h,
            left_work,
            margin,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::BelowAnchor,
        );
        assert_eq!(x2, left_work.left + margin);
    }

    #[test]
    fn clamps_flyout_on_above_monitor_with_negative_y_coordinates() {
        let top_work = RECT {
            left: 0,
            top: -1080,
            right: 1920,
            bottom: -40,
        };
        let (x, y, cw, ch) = clamp_popup_rect_in_work_area(
            1880,
            -1040,
            360,
            420,
            top_work,
            8,
            PopupAlignX::AlignRightToAnchor,
            PopupAlignY::BelowAnchor,
        );
        assert!(x >= top_work.left + 8 && x + cw <= top_work.right - 8);
        assert!(y >= top_work.top + 8 && y + ch <= top_work.bottom - 8);
    }

    #[test]
    fn clamps_tall_flyout_on_768p_at_150_and_200_dpi_without_bottom_clipping() {
        let work_768p = RECT {
            left: 0,
            top: 42,
            right: 1366,
            bottom: 768,
        };
        // 150% DPI: 360x520 DIP -> 540x780 px (taller than 726px work height!)
        let margin_150 = 12;
        let (x1, y1, w1, h1) = clamp_popup_rect_in_work_area(
            1300,
            48,
            540,
            780,
            work_768p,
            margin_150,
            PopupAlignX::AlignRightToAnchor,
            PopupAlignY::BelowAnchor,
        );
        assert!(x1 >= work_768p.left + margin_150);
        assert!(x1 + w1 <= work_768p.right - margin_150);
        assert!(y1 >= work_768p.top + margin_150);
        assert!(y1 + h1 <= work_768p.bottom - margin_150);
        assert_eq!(h1, (work_768p.bottom - work_768p.top) - margin_150 * 2);

        // 200% DPI: 360x520 DIP -> 720x1040 px
        let margin_200 = 16;
        let (x2, y2, w2, h2) = clamp_popup_rect_in_work_area(
            1350,
            60,
            720,
            1040,
            work_768p,
            margin_200,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::BelowAnchor,
        );
        assert!(x2 >= work_768p.left + margin_200);
        assert!(x2 + w2 <= work_768p.right - margin_200);
        assert!(y2 >= work_768p.top + margin_200);
        assert!(y2 + h2 <= work_768p.bottom - margin_200);
    }

    #[test]
    fn popup_bounds_guard_clamps_x_only_and_restores_previous_bounds() {
        let surround_work = RECT {
            left: 0,
            top: 0,
            right: 5760,
            bottom: 1080,
        };
        {
            let _guard = PopupBoundsGuard::new(Some((1920, 3840)));
            let (x_left, y_left, w, h) = clamp_popup_rect_in_work_area(
                1920,
                40,
                400,
                300,
                surround_work,
                8,
                PopupAlignX::CenterOnAnchor,
                PopupAlignY::BelowAnchor,
            );
            assert_eq!((x_left, y_left, w, h), (1928, 40, 400, 300));

            let (x_right, _, _, _) = clamp_popup_rect_in_work_area(
                3840,
                40,
                400,
                300,
                surround_work,
                8,
                PopupAlignX::CenterOnAnchor,
                PopupAlignY::BelowAnchor,
            );
            assert_eq!(x_right + 400, 3832);

            // A Dock preview or a corner banner opened while the bar's popup is up.
            let place = |x, align_x, align_y| {
                clamp_popup_rect_in_work_area(x, 900, 400, 300, surround_work, 8, align_x, align_y)
                    .0
            };
            let (on, right) = (PopupAlignX::CenterOnAnchor, PopupAlignX::AlignRightToAnchor);
            assert_eq!(place(1920, on, PopupAlignY::AboveAnchor), 1720);
            assert_eq!(place(5752, right, PopupAlignY::BelowAnchor), 5352);
        }
        let (x_unbounded, _, _, _) = clamp_popup_rect_in_work_area(
            1920,
            40,
            400,
            300,
            surround_work,
            8,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::BelowAnchor,
        );
        assert_eq!(x_unbounded, 1720);
    }
}

#[cfg(test)]
mod fit_tests {
    use super::*;

    #[test]
    fn a_dialog_shrinks_only_when_the_screen_is_too_small() {
        let screen = |w, h| RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        assert_eq!(fit_dpi(144.0, 548.0, 552.0, screen(2560, 1400)), 144.0);
        let dpi = fit_dpi(144.0, 548.0, 552.0, screen(1366, 728));
        assert!(dpi < 144.0);
        assert!(552.0 * dpi / 96.0 <= 728.0 - 32.0 + 0.5);
    }
}
