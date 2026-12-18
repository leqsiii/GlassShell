//! Live DWM thumbnail companion HWND for `WidgetKind::PinnedWindow`.
//!
//! Never uses `SetParent` (which breaks DPI, focus, frames, and crashes UWP/Win11 apps).
//! Instead mirrors any live open window via `DwmRegisterThumbnail` into a rounded,
//! click-through companion HWND strictly behind the glass widget overlay.

use glass_gfx::{apply_rounded_window_region, is_windows_11_or_newer};
use glass_win_shell::{enumerate_app_windows, WindowInfo};
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmRegisterThumbnail, DwmSetWindowAttribute, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWMWINDOWATTRIBUTE, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IsWindow, SetWindowPos, ShowWindow, HMENU,
    HWND_BOTTOM, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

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

pub struct PinnedThumbHost {
    thumb_hwnd: HWND,
    thumb_handle: isize,
    source_hwnd: isize,
    last_rad_px: i32,
    last_w_px: i32,
    last_h_px: i32,
    visible: bool,
}

impl PinnedThumbHost {
    pub fn new() -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).ok()?;
            PIN_CLASS_REG.with(|r| {
                if !*r.borrow() {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(pin_thumb_wnd_proc),
                        hInstance: hinst.into(),
                        lpszClassName: w!("GlassShellPinnedThumb"),
                        ..Default::default()
                    };
                    if windows::Win32::UI::WindowsAndMessaging::RegisterClassExW(&wc) != 0 {
                        *r.borrow_mut() = true;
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
            if is_windows_11_or_newer() {
                // DWMWA_WINDOW_CORNER_PREFERENCE = 33, DWMWCP_ROUND = 2
                let pref: u32 = 2;
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWINDOWATTRIBUTE(33),
                    &pref as *const u32 as *const _,
                    std::mem::size_of::<u32>() as u32,
                );
            }
            Some(Self {
                thumb_hwnd: hwnd,
                thumb_handle: 0,
                source_hwnd: 0,
                last_rad_px: 0,
                last_w_px: 0,
                last_h_px: 0,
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
        topmost: bool,
        show: bool,
    ) -> bool {
        if !show || w_px <= 16 || h_px <= 16 {
            self.hide();
            return false;
        }
        let Some(target) = find_matching_live_window(exe_path, title_hint) else {
            self.unregister();
            return false;
        };
        let src_hwnd = HWND(target.hwnd as *mut _);
        if !unsafe { IsWindow(src_hwnd).as_bool() } {
            self.unregister();
            return false;
        }
        if self.source_hwnd != target.hwnd || self.thumb_handle == 0 {
            self.unregister();
            let reg = unsafe { DwmRegisterThumbnail(self.thumb_hwnd, src_hwnd) };
            match reg {
                Ok(h) if h != 0 => {
                    self.thumb_handle = h;
                    self.source_hwnd = target.hwnd;
                }
                _ => return false,
            }
        }

        if !is_windows_11_or_newer()
            && (radius_px != self.last_rad_px || w_px != self.last_w_px || h_px != self.last_h_px)
        {
            self.last_rad_px = radius_px;
            self.last_w_px = w_px;
            self.last_h_px = h_px;
            apply_rounded_window_region(self.thumb_hwnd, w_px, h_px, radius_px);
        }

        unsafe {
            let z_after = if topmost { HWND_TOPMOST } else { HWND_BOTTOM };
            let _ = SetWindowPos(
                overlay_hwnd,
                z_after,
                x_px,
                y_px,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = SetWindowPos(
                self.thumb_hwnd,
                overlay_hwnd,
                x_px,
                y_px,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: RECT {
                    left: 0,
                    top: 0,
                    right: w_px,
                    bottom: h_px,
                },
                opacity: 255,
                fVisible: true.into(),
                ..Default::default()
            };
            let _ = DwmUpdateThumbnailProperties(self.thumb_handle, &props);
        }
        self.visible = true;
        true
    }
}

impl Drop for PinnedThumbHost {
    fn drop(&mut self) {
        self.unregister();
        unsafe {
            if !self.thumb_hwnd.0.is_null() {
                let _ = DestroyWindow(self.thumb_hwnd);
            }
        }
    }
}
