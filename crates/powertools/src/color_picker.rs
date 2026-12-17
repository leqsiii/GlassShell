use crate::toast::show_hud_toast_themed;
use crate::window_tools::copy_text_to_clipboard;
use glass_core::{ThemeConfig, UiLang};
use glass_gfx::{
    force_foreground_window, monitor_from_cursor, ActiveModalGuard, DesignTokens, FontWeight,
    GfxSurface, TextAlign,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetPixel,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
    SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    LoadCursorW, PostQuitMessage, RegisterClassExW, SetCursor, SetWindowPos, ShowWindow,
    TranslateMessage, HMENU, HWND_TOPMOST, IDC_CROSS, MSG, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_SHOW,
    WM_CLOSE, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP, WM_SETCURSOR,
    WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

struct ScreenSnapshot {
    origin_x: i32,
    origin_y: i32,
    width: i32,
    height: i32,
    /// Top-down 32-bit BGRA pixel buffer (`width * height * 4` bytes).
    bgra: Vec<u8>,
}

impl ScreenSnapshot {
    fn capture_monitor(origin_x: i32, origin_y: i32, width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let byte_len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if byte_len > 128 * 1024 * 1024 {
            return None;
        }
        unsafe {
            struct ScreenDcGuard(HDC);
            impl Drop for ScreenDcGuard {
                fn drop(&mut self) {
                    if !self.0.is_invalid() {
                        unsafe {
                            let _ = ReleaseDC(HWND::default(), self.0);
                        }
                    }
                }
            }
            struct MemDcGuard(HDC);
            impl Drop for MemDcGuard {
                fn drop(&mut self) {
                    if !self.0.is_invalid() {
                        unsafe {
                            let _ = DeleteDC(self.0);
                        }
                    }
                }
            }
            struct BmpGuard(HBITMAP);
            impl Drop for BmpGuard {
                fn drop(&mut self) {
                    if !self.0.is_invalid() {
                        unsafe {
                            let _ = DeleteObject(self.0);
                        }
                    }
                }
            }

            let screen_dc = GetDC(HWND::default());
            if screen_dc.is_invalid() {
                return None;
            }
            let _screen_guard = ScreenDcGuard(screen_dc);

            let mem_dc = CreateCompatibleDC(screen_dc);
            if mem_dc.is_invalid() {
                return None;
            }
            let _mem_guard = MemDcGuard(mem_dc);

            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let hbmp = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let _bmp_guard = BmpGuard(hbmp);
            if bits.is_null() {
                return None;
            }
            let old_obj = SelectObject(mem_dc, hbmp);
            let blt_ok = BitBlt(
                mem_dc, 0, 0, width, height, screen_dc, origin_x, origin_y, SRCCOPY,
            )
            .is_ok();
            let _ = SelectObject(mem_dc, old_obj);
            if !blt_ok {
                return None;
            }

            // SAFETY: `CreateDIBSection` allocated `width * height * 4` bytes for a 32-bit DIB
            // and `hbmp` remains alive until `_bmp_guard` drops.
            let slice = std::slice::from_raw_parts(bits as *const u8, byte_len);
            Some(Self {
                origin_x,
                origin_y,
                width,
                height,
                bgra: slice.to_vec(),
            })
        }
    }

    #[inline]
    fn sample_rgb(&self, screen_x: i32, screen_y: i32) -> Option<(u8, u8, u8)> {
        let lx = screen_x - self.origin_x;
        let ly = screen_y - self.origin_y;
        if lx < 0 || ly < 0 || lx >= self.width || ly >= self.height {
            return None;
        }
        let idx = ((ly as usize) * (self.width as usize) + (lx as usize)) * 4;
        if idx + 2 >= self.bgra.len() {
            return None;
        }
        Some((self.bgra[idx + 2], self.bgra[idx + 1], self.bgra[idx]))
    }
}

struct ColorPickerState {
    surface: GfxSurface,
    f_hex: IDWriteTextFormat,
    f_rgb: IDWriteTextFormat,
    tokens: DesignTokens,
    dpi: f32,
    origin_x: i32,
    origin_y: i32,
    screen_w: i32,
    screen_h: i32,
    snapshot: Option<ScreenSnapshot>,
    rgb: (u8, u8, u8),
    cursor_px: POINT,
    copied_hex: Option<String>,
    closed: bool,
    destroyed: bool,
}

thread_local! {
    static CP: RefCell<Option<ColorPickerState>> = const { RefCell::new(None) };
    static CP_REG: RefCell<bool> = const { RefCell::new(false) };
}
static CP_OPEN: AtomicBool = AtomicBool::new(false);

fn sample_screen_rgb_fallback(pt: POINT) -> (u8, u8, u8) {
    unsafe {
        let hdc = GetDC(HWND::default());
        if hdc.0.is_null() {
            return (0, 0, 0);
        }
        let colorref = GetPixel(hdc, pt.x, pt.y);
        let _ = ReleaseDC(HWND::default(), hdc);
        let raw = colorref.0;
        if raw == 0xFFFF_FFFF {
            return (0, 0, 0);
        }
        let r = (raw & 0xFF) as u8;
        let g = ((raw >> 8) & 0xFF) as u8;
        let b = ((raw >> 16) & 0xFF) as u8;
        (r, g, b)
    }
}

impl ColorPickerState {
    fn sample_at(&self, pt: POINT) -> (u8, u8, u8) {
        self.snapshot
            .as_ref()
            .and_then(|s| s.sample_rgb(pt.x, pt.y))
            .unwrap_or_else(|| sample_screen_rgb_fallback(pt))
    }

    fn render(&self) {
        let ctx = &self.surface.d2d_ctx;
        let (r, g, b) = self.rgb;
        let hex = format!("#{r:02X}{g:02X}{b:02X}");
        let rgb_str = format!("RGB({r}, {g}, {b})");

        let has_loupe = self.snapshot.is_some();
        let card_w = if has_loupe { 246.0_f32 } else { 182.0_f32 };
        let card_h = if has_loupe { 80.0_f32 } else { 58.0_f32 };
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
        let frame = self.surface.begin_frame_guard();
        unsafe {
            // Nearly-invisible fullscreen hit-capture surface (alpha ~2/255) so DWM routes
            // mouse moves and clicks to the Color Picker across the entire monitor.
            if let Ok(hit_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.008,
            }) {
                ctx.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: sw_dip,
                        bottom: sh_dip,
                    },
                    &hit_b,
                );
            }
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
            let Ok(ring_b) = self.surface.get_or_create_brush(tokens.accent) else {
                return;
            };

            // Precision target reticle around the sampled pixel
            ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: mx, y: my },
                    radiusX: 7.0,
                    radiusY: 7.0,
                },
                &ring_b,
                1.5,
                None,
            );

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

            let text_left = if let Some(ref snap) = self.snapshot {
                // 9x9 zoomed pixel loupe (each pixel = 6.5 DIP => 58.5 DIP square)
                let grid = 9_i32;
                let half = grid / 2;
                let cell = 6.5_f32;
                let loupe_sz = cell * grid as f32;
                let lx0 = cx + 10.0;
                let ly0 = cy + (card_h - loupe_sz) * 0.5;
                for dy in -half..=half {
                    for dx in -half..=half {
                        let (pr, pg, pb) = snap
                            .sample_rgb(self.cursor_px.x + dx, self.cursor_px.y + dy)
                            .unwrap_or((0, 0, 0));
                        if let Ok(pb_brush) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                            r: pr as f32 / 255.0,
                            g: pg as f32 / 255.0,
                            b: pb as f32 / 255.0,
                            a: 1.0,
                        }) {
                            let gx = lx0 + (dx + half) as f32 * cell;
                            let gy = ly0 + (dy + half) as f32 * cell;
                            ctx.FillRectangle(
                                &D2D_RECT_F {
                                    left: gx,
                                    top: gy,
                                    right: gx + cell,
                                    bottom: gy + cell,
                                },
                                &pb_brush,
                            );
                        }
                    }
                }
                // Highlight center sampled pixel cell
                let cpx = lx0 + half as f32 * cell;
                let cpy = ly0 + half as f32 * cell;
                ctx.DrawRectangle(
                    &D2D_RECT_F {
                        left: cpx,
                        top: cpy,
                        right: cpx + cell,
                        bottom: cpy + cell,
                    },
                    &ring_b,
                    1.5,
                    None,
                );
                // Loupe border
                ctx.DrawRectangle(
                    &D2D_RECT_F {
                        left: lx0,
                        top: ly0,
                        right: lx0 + loupe_sz,
                        bottom: ly0 + loupe_sz,
                    },
                    &rim_b,
                    1.0,
                    None,
                );
                // Compact color swatch strip next to loupe
                let sw_x = lx0 + loupe_sz + 10.0;
                let swatch = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: sw_x,
                        top: cy + 12.0,
                        right: sw_x + 22.0,
                        bottom: cy + card_h - 12.0,
                    },
                    radiusX: 6.0,
                    radiusY: 6.0,
                };
                ctx.FillRoundedRectangle(&swatch, &sw_b);
                ctx.DrawRoundedRectangle(&swatch, &rim_b, 1.0, None);
                sw_x + 30.0
            } else {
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
                cx + 58.0
            };

            let text_top = cy + (card_h - 42.0) * 0.5;
            let hw: Vec<u16> = hex.encode_utf16().collect();
            ctx.DrawText(
                &hw,
                &self.f_hex,
                &D2D_RECT_F {
                    left: text_left,
                    top: text_top,
                    right: cx + card_w - 8.0,
                    bottom: text_top + 22.0,
                },
                &txt_b,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
            let rw: Vec<u16> = rgb_str.encode_utf16().collect();
            ctx.DrawText(
                &rw,
                &self.f_rgb,
                &D2D_RECT_F {
                    left: text_left,
                    top: text_top + 22.0,
                    right: cx + card_w - 8.0,
                    bottom: text_top + 42.0,
                },
                &sub_b,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        let _ = frame.finish_immediate(&self.surface);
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
        WM_SETCURSOR => {
            if let Ok(cur) = LoadCursorW(None, IDC_CROSS) {
                let _ = SetCursor(cur);
            }
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            CP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        if should_redraw_cursor_move((st.cursor_px.x, st.cursor_px.y), (pt.x, pt.y))
                        {
                            st.cursor_px = pt;
                            st.rgb = st.sample_at(pt);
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
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 {
                CP.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.closed = true;
                        }
                    }
                });
            } else if vk == VK_RETURN.0 {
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
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            CP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            CP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.closed = true;
                        st.destroyed = true;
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
                    hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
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

        // Capture a clean 32-bit monitor snapshot BEFORE creating the fullscreen overlay so
        // pixel sampling is instant O(1), accurate on multi-monitor setups, and never self-samples.
        let snapshot = ScreenSnapshot::capture_monitor(ox, oy, sw, sh);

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

        let ts = tokens.text_scale.clamp(0.8, 1.4);
        let rtl = lang.is_rtl();
        let (Ok(f_hex), Ok(f_rgb)) = (
            surface.create_font_ex(14.5 * ts, FontWeight::Bold, TextAlign::Leading, rtl),
            surface.create_font_ex(11.5 * ts, FontWeight::Regular, TextAlign::Leading, rtl),
        ) else {
            drop(surface);
            let _ = DestroyWindow(hwnd);
            glass_gfx::trim_gpu_memory();
            return;
        };

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let initial_rgb = snapshot
            .as_ref()
            .and_then(|s| s.sample_rgb(pt.x, pt.y))
            .unwrap_or_else(|| sample_screen_rgb_fallback(pt));
        let st = ColorPickerState {
            surface,
            f_hex,
            f_rgb,
            tokens,
            dpi,
            origin_x: ox,
            origin_y: oy,
            screen_w: sw,
            screen_h: sh,
            snapshot,
            rgb: initial_rgb,
            cursor_px: pt,
            copied_hex: None,
            closed: false,
            destroyed: false,
        };
        st.render();
        CP.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register(hwnd);

        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);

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

        let (copied, already_destroyed) = CP.with(|c| {
            c.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.take())
                .map(|s| (s.copied_hex, s.destroyed))
                .unwrap_or((None, false))
        });
        if !already_destroyed {
            let _ = DestroyWindow(hwnd);
        }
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
