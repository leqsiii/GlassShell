//! Unified macOS-style Liquid Glass notification banner stack.
//!
//! - Uses `draw_glass_surface(..., GlassSurfaceLevel::Floating, ...)` and `tokens.radii.popover`
//!   so banners automatically match the ecosystem corner radius and dark/light/Energy-Saver states.
//! - Anchors cleanly to `TopRight` (default macOS, below TopBar) or `BottomCenter` (above Dock)
//!   on the active monitor's `work_rect` and DPI.
//! - Zero idle footprint: releases its `GfxSurface` and trims GPU memory as soon as the last
//!   banner dismisses.

use glass_core::{NotificationBannerPosition, ThemeConfig};
use glass_gfx::{
    color_with_alpha, draw_glass_surface, monitor_from_cursor, DesignTokens, FontWeight,
    GlassSurfaceLevel, GfxSurface, TextAlign,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, LoadCursorW, RegisterClassExW,
    SetTimer, SetWindowPos, ShowWindow, HMENU, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_TIMER, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const TIMER_BANNER_TICK: usize = 519;
const MAX_VISIBLE_BANNERS: usize = 3;
const BANNER_W_DIP: f32 = 340.0;
const BANNER_H_DIP: f32 = 76.0;
const BANNER_GAP_DIP: f32 = 8.0;
const BANNER_MARGIN_DIP: f32 = 12.0;
const BANNER_TTL: Duration = Duration::from_millis(5_500);

#[derive(Debug, Clone)]
pub struct BannerItem {
    pub id: u32,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub expires_at: Instant,
}

struct BannerHost {
    hwnd: HWND,
    surface: Option<GfxSurface>,
    dpi: f32,
    w_dip: f32,
    h_dip: f32,
    items: VecDeque<BannerItem>,
    position: NotificationBannerPosition,
    tokens: DesignTokens,
    rtl: bool,
    hovered_idx: Option<usize>,
    hover_close_idx: Option<usize>,
    tracking_mouse: bool,
}

thread_local! {
    static BANNER_HOST: RefCell<Option<BannerHost>> = const { RefCell::new(None) };
    static BANNER_REG: RefCell<bool> = const { RefCell::new(false) };
    static BANNER_ON_CLICK: RefCell<Option<Arc<dyn Fn(u32) + Send + Sync>>> = const { RefCell::new(None) };
    static BANNER_ON_DISMISS: RefCell<Option<Arc<dyn Fn(u32) + Send + Sync>>> = const { RefCell::new(None) };
}

fn card_rect(idx: usize) -> D2D_RECT_F {
    let top = idx as f32 * (BANNER_H_DIP + BANNER_GAP_DIP);
    D2D_RECT_F {
        left: 0.5,
        top: top + 0.5,
        right: BANNER_W_DIP - 0.5,
        bottom: top + BANNER_H_DIP - 0.5,
    }
}

fn close_rect(card: D2D_RECT_F, rtl: bool) -> D2D_RECT_F {
    let sz = 20.0;
    let left = if rtl {
        card.left + 8.0
    } else {
        card.right - sz - 8.0
    };
    D2D_RECT_F {
        left,
        top: card.top + 8.0,
        right: left + sz,
        bottom: card.top + 8.0 + sz,
    }
}

fn point_in(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn render_banners(st: &BannerHost) {
    let Some(ref surface) = st.surface else {
        return;
    };
    let ctx = &surface.d2d_ctx;
    let t = &st.tokens;
    let frame = surface.begin_frame_guard();

    unsafe {
        ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        let app_font = surface.create_font_ex(
            t.typography.caption,
            FontWeight::SemiBold,
            TextAlign::Leading,
            st.rtl,
        );
        let title_font = surface.create_font_ex(
            t.typography.body,
            FontWeight::SemiBold,
            TextAlign::Leading,
            st.rtl,
        );
        let body_font = surface.create_font_ex(
            t.typography.secondary,
            FontWeight::Regular,
            TextAlign::Leading,
            st.rtl,
        );

        for (i, item) in st.items.iter().take(MAX_VISIBLE_BANNERS).enumerate() {
            let r = card_rect(i);
            draw_glass_surface(
                surface,
                r,
                t.radii.popover,
                GlassSurfaceLevel::Floating,
                t,
                1.0,
            );

            // Subtle accent indicator dot
            let dot_x = if st.rtl { r.right - 16.0 } else { r.left + 16.0 };
            let dot_y = r.top + 19.0;
            if let Ok(ab) = surface.get_or_create_brush(t.accent) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: dot_x, y: dot_y },
                        radiusX: 3.5,
                        radiusY: 3.5,
                    },
                    &ab,
                );
            }

            let text_left = if st.rtl { r.left + 32.0 } else { r.left + 26.0 };
            let text_right = if st.rtl { r.right - 26.0 } else { r.right - 32.0 };
            if let (Ok(ref af), Ok(sb)) = (&app_font, surface.get_or_create_brush(t.text_secondary))
            {
                let w: Vec<u16> = item.app_name.encode_utf16().collect();
                ctx.DrawText(
                    &w,
                    af,
                    &D2D_RECT_F {
                        left: text_left,
                        top: r.top + 10.0,
                        right: text_right,
                        bottom: r.top + 26.0,
                    },
                    &sb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            if let (Ok(ref tf), Ok(tb)) = (&title_font, surface.get_or_create_brush(t.text)) {
                let w: Vec<u16> = item.title.encode_utf16().collect();
                ctx.DrawText(
                    &w,
                    tf,
                    &D2D_RECT_F {
                        left: if st.rtl { r.left + 14.0 } else { r.left + 14.0 },
                        top: r.top + 28.0,
                        right: r.right - 14.0,
                        bottom: r.top + 48.0,
                    },
                    &tb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            if !item.body.is_empty() {
                if let (Ok(ref bf), Ok(sb)) =
                    (&body_font, surface.get_or_create_brush(t.text_secondary))
                {
                    let w: Vec<u16> = item.body.encode_utf16().collect();
                    ctx.DrawText(
                        &w,
                        bf,
                        &D2D_RECT_F {
                            left: r.left + 14.0,
                            top: r.top + 48.0,
                            right: r.right - 14.0,
                            bottom: r.bottom - 8.0,
                        },
                        &sb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }

            // Close button (shown when hovered or hovering close)
            if st.hovered_idx == Some(i) || st.hover_close_idx == Some(i) {
                let cr = close_rect(r, st.rtl);
                let cx = (cr.left + cr.right) * 0.5;
                let cy = (cr.top + cr.bottom) * 0.5;
                if let Ok(hb) = surface.get_or_create_brush(if st.hover_close_idx == Some(i) {
                    color_with_alpha(t.surface_hover, 0.95)
                } else {
                    color_with_alpha(t.pill_glass_bg, 0.78)
                }) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: 9.0,
                            radiusY: 9.0,
                        },
                        &hb,
                    );
                }
                if let Ok(xb) = surface.get_or_create_brush(D2D1_COLOR_F {
                    a: 0.92,
                    ..if st.hover_close_idx == Some(i) {
                        t.text
                    } else {
                        t.text_secondary
                    }
                }) {
                    let d = 3.2;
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
                        1.4,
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
                        1.4,
                        None,
                    );
                }
            }
        }
    }

    let _ = frame.finish_immediate(surface);
}

fn layout_and_show(st: &mut BannerHost) {
    let count = st.items.len().min(MAX_VISIBLE_BANNERS);
    if count == 0 {
        unsafe {
            let _ = KillTimer(st.hwnd, TIMER_BANNER_TICK);
            let _ = ShowWindow(st.hwnd, SW_HIDE);
        }
        st.surface = None;
        st.hovered_idx = None;
        st.hover_close_idx = None;
        glass_gfx::trim_gpu_memory();
        return;
    }

    let mon = monitor_from_cursor();
    let dpi = mon.dpi.max(96.0);
    st.dpi = dpi;
    st.w_dip = BANNER_W_DIP;
    st.h_dip = count as f32 * BANNER_H_DIP + (count.saturating_sub(1)) as f32 * BANNER_GAP_DIP;

    let scale = dpi / 96.0;
    let w_px = (st.w_dip * scale).round().max(1.0) as i32;
    let h_px = (st.h_dip * scale).round().max(1.0) as i32;
    let m_px = (BANNER_MARGIN_DIP * scale).round() as i32;
    let work = mon.work_rect;
    let extra_top_px = if work.top <= mon.rect.top + 2 {
        (crate::glass_island::glass_island_top_clearance() * scale).round() as i32
    } else {
        0
    };
    let (x_px, y_px) = match st.position {
        NotificationBannerPosition::TopRight => (
            (work.right - w_px - m_px).max(work.left),
            work.top + m_px + extra_top_px,
        ),
        NotificationBannerPosition::TopCenter => (
            work.left + (work.right - work.left - w_px) / 2,
            work.top + m_px + extra_top_px,
        ),
        NotificationBannerPosition::BottomCenter => (
            work.left + (work.right - work.left - w_px) / 2,
            (work.bottom - h_px - m_px - (72.0 * scale).round() as i32).max(work.top),
        ),
    };

    if st.surface.is_none() {
        st.surface = GfxSurface::new(st.hwnd, w_px as u32, h_px as u32, dpi).ok();
    } else if let Some(ref mut s) = st.surface {
        let _ = s.resize(w_px as u32, h_px as u32, dpi);
    }

    unsafe {
        let _ = SetWindowPos(
            st.hwnd,
            HWND_TOPMOST,
            x_px,
            y_px,
            w_px,
            h_px,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let _ = ShowWindow(st.hwnd, SW_SHOWNOACTIVATE);
        let _ = SetTimer(st.hwnd, TIMER_BANNER_TICK, 500, None);
    }
    render_banners(st);
}

unsafe extern "system" fn banner_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        match msg {
            WM_TIMER if wparam.0 == TIMER_BANNER_TICK => {
                BANNER_HOST.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if st.hovered_idx.is_none() {
                                let now = Instant::now();
                                let before = st.items.len();
                                st.items.retain(|it| it.expires_at > now);
                                if st.items.len() != before {
                                    layout_and_show(st);
                                }
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let px = (lparam.0 & 0xFFFF) as i16 as f32;
                let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                BANNER_HOST.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if !st.tracking_mouse {
                                let mut tme = TRACKMOUSEEVENT {
                                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                    dwFlags: TME_LEAVE,
                                    hwndTrack: hwnd,
                                    dwHoverTime: 0,
                                };
                                let _ = TrackMouseEvent(&mut tme);
                                st.tracking_mouse = true;
                            }
                            let scale = (st.dpi / 96.0).max(1.0);
                            let x = px / scale;
                            let y = py / scale;
                            let mut next_h = None;
                            let mut next_c = None;
                            for i in 0..st.items.len().min(MAX_VISIBLE_BANNERS) {
                                let r = card_rect(i);
                                if point_in(r, x, y) {
                                    next_h = Some(i);
                                    if point_in(close_rect(r, st.rtl), x, y) {
                                        next_c = Some(i);
                                    }
                                    break;
                                }
                            }
                            if next_h != st.hovered_idx || next_c != st.hover_close_idx {
                                st.hovered_idx = next_h;
                                st.hover_close_idx = next_c;
                                render_banners(st);
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                BANNER_HOST.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.tracking_mouse = false;
                            if st.hovered_idx.is_some() || st.hover_close_idx.is_some() {
                                st.hovered_idx = None;
                                st.hover_close_idx = None;
                                render_banners(st);
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let px = (lparam.0 & 0xFFFF) as i16 as f32;
                let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                let mut pending_cb: Option<(bool, u32)> = None;
                BANNER_HOST.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let scale = (st.dpi / 96.0).max(1.0);
                            let x = px / scale;
                            let y = py / scale;
                            for i in 0..st.items.len().min(MAX_VISIBLE_BANNERS) {
                                let r = card_rect(i);
                                if point_in(r, x, y) {
                                    let is_close = point_in(close_rect(r, st.rtl), x, y);
                                    if let Some(removed) = st.items.remove(i) {
                                        pending_cb = Some((is_close, removed.id));
                                    }
                                    layout_and_show(st);
                                    break;
                                }
                            }
                        }
                    }
                });
                if let Some((is_close, clicked_id)) = pending_cb {
                    let cb = if is_close {
                        BANNER_ON_DISMISS.with(|c| c.try_borrow().ok().and_then(|g| g.clone()))
                    } else {
                        BANNER_ON_CLICK.with(|c| c.try_borrow().ok().and_then(|g| g.clone()))
                    };
                    if let Some(f) = cb {
                        f(clicked_id);
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

pub fn set_notification_banner_callbacks(
    on_click: Box<dyn Fn(u32) + Send + Sync>,
    on_dismiss: Box<dyn Fn(u32) + Send + Sync>,
) {
    BANNER_ON_CLICK.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            *g = Some(Arc::from(on_click));
        }
    });
    BANNER_ON_DISMISS.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            *g = Some(Arc::from(on_dismiss));
        }
    });
}

/// Pushes a notification card into the Liquid Glass banner stack.
pub fn show_notification_banner(
    id: u32,
    app_name: &str,
    title: &str,
    body: &str,
    position: NotificationBannerPosition,
    theme: &ThemeConfig,
    rtl: bool,
) {
    let tokens = DesignTokens::from_theme(theme);
    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        BANNER_REG.with(|r| {
            if !*r.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(banner_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellNotifBanner"),
                    ..Default::default()
                };
                if RegisterClassExW(&wc) != 0 {
                    *r.borrow_mut() = true;
                }
            }
        });

        BANNER_HOST.with(|cell| {
            let Ok(mut g) = cell.try_borrow_mut() else {
                return;
            };
            if g.is_none() {
                let Ok(hwnd) = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE
                        | WS_EX_TOPMOST,
                    w!("GlassShellNotifBanner"),
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    100,
                    60,
                    HWND::default(),
                    HMENU::default(),
                    hinstance,
                    None,
                ) else {
                    return;
                };
                *g = Some(BannerHost {
                    hwnd,
                    surface: None,
                    dpi: 96.0,
                    w_dip: BANNER_W_DIP,
                    h_dip: BANNER_H_DIP,
                    items: VecDeque::new(),
                    position,
                    tokens,
                    rtl,
                    hovered_idx: None,
                    hover_close_idx: None,
                    tracking_mouse: false,
                });
            }
            if let Some(st) = g.as_mut() {
                st.position = position;
                st.tokens = tokens;
                st.rtl = rtl;
                st.items.retain(|it| it.id != id);
                st.items.push_front(BannerItem {
                    id,
                    app_name: app_name.to_string(),
                    title: title.to_string(),
                    body: body.to_string(),
                    expires_at: Instant::now() + BANNER_TTL,
                });
                while st.items.len() > MAX_VISIBLE_BANNERS {
                    st.items.pop_back();
                }
                layout_and_show(st);
            }
        });
    }
}

/// Drops the banner HWND and GPU surface cleanly on shutdown.
pub fn destroy_notification_banners() {
    BANNER_HOST.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(mut st) = g.take() {
                unsafe {
                    let _ = KillTimer(st.hwnd, TIMER_BANNER_TICK);
                }
                st.surface = None;
                unsafe {
                    if !st.hwnd.0.is_null() {
                        let _ = DestroyWindow(st.hwnd);
                    }
                }
            }
        }
    });
}
