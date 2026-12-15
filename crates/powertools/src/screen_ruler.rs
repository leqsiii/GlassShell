use glass_core::{ThemeConfig, UiLang};
use glass_gfx::{
    color_with_alpha, monitor_from_cursor, ActiveModalGuard, DesignTokens, FontWeight, GfxSurface,
    TextAlign,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ROUNDED_RECT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    PostQuitMessage, RegisterClassExW, SetForegroundWindow, SetWindowPos, ShowWindow,
    TranslateMessage, HMENU, HWND_TOPMOST, MSG, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_SHOW, WM_CLOSE,
    WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

struct RulerState {
    surface: GfxSurface,
    tokens: DesignTokens,
    rtl: bool,
    dpi: f32,
    origin_x: i32,
    origin_y: i32,
    sw_dip: f32,
    sh_dip: f32,
    cursor_px: POINT,
    drag_start_px: Option<POINT>,
    hint_label: &'static str,
    closed: bool,
}

thread_local! {
    static RULER: RefCell<Option<RulerState>> = const { RefCell::new(None) };
    static RULER_REG: RefCell<bool> = const { RefCell::new(false) };
}
static RULER_OPEN: AtomicBool = AtomicBool::new(false);

impl RulerState {
    fn render(&self) {
        let ctx = &self.surface.d2d_ctx;
        let mx = (self.cursor_px.x - self.origin_x) as f32 * 96.0 / self.dpi;
        let my = (self.cursor_px.y - self.origin_y) as f32 * 96.0 / self.dpi;

        let tokens = &self.tokens;
        let ts = tokens.text_scale.clamp(0.8, 1.4);
        let frame = self.surface.begin_frame_guard();
        unsafe {
            let Ok(dim_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.14,
            }) else {
                return;
            };
            let Ok(accent_b) = self
                .surface
                .get_or_create_brush(color_with_alpha(tokens.accent, 0.92))
            else {
                return;
            };
            let Ok(fill_b) = self
                .surface
                .get_or_create_brush(color_with_alpha(tokens.accent, 0.16))
            else {
                return;
            };
            let Ok(pill_b) = self
                .surface
                .get_or_create_brush(color_with_alpha(tokens.popover_bg, 0.94))
            else {
                return;
            };
            let Ok(rim_b) = self.surface.get_or_create_brush(tokens.border) else {
                return;
            };
            let Ok(txt_b) = self.surface.get_or_create_brush(tokens.text) else {
                return;
            };
            let Ok(font) = self.surface.create_font_ex(
                12.5 * ts,
                FontWeight::Medium,
                TextAlign::Center,
                self.rtl,
            ) else {
                return;
            };

            ctx.FillRectangle(
                &D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: self.sw_dip,
                    bottom: self.sh_dip,
                },
                &dim_b,
            );

            // Live crosshair lines
            ctx.DrawLine(
                D2D_POINT_2F { x: 0.0, y: my },
                D2D_POINT_2F {
                    x: self.sw_dip,
                    y: my,
                },
                &accent_b,
                1.0,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F { x: mx, y: 0.0 },
                D2D_POINT_2F {
                    x: mx,
                    y: self.sh_dip,
                },
                &accent_b,
                1.0,
                None,
            );

            let label = if let Some(start) = self.drag_start_px {
                let sx = (start.x - self.origin_x) as f32 * 96.0 / self.dpi;
                let sy = (start.y - self.origin_y) as f32 * 96.0 / self.dpi;
                let rect = D2D_RECT_F {
                    left: sx.min(mx),
                    top: sy.min(my),
                    right: sx.max(mx),
                    bottom: sy.max(my),
                };
                ctx.FillRectangle(&rect, &fill_b);
                ctx.DrawRectangle(&rect, &accent_b, 1.4, None);

                let dx_px = (self.cursor_px.x - start.x).abs();
                let dy_px = (self.cursor_px.y - start.y).abs();
                let diag = ((dx_px * dx_px + dy_px * dy_px) as f32).sqrt().round() as i32;
                format!("{dx_px} × {dy_px} px  (d = {diag} px)")
            } else {
                format!(
                    "X: {}  Y: {} px  •  {}",
                    self.cursor_px.x, self.cursor_px.y, self.hint_label
                )
            };

            let pw = (label.chars().count() as f32 * 7.2 + 24.0).clamp(150.0, 420.0);
            let ph = 30.0;
            let px = (mx + 14.0).min(self.sw_dip - pw - 10.0).max(10.0);
            let py = (my + 14.0).min(self.sh_dip - ph - 10.0).max(10.0);
            let prect = D2D_RECT_F {
                left: px,
                top: py,
                right: px + pw,
                bottom: py + ph,
            };
            let prr = D2D1_ROUNDED_RECT {
                rect: prect,
                radiusX: tokens.radius_button,
                radiusY: tokens.radius_button,
            };
            ctx.FillRoundedRectangle(&prr, &pill_b);
            ctx.DrawRoundedRectangle(&prr, &rim_b, 1.0, None);

            let lw: Vec<u16> = label.encode_utf16().collect();
            ctx.DrawText(
                &lw,
                &font,
                &prect,
                &txt_b,
                D2D1_DRAW_TEXT_OPTIONS_NONE,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        let _ = frame.finish(&self.surface);
    }
}

unsafe extern "system" fn ruler_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        ruler_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn ruler_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            RULER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        st.cursor_px = pt;
                        st.drag_start_px = Some(pt);
                        st.render();
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            RULER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        if pt.x != st.cursor_px.x || pt.y != st.cursor_px.y {
                            st.cursor_px = pt;
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            RULER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.drag_start_px.take().is_some() {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            RULER.with(|c| {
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
                RULER.with(|c| {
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
            RULER.with(|c| {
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

/// Interactive Screen Ruler (`Win + Shift + M`): crosshair + click-and-drag pixel dimensions.
pub fn show_screen_ruler(lang: UiLang) {
    show_screen_ruler_themed(&ThemeConfig::default(), lang);
}

/// Interactive Screen Ruler styled with [`ThemeConfig`] design tokens.
pub fn show_screen_ruler_themed(theme: &ThemeConfig, lang: UiLang) {
    let tokens = DesignTokens::from_theme(theme);
    if RULER_OPEN.swap(true, Ordering::SeqCst) {
        return;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            RULER_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _g = Guard;

    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        RULER_REG.with(|r| {
            if !*r.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(ruler_wnd_proc),
                    hInstance: hinstance.into(),
                    lpszClassName: w!("GlassShellScreenRuler"),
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
            w!("GlassShellScreenRuler"),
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
        let st = RulerState {
            surface,
            tokens,
            rtl: lang.is_rtl(),
            dpi,
            origin_x: ox,
            origin_y: oy,
            sw_dip: sw as f32 * 96.0 / dpi,
            sh_dip: sh as f32 * 96.0 / dpi,
            cursor_px: pt,
            drag_start_px: None,
            hint_label: lang.t("pt.ruler_hint"),
            closed: false,
        };
        st.render();
        RULER.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register(hwnd);

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);

        let mut msg = MSG::default();
        loop {
            let closed = RULER.with(|c| {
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

        RULER.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = None;
            }
        });
        let _ = DestroyWindow(hwnd);
        glass_gfx::trim_gpu_memory();
    }
}
