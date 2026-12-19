//! Live DWM thumbnail companion HWND for `WidgetKind::PinnedWindow`.
//!
//! Never uses `SetParent` (which breaks DPI, focus, frames, and crashes UWP/Win11 apps).
//! Instead mirrors any live open window via `DwmRegisterThumbnail` into a rounded,
//! click-through companion HWND strictly behind the glass widget overlay.

use glass_gfx::{apply_rounded_window_region, defer_window_pos_pair};
use glass_win_shell::{enumerate_app_windows, WindowInfo};
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IsIconic, IsWindow, RegisterClassExW,
    SetWindowPos, ShowWindow, HMENU, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

/// Live mirroring state for a `WidgetKind::PinnedWindow` card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinnedLiveStatus {
    Unconfigured,
    Closed,
    Minimized,
    Live,
}

thread_local! {
    static PIN_CLASS_REG: RefCell<bool> = const { RefCell::new(false) };
}

unsafe extern "system" fn pin_thumb_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

pub fn find_matching_live_window(exe_path: &str, title_hint: &str) -> Option<WindowInfo> {
    let exe_l = exe_path.trim().to_ascii_lowercase();
    if exe_l.is_empty() {
        return None;
    }
    let title_l = title_hint.trim().to_ascii_lowercase();
    let wins = enumerate_app_windows();
    if !title_l.is_empty() {
        if let Some(exact) = wins.iter().find(|w| {
            w.exe_path.to_ascii_lowercase() == exe_l
                && w.title.to_ascii_lowercase().contains(&title_l)
        }) {
            return Some(exact.clone());
        }
    }
    wins.into_iter()
        .find(|w| w.exe_path.to_ascii_lowercase() == exe_l)
}

fn aspect_fit_rect(src_w: i32, src_h: i32, dst_w: i32, dst_h: i32) -> RECT {
    if src_w <= 0 || src_h <= 0 || dst_w <= 0 || dst_h <= 0 {
        return RECT {
            left: 0,
            top: 0,
            right: dst_w.max(1),
            bottom: dst_h.max(1),
        };
    }
    let src_aspect = src_w as f32 / src_h as f32;
    let dst_aspect = dst_w as f32 / dst_h as f32;
    let (fit_w, fit_h) = if src_aspect > dst_aspect {
        (dst_w as f32, (dst_w as f32 / src_aspect).max(1.0))
    } else {
        ((dst_h as f32 * src_aspect).max(1.0), dst_h as f32)
    };
    let left = ((dst_w as f32 - fit_w) * 0.5).round() as i32;
    let top = ((dst_h as f32 - fit_h) * 0.5).round() as i32;
    RECT {
        left,
        top,
        right: left + fit_w.round().max(1.0) as i32,
        bottom: top + fit_h.round().max(1.0) as i32,
    }
}

pub struct PinnedThumbHost {
    thumb_hwnd: HWND,
    thumb_handle: isize,
    source_hwnd: isize,
    last_rad_px: i32,
    last_w_px: i32,
    last_h_px: i32,
    last_topmost: bool,
    visible: bool,
}

impl PinnedThumbHost {
    pub fn new() -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).ok()?;
            PIN_CLASS_REG.with(|r| {
                if let Ok(mut reg) = r.try_borrow_mut() {
                    if !*reg {
                        let wc = WNDCLASSEXW {
                            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                            lpfnWndProc: Some(pin_thumb_wnd_proc),
                            hInstance: hinst.into(),
                            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                            lpszClassName: w!("GlassShellPinnedThumb"),
                            ..Default::default()
                        };
                        if RegisterClassExW(&wc) != 0 {
                            *reg = true;
                        }
                    }
                }
            });
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                w!("GlassShellPinnedThumb"),
                w!(""),
                WS_POPUP,
                0,
                0,
                16,
                16,
                HWND::default(),
                HMENU::default(),
                hinst,
                None,
            )
            .ok()?;
            Some(Self {
                thumb_hwnd: hwnd,
                thumb_handle: 0,
                source_hwnd: 0,
                last_rad_px: 0,
                last_w_px: 0,
                last_h_px: 0,
                last_topmost: false,
                visible: false,
            })
        }
    }

    pub fn unregister(&mut self) {
        if self.thumb_handle != 0 {
            unsafe {
                let _ = DwmUnregisterThumbnail(self.thumb_handle);
            }
            self.thumb_handle = 0;
        }
        self.source_hwnd = 0;
        if self.visible {
            self.visible = false;
            unsafe {
                let _ = ShowWindow(self.thumb_hwnd, SW_HIDE);
            }
        }
    }

    pub fn hide(&mut self) {
        if self.visible {
            self.visible = false;
            unsafe {
                let _ = ShowWindow(self.thumb_hwnd, SW_HIDE);
            }
        }
    }

    pub fn active_source_hwnd(&self) -> isize {
        self.source_hwnd
    }

    fn apply_z_transition_if_needed(&mut self, overlay_hwnd: HWND, topmost: bool) {
        if self.last_topmost && !topmost {
            // `HWND_BOTTOM` alone does NOT strip `WS_EX_TOPMOST`; must pass `HWND_NOTOPMOST` first.
            unsafe {
                let _ = SetWindowPos(
                    overlay_hwnd,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                let _ = SetWindowPos(
                    self.thumb_hwnd,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
        self.last_topmost = topmost;
    }

    fn sync_rounded_region(&mut self, w_px: i32, h_px: i32, radius_px: i32) {
        if radius_px != self.last_rad_px || w_px != self.last_w_px || h_px != self.last_h_px {
            self.last_rad_px = radius_px;
            self.last_w_px = w_px;
            self.last_h_px = h_px;
            // Apply exact rounded HRGN on BOTH Win10 and Win11 so 20–34 DIP widget radii
            // never bleed behind Win11's fixed 8px DWMWCP_ROUND corner frame.
            apply_rounded_window_region(self.thumb_hwnd, w_px, h_px, radius_px);
        }
    }

    /// Fast zero-enumeration reposition used during widget drag (`WM_MOUSEMOVE`).
    #[allow(clippy::too_many_arguments)]
    pub fn reposition_only(
        &mut self,
        overlay_hwnd: HWND,
        x_px: i32,
        y_px: i32,
        w_px: i32,
        h_px: i32,
        radius_px: i32,
        topmost: bool,
    ) {
        if !self.visible || self.thumb_handle == 0 {
            return;
        }
        self.apply_z_transition_if_needed(overlay_hwnd, topmost);
        self.sync_rounded_region(w_px, h_px, radius_px);
        let z_after = if topmost { HWND_TOPMOST } else { HWND_BOTTOM };
        unsafe {
            defer_window_pos_pair(
                (
                    overlay_hwnd,
                    z_after,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ),
                (
                    self.thumb_hwnd,
                    overlay_hwnd,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_live(
        &mut self,
        overlay_hwnd: HWND,
        exe_path: &str,
        title_hint: &str,
        x_px: i32,
        y_px: i32,
        w_px: i32,
        h_px: i32,
        radius_px: i32,
        widget_opacity: f32,
        topmost: bool,
        show: bool,
    ) -> PinnedLiveStatus {
        self.apply_z_transition_if_needed(overlay_hwnd, topmost);
        if exe_path.trim().is_empty() {
            self.unregister();
            return PinnedLiveStatus::Unconfigured;
        }
        if !show || w_px <= 16 || h_px <= 16 {
            self.hide();
            return PinnedLiveStatus::Closed;
        }
        let Some(target) = find_matching_live_window(exe_path, title_hint) else {
            self.unregister();
            return PinnedLiveStatus::Closed;
        };
        let src_hwnd = HWND(target.hwnd as *mut _);
        if !unsafe { IsWindow(src_hwnd).as_bool() } {
            self.unregister();
            return PinnedLiveStatus::Closed;
        }
        if unsafe { IsIconic(src_hwnd).as_bool() } {
            self.source_hwnd = target.hwnd;
            self.hide();
            return PinnedLiveStatus::Minimized;
        }
        if self.source_hwnd != target.hwnd || self.thumb_handle == 0 {
            self.unregister();
            let reg = unsafe { DwmRegisterThumbnail(self.thumb_hwnd, src_hwnd) };
            match reg {
                Ok(h) if h != 0 => {
                    self.thumb_handle = h;
                    self.source_hwnd = target.hwnd;
                }
                _ => return PinnedLiveStatus::Closed,
            }
        }

        self.sync_rounded_region(w_px, h_px, radius_px);

        let z_after = if topmost { HWND_TOPMOST } else { HWND_BOTTOM };
        let opacity = (widget_opacity.clamp(0.45, 1.0) * 255.0).round() as u8;
        unsafe {
            defer_window_pos_pair(
                (
                    overlay_hwnd,
                    z_after,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ),
                (
                    self.thumb_hwnd,
                    overlay_hwnd,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ),
            );
            let dst = DwmQueryThumbnailSourceSize(self.thumb_handle)
                .ok()
                .map(|sz| aspect_fit_rect(sz.cx, sz.cy, w_px, h_px))
                .unwrap_or(RECT {
                    left: 0,
                    top: 0,
                    right: w_px,
                    bottom: h_px,
                });
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: dst,
                opacity,
                fVisible: true.into(),
                ..Default::default()
            };
            let _ = DwmUpdateThumbnailProperties(self.thumb_handle, &props);
        }
        self.visible = true;
        PinnedLiveStatus::Live
    }
}

impl Drop for PinnedThumbHost {
    fn drop(&mut self) {
        self.unregister();
        unsafe {
            if !self.thumb_hwnd.0.is_null() && IsWindow(self.thumb_hwnd).as_bool() {
                let _ = DestroyWindow(self.thumb_hwnd);
            }
        }
    }
}
