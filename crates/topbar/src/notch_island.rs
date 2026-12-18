//! Seamless TopBar-Integrated **Glass Island** (MacBook-style concave Notch).
//!
//! Renders directly inside TopBar's own `GfxSurface`, flowing seamlessly downward from
//! `y = bar_h` with cubic-Bézier concave "ear" fillets and zero duplicate clock.
//!
//! - Click-through safety: while `ext_h > 0`, applies an OS `HRGN` uniting `[0..w, 0..bar_h]`
//!   and the padded notch rect so browser tabs left/right of the notch stay 100% clickable.
//! - Zero-idle CPU: shrinks back to `bar_h` and clears `HRGN` once settled in `Resting`.
//! - Features: SMTC album art (click to focus app), 4-bar equalizer, seekable progress bar,
//!   `‹ / −15 / ❚❚ / +15 / ›` transport controls, live widget Timer/Stopwatch badge & strip,
//!   macOS orange/green Mic/Camera privacy LEDs, incoming bridged notifications, layout-switch
//!   flashes, and compact system HUD toasts.

use glass_core::{Spring, SpringConfig};
use glass_gfx::{
    color_with_alpha, draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play,
    draw_vec_media_prev, draw_vec_music_note, DesignTokens, FontWeight, GfxSurface, IconBitmap,
    TextAlign,
};
use glass_powertools::{IslandEvent, IslandTimerSnapshot};
use glass_win_shell::{
    control_media_session_async, focus_media_source_window, get_keyboard_layout_code,
    is_camera_in_use, open_windows_notification_center, seek_media_session, LocalDateTime,
    MediaControlCmd, MediaTrackInfo, MicrophoneUsageState,
};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, SetWindowRgn, RGN_OR,
};

const REST_EAR_PAD_DIP: f32 = 16.0;
const MEDIA_GLANCE_TTL: Duration = Duration::from_millis(5_500);
const LAYOUT_FLASH_TTL: Duration = Duration::from_millis(1_350);
const HUD_TTL: Duration = Duration::from_millis(2_300);
const NOTIF_TTL: Duration = Duration::from_millis(5_500);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotchView {
    Resting,
    HoverPeek,
    Expanded,
    LayoutFlash {
        code: String,
    },
    HudToast {
        message: String,
    },
    Notification {
        id: u32,
        app_name: String,
        title: String,
        body: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotchHitAction {
    ToggleExpand,
    Prev,
    SeekBack15,
    PlayPause,
    SeekFwd15,
    Next,
    SeekAt(u32),
    FocusMediaApp,
    OpenNotificationCenter,
}

pub struct NotchIsland {
    pub view: NotchView,
    pub hovered: bool,
    pub hover_action: Option<NotchHitAction>,
    pub ext_h: Spring,
    pub width: Spring,
    pub content_alpha: Spring,
    pub eq_phase: f32,
    pub revert_at: Option<Instant>,
    pub last_art_key: String,
    pub art_bitmap: Option<IconBitmap>,
    pub camera_active: bool,
    pub last_cam_check: Instant,
    pub last_applied_rgn: Option<(i32, i32, i32, i32, i32)>,
    pub last_center_rect: D2D_RECT_F,
    pub last_notch_rect: D2D_RECT_F,
    hit_rects: Vec<(D2D_RECT_F, NotchHitAction)>,
    seek_bar_rect: Option<(D2D_RECT_F, u32)>,
}

impl Default for NotchIsland {
    fn default() -> Self {
        Self::new()
    }
}

impl NotchIsland {
    pub fn new() -> Self {
        Self {
            view: NotchView::Resting,
            hovered: false,
            hover_action: None,
            ext_h: Spring::new(0.0, SpringConfig::MACOS_SLIDE),
            width: Spring::new(220.0, SpringConfig::MACOS_SLIDE),
            content_alpha: Spring::new(0.0, SpringConfig::NORMALIZED_SMOOTH),
            eq_phase: 0.0,
            revert_at: None,
            last_art_key: String::new(),
            art_bitmap: None,
            camera_active: false,
            last_cam_check: Instant::now() - Duration::from_secs(60),
            last_applied_rgn: None,
            last_center_rect: D2D_RECT_F::default(),
            last_notch_rect: D2D_RECT_F::default(),
            hit_rects: Vec::new(),
            seek_bar_rect: None,
        }
    }

    pub fn current_ext_h_dip(&self) -> f32 {
        self.ext_h.value.max(0.0)
    }

    pub fn is_open_or_animating(&self) -> bool {
        self.ext_h.value > 0.4
            || !self.ext_h.is_settled()
            || !self.width.is_settled()
            || !self.content_alpha.is_settled()
    }

    pub fn is_animating(&self, media_playing: bool) -> bool {
        let eq_needed = media_playing
            && matches!(self.view, NotchView::HoverPeek | NotchView::Expanded)
            && self.ext_h.value > 8.0;
        !self.ext_h.is_settled()
            || !self.width.is_settled()
            || !self.content_alpha.is_settled()
            || eq_needed
            || self.revert_at.is_some()
    }

    pub fn collapse_to_resting(&mut self) {
        self.view = NotchView::Resting;
        self.revert_at = None;
        self.hover_action = None;
        self.retarget();
    }

    pub fn set_hovered(&mut self, inside: bool, has_media: bool, has_timer: bool) -> bool {
        if self.hovered == inside {
            return false;
        }
        self.hovered = inside;
        if inside {
            if matches!(self.view, NotchView::Resting) {
                self.view = NotchView::HoverPeek;
                self.retarget();
                return true;
            }
            // Pause transient auto-revert while hovered.
            if self.revert_at.is_some() {
                self.revert_at = Some(Instant::now() + Duration::from_secs(30));
            }
        } else {
            self.hover_action = None;
            if matches!(self.view, NotchView::HoverPeek) {
                let _ = (has_media, has_timer);
                self.view = NotchView::Resting;
                self.retarget();
                return true;
            }
            if matches!(
                self.view,
                NotchView::LayoutFlash { .. }
                    | NotchView::HudToast { .. }
                    | NotchView::Notification { .. }
            ) {
                self.revert_at = Some(Instant::now() + Duration::from_millis(900));
            }
        }
        false
    }

    pub fn toggle_expand(&mut self) -> bool {
        self.view = match self.view {
            NotchView::Expanded => NotchView::Resting,
            _ => NotchView::Expanded,
        };
        self.revert_at = None;
        self.retarget();
        true
    }

    pub fn handle_event(&mut self, ev: IslandEvent, media: Option<&MediaTrackInfo>) -> bool {
        match ev {
            IslandEvent::LayoutFlash { code } => {
                if !matches!(self.view, NotchView::Expanded) {
                    self.view = NotchView::LayoutFlash { code };
                    self.revert_at = Some(Instant::now() + LAYOUT_FLASH_TTL);
                    self.retarget();
                    return true;
                }
            }
            IslandEvent::HudToast { message } => {
                if !matches!(self.view, NotchView::Expanded) {
                    self.view = NotchView::HudToast { message };
                    self.revert_at = Some(Instant::now() + HUD_TTL);
                    self.retarget();
                    return true;
                }
            }
            IslandEvent::Notification {
                id,
                app_name,
                title,
                body,
            } => {
                self.view = NotchView::Notification {
                    id,
                    app_name,
                    title,
                    body,
                };
                self.revert_at = Some(Instant::now() + NOTIF_TTL);
                self.retarget();
                return true;
            }
            IslandEvent::MediaUpdate { track_changed } => {
                if track_changed && media.map(|m| m.is_playing && m.has_track()).unwrap_or(false) {
                    if matches!(self.view, NotchView::Resting | NotchView::HoverPeek) {
                        self.view = NotchView::HoverPeek;
                        self.revert_at = Some(Instant::now() + MEDIA_GLANCE_TTL);
                        self.retarget();
                        return true;
                    }
                }
                return true;
            }
        }
        false
    }

    pub fn refresh_camera_if_stale(&mut self) {
        if self.last_cam_check.elapsed() >= Duration::from_secs(4) {
            self.last_cam_check = Instant::now();
            self.camera_active = is_camera_in_use();
        }
    }

    fn target_dims(&self) -> (f32, f32, f32) {
        match self.view {
            NotchView::Resting => (220.0, 0.0, 0.0),
            NotchView::HoverPeek => (336.0, 56.0, 1.0),
            NotchView::Expanded => (412.0, 140.0, 1.0),
            NotchView::LayoutFlash { .. } => (160.0, 36.0, 1.0),
            NotchView::HudToast { .. } => (264.0, 38.0, 1.0),
            NotchView::Notification { .. } => (368.0, 76.0, 1.0),
        }
    }

    fn retarget(&mut self) {
        let (tw, th, ta) = self.target_dims();
        self.width.set_target(tw);
        self.ext_h.set_target(th);
        self.content_alpha.set_target(ta);
    }

    pub fn step(&mut self, dt: f32, reduced_motion: bool, media_playing: bool) -> bool {
        if let Some(at) = self.revert_at {
            if Instant::now() >= at && !self.hovered {
                self.revert_at = None;
                self.view = NotchView::Resting;
                self.retarget();
            }
        }
        let mut active = false;
        if reduced_motion {
            self.width.snap(self.width.target);
            self.ext_h.snap(self.ext_h.target);
            self.content_alpha.snap(self.content_alpha.target);
        } else {
            if self.width.step(dt) {
                active = true;
            }
            if self.ext_h.step(dt) {
                active = true;
            }
            if self.content_alpha.step(dt) {
                active = true;
            }
        }
        if media_playing
            && matches!(self.view, NotchView::HoverPeek | NotchView::Expanded)
            && self.ext_h.value > 8.0
            && !reduced_motion
        {
            self.eq_phase = (self.eq_phase + dt * 9.0).rem_euclid(std::f32::consts::TAU);
            active = true;
        }
        if self.revert_at.is_some() {
            active = true;
        }
        active
    }

    pub fn point_in_notch(&self, x_dip: f32, y_dip: f32, bar_h_dip: f32) -> bool {
        if self.ext_h.value <= 0.5 {
            return false;
        }
        let r = self.last_notch_rect;
        y_dip >= bar_h_dip - 1.0 && y_dip <= r.bottom && x_dip >= r.left - 12.0 && x_dip <= r.right + 12.0
    }

    pub fn hit_test(&self, x_dip: f32, y_dip: f32) -> Option<NotchHitAction> {
        if let Some((sr, dur)) = self.seek_bar_rect {
            if dur > 0
                && x_dip >= sr.left
                && x_dip <= sr.right
                && y_dip >= sr.top - 5.0
                && y_dip <= sr.bottom + 5.0
            {
                let frac = ((x_dip - sr.left) / (sr.right - sr.left).max(1.0)).clamp(0.0, 1.0);
                return Some(NotchHitAction::SeekAt((frac * dur as f32).round() as u32));
            }
        }
        for &(r, act) in self.hit_rects.iter().rev() {
            if x_dip >= r.left && x_dip <= r.right && y_dip >= r.top && y_dip <= r.bottom {
                return Some(act);
            }
        }
        if self.ext_h.value > 8.0
            && x_dip >= self.last_notch_rect.left
            && x_dip <= self.last_notch_rect.right
            && y_dip >= self.last_notch_rect.top
            && y_dip <= self.last_notch_rect.bottom
        {
            return match self.view {
                NotchView::Notification { .. } => Some(NotchHitAction::OpenNotificationCenter),
                _ => Some(NotchHitAction::ToggleExpand),
            };
        }
        None
    }

    pub fn execute_action(&mut self, act: NotchHitAction, media: Option<&MediaTrackInfo>) -> bool {
        match act {
            NotchHitAction::ToggleExpand => self.toggle_expand(),
            NotchHitAction::OpenNotificationCenter => {
                open_windows_notification_center();
                self.collapse_to_resting();
                true
            }
            NotchHitAction::FocusMediaApp => {
                if let Some(m) = media {
                    focus_media_source_window(&m.source_app, &m.title);
                }
                false
            }
            NotchHitAction::Prev => {
                if let Some(m) = media {
                    control_media_session_async(&m.source_app, MediaControlCmd::Previous);
                }
                false
            }
            NotchHitAction::PlayPause => {
                if let Some(m) = media {
                    control_media_session_async(&m.source_app, MediaControlCmd::TogglePlayPause);
                }
                false
            }
            NotchHitAction::Next => {
                if let Some(m) = media {
                    control_media_session_async(&m.source_app, MediaControlCmd::Next);
                }
                false
            }
            NotchHitAction::SeekBack15 => {
                if let Some(m) = media {
                    let src = m.source_app.clone();
                    let next = m.position_secs.saturating_sub(15);
                    std::thread::spawn(move || seek_media_session(&src, next));
                }
                false
            }
            NotchHitAction::SeekFwd15 => {
                if let Some(m) = media {
                    let src = m.source_app.clone();
                    let next = (m.position_secs.saturating_add(15)).min(m.duration_secs.max(m.position_secs + 15));
                    std::thread::spawn(move || seek_media_session(&src, next));
                }
                false
            }
            NotchHitAction::SeekAt(sec) => {
                if let Some(m) = media {
                    let src = m.source_app.clone();
                    std::thread::spawn(move || seek_media_session(&src, sec));
                }
                false
            }
        }
    }

    /// Updates OS click-through `HRGN` so Chrome/Explorer tabs left & right of the notch
    /// remain 100% clickable while the notch is dropped down.
    pub fn sync_window_rgn(&mut self, hwnd: HWND, screen_w_px: i32, bar_h_px: i32, dpi: f32) {
        let ext_dip = self.ext_h.value.max(0.0);
        if ext_dip <= 0.5 {
            if self.last_applied_rgn.take().is_some() {
                unsafe {
                    let _ = SetWindowRgn(hwnd, None, true);
                }
            }
            return;
        }
        let s = dpi / 96.0;
        let ext_px = (ext_dip * s).ceil() as i32;
        let ear_px = (REST_EAR_PAD_DIP * s).ceil() as i32;
        let left = ((self.last_notch_rect.left * s).floor() as i32 - ear_px).max(0);
        let right = ((self.last_notch_rect.right * s).ceil() as i32 + ear_px).min(screen_w_px);
        let key = (screen_w_px, bar_h_px, left, right, ext_px);
        if self.last_applied_rgn == Some(key) {
            return;
        }
        unsafe {
            let r_bar = CreateRectRgn(0, 0, screen_w_px, bar_h_px);
            let r_notch = CreateRectRgn(left, bar_h_px - 1, right, bar_h_px + ext_px + 2);
            if !r_bar.is_invalid() && !r_notch.is_invalid() {
                let _ = CombineRgn(r_bar, r_bar, r_notch, RGN_OR);
                let _ = DeleteObject(r_notch);
                if SetWindowRgn(hwnd, r_bar, true) == 0 {
                    let _ = DeleteObject(r_bar);
                } else {
                    self.last_applied_rgn = Some(key);
                }
            } else {
                if !r_bar.is_invalid() {
                    let _ = DeleteObject(r_bar);
                }
                if !r_notch.is_invalid() {
                    let _ = DeleteObject(r_notch);
                }
            }
        }
    }

    pub fn update_artwork(&mut self, surface: &GfxSurface, key: String, w: u32, h: u32, bgra: &[u8]) {
        self.last_art_key = key;
        self.art_bitmap = surface.create_icon_bitmap(w, h, bgra).ok();
    }

    pub fn clear_artwork(&mut self) {
        self.last_art_key.clear();
        self.art_bitmap = None;
    }

    /// Renders compact inline LEDs / mini equalizer / running timer chip right inside TopBar rest zone.
    pub fn draw_inline_indicators(
        &self,
        surface: &GfxSurface,
        anchor_x: f32,
        bar_h_dip: f32,
        media: Option<&MediaTrackInfo>,
        mic: &MicrophoneUsageState,
        timer: Option<&IslandTimerSnapshot>,
        tokens: &DesignTokens,
    ) -> f32 {
        let mut cx = anchor_x;
        let cy = bar_h_dip * 0.5;
        unsafe {
            let ctx = &surface.d2d_ctx;
            // Privacy LEDs (macOS orange mic + green camera)
            if mic.active {
                if let Ok(b) = surface.get_or_create_brush(D2D1_COLOR_F {
                    r: 1.0,
                    g: 0.62,
                    b: 0.04,
                    a: 0.96,
                }) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx + 4.0, y: cy },
                            radiusX: 3.0,
                            radiusY: 3.0,
                        },
                        &b,
                    );
                }
                cx += 11.0;
            }
            if self.camera_active {
                if let Ok(b) = surface.get_or_create_brush(D2D1_COLOR_F {
                    r: 0.19,
                    g: 0.82,
                    b: 0.35,
                    a: 0.96,
                }) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx + 4.0, y: cy },
                            radiusX: 3.0,
                            radiusY: 3.0,
                        },
                        &b,
                    );
                }
                cx += 11.0;
            }
            if media.map(|m| m.is_playing && m.has_track()).unwrap_or(false) {
                draw_mini_eq(surface, cx + 1.0, cy, 12.0, self.eq_phase, tokens.accent, true);
                cx += 16.0;
            }
            if let Some(t) = timer {
                let txt = fmt_mmss(t.display_secs);
                let pill_w = 42.0;
                let pr = D2D_RECT_F {
                    left: cx + 2.0,
                    top: cy - 8.5,
                    right: cx + 2.0 + pill_w,
                    bottom: cy + 8.5,
                };
                let bg = if t.finished {
                    color_with_alpha(tokens.danger, 0.86)
                } else {
                    color_with_alpha(tokens.accent_soft, 0.90)
                };
                if let Ok(pb) = surface.get_or_create_brush(bg) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: pr,
                            radiusX: 8.5,
                            radiusY: 8.5,
                        },
                        &pb,
                    );
                }
                let fg = if t.finished { tokens.text } else { tokens.accent };
                if let (Ok(fmt), Ok(tb)) = (
                    surface.create_font_ex(10.5, FontWeight::Bold, TextAlign::Center, false),
                    surface.get_or_create_brush(fg),
                ) {
                    let w: Vec<u16> = txt.encode_utf16().collect();
                    ctx.DrawText(
                        &w,
                        &fmt,
                        &pr,
                        &tb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                cx += pill_w + 6.0;
            }
        }
        cx - anchor_x
    }

    /// Renders the seamless downward-flowing Notch attached directly to TopBar's bottom edge.
    pub fn render_notch_dropdown(
        &mut self,
        surface: &GfxSurface,
        screen_w_dip: f32,
        bar_h_dip: f32,
        bar_bg: [f32; 4],
        media: Option<&MediaTrackInfo>,
        mic: &MicrophoneUsageState,
        timer: Option<&IslandTimerSnapshot>,
        tokens: &DesignTokens,
        rtl: bool,
    ) {
        self.hit_rects.clear();
        self.seek_bar_rect = None;
        let ext_h = self.ext_h.value.max(0.0);
        if ext_h <= 0.5 {
            self.last_notch_rect = D2D_RECT_F::default();
            return;
        }
        let w = self.width.value.clamp(120.0, screen_w_dip - 32.0);
        let cx = screen_w_dip * 0.5;
        let left = cx - w * 0.5;
        let right = cx + w * 0.5;
        let top = bar_h_dip - 1.0; // 1px overlap eliminates hairline seam
        let bottom = bar_h_dip + ext_h;
        self.last_notch_rect = D2D_RECT_F {
            left,
            top,
            right,
            bottom,
        };

        let ear_r = (ext_h * 0.28).clamp(6.0, 14.0);
        let bot_r = (ext_h * 0.36).clamp(10.0, 22.0);
        let alpha = self.content_alpha.value.clamp(0.0, 1.0);

        unsafe {
            let ctx = &surface.d2d_ctx;
            // Draw filled seamless concave-ear notch polygon matching TopBar color
            if let Ok(geo) = surface.d2d_factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(
                        D2D_POINT_2F {
                            x: left - ear_r,
                            y: top,
                        },
                        D2D1_FIGURE_BEGIN_FILLED,
                    );
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: left, y: top },
                        point2: D2D_POINT_2F { x: left, y: top + ear_r * 0.35 },
                        point3: D2D_POINT_2F { x: left, y: top + ear_r },
                    });
                    sink.AddLine(D2D_POINT_2F {
                        x: left,
                        y: bottom - bot_r,
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: left, y: bottom },
                        point2: D2D_POINT_2F { x: left + bot_r * 0.3, y: bottom },
                        point3: D2D_POINT_2F { x: left + bot_r, y: bottom },
                    });
                    sink.AddLine(D2D_POINT_2F {
                        x: right - bot_r,
                        y: bottom,
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: right, y: bottom },
                        point2: D2D_POINT_2F { x: right, y: bottom - bot_r * 0.3 },
                        point3: D2D_POINT_2F { x: right, y: bottom - bot_r },
                    });
                    sink.AddLine(D2D_POINT_2F {
                        x: right,
                        y: top + ear_r,
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: right, y: top + ear_r * 0.35 },
                        point2: D2D_POINT_2F { x: right, y: top },
                        point3: D2D_POINT_2F { x: right + ear_r, y: top },
                    });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();

                    // Slightly richer glass tint than bar edge for crystal readability over white pages
                    let fill_col = D2D1_COLOR_F {
                        r: bar_bg[0],
                        g: bar_bg[1],
                        b: bar_bg[2],
                        a: bar_bg[3].max(0.86).min(0.97),
                    };
                    if let Ok(fb) = surface.get_or_create_brush(fill_col) {
                        ctx.FillGeometry(&geo, &fb, None);
                    }
                }
            }

            // Crisp specular rim strictly along outer notch curve (open top -> zero seam with TopBar!)
            if let Ok(rim_geo) = surface.d2d_factory.CreatePathGeometry() {
                if let Ok(sink) = rim_geo.Open() {
                    sink.BeginFigure(
                        D2D_POINT_2F {
                            x: left - ear_r,
                            y: top + 0.5,
                        },
                        D2D1_FIGURE_BEGIN_HOLLOW,
                    );
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: left, y: top + 0.5 },
                        point2: D2D_POINT_2F { x: left, y: top + ear_r * 0.35 },
                        point3: D2D_POINT_2F { x: left, y: top + ear_r },
                    });
                    sink.AddLine(D2D_POINT_2F {
                        x: left,
                        y: bottom - bot_r,
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: left, y: bottom - 0.5 },
                        point2: D2D_POINT_2F { x: left + bot_r * 0.3, y: bottom - 0.5 },
                        point3: D2D_POINT_2F { x: left + bot_r, y: bottom - 0.5 },
                    });
                    sink.AddLine(D2D_POINT_2F {
                        x: right - bot_r,
                        y: bottom - 0.5,
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: right, y: bottom - 0.5 },
                        point2: D2D_POINT_2F { x: right, y: bottom - bot_r * 0.3 },
                        point3: D2D_POINT_2F { x: right, y: bottom - bot_r },
                    });
                    sink.AddLine(D2D_POINT_2F {
                        x: right,
                        y: top + ear_r,
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: right, y: top + ear_r * 0.35 },
                        point2: D2D_POINT_2F { x: right, y: top + 0.5 },
                        point3: D2D_POINT_2F { x: right + ear_r, y: top + 0.5 },
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    if let Ok(rb) = surface.get_or_create_brush(color_with_alpha(tokens.border, 0.72)) {
                        ctx.DrawGeometry(&rim_geo, &rb, 1.0, None);
                    }
                }
            }

            if alpha <= 0.05 {
                return;
            }
            let content = D2D_RECT_F {
                left: left + 16.0,
                top: bar_h_dip + 6.0,
                right: right - 16.0,
                bottom: bottom - 8.0,
            };
            match &self.view {
                NotchView::Resting => {}
                NotchView::LayoutFlash { code } => {
                    draw_text_op(
                        surface,
                        code,
                        14.0,
                        FontWeight::Bold,
                        TextAlign::Center,
                        false,
                        content,
                        tokens.accent,
                        alpha,
                    );
                }
                NotchView::HudToast { message } => {
                    draw_text_op(
                        surface,
                        message,
                        12.5,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                        content,
                        tokens.text,
                        alpha,
                    );
                }
                NotchView::Notification {
                    app_name,
                    title,
                    body,
                    ..
                } => {
                    let dot_x = if rtl { content.right - 4.0 } else { content.left + 4.0 };
                    if let Ok(ab) = surface.get_or_create_brush(tokens.accent) {
                        ab.SetOpacity(alpha);
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: dot_x,
                                    y: content.top + 8.0,
                                },
                                radiusX: 3.5,
                                radiusY: 3.5,
                            },
                            &ab,
                        );
                        ab.SetOpacity(1.0);
                    }
                    let tl = if rtl { content.left } else { content.left + 14.0 };
                    let tr = if rtl { content.right - 14.0 } else { content.right };
                    draw_text_op(
                        surface,
                        app_name,
                        11.0,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        rtl,
                        D2D_RECT_F {
                            left: tl,
                            top: content.top,
                            right: tr,
                            bottom: content.top + 16.0,
                        },
                        tokens.text_secondary,
                        alpha,
                    );
                    draw_text_op(
                        surface,
                        title,
                        13.0,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        rtl,
                        D2D_RECT_F {
                            left: content.left,
                            top: content.top + 18.0,
                            right: content.right,
                            bottom: content.top + 36.0,
                        },
                        tokens.text,
                        alpha,
                    );
                    if !body.is_empty() {
                        draw_text_op(
                            surface,
                            body,
                            11.5,
                            FontWeight::Regular,
                            TextAlign::Leading,
                            rtl,
                            D2D_RECT_F {
                                left: content.left,
                                top: content.top + 37.0,
                                right: content.right,
                                bottom: content.bottom,
                            },
                            tokens.text_secondary,
                            alpha,
                        );
                    }
                    self.hit_rects
                        .push((self.last_notch_rect, NotchHitAction::OpenNotificationCenter));
                }
                NotchView::HoverPeek => {
                    if let Some(m) = media.filter(|m| m.has_track()) {
                        let art_sz = 34.0;
                        let art_r = D2D_RECT_F {
                            left: content.left,
                            top: content.top + (content.bottom - content.top - art_sz) * 0.5,
                            right: content.left + art_sz,
                            bottom: content.top + (content.bottom - content.top + art_sz) * 0.5,
                        };
                        self.draw_artwork(surface, art_r, 8.0, tokens, alpha);
                        self.hit_rects.push((art_r, NotchHitAction::FocusMediaApp));
                        let tx_l = art_r.right + 10.0;
                        let tx_r = content.right - 92.0;
                        draw_text_op(
                            surface,
                            &m.title,
                            12.5,
                            FontWeight::SemiBold,
                            TextAlign::Leading,
                            rtl,
                            D2D_RECT_F {
                                left: tx_l,
                                top: art_r.top,
                                right: tx_r,
                                bottom: art_r.top + 18.0,
                            },
                            tokens.text,
                            alpha,
                        );
                        draw_text_op(
                            surface,
                            &m.artist,
                            11.0,
                            FontWeight::Regular,
                            TextAlign::Leading,
                            rtl,
                            D2D_RECT_F {
                                left: tx_l,
                                top: art_r.top + 18.0,
                                right: tx_r,
                                bottom: art_r.bottom,
                            },
                            tokens.text_secondary,
                            alpha,
                        );
                        let cy = (art_r.top + art_r.bottom) * 0.5;
                        self.draw_compact_transport(
                            surface,
                            content.right - 84.0,
                            cy,
                            m.is_playing,
                            tokens,
                            alpha,
                        );
                    } else if let Some(t) = timer {
                        let txt = format!(
                            "{}  •  {}",
                            if t.is_stopwatch { "Stopwatch" } else { "Timer" },
                            fmt_mmss(t.display_secs)
                        );
                        draw_text_op(
                            surface,
                            &txt,
                            13.5,
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            rtl,
                            content,
                            if t.finished { tokens.danger } else { tokens.accent },
                            alpha,
                        );
                    } else {
                        let now = LocalDateTime::now();
                        let kb = get_keyboard_layout_code();
                        let summary = if kb.is_empty() {
                            format!("{:02}.{:02}.{}", now.day, now.month, now.year)
                        } else {
                            format!("{:02}.{:02}.{}   •   {}", now.day, now.month, now.year, kb)
                        };
                        draw_text_op(
                            surface,
                            &summary,
                            12.5,
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            rtl,
                            content,
                            tokens.text,
                            alpha,
                        );
                    }
                }
                NotchView::Expanded => {
                    let mut y = content.top + 2.0;
                    if let Some(m) = media.filter(|m| m.has_track()) {
                        let art_sz = 48.0;
                        let art_r = D2D_RECT_F {
                            left: content.left,
                            top: y,
                            right: content.left + art_sz,
                            bottom: y + art_sz,
                        };
                        self.draw_artwork(surface, art_r, 10.0, tokens, alpha);
                        self.hit_rects.push((art_r, NotchHitAction::FocusMediaApp));

                        let tx_l = art_r.right + 12.0;
                        let tx_r = content.right - 22.0;
                        draw_text_op(
                            surface,
                            &m.title,
                            13.5,
                            FontWeight::SemiBold,
                            TextAlign::Leading,
                            rtl,
                            D2D_RECT_F {
                                left: tx_l,
                                top: y + 4.0,
                                right: tx_r,
                                bottom: y + 24.0,
                            },
                            tokens.text,
                            alpha,
                        );
                        draw_text_op(
                            surface,
                            &m.artist,
                            11.5,
                            FontWeight::Regular,
                            TextAlign::Leading,
                            rtl,
                            D2D_RECT_F {
                                left: tx_l,
                                top: y + 24.0,
                                right: tx_r,
                                bottom: y + 42.0,
                            },
                            tokens.text_secondary,
                            alpha,
                        );
                        self.hit_rects.push((
                            D2D_RECT_F {
                                left: tx_l,
                                top: y,
                                right: tx_r,
                                bottom: y + art_sz,
                            },
                            NotchHitAction::FocusMediaApp,
                        ));
                        draw_mini_eq(
                            surface,
                            content.right - 14.0,
                            y + art_sz * 0.5,
                            14.0,
                            self.eq_phase,
                            tokens.accent,
                            m.is_playing,
                        );

                        // Seekable progress bar
                        let bar_y = y + art_sz + 14.0;
                        let pos_txt = fmt_mmss(m.position_secs);
                        let dur_txt = fmt_mmss(m.duration_secs);
                        draw_text_op(
                            surface,
                            &pos_txt,
                            10.0,
                            FontWeight::Regular,
                            TextAlign::Leading,
                            false,
                            D2D_RECT_F {
                                left: content.left,
                                top: bar_y - 6.0,
                                right: content.left + 36.0,
                                bottom: bar_y + 8.0,
                            },
                            tokens.text_secondary,
                            alpha,
                        );
                        draw_text_op(
                            surface,
                            &dur_txt,
                            10.0,
                            FontWeight::Regular,
                            TextAlign::Trailing,
                            false,
                            D2D_RECT_F {
                                left: content.right - 36.0,
                                top: bar_y - 6.0,
                                right: content.right,
                                bottom: bar_y + 8.0,
                            },
                            tokens.text_secondary,
                            alpha,
                        );
                        let track_r = D2D_RECT_F {
                            left: content.left + 40.0,
                            top: bar_y - 2.0,
                            right: content.right - 40.0,
                            bottom: bar_y + 2.0,
                        };
                        let prog = if m.duration_secs > 0 {
                            (m.position_secs as f32 / m.duration_secs as f32).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        if let Ok(trb) =
                            surface.get_or_create_brush(color_with_alpha(tokens.text_secondary, 0.30))
                        {
                            trb.SetOpacity(alpha);
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: track_r,
                                    radiusX: 2.0,
                                    radiusY: 2.0,
                                },
                                &trb,
                            );
                            trb.SetOpacity(1.0);
                        }
                        if prog > 0.005 {
                            let fill_r = D2D_RECT_F {
                                right: track_r.left + (track_r.right - track_r.left) * prog,
                                ..track_r
                            };
                            if let Ok(fb) = surface.get_or_create_brush(tokens.accent) {
                                fb.SetOpacity(alpha);
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: fill_r,
                                        radiusX: 2.0,
                                        radiusY: 2.0,
                                    },
                                    &fb,
                                );
                                fb.SetOpacity(1.0);
                            }
                        }
                        self.seek_bar_rect = Some((track_r, m.duration_secs));

                        // Harmonious 5-button row: Prev | -15 | Play/Pause | +15 | Next
                        let btn_cy = bar_y + 26.0;
                        let mid = (content.left + content.right) * 0.5;
                        let specs: [(f32, f32, NotchHitAction); 5] = [
                            (mid - 92.0, 26.0, NotchHitAction::Prev),
                            (mid - 48.0, 32.0, NotchHitAction::SeekBack15),
                            (mid, 34.0, NotchHitAction::PlayPause),
                            (mid + 48.0, 32.0, NotchHitAction::SeekFwd15),
                            (mid + 92.0, 26.0, NotchHitAction::Next),
                        ];
                        for (bx, bw, act) in specs {
                            let br = D2D_RECT_F {
                                left: bx - bw * 0.5,
                                top: btn_cy - 14.0,
                                right: bx + bw * 0.5,
                                bottom: btn_cy + 14.0,
                            };
                            let hov = self.hover_action == Some(act);
                            let is_play = act == NotchHitAction::PlayPause;
                            let bg = if is_play {
                                if hov {
                                    tokens.accent_hover
                                } else {
                                    tokens.accent
                                }
                            } else if hov {
                                tokens.surface_hover
                            } else {
                                color_with_alpha(tokens.pill_glass_bg, 0.55)
                            };
                            if let Ok(bb) = surface.get_or_create_brush(bg) {
                                bb.SetOpacity(alpha);
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: br,
                                        radiusX: 14.0,
                                        radiusY: 14.0,
                                    },
                                    &bb,
                                );
                                bb.SetOpacity(1.0);
                            }
                            let fg = if is_play {
                                color_with_alpha(
                                    D2D1_COLOR_F {
                                        r: 1.0,
                                        g: 1.0,
                                        b: 1.0,
                                        a: 1.0,
                                    },
                                    alpha,
                                )
                            } else {
                                color_with_alpha(tokens.text, alpha)
                            };
                            match act {
                                NotchHitAction::Prev => {
                                    let _ = draw_vec_media_prev(surface, bx, btn_cy, 12.0, fg);
                                }
                                NotchHitAction::PlayPause => {
                                    if m.is_playing {
                                        let _ = draw_vec_media_pause(surface, bx, btn_cy, 12.0, fg);
                                    } else {
                                        let _ = draw_vec_media_play(surface, bx, btn_cy, 12.0, fg);
                                    }
                                }
                                NotchHitAction::Next => {
                                    let _ = draw_vec_media_next(surface, bx, btn_cy, 12.0, fg);
                                }
                                NotchHitAction::SeekBack15 => {
                                    draw_text_op(
                                        surface,
                                        "−15",
                                        10.5,
                                        FontWeight::SemiBold,
                                        TextAlign::Center,
                                        false,
                                        br,
                                        tokens.text,
                                        alpha,
                                    );
                                }
                                NotchHitAction::SeekFwd15 => {
                                    draw_text_op(
                                        surface,
                                        "+15",
                                        10.5,
                                        FontWeight::SemiBold,
                                        TextAlign::Center,
                                        false,
                                        br,
                                        tokens.text,
                                        alpha,
                                    );
                                }
                                _ => {}
                            }
                            self.hit_rects.push((br, act));
                        }
                        y = btn_cy + 20.0;
                    } else {
                        let now = LocalDateTime::now();
                        let kb = get_keyboard_layout_code();
                        let hdr = format!("{:02}.{:02}.{}   •   {}", now.day, now.month, now.year, kb);
                        draw_text_op(
                            surface,
                            &hdr,
                            14.0,
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            rtl,
                            D2D_RECT_F {
                                left: content.left,
                                top: y + 10.0,
                                right: content.right,
                                bottom: y + 34.0,
                            },
                            tokens.text,
                            alpha,
                        );
                        y += 46.0;
                    }

                    // Bottom status strip: active widget timer + mic/camera privacy LEDs
                    let strip_r = D2D_RECT_F {
                        left: content.left,
                        top: y,
                        right: content.right,
                        bottom: content.bottom,
                    };
                    let mut parts: Vec<String> = Vec::new();
                    if let Some(t) = timer {
                        parts.push(format!(
                            "{} {}",
                            if t.is_stopwatch { "Stopwatch" } else { "Timer" },
                            fmt_mmss(t.display_secs)
                        ));
                    }
                    if mic.active {
                        let n = mic.primary_app_names();
                        parts.push(if n.is_empty() {
                            "Mic".into()
                        } else {
                            format!("Mic: {n}")
                        });
                    }
                    if self.camera_active {
                        parts.push("Camera".into());
                    }
                    if !parts.is_empty() {
                        draw_text_op(
                            surface,
                            &parts.join("   •   "),
                            10.5,
                            FontWeight::Medium,
                            TextAlign::Center,
                            rtl,
                            strip_r,
                            tokens.text_secondary,
                            alpha,
                        );
                    }
                }
            }
        }
    }

    fn draw_artwork(
        &self,
        surface: &GfxSurface,
        r: D2D_RECT_F,
        rad: f32,
        tokens: &DesignTokens,
        alpha: f32,
    ) {
        unsafe {
            let ctx = &surface.d2d_ctx;
            if let Some(ref bmp) = self.art_bitmap {
                if let Ok(geo) = surface.d2d_factory.CreateRoundedRectangleGeometry(
                    &D2D1_ROUNDED_RECT {
                        rect: r,
                        radiusX: rad,
                        radiusY: rad,
                    },
                ) {
                    if let Ok(layer) = ctx.CreateLayer(Some(&D2D_SIZE_F {
                        width: r.right - r.left,
                        height: r.bottom - r.top,
                    })) {
                        let mut params = D2D1_LAYER_PARAMETERS1 {
                            contentBounds: r,
                            geometricMask: std::mem::ManuallyDrop::new(Some(geo.into())),
                            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                            opacity: alpha,
                            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                            ..Default::default()
                        };
                        ctx.PushLayer(&params, &layer);
                        ctx.DrawBitmap(
                            &bmp.bitmap,
                            Some(&r),
                            alpha,
                            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                            None,
                            None,
                        );
                        ctx.PopLayer();
                        std::mem::ManuallyDrop::drop(&mut params.geometricMask);
                        return;
                    }
                }
            }
            if let Ok(bg) = surface.get_or_create_brush(color_with_alpha(tokens.accent_soft, 0.85))
            {
                bg.SetOpacity(alpha);
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: r,
                        radiusX: rad,
                        radiusY: rad,
                    },
                    &bg,
                );
                bg.SetOpacity(1.0);
            }
            let _ = draw_vec_music_note(
                surface,
                (r.left + r.right) * 0.5,
                (r.top + r.bottom) * 0.5,
                (r.bottom - r.top) * 0.45,
                color_with_alpha(tokens.accent, alpha),
            );
        }
    }

    fn draw_compact_transport(
        &mut self,
        surface: &GfxSurface,
        start_x: f32,
        cy: f32,
        is_playing: bool,
        tokens: &DesignTokens,
        alpha: f32,
    ) {
        let items = [
            (NotchHitAction::Prev, start_x + 12.0),
            (NotchHitAction::PlayPause, start_x + 40.0),
            (NotchHitAction::Next, start_x + 68.0),
        ];
        unsafe {
            for (act, cx) in items {
                let br = D2D_RECT_F {
                    left: cx - 12.0,
                    top: cy - 12.0,
                    right: cx + 12.0,
                    bottom: cy + 12.0,
                };
                if self.hover_action == Some(act) {
                    if let Ok(hb) = surface.get_or_create_brush(tokens.surface_hover) {
                        hb.SetOpacity(alpha);
                        surface.d2d_ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: 11.5,
                                radiusY: 11.5,
                            },
                            &hb,
                        );
                        hb.SetOpacity(1.0);
                    }
                }
                let fg = color_with_alpha(tokens.text, alpha);
                match act {
                    NotchHitAction::Prev => {
                        let _ = draw_vec_media_prev(surface, cx, cy, 10.5, fg);
                    }
                    NotchHitAction::PlayPause => {
                        if is_playing {
                            let _ = draw_vec_media_pause(surface, cx, cy, 10.5, fg);
                        } else {
                            let _ = draw_vec_media_play(surface, cx, cy, 10.5, fg);
                        }
                    }
                    NotchHitAction::Next => {
                        let _ = draw_vec_media_next(surface, cx, cy, 10.5, fg);
                    }
                    _ => {}
                }
                self.hit_rects.push((br, act));
            }
        }
    }
}

fn fmt_mmss(secs: u32) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{m}:{s:02}")
}

unsafe fn draw_mini_eq(
    surface: &GfxSurface,
    left: f32,
    cy: f32,
    max_h: f32,
    phase: f32,
    color: D2D1_COLOR_F,
    playing: bool,
) {
    if let Ok(b) = surface.get_or_create_brush(color) {
        for i in 0..4 {
            let amp = if playing {
                0.28 + 0.72 * ((phase + i as f32 * 1.15).sin() * 0.5 + 0.5)
            } else {
                0.22
            };
            let bh = (max_h * amp).max(3.0);
            let x = left + i as f32 * 3.0;
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: cy - bh * 0.5,
                        right: x + 2.0,
                        bottom: cy + bh * 0.5,
                    },
                    radiusX: 1.0,
                    radiusY: 1.0,
                },
                &b,
            );
        }
    }
}

unsafe fn draw_text_op(
    surface: &GfxSurface,
    text: &str,
    size: f32,
    weight: FontWeight,
    align: TextAlign,
    rtl: bool,
    rect: D2D_RECT_F,
    color: D2D1_COLOR_F,
    opacity: f32,
) {
    if opacity <= 0.01 {
        return;
    }
    if let (Ok(fmt), Ok(b)) = (
        surface.create_font_ex(size, weight, align, rtl),
        surface.get_or_create_brush(color),
    ) {
        b.SetOpacity(opacity.clamp(0.0, 1.0));
        let w: Vec<u16> = text.encode_utf16().collect();
        surface.d2d_ctx.DrawText(
            &w,
            &fmt,
            &rect,
            &b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
        b.SetOpacity(1.0);
    }
}
