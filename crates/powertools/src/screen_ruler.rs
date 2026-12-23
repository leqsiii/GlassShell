use crate::toast::{emit_system_status, StatusEventKind, StatusNoticePayload};
use crate::window_tools::copy_text_to_clipboard;
use glass_core::{ThemeConfig, UiLang};
use glass_gfx::{
    color_with_alpha, draw_glass_surface, draw_keycap_badge, force_foreground_window,
    monitor_from_cursor, ActiveModalGuard, DesignTokens, FontWeight, GfxSurface, GlassSurfaceLevel,
    TextAlign,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_C, VK_CONTROL, VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    LoadCursorW, PostQuitMessage, RegisterClassExW, SetCursor, SetWindowPos, ShowWindow,
    TranslateMessage, HMENU, HWND_TOPMOST, IDC_CROSS, MSG, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_SHOW,
    WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

struct RulerState {
    surface: GfxSurface,
    f_pill: IDWriteTextFormat,
    tokens: DesignTokens,
    dpi: f32,
    origin_x: i32,
    origin_y: i32,
    sw_dip: f32,
    sh_dip: f32,
    cursor_px: POINT,
    dragging: bool,
    drag_start_px: Option<POINT>,
    drag_end_px: Option<POINT>,
    hint_label: &'static str,
    copied_measure: Option<String>,
    closed: bool,
    destroyed: bool,
}

thread_local! {
    static RULER: RefCell<Option<RulerState>> = const { RefCell::new(None) };
    static RULER_REG: RefCell<bool> = const { RefCell::new(false) };
}
static RULER_OPEN: AtomicBool = AtomicBool::new(false);

impl RulerState {
    fn active_box(&self) -> Option<(POINT, POINT)> {
        let start = self.drag_start_px?;
        let end = if self.dragging {
            self.cursor_px
        } else {
            self.drag_end_px.unwrap_or(self.cursor_px)
        };
        Some((start, end))
    }

    fn render(&self) {
        let ctx = &self.surface.d2d_ctx;
        let mx = (self.cursor_px.x - self.origin_x) as f32 * 96.0 / self.dpi;
        let my = (self.cursor_px.y - self.origin_y) as f32 * 96.0 / self.dpi;

        let tokens = &self.tokens;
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
                .get_or_create_brush(color_with_alpha(tokens.accent, 0.22))
            else {
                return;
            };
            let Ok(dot_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.96,
            }) else {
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

            // Thin crisp crosshair lines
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

            let (label, show_enter_cap, pill_anchor) = if let Some((start, end)) = self.active_box()
            {
                let sx = (start.x - self.origin_x) as f32 * 96.0 / self.dpi;
                let sy = (start.y - self.origin_y) as f32 * 96.0 / self.dpi;
                let ex = (end.x - self.origin_x) as f32 * 96.0 / self.dpi;
                let ey = (end.y - self.origin_y) as f32 * 96.0 / self.dpi;
                let rect = D2D_RECT_F {
                    left: sx.min(ex),
                    top: sy.min(ey),
                    right: sx.max(ex),
                    bottom: sy.max(ey),
                };
                ctx.FillRectangle(&rect, &fill_b);
                ctx.DrawRectangle(&rect, &accent_b, 1.3, None);

                // Crisp white-filled, accent-ringed corner + midpoint dots (Card 4F)
                let mid_x = (rect.left + rect.right) * 0.5;
                let mid_y = (rect.top + rect.bottom) * 0.5;
                for (dx, dy) in [
                    (rect.left, rect.top),
                    (rect.right, rect.top),
                    (rect.left, rect.bottom),
                    (rect.right, rect.bottom),
                    (mid_x, rect.top),
                    (mid_x, rect.bottom),
                    (rect.left, mid_y),
                    (rect.right, mid_y),
                ] {
                    let ell = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: dx, y: dy },
                        radiusX: 3.2,
                        radiusY: 3.2,
                    };
                    ctx.FillEllipse(&ell, &dot_b);
                    ctx.DrawEllipse(&ell, &accent_b, 1.2, None);
                }

                let dx_px = (end.x - start.x).abs();
                let dy_px = (end.y - start.y).abs();
                let diag = ((dx_px * dx_px + dy_px * dy_px) as f32).sqrt().round() as i32;
                (
                    format!("{dx_px} × {dy_px} px · d = {diag} px"),
                    !self.dragging,
                    if (rect.right - rect.left) >= 210.0 && (rect.bottom - rect.top) >= 56.0 {
                        Some((mid_x, mid_y))
                    } else {
                        None
                    },
                )
            } else {
                (
                    format!(
                        "X: {}  Y: {} px · {}",
                        self.cursor_px.x, self.cursor_px.y, self.hint_label
                    ),
                    false,
                    None,
                )
            };

            let measured_w = self.surface.measure_text_width(&label, &self.f_pill);
            let cap_w = if show_enter_cap { 48.0 } else { 0.0 };
            let pw = (measured_w + 30.0 + cap_w).clamp(150.0, 500.0);
            let ph = 32.0;
            let (px, py) = if let Some((cx, cy)) = pill_anchor {
                (
                    (cx - pw * 0.5).clamp(10.0, (self.sw_dip - pw - 10.0).max(10.0)),
                    (cy - ph * 0.5).clamp(10.0, (self.sh_dip - ph - 10.0).max(10.0)),
                )
            } else {
                (
                    (mx + 14.0).min(self.sw_dip - pw - 10.0).max(10.0),
                    (my + 14.0).min(self.sh_dip - ph - 10.0).max(10.0),
                )
            };
            let prect = D2D_RECT_F {
                left: px,
                top: py,
                right: px + pw,
                bottom: py + ph,
            };
            // R_CAPSULE Liquid Glass dimension pill with tabular numerals + frosted Enter keycap.
            draw_glass_surface(
                &self.surface,
                prect,
                ph * 0.5,
                GlassSurfaceLevel::Floating,
                tokens,
                1.0,
            );
            let text_rect = D2D_RECT_F {
                left: prect.left + 12.0,
                top: prect.top,
                right: prect.right - 12.0 - cap_w,
                bottom: prect.bottom,
            };
            self.surface.draw_tabular_line(
                &label,
                glass_core::T_BODY * tokens.text_scale.clamp(0.8, 1.4),
                FontWeight::Medium,
                TextAlign::Center,
                false,
                text_rect,
                tokens.text,
            );
            if show_enter_cap {
                let kc_r = D2D_RECT_F {
                    left: prect.right - 50.0,
                    top: prect.top + 6.0,
                    right: prect.right - 8.0,
                    bottom: prect.bottom - 6.0,
                };
                draw_keycap_badge(&self.surface, kc_r, "Enter", tokens);
            }
        }
        let _ = frame.finish_immediate(&self.surface);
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
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            RULER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.surface.recover_from_device_loss(hwnd, "screen_ruler") {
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
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            RULER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        st.cursor_px = pt;
                        st.dragging = true;
                        st.drag_start_px = Some(pt);
                        st.drag_end_px = Some(pt);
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
                            if st.dragging {
                                st.drag_end_px = Some(pt);
                            }
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut was_dragging = false;
            RULER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.dragging {
                            was_dragging = true;
                            let mut pt = POINT::default();
                            let _ = GetCursorPos(&mut pt);
                            st.cursor_px = pt;
                            st.dragging = false;
                            // Keep measured box visible if user dragged at least 2 px; otherwise clear.
                            let keep = st
                                .drag_start_px
                                .map(|s| (pt.x - s.x).abs() >= 2 || (pt.y - s.y).abs() >= 2)
                                .unwrap_or(false);
                            if keep {
                                st.drag_end_px = Some(pt);
                            } else {
                                st.drag_start_px = None;
                                st.drag_end_px = None;
                            }
                            st.render();
                        }
                    }
                }
            });
            if was_dragging {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            RULER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.dragging = false;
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
            let vk = wparam.0 as u16;
            let ctrl_down = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            if vk == VK_ESCAPE.0 {
                RULER.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.closed = true;
                        }
                    }
                });
            } else if vk == VK_RETURN.0 || (ctrl_down && vk == VK_C.0) {
                RULER.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let text = if let Some((s, e)) = st.active_box() {
                                format!("{} × {} px", (e.x - s.x).abs(), (e.y - s.y).abs())
                            } else {
                                format!("{}, {} px", st.cursor_px.x, st.cursor_px.y)
                            };
                            copy_text_to_clipboard(&text);
                            st.copied_measure = Some(text);
                            st.closed = true;
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            RULER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            RULER.with(|c| {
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
                    hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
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

        let ts = tokens.text_scale.clamp(0.8, 1.4);
        let Ok(f_pill) = surface.create_font_ex(
            glass_core::T_BODY * ts,
            FontWeight::Medium,
            TextAlign::Center,
            lang.is_rtl(),
        ) else {
            drop(surface);
            let _ = DestroyWindow(hwnd);
            glass_gfx::trim_gpu_memory();
            return;
        };

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let st = RulerState {
            surface,
            f_pill,
            tokens,
            dpi,
            origin_x: ox,
            origin_y: oy,
            sw_dip: sw as f32 * 96.0 / dpi,
            sh_dip: sh as f32 * 96.0 / dpi,
            cursor_px: pt,
            dragging: false,
            drag_start_px: None,
            drag_end_px: None,
            hint_label: lang.t("pt.ruler_hint"),
            copied_measure: None,
            closed: false,
            destroyed: false,
        };
        st.render();
        RULER.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register_overlay(hwnd);

        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);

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

        let (copied, already_destroyed) = RULER.with(|c| {
            c.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.take())
                .map(|s| (s.copied_measure, s.destroyed))
                .unwrap_or((None, false))
        });
        if !already_destroyed {
            let _ = DestroyWindow(hwnd);
        }
        glass_gfx::trim_gpu_memory();

        if let Some(text) = copied {
            let prefix = lang.t("pt.color_copied");
            let _ = emit_system_status(StatusNoticePayload {
                kind: StatusEventKind::Clipboard,
                title: prefix,
                subtitle: &text,
                dwell_ms: 1_900,
                theme,
                rtl: lang.is_rtl(),
                suppressed: false,
            });
        }
    }
}
