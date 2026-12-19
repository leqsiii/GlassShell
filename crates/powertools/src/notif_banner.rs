//! Unified macOS-style Liquid Glass notification banner stack.
//!
//! - Uses Win11 `RoundedBlurBackdrop` (single card) and `GlassBackdropWindow` (stacked cards /
//!   Win10 per-card rounded `HRGN` union) + `draw_glass_surface(..., GlassSurfaceLevel::Floating)`
//!   with shadow padding and `tokens.radii.popover`.
//! - Anchors cleanly to `TopRight` (mirrored to `TopLeft` in RTL), `TopCenter`, or `BottomCenter`
//!   (with Dock clearance) clamped strictly inside the locked active monitor's `work_rect`.
//! - Zero idle footprint: uses an exact one-shot timer to earliest expiry (killed while hovered),
//!   hides & drops `GfxSurface` + trims GPU memory on dismiss or fullscreen games.

use glass_core::{NotificationBannerPosition, Spring, ThemeConfig};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, dpi_from_wm_dpichanged, draw_glass_surface,
    is_windows_11_or_newer, monitor_from_cursor, DesignTokens, FontWeight, GfxSurface,
    GlassBackdropWindow, GlassSurfaceLevel, MonitorBounds, PopupAlignX, PopupAlignY,
    RoundedBlurBackdrop, TextAlign,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::Graphics::Gdi::{CombineRgn, CreateRoundRectRgn, DeleteObject, HRGN, RGN_OR};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IsWindow, KillTimer, LoadCursorW,
    RegisterClassExW, SetTimer, SetWindowPos, ShowWindow, HMENU, HWND_TOPMOST, IDC_ARROW,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WM_DPICHANGED, WM_LBUTTONDOWN,
    WM_MOUSEMOVE, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const TIMER_BANNER_TICK: usize = 519;
const TIMER_BANNER_ANIM: usize = 520;
const MAX_VISIBLE_BANNERS: usize = 3;
const BANNER_W_DIP: f32 = 340.0;
const BASE_BANNER_H_DIP: f32 = 76.0;
const BANNER_GAP_DIP: f32 = 8.0;
const BANNER_MARGIN_DIP: f32 = 12.0;
const SHADOW_PAD_X: f32 = 2.0;
const SHADOW_PAD_TOP: f32 = 2.0;
const SHADOW_PAD_BOT: f32 = 4.0;
const BANNER_TTL: Duration = Duration::from_millis(5_500);
const HOVER_LEAVE_GRACE: Duration = Duration::from_millis(900);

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
    comp_blur: Option<RoundedBlurBackdrop>,
    backdrop: Option<GlassBackdropWindow>,
    surface: Option<GfxSurface>,
    locked_monitor: Option<MonitorBounds>,
    dpi: f32,
    w_dip: f32,
    h_dip: f32,
    items: VecDeque<BannerItem>,
    position: NotificationBannerPosition,
    tokens: DesignTokens,
    rtl: bool,
    fullscreen_hidden: bool,
    hovered_idx: Option<usize>,
    hover_close_idx: Option<usize>,
    tracking_mouse: bool,
    anim: Spring,
    last_anim_frame: Instant,
    anim_active: bool,
}

thread_local! {
    static BANNER_HOST: RefCell<Option<BannerHost>> = const { RefCell::new(None) };
    static BANNER_REG: RefCell<bool> = const { RefCell::new(false) };
    static BANNER_ON_CLICK: RefCell<Option<Arc<dyn Fn(u32) + Send + Sync>>> = const { RefCell::new(None) };
    static BANNER_ON_DISMISS: RefCell<Option<Arc<dyn Fn(u32) + Send + Sync>>> = const { RefCell::new(None) };
}

fn card_h_dip(tokens: &DesignTokens) -> f32 {
    (BASE_BANNER_H_DIP * tokens.text_scale.clamp(0.92, 1.25)).round()
}

fn card_rect(idx: usize, ch: f32) -> D2D_RECT_F {
    let top = SHADOW_PAD_TOP + idx as f32 * (ch + BANNER_GAP_DIP);
    D2D_RECT_F {
        left: SHADOW_PAD_X,
        top,
        right: SHADOW_PAD_X + BANNER_W_DIP,
        bottom: top + ch,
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

fn schedule_next_expiry_timer(st: &BannerHost) {
    unsafe {
        if st.items.is_empty() || st.hovered_idx.is_some() || st.fullscreen_hidden {
            let _ = KillTimer(st.hwnd, TIMER_BANNER_TICK);
            return;
        }
        let now = Instant::now();
        let earliest = st
            .items
            .iter()
            .take(MAX_VISIBLE_BANNERS)
            .map(|it| it.expires_at)
            .min();
        if let Some(at) = earliest {
            let rem = at.saturating_duration_since(now).as_millis() as u32;
            let _ = SetTimer(st.hwnd, TIMER_BANNER_TICK, rem.clamp(40, 30_000), None);
        } else {
            let _ = KillTimer(st.hwnd, TIMER_BANNER_TICK);
        }
    }
}

fn render_banners(st: &mut BannerHost) {
    let Some(ref surface) = st.surface else {
        return;
    };
    let ctx = &surface.d2d_ctx;
    let t = &st.tokens;
    let ch = card_h_dip(t);
    let ts = t.text_scale.clamp(0.90, 1.25);
    let round_stroke = surface.round_stroke_style();
    let frame = surface.begin_frame_guard();
    let a = st.anim.value.clamp(0.0, 1.0);
    let full_bounds = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: st.w_dip,
        bottom: st.h_dip,
    };
    let is_bottom = matches!(
        st.position,
        NotificationBannerPosition::BottomRight
            | NotificationBannerPosition::BottomLeft
            | NotificationBannerPosition::BottomCenter
    );
    let _opacity_layer = surface.push_opacity_layer(a, full_bounds);
    struct TransformReset<'a>(
        &'a windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
        bool,
    );
    impl Drop for TransformReset<'_> {
        fn drop(&mut self) {
            if self.1 {
                // SAFETY: `self.0` is the active D2D device context inside `begin_frame_guard`.
                unsafe {
                    self.0.SetTransform(&Matrix3x2::identity());
                }
            }
        }
    }
    let scale_anim = if t.motion.enabled && (1.0 - a).abs() > 0.002 {
        0.97 + 0.03 * a
    } else {
        1.0
    };
    let dy_anim = if t.motion.enabled && (1.0 - a).abs() > 0.002 {
        (1.0 - a) * if is_bottom { 12.0 } else { -12.0 }
    } else {
        0.0
    };
    let need_xf = (scale_anim - 1.0).abs() > 0.0005 || dy_anim.abs() > 0.05;
    let _xf_reset = TransformReset(ctx, need_xf);

    unsafe {
        if need_xf {
            let cx = st.w_dip * 0.5;
            let cy = st.h_dip * 0.5;
            let s_xf = Matrix3x2 {
                M11: scale_anim,
                M12: 0.0,
                M21: 0.0,
                M22: scale_anim,
                M31: 0.0,
                M32: 0.0,
            };
            let xf =
                Matrix3x2::translation(-cx, -cy) * s_xf * Matrix3x2::translation(cx, cy + dy_anim);
            ctx.SetTransform(&xf);
        }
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
            let r = card_rect(i, ch);
            draw_glass_surface(
                surface,
                r,
                t.radii.popover,
                GlassSurfaceLevel::Floating,
                t,
                1.0,
            );

            // Subtle accent indicator dot
            let dot_x = if st.rtl {
                r.right - 16.0
            } else {
                r.left + 16.0
            };
            let dot_y = r.top + (18.0 * ts).min(22.0);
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
            let text_right = if st.rtl {
                r.right - 26.0
            } else {
                r.right - 32.0
            };
            let app_top = r.top + 9.0;
            let app_bot = app_top + (16.0 * ts).round();
            let title_top = app_bot + 2.0;
            let title_bot = title_top + (19.0 * ts).round();
            let body_top = title_bot + 1.0;

            if let (Ok(ref af), Ok(sb)) = (&app_font, surface.get_or_create_brush(t.text_secondary))
            {
                let w: Vec<u16> = item.app_name.encode_utf16().collect();
                ctx.DrawText(
                    &w,
                    af,
                    &D2D_RECT_F {
                        left: text_left,
                        top: app_top,
                        right: text_right,
                        bottom: app_bot,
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
                        left: r.left + 14.0,
                        top: title_top,
                        right: r.right - 14.0,
                        bottom: title_bot,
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
                            top: body_top,
                            right: r.right - 14.0,
                            bottom: r.bottom - 7.0,
                        },
                        &sb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }

            // Close button (shown when hovered)
            if st.hovered_idx == Some(i) || st.hover_close_idx == Some(i) {
                let cr = close_rect(r, st.rtl);
                let cx = (cr.left + cr.right) * 0.5;
                let cy = (cr.top + cr.bottom) * 0.5;
                let close_fill = if st.hover_close_idx == Some(i) {
                    t.control_pressed
                } else {
                    t.pill_glass_bg
                };
                if let Ok(hb) = surface.get_or_create_brush(close_fill) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: 9.0,
                            radiusY: 9.0,
                        },
                        &hb,
                    );
                }
                let x_col = color_with_alpha(
                    if st.hover_close_idx == Some(i) {
                        t.text
                    } else {
                        t.text_secondary
                    },
                    0.94,
                );
                if let Ok(xb) = surface.get_or_create_brush(x_col) {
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
                        round_stroke,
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
                        round_stroke,
                    );
                }
            }
        }
    }

    drop(_xf_reset);
    drop(_opacity_layer);
    if let Err(e) = frame.finish_immediate(surface) {
        if let Some(ref mut s) = st.surface {
            let _ = s.recover_after_error(st.hwnd, e.code().0);
        }
    }
}

fn hide_and_release_banners(st: &mut BannerHost) {
    unsafe {
        let _ = KillTimer(st.hwnd, TIMER_BANNER_TICK);
        let _ = KillTimer(st.hwnd, TIMER_BANNER_ANIM);
        let _ = ShowWindow(st.hwnd, SW_HIDE);
    }
    st.anim_active = false;
    st.anim.snap(0.0);
    if let Some(ref mut cb) = st.comp_blur {
        cb.set_visible(false);
    }
    if let Some(ref mut bd) = st.backdrop {
        bd.hide();
    }
    st.hovered_idx = None;
    st.hover_close_idx = None;
    st.tracking_mouse = false;
    st.locked_monitor = None;
    crate::layout_indicator::report_banner_obstacle(
        crate::layout_indicator::BannerObstacleSource::NotificationBanner,
        None,
    );
    if st.surface.take().is_some() {
        glass_gfx::trim_gpu_memory();
    }
}

fn build_stacked_cards_rgn(count: usize, ch: f32, rad_dip: f32, scale: f32) -> Option<HRGN> {
    if count == 0 {
        return None;
    }
    let rad2 = ((rad_dip * scale).round() as i32 * 2).max(2);
    unsafe {
        let mut combined: Option<HRGN> = None;
        for i in 0..count {
            let r = card_rect(i, ch);
            let cr = CreateRoundRectRgn(
                (r.left * scale).round() as i32,
                (r.top * scale).round() as i32,
                (r.right * scale).round() as i32 + 1,
                (r.bottom * scale).round() as i32 + 1,
                rad2,
                rad2,
            );
            if cr.is_invalid() {
                continue;
            }
            if let Some(acc) = combined {
                let _ = CombineRgn(acc, acc, cr, RGN_OR);
                let _ = DeleteObject(cr);
            } else {
                combined = Some(cr);
            }
        }
        combined
    }
}

fn layout_and_show(st: &mut BannerHost) {
    let count = st.items.len().min(MAX_VISIBLE_BANNERS);
    if count == 0 || st.fullscreen_hidden {
        hide_and_release_banners(st);
        return;
    }

    // Lock the banner stack's monitor while visible so moving the cursor to another display
    // never teleports already-visible banners mid-read.
    let mon = *st.locked_monitor.get_or_insert_with(monitor_from_cursor);
    let dpi = mon.dpi.max(96.0);
    st.dpi = dpi;
    let ch = card_h_dip(&st.tokens);
    st.w_dip = BANNER_W_DIP + SHADOW_PAD_X * 2.0;
    st.h_dip = SHADOW_PAD_TOP
        + SHADOW_PAD_BOT
        + count as f32 * ch
        + (count.saturating_sub(1)) as f32 * BANNER_GAP_DIP;

    let scale = dpi / 96.0;
    let w_px = (st.w_dip * scale).round().max(16.0) as i32;
    let h_px = (st.h_dip * scale).round().max(16.0) as i32;
    let m_px = (BANNER_MARGIN_DIP * scale).round() as i32;
    let work = mon.work_rect;
    let extra_top_px = if work.top <= mon.rect.top + 2 {
        (crate::glass_island::glass_island_top_clearance() * scale).round() as i32
    } else {
        0
    };
    let (raw_x, raw_y, align_x, align_y) = match st.position {
        NotificationBannerPosition::TopRight => {
            let y = work.top + m_px + extra_top_px;
            if st.rtl {
                (
                    work.left + m_px,
                    y,
                    PopupAlignX::AlignLeftToAnchor,
                    PopupAlignY::BelowAnchor,
                )
            } else {
                (
                    work.right - m_px,
                    y,
                    PopupAlignX::AlignRightToAnchor,
                    PopupAlignY::BelowAnchor,
                )
            }
        }
        NotificationBannerPosition::TopCenter => (
            (work.left + work.right) / 2,
            work.top + m_px + extra_top_px,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::BelowAnchor,
        ),
        NotificationBannerPosition::BottomRight => (
            work.right - m_px,
            work.bottom - m_px - (72.0 * scale).round() as i32,
            PopupAlignX::AlignRightToAnchor,
            PopupAlignY::AboveAnchor,
        ),
        NotificationBannerPosition::BottomLeft => (
            work.left + m_px,
            work.bottom - m_px - (72.0 * scale).round() as i32,
            PopupAlignX::AlignLeftToAnchor,
            PopupAlignY::AboveAnchor,
        ),
        NotificationBannerPosition::BottomCenter => (
            (work.left + work.right) / 2,
            work.bottom - m_px - (72.0 * scale).round() as i32,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::AboveAnchor,
        ),
    };
    let (x_px, y_px, w_px, h_px) =
        clamp_popup_rect_in_work_area(raw_x, raw_y, w_px, h_px, work, m_px, align_x, align_y);

    let recreate = match st.surface {
        None => true,
        Some(ref s) => s.is_device_lost(),
    };
    if recreate {
        st.surface = None;
        st.surface = GfxSurface::new(st.hwnd, w_px as u32, h_px as u32, dpi).ok();
    } else if let Some(ref mut s) = st.surface {
        if s.resize(w_px as u32, h_px as u32, dpi).is_err() {
            st.surface = None;
            st.surface = GfxSurface::new(st.hwnd, w_px as u32, h_px as u32, dpi).ok();
        }
    }

    let blur_on = st.tokens.effects.blur_enabled;
    let rad_dip = st.tokens.radii.popover;
    let use_win11_single = blur_on && count == 1 && st.comp_blur.is_some();
    if let Some(ref mut cb) = st.comp_blur {
        if use_win11_single {
            let r0 = card_rect(0, ch);
            cb.update_pill(
                (r0.left * scale).round(),
                (r0.top * scale).round(),
                ((r0.right - r0.left) * scale).round(),
                ((r0.bottom - r0.top) * scale).round(),
                (rad_dip * scale).round(),
            );
        } else {
            cb.set_visible(false);
        }
    }
    let mut positioned = false;
    if let Some(ref mut bd) = st.backdrop {
        bd.set_blur_enabled(blur_on && !use_win11_single, st.tokens.dark);
        if blur_on && !use_win11_single {
            if let Some(rgn) = build_stacked_cards_rgn(count, ch, rad_dip, scale) {
                // `sync_pair_rounded` positions the companion backdrop right below `st.hwnd`;
                // override its clip region with our exact multi-card rounded union.
                bd.sync_pair_rounded(
                    st.hwnd,
                    HWND_TOPMOST,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    0,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    true,
                );
                positioned = true;
                unsafe {
                    if windows::Win32::Graphics::Gdi::SetWindowRgn(bd.hwnd, rgn, true) == 0 {
                        let _ = DeleteObject(rgn);
                    }
                }
            }
        } else {
            bd.hide();
        }
    }

    unsafe {
        if !positioned {
            let _ = SetWindowPos(
                st.hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        let _ = ShowWindow(st.hwnd, SW_SHOWNOACTIVATE);
    }
    schedule_next_expiry_timer(st);
    crate::layout_indicator::report_banner_obstacle(
        crate::layout_indicator::BannerObstacleSource::NotificationBanner,
        Some(windows::Win32::Foundation::RECT {
            left: x_px,
            top: y_px,
            right: x_px + w_px,
            bottom: y_px + h_px,
        }),
    );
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
            WM_DPICHANGED => {
                if let Some((new_dpi, _)) = dpi_from_wm_dpichanged(wparam, lparam) {
                    BANNER_HOST.with(|cell| {
                        if let Ok(mut g) = cell.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                if let Some(ref mut m) = st.locked_monitor {
                                    m.dpi = new_dpi;
                                }
                                st.dpi = new_dpi;
                                if !st.items.is_empty() && !st.fullscreen_hidden {
                                    layout_and_show(st);
                                }
                            }
                        }
                    });
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == TIMER_BANNER_ANIM => {
                BANNER_HOST.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if st.items.is_empty() || st.fullscreen_hidden {
                                let _ = KillTimer(hwnd, TIMER_BANNER_ANIM);
                                st.anim_active = false;
                                return;
                            }
                            let now = Instant::now();
                            let dt = (now - st.last_anim_frame).as_secs_f32().clamp(0.0005, 0.05);
                            st.last_anim_frame = now;
                            let still = st.tokens.motion.step_spring(&mut st.anim, dt);
                            render_banners(st);
                            if !still {
                                let _ = KillTimer(hwnd, TIMER_BANNER_ANIM);
                                st.anim_active = false;
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == TIMER_BANNER_TICK => {
                let _ = KillTimer(hwnd, TIMER_BANNER_TICK);
                BANNER_HOST.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if st.hovered_idx.is_none() {
                                let now = Instant::now();
                                let before = st.items.len();
                                st.items.retain(|it| it.expires_at > now);
                                if st.items.len() != before {
                                    layout_and_show(st);
                                } else {
                                    schedule_next_expiry_timer(st);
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
                            let ch = card_h_dip(&st.tokens);
                            let mut next_h = None;
                            let mut next_c = None;
                            for i in 0..st.items.len().min(MAX_VISIBLE_BANNERS) {
                                let r = card_rect(i, ch);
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
                                schedule_next_expiry_timer(st);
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
                                // Grant a brief grace period for items whose TTL elapsed while hovered.
                                let min_exp = Instant::now() + HOVER_LEAVE_GRACE;
                                for it in &mut st.items {
                                    if it.expires_at < min_exp {
                                        it.expires_at = min_exp;
                                    }
                                }
                                schedule_next_expiry_timer(st);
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
                            let ch = card_h_dip(&st.tokens);
                            for i in 0..st.items.len().min(MAX_VISIBLE_BANNERS) {
                                let r = card_rect(i, ch);
                                if point_in(r, x, y) {
                                    let is_close = point_in(close_rect(r, st.rtl), x, y);
                                    if let Some(removed) = st.items.remove(i) {
                                        pending_cb = Some((is_close, removed.id));
                                    }
                                    st.hovered_idx = None;
                                    st.hover_close_idx = None;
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

/// Suppresses notification banners during fullscreen games (drops GPU surface & trims VRAM).
pub fn set_notification_banner_fullscreen_hidden(hidden: bool) {
    BANNER_HOST.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                if st.fullscreen_hidden != hidden {
                    st.fullscreen_hidden = hidden;
                    if hidden {
                        hide_and_release_banners(st);
                    } else if !st.items.is_empty() {
                        let now = Instant::now();
                        st.items.retain(|it| it.expires_at > now);
                        layout_and_show(st);
                    }
                }
            }
        }
    });
}

/// Live-updates open banner styling/position/RTL when Settings or theme changes.
pub fn update_notification_banner_style(
    position: NotificationBannerPosition,
    theme: &ThemeConfig,
    rtl: bool,
) {
    BANNER_HOST.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                st.position = position;
                st.tokens = DesignTokens::from_theme(theme);
                st.rtl = rtl;
                if !st.items.is_empty() && !st.fullscreen_hidden {
                    layout_and_show(st);
                }
            }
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
            if let Ok(mut reg) = r.try_borrow_mut() {
                if !*reg {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(banner_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellNotifBanner"),
                        ..Default::default()
                    };
                    if RegisterClassExW(&wc) != 0 {
                        *reg = true;
                    }
                }
            }
        });

        BANNER_HOST.with(|cell| {
            let Ok(mut g) = cell.try_borrow_mut() else {
                return;
            };
            if g.is_none() {
                let Ok(hwnd) = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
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
                let comp_blur = if is_windows_11_or_newer() {
                    RoundedBlurBackdrop::new(hwnd, tokens.effects.blur_sigma).ok()
                } else {
                    None
                };
                let backdrop =
                    GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled);
                *g = Some(BannerHost {
                    hwnd,
                    comp_blur,
                    backdrop,
                    surface: None,
                    locked_monitor: None,
                    dpi: 96.0,
                    w_dip: BANNER_W_DIP,
                    h_dip: BASE_BANNER_H_DIP,
                    items: VecDeque::new(),
                    position,
                    tokens,
                    rtl,
                    fullscreen_hidden: false,
                    hovered_idx: None,
                    hover_close_idx: None,
                    tracking_mouse: false,
                    anim: Spring::new(0.0, tokens.motion.open_spring),
                    last_anim_frame: Instant::now(),
                    anim_active: false,
                });
            }
            if let Some(st) = g.as_mut() {
                let was_empty = st.items.is_empty();
                st.position = position;
                st.tokens = tokens;
                st.rtl = rtl;
                if st.fullscreen_hidden {
                    return;
                }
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
                if st.tokens.motion.enabled {
                    st.anim.config = st.tokens.motion.open_spring;
                    if was_empty || !st.anim_active && st.anim.value <= 0.1 {
                        st.anim.snap(0.0);
                    } else {
                        st.anim.value = st.anim.value.min(0.68);
                    }
                    st.anim.set_target(1.0);
                    st.last_anim_frame = Instant::now();
                    st.anim_active = true;
                    let _ = SetTimer(st.hwnd, TIMER_BANNER_ANIM, 16, None);
                } else {
                    st.anim.snap(1.0);
                    st.anim_active = false;
                    let _ = KillTimer(st.hwnd, TIMER_BANNER_ANIM);
                }
                layout_and_show(st);
            }
        });
    }
}

/// Drops the banner HWND and GPU surface cleanly on shutdown or runtime disable.
pub fn destroy_notification_banners() {
    let mut had_surface = false;
    BANNER_HOST.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(mut st) = g.take() {
                unsafe {
                    let _ = KillTimer(st.hwnd, TIMER_BANNER_TICK);
                    let _ = KillTimer(st.hwnd, TIMER_BANNER_ANIM);
                }
                st.comp_blur = None;
                st.backdrop = None;
                had_surface = st.surface.take().is_some();
                unsafe {
                    if !st.hwnd.0.is_null() && IsWindow(st.hwnd).as_bool() {
                        let _ = DestroyWindow(st.hwnd);
                    }
                }
            }
        }
    });
    if had_surface {
        glass_gfx::trim_gpu_memory();
    }
    crate::layout_indicator::report_banner_obstacle(
        crate::layout_indicator::BannerObstacleSource::NotificationBanner,
        None,
    );
}
