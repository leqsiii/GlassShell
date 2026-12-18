use glass_core::ThemeConfig;
use glass_gfx::{
    draw_button, draw_toast_pill, monitor_from_cursor, monitor_from_point, ButtonVariant,
    ControlState, DesignTokens, FontWeight, GfxSurface, StatusTone, TextAlign,
};
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, LoadCursorW, RegisterClassExW,
    SetCursor, SetTimer, SetWindowPos, ShowWindow, HMENU, HWND_TOPMOST, IDC_ARROW, IDC_HAND,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_SETCURSOR, WM_TIMER,
    WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

const TIMER_TOAST_HIDE: usize = 515;
const TIMER_UPDATE_TOAST_HIDE: usize = 516;

struct ToastState {
    hwnd: HWND,
    surface: Option<GfxSurface>,
    dpi: f32,
}

struct UpdateToastState {
    hwnd: HWND,
    surface: Option<GfxSurface>,
    dpi: f32,
    w_dip: f32,
    h_dip: f32,
    title: String,
    action_label: String,
    tokens: DesignTokens,
    rtl: bool,
    btn_rect: D2D_RECT_F,
    close_rect: D2D_RECT_F,
    hover_btn: bool,
    hover_close: bool,
    hover_card: bool,
    tracking_mouse: bool,
    on_action: Option<Box<dyn FnOnce()>>,
}

thread_local! {
    static TOAST: RefCell<Option<ToastState>> = const { RefCell::new(None) };
    static TOAST_REG: RefCell<bool> = const { RefCell::new(false) };
    static UPD_TOAST: RefCell<Option<UpdateToastState>> = const { RefCell::new(None) };
    static UPD_TOAST_REG: RefCell<bool> = const { RefCell::new(false) };
}

unsafe extern "system" fn toast_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if msg == WM_TIMER && wparam.0 == TIMER_TOAST_HIDE {
            let _ = KillTimer(hwnd, TIMER_TOAST_HIDE);
            let _ = ShowWindow(hwnd, SW_HIDE);
            TOAST.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.surface = None;
                    }
                }
            });
            glass_gfx::trim_gpu_memory();
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

/// Shows a sleek, non-blocking HUD toast pill themed with [`DesignTokens`] (zero overhead when idle).
pub fn show_hud_toast_themed(message: &str, theme: &ThemeConfig) {
    let tokens = DesignTokens::from_theme(theme);
    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        TOAST_REG.with(|r| {
            if !*r.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(toast_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellHudToast"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *r.borrow_mut() = true;
            }
        });

        let h_dip = (tokens.metrics.button_height + 6.0).clamp(34.0, 44.0);

        TOAST.with(|cell| {
            let Ok(mut guard) = cell.try_borrow_mut() else {
                return;
            };
            if guard.is_none() {
                if let Ok(hwnd) = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP
                        | WS_EX_TRANSPARENT
                        | WS_EX_NOACTIVATE
                        | WS_EX_TOOLWINDOW
                        | WS_EX_TOPMOST,
                    w!("GlassShellHudToast"),
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    200,
                    38,
                    HWND::default(),
                    HMENU::default(),
                    hinstance,
                    None,
                ) {
                    let mon = monitor_from_cursor();
                    let dpi = mon.dpi;
                    if let Ok(surface) = GfxSurface::new(hwnd, 200, 38, dpi) {
                        *guard = Some(ToastState {
                            hwnd,
                            surface: Some(surface),
                            dpi,
                        });
                    } else {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }

            let Some(st) = guard.as_mut() else {
                return;
            };
            let mon = monitor_from_cursor();
            st.dpi = mon.dpi;

            if st.surface.is_none() {
                let Ok(s) = GfxSurface::new(st.hwnd, 200, 38, st.dpi) else {
                    return;
                };
                st.surface = Some(s);
            }
            let Some(ref mut surface) = st.surface else {
                return;
            };

            let measured_w = surface
                .create_font_ex(
                    tokens.typography.body,
                    FontWeight::Medium,
                    TextAlign::Center,
                    false,
                )
                .map(|f| surface.measure_text_width(message, &f))
                .unwrap_or_else(|_| message.chars().count() as f32 * 8.0);
            let w_dip = (measured_w + 40.0).clamp(130.0, 420.0);

            let w_px = (w_dip * st.dpi / 96.0).round() as i32;
            let h_px = (h_dip * st.dpi / 96.0).round() as i32;
            let bottom_margin_px = (108.0 * st.dpi / 96.0).round() as i32;
            let x_px = mon.work_rect.left + (mon.work_width() - w_px) / 2;
            let y_px = (mon.work_rect.bottom - h_px - bottom_margin_px).max(mon.work_rect.top + 8);

            let _ = SetWindowPos(
                st.hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = surface.resize(w_px.max(1) as u32, h_px.max(1) as u32, st.dpi);

            let frame = surface.begin_frame_guard();
            draw_toast_pill(
                surface,
                D2D_RECT_F {
                    left: 1.0,
                    top: 1.0,
                    right: w_dip - 1.0,
                    bottom: h_dip - 1.0,
                },
                message,
                StatusTone::Neutral,
                &tokens,
                1.0,
                false,
            );
            let _ = frame.finish(surface);
            let _ = SetTimer(st.hwnd, TIMER_TOAST_HIDE, 1300, None);
        });
    }
}

/// Shows a sleek, non-blocking glass HUD toast pill using default theme accents for `dark_mode`.
pub fn show_hud_toast(message: &str, dark_mode: bool) {
    let theme = ThemeConfig {
        dark_mode,
        ..ThemeConfig::default()
    };
    show_hud_toast_themed(message, &theme);
}

pub fn destroy_hud_toast() {
    let taken = TOAST.with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.take()));
    if let Some(mut st) = taken {
        let hwnd = st.hwnd;
        // Drop DirectComposition/DXGI surface strictly before destroying the underlying HWND.
        st.surface = None;
        drop(st);
        unsafe {
            let _ = KillTimer(hwnd, TIMER_TOAST_HIDE);
            let _ = DestroyWindow(hwnd);
        }
    }
    let upd_taken = UPD_TOAST.with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.take()));
    if let Some(mut st) = upd_taken {
        let hwnd = st.hwnd;
        st.surface = None;
        st.on_action = None;
        drop(st);
        unsafe {
            let _ = KillTimer(hwnd, TIMER_UPDATE_TOAST_HIDE);
            let _ = DestroyWindow(hwnd);
        }
    }
}

fn rect_contains(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn render_update_toast(st: &UpdateToastState) {
    let Some(ref surface) = st.surface else {
        return;
    };
    let tokens = &st.tokens;
    let ctx = &surface.d2d_ctx;
    let frame = surface.begin_frame_guard();
    unsafe {
        ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        let bg_col = if st.hover_card {
            D2D1_COLOR_F {
                a: tokens.surface_glass.a.max(0.92),
                ..tokens.surface_hover
            }
        } else {
            D2D1_COLOR_F {
                a: tokens.surface_glass.a.max(0.90),
                ..tokens.surface_glass
            }
        };
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 0.75,
                top: 0.75,
                right: st.w_dip - 0.75,
                bottom: st.h_dip - 0.75,
            },
            radiusX: tokens.radii.card,
            radiusY: tokens.radii.card,
        };
        if let Ok(bg_b) = surface.get_or_create_brush(bg_col) {
            ctx.FillRoundedRectangle(&rr, &bg_b);
        }
        if let Ok(bd_b) = surface.get_or_create_brush(tokens.border) {
            ctx.DrawRoundedRectangle(&rr, &bd_b, 1.0, None);
        }
        // Subtle specular top rim highlight (macOS liquid glass edge).
        if let Ok(spec_b) = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: if tokens.dark { 0.14 } else { 0.45 },
        }) {
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: rr.rect.left + tokens.radii.card,
                    y: rr.rect.top + 0.5,
                },
                D2D_POINT_2F {
                    x: rr.rect.right - tokens.radii.card,
                    y: rr.rect.top + 0.5,
                },
                &spec_b,
                0.85,
                None,
            );
        }
        // Accent status dot.
        let dot_x = if st.rtl { st.w_dip - 18.0 } else { 18.0 };
        let dot_y = st.h_dip * 0.5;
        if let Ok(acc_b) = surface.get_or_create_brush(tokens.accent) {
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: dot_x, y: dot_y },
                    radiusX: 4.5,
                    radiusY: 4.5,
                },
                &acc_b,
            );
        }
        // Title text.
        let text_r = if st.rtl {
            D2D_RECT_F {
                left: st.btn_rect.right + 10.0,
                top: 10.0,
                right: st.w_dip - 32.0,
                bottom: st.h_dip - 10.0,
            }
        } else {
            D2D_RECT_F {
                left: 32.0,
                top: 10.0,
                right: st.btn_rect.left - 10.0,
                bottom: st.h_dip - 10.0,
            }
        };
        if let (Ok(font), Ok(txt_b)) = (
            surface.create_font_ex(
                tokens.typography.body,
                FontWeight::SemiBold,
                TextAlign::Leading,
                st.rtl,
            ),
            surface.get_or_create_brush(tokens.text),
        ) {
            let tw: Vec<u16> = st.title.encode_utf16().collect();
            ctx.DrawText(
                &tw,
                &font,
                &text_r,
                &txt_b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
        // Primary action button.
        let btn_state = ControlState {
            hovered: st.hover_btn || st.hover_card,
            ..ControlState::default()
        };
        draw_button(
            surface,
            st.btn_rect,
            &st.action_label,
            ButtonVariant::Primary,
            btn_state,
            tokens,
            1.0,
            st.rtl,
        );
        // Close × icon.
        let cx = (st.close_rect.left + st.close_rect.right) * 0.5;
        let cy = (st.close_rect.top + st.close_rect.bottom) * 0.5;
        if st.hover_close {
            if let Ok(hb) = surface.get_or_create_brush(tokens.surface_hover) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy },
                        radiusX: 10.0,
                        radiusY: 10.0,
                    },
                    &hb,
                );
            }
        }
        if let Ok(xb) = surface.get_or_create_brush(if st.hover_close {
            tokens.text
        } else {
            tokens.text_secondary
        }) {
            let d = 3.5;
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: cx - d,
                    y: cy - d,
                },
                D2D_POINT_2F {
                    x: cx + d,
                    y: cy + d,
                },
                &xb,
                1.25,
                None,
            );
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: cx + d,
                    y: cy - d,
                },
                D2D_POINT_2F {
                    x: cx - d,
                    y: cy + d,
                },
                &xb,
                1.25,
                None,
            );
        }
    }
    let _ = frame.finish(surface);
}

fn hide_update_toast(fire_action: bool) {
    let mut cb: Option<Box<dyn FnOnce()>> = None;
    let mut hwnd_to_hide = HWND::default();
    UPD_TOAST.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                hwnd_to_hide = st.hwnd;
                st.hover_btn = false;
                st.hover_close = false;
                st.hover_card = false;
                st.tracking_mouse = false;
                st.surface = None;
                let taken = st.on_action.take();
                if fire_action {
                    cb = taken;
                }
            }
        }
    });
    if !hwnd_to_hide.0.is_null() {
        unsafe {
            let _ = KillTimer(hwnd_to_hide, TIMER_UPDATE_TOAST_HIDE);
            let _ = ShowWindow(hwnd_to_hide, SW_HIDE);
        }
    }
    glass_gfx::trim_gpu_memory();
    if let Some(f) = cb {
        f();
    }
}

unsafe extern "system" fn update_toast_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        match msg {
            WM_TIMER if wparam.0 == TIMER_UPDATE_TOAST_HIDE => {
                hide_update_toast(false);
                LRESULT(0)
            }
            WM_SETCURSOR => {
                if let Ok(cur) = LoadCursorW(None, IDC_HAND) {
                    let _ = SetCursor(cur);
                }
                LRESULT(1)
            }
            WM_MOUSEMOVE => {
                UPD_TOAST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if !st.tracking_mouse {
                                let mut tme = TRACKMOUSEEVENT {
                                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                    dwFlags: TME_LEAVE,
                                    hwndTrack: hwnd,
                                    dwHoverTime: 0,
                                };
                                let _ = TrackMouseEvent(&mut tme);
                                st.tracking_mouse = true;
                                // Pause auto-dismiss while the user hovers over the update banner.
                                let _ = KillTimer(hwnd, TIMER_UPDATE_TOAST_HIDE);
                            }
                            let x = ((lparam.0 & 0xFFFF) as i16) as f32 * 96.0 / st.dpi;
                            let y = (((lparam.0 >> 16) & 0xFFFF) as i16) as f32 * 96.0 / st.dpi;
                            let nh_close = rect_contains(st.close_rect, x, y);
                            let nh_btn = !nh_close && rect_contains(st.btn_rect, x, y);
                            let nh_card = !nh_close;
                            if nh_close != st.hover_close
                                || nh_btn != st.hover_btn
                                || nh_card != st.hover_card
                            {
                                st.hover_close = nh_close;
                                st.hover_btn = nh_btn;
                                st.hover_card = nh_card;
                                render_update_toast(st);
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                UPD_TOAST.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.tracking_mouse = false;
                            st.hover_close = false;
                            st.hover_btn = false;
                            st.hover_card = false;
                            render_update_toast(st);
                            let _ = SetTimer(hwnd, TIMER_UPDATE_TOAST_HIDE, 4_000, None);
                        }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let hit_close = UPD_TOAST.with(|cell| {
                    cell.try_borrow()
                        .ok()
                        .and_then(|g| {
                            g.as_ref().map(|st| {
                                let x = ((lparam.0 & 0xFFFF) as i16) as f32 * 96.0 / st.dpi;
                                let y = (((lparam.0 >> 16) & 0xFFFF) as i16) as f32 * 96.0 / st.dpi;
                                rect_contains(st.close_rect, x, y)
                            })
                        })
                        .unwrap_or(false)
                });
                hide_update_toast(!hit_close);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

/// Shows a clickable, hover-pausing macOS-style update notification banner in the top-right
/// (top-left in RTL) corner of the primary monitor. Clicking the banner invokes `on_action`.
/// Releases its GPU surface immediately on hide/dismiss for zero idle footprint.
pub fn show_update_toast_themed(
    title: &str,
    action_label: &str,
    theme: &ThemeConfig,
    rtl: bool,
    on_action: Box<dyn FnOnce()>,
) {
    let tokens = DesignTokens::from_theme(theme);
    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        UPD_TOAST_REG.with(|r| {
            if !*r.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(update_toast_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
                    lpszClassName: w!("GlassShellUpdateToast"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *r.borrow_mut() = true;
            }
        });

        let mon = monitor_from_point(POINT { x: 0, y: 0 });
        let dpi = mon.dpi;
        let h_dip = 54.0_f32;

        UPD_TOAST.with(|cell| {
            let Ok(mut guard) = cell.try_borrow_mut() else {
                return;
            };
            if guard.is_none() {
                if let Ok(hwnd) = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                    w!("GlassShellUpdateToast"),
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    360,
                    54,
                    HWND::default(),
                    HMENU::default(),
                    hinstance,
                    None,
                ) {
                    if let Ok(surface) = GfxSurface::new(hwnd, 360, 54, dpi) {
                        *guard = Some(UpdateToastState {
                            hwnd,
                            surface: Some(surface),
                            dpi,
                            w_dip: 360.0,
                            h_dip,
                            title: String::new(),
                            action_label: String::new(),
                            tokens,
                            rtl,
                            btn_rect: D2D_RECT_F::default(),
                            close_rect: D2D_RECT_F::default(),
                            hover_btn: false,
                            hover_close: false,
                            hover_card: false,
                            tracking_mouse: false,
                            on_action: None,
                        });
                    } else {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }
            let Some(st) = guard.as_mut() else {
                return;
            };
            st.dpi = dpi;
            if st.surface.is_none() {
                let Ok(s) = GfxSurface::new(st.hwnd, 360, 54, dpi) else {
                    return;
                };
                st.surface = Some(s);
            }
            let (title_w, btn_w) = if let Some(ref surface) = st.surface {
                let tw = surface
                    .create_font_ex(
                        tokens.typography.body,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        rtl,
                    )
                    .map(|f| surface.measure_text_width(title, &f))
                    .unwrap_or_else(|_| title.chars().count() as f32 * 7.5);
                let bw = surface
                    .create_font_ex(
                        tokens.typography.secondary,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                    )
                    .map(|f| surface.measure_text_width(action_label, &f))
                    .unwrap_or_else(|_| action_label.chars().count() as f32 * 7.0);
                (tw, (bw + 24.0).clamp(76.0, 148.0))
            } else {
                (180.0, 92.0)
            };
            let w_dip = (title_w + btn_w + 88.0).clamp(290.0, 460.0);
            st.w_dip = w_dip;
            st.h_dip = h_dip;
            st.title = title.to_string();
            st.action_label = action_label.to_string();
            st.tokens = tokens;
            st.rtl = rtl;
            st.hover_btn = false;
            st.hover_close = false;
            st.hover_card = false;
            st.tracking_mouse = false;
            st.on_action = Some(on_action);

            let btn_h = 28.0_f32;
            let btn_y = (h_dip - btn_h) * 0.5;
            if rtl {
                st.close_rect = D2D_RECT_F {
                    left: 8.0,
                    top: (h_dip - 22.0) * 0.5,
                    right: 30.0,
                    bottom: (h_dip + 22.0) * 0.5,
                };
                st.btn_rect = D2D_RECT_F {
                    left: 34.0,
                    top: btn_y,
                    right: 34.0 + btn_w,
                    bottom: btn_y + btn_h,
                };
            } else {
                st.close_rect = D2D_RECT_F {
                    left: w_dip - 30.0,
                    top: (h_dip - 22.0) * 0.5,
                    right: w_dip - 8.0,
                    bottom: (h_dip + 22.0) * 0.5,
                };
                st.btn_rect = D2D_RECT_F {
                    left: w_dip - 34.0 - btn_w,
                    top: btn_y,
                    right: w_dip - 34.0,
                    bottom: btn_y + btn_h,
                };
            }

            let w_px = (w_dip * dpi / 96.0).round() as i32;
            let h_px = (h_dip * dpi / 96.0).round() as i32;
            let margin_px = (14.0 * dpi / 96.0).round() as i32;
            let x_px = if rtl {
                mon.work_rect.left + margin_px
            } else {
                (mon.work_rect.right - w_px - margin_px).max(mon.work_rect.left + 8)
            };
            let y_px = mon.work_rect.top + margin_px;

            let _ = SetWindowPos(
                st.hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            if let Some(ref mut surface) = st.surface {
                let _ = surface.resize(w_px.max(1) as u32, h_px.max(1) as u32, dpi);
            }
            render_update_toast(st);
            let _ = SetTimer(st.hwnd, TIMER_UPDATE_TOAST_HIDE, 9_000, None);
        });
    }
}
