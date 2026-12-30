//! Live DWM thumbnail companion HWND for `WidgetKind::PinnedWindow`.
//!
//! Never uses `SetParent` (which breaks DPI, focus, frames, and crashes UWP/Win11 apps).
//! Instead mirrors any live open window via `DwmRegisterThumbnail` into a rounded,
//! click-through companion HWND strictly behind the glass widget overlay.

use glass_gfx::defer_window_pos_pair;
use glass_win_shell::{
    attach_desktop_popup_owner_1x1, detach_desktop_popup_owner, enumerate_windows_on_all_desktops,
    DesktopHostInfo, WindowInfo,
};
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateRoundRectRgn, DeleteObject, EndPaint, SetWindowRgn, HBRUSH, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, IsIconic, IsWindow,
    RegisterClassExW, SetWindowPos, ShowWindow, HMENU, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, WM_ERASEBKGND, WM_PAINT,
    WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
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
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                // Keep client untouched so DWM thumbnail renders cleanly without black letterbox bars.
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

pub fn find_matching_live_window(exe_path: &str, title_hint: &str) -> Option<WindowInfo> {
    let exe_l = exe_path.trim().to_ascii_lowercase();
    if exe_l.is_empty() {
        return None;
    }
    let title_l = title_hint.trim().to_lowercase();
    let wins = enumerate_windows_on_all_desktops();
    if !title_l.is_empty() {
        if let Some(exact) = wins.iter().find(|w| {
            w.exe_path.to_ascii_lowercase() == exe_l && w.title.to_lowercase().contains(&title_l)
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
    attached_owner: isize,
    last_rgn_key: (i32, i32, i32, i32, i32),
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
                            hbrBackground: HBRUSH::default(),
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
                attached_owner: 0,
                last_rgn_key: (0, 0, 0, 0, -1),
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

    fn sync_desktop_owner(
        &mut self,
        desktop_host: Option<&DesktopHostInfo>,
        topmost: bool,
        x_px: i32,
        y_px: i32,
        w_px: i32,
        h_px: i32,
    ) {
        if topmost {
            if self.attached_owner != 0 {
                detach_desktop_popup_owner(self.thumb_hwnd);
                self.attached_owner = 0;
            }
            return;
        }
        if let Some(host) = desktop_host {
            if self.attached_owner != host.owner_hwnd
                && attach_desktop_popup_owner_1x1(self.thumb_hwnd, host, x_px, y_px, w_px, h_px)
            {
                self.attached_owner = host.owner_hwnd;
            }
        }
    }

    fn sync_rounded_region(&mut self, rect: RECT, radius_px: i32) {
        let key = (rect.left, rect.top, rect.right, rect.bottom, radius_px);
        if key == self.last_rgn_key {
            return;
        }
        self.last_rgn_key = key;
        let rw = (rect.right - rect.left).max(2);
        let rh = (rect.bottom - rect.top).max(2);
        let er = radius_px.min(rw / 4).min(rh / 4).max(2);
        let diam = (er * 2 + 1).clamp(2, rw.min(rh));
        // SAFETY: `SetWindowRgn` takes ownership of `rgn` when returning non-zero;
        // otherwise `DeleteObject` frees it immediately.
        unsafe {
            let rgn = CreateRoundRectRgn(
                rect.left,
                rect.top,
                rect.right + 1,
                rect.bottom + 1,
                diam,
                diam,
            );
            if !rgn.is_invalid() && SetWindowRgn(self.thumb_hwnd, rgn, false) == 0 {
                let _ = DeleteObject(rgn);
            }
        }
    }

    /// Fast zero-enumeration reposition used during widget drag (`WM_MOUSEMOVE`).
    /// Concentric 12-DIP inset yields a crisp `10 DIP` inner radius on `22 DIP` widgets.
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
        let pad_px = ((w_px.min(h_px) as f32 * 0.05).round() as i32).clamp(6, 12);
        let iw = (w_px - pad_px * 2).max(16);
        let ih = (h_px - pad_px * 2).max(16);
        let ir = (radius_px - pad_px).max(6);
        let dst = RECT {
            left: 0,
            top: 0,
            right: iw,
            bottom: ih,
        };
        let fitted = self.compute_fitted_dst(iw, ih).unwrap_or(dst);
        self.sync_rounded_region(fitted, ir);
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
                    x_px + pad_px,
                    y_px + pad_px,
                    iw,
                    ih,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ),
            );
        }
    }

    fn compute_fitted_dst(&self, iw: i32, ih: i32) -> Option<RECT> {
        let src_hwnd = HWND(self.source_hwnd as *mut _);
        unsafe {
            let mut client = RECT::default();
            if !src_hwnd.0.is_null()
                && !IsIconic(src_hwnd).as_bool()
                && GetClientRect(src_hwnd, &mut client).is_ok()
            {
                let cw = client.right - client.left;
                let ch = client.bottom - client.top;
                if cw > 0 && ch > 0 {
                    return Some(aspect_fit_rect(cw, ch, iw, ih));
                }
            }
            DwmQueryThumbnailSourceSize(self.thumb_handle)
                .ok()
                .map(|sz| aspect_fit_rect(sz.cx, sz.cy, iw, ih))
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sync_live(
        &mut self,
        overlay_hwnd: HWND,
        desktop_host: Option<&DesktopHostInfo>,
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

        let pad_px = ((w_px.min(h_px) as f32 * 0.05).round() as i32).clamp(6, 12);
        let iw = (w_px - pad_px * 2).max(16);
        let ih = (h_px - pad_px * 2).max(16);
        let ir = (radius_px - pad_px).max(6);
        self.sync_desktop_owner(desktop_host, topmost, x_px + pad_px, y_px + pad_px, iw, ih);

        let dst = self.compute_fitted_dst(iw, ih).unwrap_or(RECT {
            left: 0,
            top: 0,
            right: iw,
            bottom: ih,
        });
        // Clip strictly to the fitted thumbnail rect so zero letterbox bars show around it.
        self.sync_rounded_region(dst, ir);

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
                    x_px + pad_px,
                    y_px + pad_px,
                    iw,
                    ih,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                ),
            );
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION
                    | DWM_TNP_VISIBLE
                    | DWM_TNP_OPACITY
                    | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: dst,
                opacity,
                fVisible: true.into(),
                fSourceClientAreaOnly: true.into(),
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
