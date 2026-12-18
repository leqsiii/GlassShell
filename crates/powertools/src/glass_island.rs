//! Opt-in **Glass Island** — adaptive Liquid Glass pill centered at the top edge of the monitor.
//!
//! - Strictly **OFF by default**: holds 0 HWNDs, 0 timers, and 0 GPU RAM until enabled.
//! - Resting base displays a minimal live **Clock** (updated by a single one-shot timer aligned
//!   to the next minute boundary — zero polling).
//! - When SMTC reports a playing/changed track, morphs smoothly (exact analytical spring width,
//!   height, crossfade, and vertical slide) into a live Track pill, expands on hover with
//!   `‹ / ❚❚ / ›` controls, then smoothly animates back to the Clock when done/paused/stopped.
//! - Driven directly by the main loop's `DwmFlush()` VSync pass via `is_glass_island_animating()`
//!   and `step_glass_island_frame()` for silky native 60..720+ Hz smoothness and 0% idle CPU.

use glass_core::{Spring, SpringConfig, ThemeConfig};
use glass_gfx::{
    color_with_alpha, draw_glass_surface, monitor_from_cursor, DesignTokens, FontWeight,
    GlassSurfaceLevel, GfxSurface, TextAlign,
};
use glass_win_shell::{control_media_session_async, LocalDateTime, MediaControlCmd};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IsWindow, KillTimer, LoadCursorW,
    PostMessageW, RegisterClassExW, SetCursor, SetTimer, SetWindowPos, ShowWindow, HMENU,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_LBUTTONDOWN,
    WM_MOUSEMOVE, WM_NULL, WM_SETCURSOR, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const TIMER_ISLAND_REVERT: usize = 542;
const TIMER_ISLAND_MEDIA_REVERT: usize = 543;
const TIMER_ISLAND_CLOCK_MIN: usize = 544;
const TOP_OFFSET_DIP: f32 = 8.0;
const MEDIA_GLANCE_TTL_MS: u32 = 6_500;
const MEDIA_PAUSE_REVERT_MS: u32 = 1_600;

static ISLAND_ENABLED_FLAG: AtomicBool = AtomicBool::new(false);
static ISLAND_WAKE_HWND: AtomicIsize = AtomicIsize::new(0);

#[derive(Debug, Clone)]
struct IslandMedia {
    title: String,
    artist: String,
    source_app: String,
    is_playing: bool,
}

#[derive(Debug, Clone)]
enum IslandMode {
    Idle,
    LayoutFlash {
        code: String,
    },
    Toast {
        message: String,
    },
    Notification {
        id: u32,
        app_name: String,
        title: String,
        body: String,
    },
}

struct GlassIslandHost {
    hwnd: HWND,
    surface: Option<GfxSurface>,
    dpi: f32,
    tokens: DesignTokens,
    rtl: bool,
    clock_24h: bool,
    clock_text: String,
    enabled: bool,
    fullscreen_hidden: bool,
    hovered: bool,
    tracking_mouse: bool,
    hover_btn: Option<u8>,
    mode: IslandMode,
    media: Option<IslandMedia>,
    showing_media_glance: bool,
    w_spring: Spring,
    h_spring: Spring,
    /// `0.0` = Clock base, `1.0` = Media Track face (smooth crossfade + vertical slide).
    media_blend: Spring,
    last_frame: Instant,
    anim_active: bool,
    on_notif_click: Option<Arc<dyn Fn(u32) + Send + Sync>>,
}

thread_local! {
    static ISLAND_HOST: RefCell<Option<GlassIslandHost>> = const { RefCell::new(None) };
    static ISLAND_REG: RefCell<bool> = const { RefCell::new(false) };
}

fn format_clock(now: &LocalDateTime, clock_24h: bool) -> String {
    if clock_24h {
        format!("{:02}:{:02}", now.hour, now.minute)
    } else {
        let h12 = match now.hour % 12 {
            0 => 12,
            v => v,
        };
        format!("{h12}:{:02}", now.minute)
    }
}

fn ms_until_next_minute(now: &LocalDateTime) -> u32 {
    let rem_s = 60u32.saturating_sub((now.second as u32).min(59));
    (rem_s * 1_000 + 250).clamp(1_000, 61_000)
}

fn target_dims(st: &GlassIslandHost) -> (f32, f32, f32) {
    match st.mode {
        IslandMode::Notification { .. } => (336.0, 72.0, 0.0),
        IslandMode::Toast { .. } => (296.0, 40.0, 0.0),
        IslandMode::LayoutFlash { .. } => (108.0, 34.0, 0.0),
        IslandMode::Idle => {
            if st.media.is_some() && st.hovered {
                (328.0, 64.0, 1.0)
            } else if st.media.is_some() && st.showing_media_glance {
                (232.0, 32.0, 1.0)
            } else if st.hovered {
                (122.0, 30.0, 0.0)
            } else {
                (96.0, 26.0, 0.0)
            }
        }
    }
}

fn media_btn_rect(w: f32, h: f32, idx: u8, rtl: bool) -> D2D_RECT_F {
    let sz = 24.0;
    let gap = 6.0;
    let cy = h * 0.5;
    let total_w = sz * 3.0 + gap * 2.0;
    let start_x = if rtl { 12.0 } else { w - total_w - 12.0 };
    let slot = if rtl { 2 - idx } else { idx };
    let left = start_x + slot as f32 * (sz + gap);
    D2D_RECT_F {
        left,
        top: cy - sz * 0.5,
        right: left + sz,
        bottom: cy + sz * 0.5,
    }
}

fn pt_in(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn wake_vsync_loop() {
    let raw = ISLAND_WAKE_HWND.load(Ordering::Acquire);
    if raw != 0 {
        unsafe {
            let h = HWND(raw as *mut _);
            if IsWindow(h).as_bool() {
                let _ = PostMessageW(h, WM_NULL, WPARAM(0), LPARAM(0));
            }
        }
    }
}

unsafe fn draw_text_with_opacity(
    surface: &GfxSurface,
    text: &str,
    font_size: f32,
    weight: FontWeight,
    align: TextAlign,
    rtl: bool,
    rect: D2D_RECT_F,
    color: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F,
    opacity: f32,
) {
    if opacity <= 0.01 {
        return;
    }
    if let (Ok(font), Ok(brush)) = (
        surface.create_font_ex(font_size, weight, align, rtl),
        surface.get_or_create_brush(color),
    ) {
        brush.SetOpacity(opacity.clamp(0.0, 1.0));
        let wide: Vec<u16> = text.encode_utf16().collect();
        surface.d2d_ctx.DrawText(
            &wide,
            &font,
            &rect,
            &brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        brush.SetOpacity(1.0);
    }
}

impl GlassIslandHost {
    fn schedule_next_clock_tick(&self) {
        if !self.enabled || self.fullscreen_hidden {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_ISLAND_CLOCK_MIN);
            }
            return;
        }
        let now = LocalDateTime::now();
        unsafe {
            let _ = SetTimer(
                self.hwnd,
                TIMER_ISLAND_CLOCK_MIN,
                ms_until_next_minute(&now),
                None,
            );
        }
    }

    fn retarget(&mut self) {
        let (tw, th, t_media) = target_dims(self);
        if self.tokens.motion.reduced_motion {
            self.w_spring.snap(tw);
            self.h_spring.snap(th);
            self.media_blend.snap(t_media);
            self.anim_active = false;
        } else {
            self.w_spring.set_target(tw);
            self.h_spring.set_target(th);
            self.media_blend.set_target(t_media);
            self.last_frame = Instant::now();
            self.anim_active = !(self.w_spring.is_settled()
                && self.h_spring.is_settled()
                && self.media_blend.is_settled());
            if self.anim_active {
                wake_vsync_loop();
            }
        }
        self.apply_geometry_and_render();
    }

    fn hide_and_release(&mut self) {
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_ISLAND_REVERT);
            let _ = KillTimer(self.hwnd, TIMER_ISLAND_MEDIA_REVERT);
            let _ = KillTimer(self.hwnd, TIMER_ISLAND_CLOCK_MIN);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.anim_active = false;
        if self.surface.take().is_some() {
            glass_gfx::trim_gpu_memory();
        }
    }

    fn apply_geometry_and_render(&mut self) {
        if !self.enabled || self.fullscreen_hidden {
            self.hide_and_release();
            return;
        }
        let w_dip = self.w_spring.value.max(76.0);
        let h_dip = self.h_spring.value.max(22.0);
        let mon = monitor_from_cursor();
        let dpi = mon.dpi;
        let scale = dpi / 96.0;
        let w_px = (w_dip * scale).round().max(1.0) as i32;
        let h_px = (h_dip * scale).round().max(1.0) as i32;
        let work_w = mon.work_rect.right - mon.work_rect.left;
        let x_px = mon.work_rect.left + (work_w - w_px) / 2;
        let y_px = mon.work_rect.top + (TOP_OFFSET_DIP * scale).round() as i32;

        let need_new = self.surface.is_none() || (self.dpi - dpi).abs() > 0.5;
        if need_new {
            self.dpi = dpi;
            self.surface = GfxSurface::new(self.hwnd, w_px as u32, h_px as u32, dpi).ok();
        } else if let Some(ref mut s) = self.surface {
            let _ = s.resize(w_px as u32, h_px as u32, dpi);
        }
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }

        let Some(ref surface) = self.surface else {
            return;
        };
        let t = &self.tokens;
        let frame = surface.begin_frame_guard();
        unsafe {
            let ctx = &surface.d2d_ctx;
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let full = D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: w_dip - 0.5,
                bottom: h_dip - 0.5,
            };
            let rad = (h_dip * 0.5).min(t.radii.popover);
            draw_glass_surface(surface, full, rad, GlassSurfaceLevel::Floating, t, 1.0);

            match &self.mode {
                IslandMode::Idle => {
                    let blend = self.media_blend.value.clamp(0.0, 1.0);
                    let clock_alpha = (1.0 - blend * 1.4).clamp(0.0, 1.0);
                    let media_alpha = ((blend - 0.15) / 0.85).clamp(0.0, 1.0);

                    // Resting base: minimal Clock with subtle slide-out on track morph
                    if clock_alpha > 0.01 {
                        let slide_y = -blend * 7.0;
                        let crect = D2D_RECT_F {
                            left: 10.0,
                            top: slide_y,
                            right: w_dip - 10.0,
                            bottom: h_dip + slide_y,
                        };
                        draw_text_with_opacity(
                            surface,
                            &self.clock_text,
                            t.typography.caption.max(12.0),
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            false,
                            crect,
                            t.text,
                            clock_alpha * if self.hovered { 1.0 } else { 0.92 },
                        );
                    }

                    // Active Media layer (fades & glides in smoothly over the Clock base)
                    if let Some(ref m) = self.media {
                        if media_alpha > 0.01 {
                            let slide_y = (1.0 - blend) * 7.0;
                            if self.hovered && w_dip > 250.0 {
                                let title_left = if self.rtl { 108.0 } else { 14.0 };
                                let title_right = if self.rtl { w_dip - 14.0 } else { w_dip - 108.0 };
                                draw_text_with_opacity(
                                    surface,
                                    &m.title,
                                    t.typography.body,
                                    FontWeight::SemiBold,
                                    TextAlign::Leading,
                                    self.rtl,
                                    D2D_RECT_F {
                                        left: title_left,
                                        top: 12.0 + slide_y,
                                        right: title_right,
                                        bottom: 32.0 + slide_y,
                                    },
                                    t.text,
                                    media_alpha,
                                );
                                draw_text_with_opacity(
                                    surface,
                                    &m.artist,
                                    t.typography.caption,
                                    FontWeight::Regular,
                                    TextAlign::Leading,
                                    self.rtl,
                                    D2D_RECT_F {
                                        left: title_left,
                                        top: 34.0 + slide_y,
                                        right: title_right,
                                        bottom: 52.0 + slide_y,
                                    },
                                    t.text_secondary,
                                    media_alpha,
                                );
                                let glyphs = ["‹", if m.is_playing { "❚❚" } else { "▶" }, "›"];
                                for i in 0u8..3 {
                                    let br = media_btn_rect(w_dip, h_dip, i, self.rtl);
                                    let bg = if self.hover_btn == Some(i) {
                                        t.surface_hover
                                    } else {
                                        color_with_alpha(t.pill_glass_bg, 0.72)
                                    };
                                    if let Ok(bb) = surface.get_or_create_brush(bg) {
                                        bb.SetOpacity(media_alpha);
                                        ctx.FillEllipse(
                                            &D2D1_ELLIPSE {
                                                point: D2D_POINT_2F {
                                                    x: (br.left + br.right) * 0.5,
                                                    y: (br.top + br.bottom) * 0.5 + slide_y,
                                                },
                                                radiusX: 11.5,
                                                radiusY: 11.5,
                                            },
                                            &bb,
                                        );
                                        bb.SetOpacity(1.0);
                                    }
                                    draw_text_with_opacity(
                                        surface,
                                        glyphs[i as usize],
                                        11.0,
                                        FontWeight::Bold,
                                        TextAlign::Center,
                                        false,
                                        D2D_RECT_F {
                                            top: br.top + slide_y,
                                            bottom: br.bottom + slide_y,
                                            ..br
                                        },
                                        t.text,
                                        media_alpha,
                                    );
                                }
                            } else {
                                // Compact morphing Track glance pill
                                let dot_x = if self.rtl { w_dip - 15.0 } else { 15.0 };
                                if let Ok(ab) = surface.get_or_create_brush(if m.is_playing {
                                    t.accent
                                } else {
                                    t.text_secondary
                                }) {
                                    ab.SetOpacity(media_alpha);
                                    ctx.FillEllipse(
                                        &D2D1_ELLIPSE {
                                            point: D2D_POINT_2F {
                                                x: dot_x,
                                                y: h_dip * 0.5 + slide_y,
                                            },
                                            radiusX: 3.5,
                                            radiusY: 3.5,
                                        },
                                        &ab,
                                    );
                                    ab.SetOpacity(1.0);
                                }
                                let label = if m.artist.is_empty() {
                                    m.title.clone()
                                } else {
                                    format!("{} — {}", m.title, m.artist)
                                };
                                draw_text_with_opacity(
                                    surface,
                                    &label,
                                    t.typography.caption.max(11.5),
                                    FontWeight::SemiBold,
                                    TextAlign::Leading,
                                    self.rtl,
                                    D2D_RECT_F {
                                        left: if self.rtl { 12.0 } else { 25.0 },
                                        top: slide_y,
                                        right: if self.rtl { w_dip - 25.0 } else { w_dip - 12.0 },
                                        bottom: h_dip + slide_y,
                                    },
                                    t.text,
                                    media_alpha,
                                );
                            }
                        }
                    }
                }
                IslandMode::LayoutFlash { code } => {
                    draw_text_with_opacity(
                        surface,
                        code,
                        t.typography.body,
                        FontWeight::Bold,
                        TextAlign::Center,
                        self.rtl,
                        full,
                        t.accent,
                        1.0,
                    );
                }
                IslandMode::Toast { message } => {
                    draw_text_with_opacity(
                        surface,
                        message,
                        t.typography.secondary,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        self.rtl,
                        D2D_RECT_F {
                            left: 14.0,
                            top: 0.0,
                            right: w_dip - 14.0,
                            bottom: h_dip,
                        },
                        t.text,
                        1.0,
                    );
                }
                IslandMode::Notification {
                    app_name,
                    title,
                    body,
                    ..
                } => {
                    let dot_x = if self.rtl { w_dip - 16.0 } else { 16.0 };
                    if let Ok(ab) = surface.get_or_create_brush(t.accent) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: dot_x, y: 18.0 },
                                radiusX: 3.5,
                                radiusY: 3.5,
                            },
                            &ab,
                        );
                    }
                    let tl = if self.rtl { 14.0 } else { 26.0 };
                    let tr = if self.rtl { w_dip - 26.0 } else { w_dip - 14.0 };
                    draw_text_with_opacity(
                        surface,
                        app_name,
                        t.typography.caption,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        self.rtl,
                        D2D_RECT_F {
                            left: tl,
                            top: 9.0,
                            right: tr,
                            bottom: 25.0,
                        },
                        t.text_secondary,
                        1.0,
                    );
                    draw_text_with_opacity(
                        surface,
                        title,
                        t.typography.body,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        self.rtl,
                        D2D_RECT_F {
                            left: 14.0,
                            top: 26.0,
                            right: w_dip - 14.0,
                            bottom: 45.0,
                        },
                        t.text,
                        1.0,
                    );
                    if !body.is_empty() {
                        draw_text_with_opacity(
                            surface,
                            body,
                            t.typography.caption,
                            FontWeight::Regular,
                            TextAlign::Leading,
                            self.rtl,
                            D2D_RECT_F {
                                left: 14.0,
                                top: 46.0,
                                right: w_dip - 14.0,
                                bottom: h_dip - 8.0,
                            },
                            t.text_secondary,
                            1.0,
                        );
                    }
                }
            }
        }
        let _ = frame;
    }

    fn show_transient(&mut self, mode: IslandMode, ttl: Duration) {
        if !self.enabled || self.fullscreen_hidden {
            return;
        }
        self.mode = mode;
        unsafe {
            let _ = SetTimer(
                self.hwnd,
                TIMER_ISLAND_REVERT,
                ttl.as_millis().clamp(400, 15_000) as u32,
                None,
            );
        }
        self.retarget();
    }
}

unsafe extern "system" fn island_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        match msg {
            WM_TIMER => {
                ISLAND_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            match wparam.0 {
                                TIMER_ISLAND_REVERT => {
                                    let _ = KillTimer(hwnd, TIMER_ISLAND_REVERT);
                                    st.mode = IslandMode::Idle;
                                    st.retarget();
                                }
                                TIMER_ISLAND_MEDIA_REVERT => {
                                    let _ = KillTimer(hwnd, TIMER_ISLAND_MEDIA_REVERT);
                                    if !st.hovered {
                                        st.showing_media_glance = false;
                                        st.retarget();
                                    }
                                }
                                TIMER_ISLAND_CLOCK_MIN => {
                                    let now = LocalDateTime::now();
                                    let next = format_clock(&now, st.clock_24h);
                                    if next != st.clock_text {
                                        st.clock_text = next;
                                        if matches!(st.mode, IslandMode::Idle)
                                            && st.media_blend.value < 0.99
                                        {
                                            st.apply_geometry_and_render();
                                        }
                                    }
                                    st.schedule_next_clock_tick();
                                }
                                _ => {}
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_SETCURSOR => {
                let _ = SetCursor(
                    LoadCursorW(None, IDC_HAND)
                        .unwrap_or(LoadCursorW(None, IDC_ARROW).unwrap_or_default()),
                );
                LRESULT(1)
            }
            WM_MOUSEMOVE => {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                ISLAND_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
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
                            let was_hov = st.hovered;
                            st.hovered = true;
                            if matches!(st.mode, IslandMode::Idle) && st.media.is_some() {
                                let x = x_px as f32 * 96.0 / st.dpi;
                                let y = y_px as f32 * 96.0 / st.dpi;
                                let next_btn = (0u8..3).find(|&i| {
                                    pt_in(
                                        media_btn_rect(
                                            st.w_spring.value,
                                            st.h_spring.value,
                                            i,
                                            st.rtl,
                                        ),
                                        x,
                                        y,
                                    )
                                });
                                if next_btn != st.hover_btn {
                                    st.hover_btn = next_btn;
                                    st.apply_geometry_and_render();
                                }
                            }
                            if !was_hov && matches!(st.mode, IslandMode::Idle) {
                                st.retarget();
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                ISLAND_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.tracking_mouse = false;
                            st.hovered = false;
                            st.hover_btn = None;
                            if matches!(st.mode, IslandMode::Idle) {
                                st.retarget();
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut notif_click_id: Option<u32> = None;
                let mut media_cmd: Option<(String, MediaControlCmd)> = None;
                ISLAND_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            match &st.mode {
                                IslandMode::Notification { id, .. } => {
                                    notif_click_id = Some(*id);
                                    st.mode = IslandMode::Idle;
                                    let _ = KillTimer(hwnd, TIMER_ISLAND_REVERT);
                                    st.retarget();
                                }
                                IslandMode::Toast { .. } | IslandMode::LayoutFlash { .. } => {
                                    st.mode = IslandMode::Idle;
                                    let _ = KillTimer(hwnd, TIMER_ISLAND_REVERT);
                                    st.retarget();
                                }
                                IslandMode::Idle => {
                                    if let Some(ref m) = st.media {
                                        let x = x_px as f32 * 96.0 / st.dpi;
                                        let y = y_px as f32 * 96.0 / st.dpi;
                                        let hit = (0u8..3).find(|&i| {
                                            pt_in(
                                                media_btn_rect(
                                                    st.w_spring.value,
                                                    st.h_spring.value,
                                                    i,
                                                    st.rtl,
                                                ),
                                                x,
                                                y,
                                            )
                                        });
                                        if let Some(btn) = hit {
                                            let cmd = match btn {
                                                0 => MediaControlCmd::Previous,
                                                1 => MediaControlCmd::TogglePlayPause,
                                                _ => MediaControlCmd::Next,
                                            };
                                            media_cmd = Some((m.source_app.clone(), cmd));
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
                if let Some((src, cmd)) = media_cmd {
                    control_media_session_async(&src, cmd);
                }
                if let Some(nid) = notif_click_id {
                    let cb = ISLAND_HOST.with(|c| {
                        c.try_borrow()
                            .ok()
                            .and_then(|g| g.as_ref()?.on_notif_click.clone())
                    });
                    if let Some(f) = cb {
                        f(nid);
                    }
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

fn ensure_island_host(theme: &ThemeConfig, rtl: bool, clock_24h: bool) -> bool {
    ISLAND_REG.with(|r| {
        if !*r.borrow() {
            unsafe {
                if let Ok(hinst) = GetModuleHandleW(None) {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(island_wnd_proc),
                        hInstance: hinst.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellIsland"),
                        ..Default::default()
                    };
                    if RegisterClassExW(&wc) != 0 {
                        *r.borrow_mut() = true;
                    }
                }
            }
        }
    });

    ISLAND_HOST.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else {
            return false;
        };
        if g.is_some() {
            return true;
        }
        let Ok(hinst) = (unsafe { GetModuleHandleW(None) }) else {
            return false;
        };
        let Ok(hwnd) = (unsafe {
            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                w!("GlassShellIsland"),
                w!("Glass Island"),
                WS_POPUP,
                0,
                0,
                96,
                26,
                HWND::default(),
                HMENU::default(),
                hinst,
                None,
            )
        }) else {
            return false;
        };
        let tokens = DesignTokens::from_theme(theme);
        let now = LocalDateTime::now();
        *g = Some(GlassIslandHost {
            hwnd,
            surface: None,
            dpi: 96.0,
            tokens,
            rtl,
            clock_24h,
            clock_text: format_clock(&now, clock_24h),
            enabled: false,
            fullscreen_hidden: false,
            hovered: false,
            tracking_mouse: false,
            hover_btn: None,
            mode: IslandMode::Idle,
            media: None,
            showing_media_glance: false,
            w_spring: Spring::new(96.0, SpringConfig::MACOS_SLIDE),
            h_spring: Spring::new(26.0, SpringConfig::MACOS_SLIDE),
            media_blend: Spring::new(0.0, SpringConfig::NORMALIZED_SMOOTH),
            last_frame: Instant::now(),
            anim_active: false,
            on_notif_click: None,
        });
        true
    })
}

/// Registers the UI loop's wake HWND so Glass Island animations start the unified `DwmFlush()` loop immediately.
pub fn set_glass_island_wake_hwnd(hwnd: isize) {
    ISLAND_WAKE_HWND.store(hwnd, Ordering::Release);
}

/// Enables/disables Glass Island (disabled => destroys HWND and frees GPU surface completely).
pub fn apply_glass_island_config(enabled: bool, theme: &ThemeConfig, rtl: bool, clock_24h: bool) {
    ISLAND_ENABLED_FLAG.store(enabled, Ordering::Release);
    if !enabled {
        destroy_glass_island();
        return;
    }
    if !ensure_island_host(theme, rtl, clock_24h) {
        return;
    }
    ISLAND_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                st.enabled = true;
                st.tokens = DesignTokens::from_theme(theme);
                st.rtl = rtl;
                st.clock_24h = clock_24h;
                st.clock_text = format_clock(&LocalDateTime::now(), clock_24h);
                st.schedule_next_clock_tick();
                st.retarget();
            }
        }
    });
}

/// Returns whether Glass Island is currently active.
pub fn is_glass_island_enabled() -> bool {
    ISLAND_ENABLED_FLAG.load(Ordering::Acquire)
}

/// Returns `true` while Glass Island springs are animating inside the unified `DwmFlush()` loop.
pub fn is_glass_island_animating() -> bool {
    if !ISLAND_ENABLED_FLAG.load(Ordering::Acquire) {
        return false;
    }
    ISLAND_HOST.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.anim_active && s.enabled && !s.fullscreen_hidden))
            .unwrap_or(false)
    })
}

/// Advances Glass Island springs by the exact elapsed VSync frame delta (supports 60..720+ Hz).
pub fn step_glass_island_frame() -> bool {
    if !ISLAND_ENABLED_FLAG.load(Ordering::Acquire) {
        return false;
    }
    ISLAND_HOST.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else {
            return false;
        };
        let Some(st) = g.as_mut() else {
            return false;
        };
        if !st.anim_active || !st.enabled || st.fullscreen_hidden {
            st.anim_active = false;
            return false;
        }
        let now = Instant::now();
        let dt = now
            .saturating_duration_since(st.last_frame)
            .as_secs_f32()
            .clamp(0.0002, 0.05);
        st.last_frame = now;
        let a = st.w_spring.step(dt);
        let b = st.h_spring.step(dt);
        let m = st.media_blend.step(dt);
        st.anim_active = a || b || m;
        st.apply_geometry_and_render();
        st.anim_active
    })
}

/// Sets optional callback fired when a notification glance on Glass Island is clicked.
pub fn set_glass_island_notification_callback(cb: Option<Box<dyn Fn(u32) + Send + Sync>>) {
    ISLAND_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                st.on_notif_click = cb.map(Arc::from);
            }
        }
    });
}

/// Updates media playback metadata and triggers the smooth Clock → Track → Clock morph animation.
pub fn glass_island_update_media(
    title: Option<String>,
    artist: String,
    source_app: String,
    is_playing: bool,
    track_changed: bool,
) {
    if !ISLAND_ENABLED_FLAG.load(Ordering::Acquire) {
        return;
    }
    ISLAND_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                let prev_title = st.media.as_ref().map(|m| m.title.clone());
                let prev_playing = st.media.as_ref().map(|m| m.is_playing).unwrap_or(false);
                st.media = title
                    .filter(|t| !t.trim().is_empty())
                    .map(|t| IslandMedia {
                        title: t,
                        artist,
                        source_app,
                        is_playing,
                    });
                match &st.media {
                    Some(m) => {
                        let started = !prev_playing && m.is_playing;
                        let title_diff = prev_title.as_deref() != Some(m.title.as_str());
                        if m.is_playing && (track_changed || started || title_diff) {
                            st.showing_media_glance = true;
                            unsafe {
                                let _ = SetTimer(
                                    st.hwnd,
                                    TIMER_ISLAND_MEDIA_REVERT,
                                    MEDIA_GLANCE_TTL_MS,
                                    None,
                                );
                            }
                        } else if !m.is_playing && prev_playing && !st.hovered {
                            unsafe {
                                let _ = SetTimer(
                                    st.hwnd,
                                    TIMER_ISLAND_MEDIA_REVERT,
                                    MEDIA_PAUSE_REVERT_MS,
                                    None,
                                );
                            }
                        }
                    }
                    None => {
                        st.showing_media_glance = false;
                        unsafe {
                            let _ = KillTimer(st.hwnd, TIMER_ISLAND_MEDIA_REVERT);
                        }
                    }
                }
                if matches!(st.mode, IslandMode::Idle) {
                    st.retarget();
                }
            }
        }
    });
}

/// Flashes a keyboard layout code (`EN`/`RU`/`UK`) inside Glass Island.
pub fn glass_island_flash_layout(code: &str, theme: &ThemeConfig, rtl: bool) {
    if !is_glass_island_enabled() {
        return;
    }
    ISLAND_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                st.tokens = DesignTokens::from_theme(theme);
                st.rtl = rtl;
                st.show_transient(
                    IslandMode::LayoutFlash {
                        code: code.to_string(),
                    },
                    Duration::from_millis(1_350),
                );
            }
        }
    });
}

/// Shows a transient status toast inside Glass Island.
pub fn glass_island_show_toast(message: &str, theme: &ThemeConfig, rtl: bool) {
    if !is_glass_island_enabled() {
        return;
    }
    ISLAND_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                st.tokens = DesignTokens::from_theme(theme);
                st.rtl = rtl;
                st.show_transient(
                    IslandMode::Toast {
                        message: message.to_string(),
                    },
                    Duration::from_millis(2_400),
                );
            }
        }
    });
}

/// Shows an incoming bridged notification glance inside Glass Island.
pub fn glass_island_show_notification(
    id: u32,
    app_name: &str,
    title: &str,
    body: &str,
    theme: &ThemeConfig,
    rtl: bool,
) {
    if !is_glass_island_enabled() {
        return;
    }
    ISLAND_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                st.tokens = DesignTokens::from_theme(theme);
                st.rtl = rtl;
                st.show_transient(
                    IslandMode::Notification {
                        id,
                        app_name: app_name.to_string(),
                        title: title.to_string(),
                        body: body.to_string(),
                    },
                    Duration::from_millis(5_000),
                );
            }
        }
    });
}

/// Hides Glass Island immediately (and releases GPU surface) while a fullscreen game/app runs.
pub fn glass_island_set_fullscreen_hidden(hidden: bool) {
    ISLAND_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                if st.fullscreen_hidden != hidden {
                    st.fullscreen_hidden = hidden;
                    if hidden {
                        st.hide_and_release();
                    } else if st.enabled {
                        st.schedule_next_clock_tick();
                        st.retarget();
                    }
                }
            }
        }
    });
}

/// Destroys Glass Island HWND and releases GPU memory completely.
pub fn destroy_glass_island() {
    ISLAND_ENABLED_FLAG.store(false, Ordering::Release);
    ISLAND_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(mut st) = g.take() {
                st.hide_and_release();
                unsafe {
                    if !st.hwnd.0.is_null() && IsWindow(st.hwnd).as_bool() {
                        let _ = DestroyWindow(st.hwnd);
                    }
                }
            }
        }
    });
}
