use crate::toast::{emit_system_status, StatusEventKind, StatusNoticePayload};
use crate::window_tools::copy_text_to_clipboard;
use glass_core::{ThemeConfig, UiLang};
use glass_gfx::{
    color_with_alpha, draw_glass_surface, force_foreground_window, monitor_from_cursor,
    ActiveModalGuard, DesignTokens, FontWeight, GfxSurface, GlassSurfaceLevel, TextAlign,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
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
    lang: UiLang,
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
    picked_rgb: Option<[u8; 3]>,
    copy_on_pick: bool,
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

        let mx = (self.cursor_px.x - self.origin_x) as f32 * 96.0 / self.dpi;
        let my = (self.cursor_px.y - self.origin_y) as f32 * 96.0 / self.dpi;
        let sw_dip = self.screen_w as f32 * 96.0 / self.dpi;
        let sh_dip = self.screen_h as f32 * 96.0 / self.dpi;

        let loupe_diam = 88.0_f32;
        let loupe_r = loupe_diam * 0.5;
        let pill_w = 136.0_f32;
        let pill_h = 30.0_f32;
        let total_h = loupe_diam + 10.0 + pill_h;
        let lcx = if mx + 22.0 + pill_w * 0.5 < sw_dip {
            (mx + 20.0 + loupe_r).min(sw_dip - pill_w * 0.5 - 8.0)
        } else {
            (mx - 20.0 - loupe_r).max(pill_w * 0.5 + 8.0)
        };
        let ltop = if my + 20.0 + total_h < sh_dip {
            my + 16.0
        } else {
            (my - 16.0 - total_h).max(8.0)
        };
        let lcy = ltop + loupe_r;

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
            let Ok(white_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.96,
            }) else {
                return;
            };
            let Ok(ring_b) = self.surface.get_or_create_brush(tokens.accent) else {
                return;
            };

            // Precision target reticle around the sampled pixel
            ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: mx, y: my },
                    radiusX: tokens.radii.sm,
                    radiusY: tokens.radii.sm,
                },
                &ring_b,
                1.4,
                None,
            );

            // Circular magnified glass loupe with crisp white center target square (Card 4F)
            let loupe_ell = D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: lcx, y: lcy },
                radiusX: loupe_r,
                radiusY: loupe_r,
            };
            if let Some(ref snap) = self.snapshot {
                let grid = 9_i32;
                let half = grid / 2;
                let cell = loupe_diam / grid as f32;
                let lx0 = lcx - loupe_r;
                let ly0 = lcy - loupe_r;
                let geo = self
                    .surface
                    .d2d_factory
                    .CreateEllipseGeometry(&loupe_ell)
                    .ok();
                let mut pushed_params = if let Some(g) = geo {
                    let geom: windows::Win32::Graphics::Direct2D::ID2D1Geometry = g.into();
                    let params = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: D2D_RECT_F {
                            left: lx0,
                            top: ly0,
                            right: lx0 + loupe_diam,
                            bottom: ly0 + loupe_diam,
                        },
                        geometricMask: std::mem::ManuallyDrop::new(Some(geom)),
                        maskAntialiasMode:
                            windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: std::mem::ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                    };
                    ctx.PushLayer(&params, None);
                    Some(params)
                } else {
                    None
                };
                for dy in -half..=half {
                    for dx in -half..=half {
                        let (pr, pg, pb) = snap
                            .sample_rgb(self.cursor_px.x + dx, self.cursor_px.y + dy)
                            .unwrap_or((r, g, b));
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
                                    right: gx + cell + 0.5,
                                    bottom: gy + cell + 0.5,
                                },
                                &pb_brush,
                            );
                        }
                    }
                }
                if let Some(ref mut params) = pushed_params {
                    ctx.PopLayer();
                    std::mem::ManuallyDrop::drop(&mut params.geometricMask);
                }
            } else {
                ctx.FillEllipse(&loupe_ell, &sw_b);
            }

            // Crisp white center target square
            let csq = 11.0;
            ctx.DrawRectangle(
                &D2D_RECT_F {
                    left: lcx - csq * 0.5,
                    top: lcy - csq * 0.5,
                    right: lcx + csq * 0.5,
                    bottom: lcy + csq * 0.5,
                },
                &white_b,
                1.6,
                None,
            );
            // Outer glass bezel ring
            if let Ok(bezel_b) = self
                .surface
                .get_or_create_brush(color_with_alpha(tokens.specular_top, 0.72))
            {
                ctx.DrawEllipse(&loupe_ell, &bezel_b, 2.2, None);
            }

            // Attached Liquid Glass R_CAPSULE pill: color dot + mono #HEX + Copy
            let prect = D2D_RECT_F {
                left: lcx - pill_w * 0.5,
                top: ltop + loupe_diam + 10.0,
                right: lcx + pill_w * 0.5,
                bottom: ltop + loupe_diam + 10.0 + pill_h,
            };
            draw_glass_surface(
                &self.surface,
                prect,
                pill_h * 0.5,
                GlassSurfaceLevel::Floating,
                tokens,
                1.0,
            );
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: prect.left + 16.0,
                        y: (prect.top + prect.bottom) * 0.5,
                    },
                    radiusX: tokens.radii.sm,
                    radiusY: tokens.radii.sm,
                },
                &sw_b,
            );
            let mono_f = self
                .surface
                .create_mono_font(
                    glass_core::T_SECONDARY,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    false,
                )
                .ok();
            let hw: Vec<u16> = hex.encode_utf16().collect();
            ctx.DrawText(
                &hw,
                mono_f.as_ref().unwrap_or(&self.f_hex),
                &D2D_RECT_F {
                    left: prect.left + 28.0,
                    top: prect.top,
                    right: prect.right - 40.0,
                    bottom: prect.bottom,
                },
                &txt_b,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
            let cw: Vec<u16> = self.lang.t("spot.tag_copy").encode_utf16().collect();
            ctx.DrawText(
                &cw,
                &self.f_rgb,
                &D2D_RECT_F {
                    left: prect.right - 42.0,
                    top: prect.top,
                    right: prect.right - 10.0,
                    bottom: prect.bottom,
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
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            CP.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.surface.recover_from_device_loss(hwnd, "color_picker") {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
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
                        st.picked_rgb = Some([r, g, b]);
                        if st.copy_on_pick {
                            let hex = format!("#{r:02X}{g:02X}{b:02X}");
                            copy_text_to_clipboard(&hex);
                            st.copied_hex = Some(hex);
                        }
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
                            st.picked_rgb = Some([r, g, b]);
                            if st.copy_on_pick {
                                let hex = format!("#{r:02X}{g:02X}{b:02X}");
                                copy_text_to_clipboard(&hex);
                                st.copied_hex = Some(hex);
                            }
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
    let _ = run_color_picker_inner(theme, lang, true);
}

/// Interactive eyedropper reusing the system Color Picker loupe without overwriting clipboard.
/// Returns `Some([r, g, b])` when the user picks a pixel, or `None` on cancel.
pub fn pick_screen_color_rgb_themed(theme: &ThemeConfig, lang: UiLang) -> Option<[u8; 3]> {
    run_color_picker_inner(theme, lang, false)
}

fn run_color_picker_inner(
    theme: &ThemeConfig,
    lang: UiLang,
    copy_on_pick: bool,
) -> Option<[u8; 3]> {
    let tokens = DesignTokens::from_theme(theme);
    if CP_OPEN.swap(true, Ordering::SeqCst) {
        return None;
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
            return None;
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
            return None;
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
            return None;
        };

        let ts = tokens.text_scale.clamp(0.8, 1.4);
        let rtl = lang.is_rtl();
        let (Ok(f_hex), Ok(f_rgb)) = (
            surface.create_font_ex(
                glass_core::T_TITLE * ts,
                FontWeight::Bold,
                TextAlign::Leading,
                rtl,
            ),
            surface.create_font_ex(
                glass_core::T_SECONDARY * ts,
                FontWeight::Regular,
                TextAlign::Leading,
                rtl,
            ),
        ) else {
            drop(surface);
            let _ = DestroyWindow(hwnd);
            glass_gfx::trim_gpu_memory();
            return None;
        };

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let initial_rgb = snapshot
            .as_ref()
            .and_then(|s| s.sample_rgb(pt.x, pt.y))
            .unwrap_or_else(|| sample_screen_rgb_fallback(pt));
        let st = ColorPickerState {
            lang,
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
            picked_rgb: None,
            copy_on_pick,
            closed: false,
            destroyed: false,
        };
        st.render();
        CP.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register_overlay(hwnd);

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

        let (picked, copied, already_destroyed) = CP.with(|c| {
            c.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.take())
                .map(|s| (s.picked_rgb, s.copied_hex, s.destroyed))
                .unwrap_or((None, None, false))
        });
        if !already_destroyed {
            let _ = DestroyWindow(hwnd);
        }
        glass_gfx::trim_gpu_memory();

        if copy_on_pick {
            if let Some(hex) = copied {
                let prefix = lang.t("pt.color_copied");
                let _ = emit_system_status(StatusNoticePayload {
                    kind: StatusEventKind::Clipboard,
                    title: prefix,
                    subtitle: &hex,
                    dwell_ms: 1_900,
                    theme,
                    rtl: lang.is_rtl(),
                    suppressed: false,
                });
            }
        }
        picked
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
