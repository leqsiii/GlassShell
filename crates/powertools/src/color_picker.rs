use crate::toast::show_hud_toast_themed;
use crate::window_tools::copy_text_to_clipboard;
use glass_core::{ThemeConfig, UiLang};
use glass_gfx::{
    monitor_from_cursor, ActiveModalGuard, DesignTokens, FontWeight, GfxSurface, TextAlign,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ROUNDED_RECT};
use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    PostQuitMessage, RegisterClassExW, SetForegroundWindow, SetWindowPos, ShowWindow,
    TranslateMessage, HMENU, HWND_TOPMOST, MSG, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_SHOW, WM_CLOSE,
    WM_DESTROY, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

struct ColorPickerState {
    surface: GfxSurface,
    tokens: DesignTokens,
    rtl: bool,
    dpi: f32,
    origin_x: i32,
    origin_y: i32,
    screen_w: i32,
    screen_h: i32,
    rgb: (u8, u8, u8),
    cursor_px: POINT,
    copied_hex: Option<String>,
    closed: bool,
}

thread_local! {
    static CP: RefCell<Option<ColorPickerState>> = const { RefCell::new(None) };
    static CP_REG: RefCell<bool> = const { RefCell::new(false) };
}
static CP_OPEN: AtomicBool = AtomicBool::new(false);

fn sample_screen_rgb(pt: POINT) -> (u8, u8, u8) {
    unsafe {
        let hdc = GetDC(HWND::default());
        if hdc.0.is_null() {
            return (0, 0, 0);
        }
        let colorref = GetPixel(hdc, pt.x, pt.y);
        let _ = ReleaseDC(HWND::default(), hdc);
        let raw = colorref.0;
        let r = (raw & 0xFF) as u8;
        let g = ((raw >> 8) & 0xFF) as u8;
        let b = ((raw >> 16) & 0xFF) as u8;
        (r, g, b)
    }
}

impl ColorPickerState {
    fn render(&self) {
        let ctx = &self.surface.d2d_ctx;
        let (r, g, b) = self.rgb;
        let hex = format!("#{r:02X}{g:02X}{b:02X}");
        let rgb_str = format!("RGB({r}, {g}, {b})");

        let card_w = 178.0_f32;
        let card_h = 58.0_f32;
        let mx = (self.cursor_px.x - self.origin_x) as f32 * 96.0 / self.dpi;
        let my = (self.cursor_px.y - self.origin_y) as f32 * 96.0 / self.dpi;
        let sw_dip = self.screen_w as f32 * 96.0 / self.dpi;
        let sh_dip = self.screen_h as f32 * 96.0 / self.dpi;

        let cx = if mx + 22.0 + card_w < sw_dip {
            mx + 20.0
        } else {
            (mx - 20.0 - card_w).max(8.0)
        };
        let cy = if my + 22.0 + card_h < sh_dip {
            my + 20.0
        } else {
            (my - 20.0 - card_h).max(8.0)
        };

        let tokens = &self.tokens;
        let ts = tokens.text_scale.clamp(0.8, 1.4);
        let frame = self.surface.begin_frame_guard();
        unsafe {
            let Ok(bg_b) = self.surface.get_or_create_brush(tokens.popover_bg) else {
                return;
            };
            let Ok(rim_b) = self.surface.get_or_create_brush(tokens.border) else {
                return;
            };
            let Ok(sw_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                r: r as f32 / 255.0,
                g: g as f32 / 255.0,
                b: b as f32 / 255.0,
                a: 1.0,
            }) else {
                return;
            };
            let Ok(txt_b) = self.surface.get_or_create_brush(tokens.text) else {
                return;
            };
            let Ok(sub_b) = self.surface.get_or_create_brush(tokens.muted) else {
                return;
            };
            let Ok(f_hex) = self.surface.create_font_ex(
                14.5 * ts,
                FontWeight::Bold,
                TextAlign::Leading,
                self.rtl,
            ) else {
                return;
            };
            let Ok(f_rgb) = self.surface.create_font_ex(
                11.5 * ts,
                FontWeight::Regular,
                TextAlign::Leading,
                self.rtl,
            ) else {
                return;
            };

            let card = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx,
                    top: cy,
                    right: cx + card_w,
                    bottom: cy + card_h,
                },
                radiusX: tokens.radius_card,
                radiusY: tokens.radius_card,
            };
            ctx.FillRoundedRectangle(&card, &bg_b);
            ctx.DrawRoundedRectangle(&card, &rim_b, 1.0, None);

            // Live color swatch box
            let swatch = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx + 10.0,
                    top: cy + 10.0,
                    right: cx + 48.0,
                    bottom: cy + 48.0,
                },
                radiusX: 8.0,
                radiusY: 8.0,
            };
            ctx.FillRoundedRectangle(&swatch, &sw_b);
            ctx.DrawRoundedRectangle(&swatch, &rim_b, 1.0, None);

            let hw: Vec<u16> = hex.encode_utf16().collect();
            ctx.DrawText(
                &hw,
                &f_hex,
                &D2D_RECT_F {
                    left: cx + 58.0,
                    top: cy + 9.0,
                    right: cx + card_w - 8.0,
                    bottom: cy + 31.0,
                },
                &txt_b,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
            let rw: Vec<u16> = rgb_str.encode_utf16().collect();
            ctx.DrawText(
                &rw,
                &f_rgb,
                &D2D_RECT_F {
                    left: cx + 58.0,
                    top: cy + 31.0,
                    right: cx + card_w - 8.0,
                    bottom: cy + 50.0,
                },
                &sub_b,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        let _ = frame.finish(&self.surface);
    }
}

unsafe extern "system" fn cp_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        cp_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

#[inline]
pub(crate) fn should_redraw_cursor_move(prev: (i32, i32), next: (i32, i32)) -> bool {
    prev != next
}

unsafe fn cp_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            CP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        if should_redraw_cursor_move((st.cursor_px.x, st.cursor_px.y), (pt.x, pt.y))
                        {
                            st.cursor_px = pt;
                            st.rgb = sample_screen_rgb(pt);
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            CP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let (r, g, b) = st.rgb;
                        let hex = format!("#{r:02X}{g:02X}{b:02X}");
                        copy_text_to_clipboard(&hex);
                        st.copied_hex = Some(hex);
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            CP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
                CP.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.closed = true;
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_CLOSE | WM_DESTROY => {
            CP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Interactive system-wide Color Picker (`Win + Shift + C`): hover anywhere, click to copy `#RRGGBB`.
pub fn show_color_picker(dark_mode: bool, lang: UiLang) {
    let theme = ThemeConfig {
        dark_mode,
        ..ThemeConfig::default()
    };
    show_color_picker_themed(&theme, lang);
}

/// Interactive system-wide Color Picker styled with [`ThemeConfig`] design tokens.
pub fn show_color_picker_themed(theme: &ThemeConfig, lang: UiLang) {
    let tokens = DesignTokens::from_theme(theme);
    if CP_OPEN.swap(true, Ordering::SeqCst) {
        return;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            CP_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _g = Guard;

    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        CP_REG.with(|r| {
            if !*r.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(cp_wnd_proc),
                    hInstance: hinstance.into(),
                    lpszClassName: w!("GlassShellColorPicker"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *r.borrow_mut() = true;
            }
        });

        let mon = monitor_from_cursor();
        let ox = mon.rect.left;
        let oy = mon.rect.top;
        let sw = mon.width();
        let sh = mon.height();
        let dpi = mon.dpi;
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellColorPicker"),
            w!(""),
            WS_POPUP,
            ox,
            oy,
            sw,
            sh,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        ) else {
            return;
        };

        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            ox,
            oy,
            sw,
            sh,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let Ok(surface) = GfxSurface::new(hwnd, sw as u32, sh as u32, dpi) else {
            let _ = DestroyWindow(hwnd);
            glass_gfx::trim_gpu_memory();
            return;
        };

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let st = ColorPickerState {
            surface,
            tokens,
            rtl: lang.is_rtl(),
            dpi,
            origin_x: ox,
            origin_y: oy,
            screen_w: sw,
            screen_h: sh,
            rgb: sample_screen_rgb(pt),
            cursor_px: pt,
            copied_hex: None,
            closed: false,
        };
        st.render();
        CP.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register(hwnd);

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);

        let mut msg = MSG::default();
        loop {
            let closed = CP.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| s.closed))
                    .unwrap_or(true)
            });
            if closed {
                break;
            }
            let ret = GetMessageW(&mut msg, HWND::default(), 0, 0);
            if ret.0 == 0 {
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            if ret.0 < 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let copied = CP.with(|c| {
            c.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.take())
                .and_then(|s| s.copied_hex)
        });
        let _ = DestroyWindow(hwnd);
        glass_gfx::trim_gpu_memory();

        if let Some(hex) = copied {
            let prefix = lang.t("pt.color_copied");
            show_hud_toast_themed(&format!("{prefix} {hex}"), theme);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_move_skips_redraw_when_coords_unchanged() {
        assert!(!should_redraw_cursor_move((100, 200), (100, 200)));
        assert!(should_redraw_cursor_move((100, 200), (101, 200)));
        assert!(should_redraw_cursor_move((100, 200), (100, 201)));
    }
}
