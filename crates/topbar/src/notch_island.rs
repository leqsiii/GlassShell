//! Seamless TopBar-Integrated **Glass Island** (MacBook-style concave Notch).
//!
//! Renders directly inside TopBar's own `GfxSurface`, flowing seamlessly downward from
//! `y = bar_h` with cubic-Bézier concave "ear" fillets and deep obsidian frosted glass
//! (guaranteed WCAG AAA contrast regardless of adaptive TopBar tab colors).
//!
//! - Click-through safety: while `ext_h > 0`, applies an OS `HRGN` uniting `[0..w, 0..bar_h]`
//!   and the padded notch rect so browser/IDE tabs left & right of the notch stay 100% clickable.
//! - Zero-idle CPU: shrinks back to `bar_h`, clears `HRGN`, and sleeps WASAPI loopback capture
//!   the instant playback pauses, fullscreen engages, or the notch settles in `Resting`.
//! - Features: live WASAPI 4-band beat-synced equalizer, center-cropped SMTC album art
//!   (click to focus player), seekable progress bar, `‹ / −15 / ❚❚ / +15 / ›` transport controls,
//!   1-click Calendar pill, live widget Timer/Stopwatch chip, macOS orange/green Mic/Camera
//!   privacy LEDs, incoming notifications, layout flashes, and compact system HUD toasts.

use glass_core::{Spring, SpringConfig};
use glass_gfx::{
    color_with_alpha, draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play,
    draw_vec_media_prev, draw_vec_music_note, DesignTokens, FontWeight, GfxSurface, IconBitmap,
    TextAlign,
};
use glass_powertools::{IslandEvent, IslandTimerSnapshot};
use glass_win_shell::{
    audio_viz_beat_pulse, audio_viz_levels, control_media_session_async,
    focus_media_source_window, get_keyboard_layout_code, is_camera_in_use,
    open_windows_notification_center, seek_media_session, LocalDateTime, MediaControlCmd,
    MediaTrackInfo, MicrophoneUsageState,
};
use std::time::{Duration, Instant};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D_POINT_2F, D2D_RECT_F,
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

const REST_EAR_PAD_DIP: f32 = 18.0;
const MEDIA_GLANCE_TTL: Duration = Duration::from_millis(5_200);
const LAYOUT_FLASH_TTL: Duration = Duration::from_millis(1_350);
const HUD_TTL: Duration = Duration::from_millis(2_300);
const NOTIF_TTL: Duration = Duration::from_millis(5_500);
const HOVER_LEAVE_GRACE: Duration = Duration::from_millis(210);
pub const NOTCH_MAX_EXT_DIP: f32 = 152.0;

// Apple Dynamic Island-inspired asymmetric springs: snappy organic open, crisp fast tuck-in.
const NOTCH_WIDTH_OPEN: SpringConfig = SpringConfig {
    stiffness: 420.0,
    damping: 35.5,
    mass: 1.0,
    epsilon: 0.15,
};
const NOTCH_HEIGHT_OPEN: SpringConfig = SpringConfig {
    stiffness: 450.0,
    damping: 37.5,
    mass: 1.0,
    epsilon: 0.12,
};
const NOTCH_CONTENT_OPEN: SpringConfig = SpringConfig {
    stiffness: 620.0,
    damping: 49.0,
    mass: 1.0,
    epsilon: 0.004,
};
const NOTCH_CLOSE: SpringConfig = SpringConfig {
    stiffness: 560.0,
    damping: 47.4,
    mass: 1.0,
    epsilon: 0.15,
};
const NOTCH_CONTENT_CLOSE: SpringConfig = SpringConfig {
    stiffness: 780.0,
    damping: 55.8,
    mass: 1.0,
    epsilon: 0.004,
};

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
    OpenCalendar,
    OpenNotificationCenter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotchActionResult {
    None,
    Redraw,
    OpenCalendar,
}

/// Computes guaranteed high-contrast obsidian notch background tinted subtly (<= 8%) by the
/// active adaptive TopBar hue so white text & equalizer stay crystal readable on neon/white tabs.
pub(crate) fn compute_obsidian_notch_bg(bar_bg: [f32; 4]) -> D2D1_COLOR_F {
    let base_r = 0.045_f32;
    let base_g = 0.048_f32;
    let base_b = 0.064_f32;
    let tint = 0.08_f32;
    let r = (base_r * (1.0 - tint) + bar_bg[0].clamp(0.0, 1.0) * tint).min(0.14);
    let g = (base_g * (1.0 - tint) + bar_bg[1].clamp(0.0, 1.0) * tint).min(0.14);
    let b = (base_b * (1.0 - tint) + bar_bg[2].clamp(0.0, 1.0) * tint).min(0.16);
    D2D1_COLOR_F { r, g, b, a: 0.94 }
}

/// Ensures accent color pops cleanly against obsidian glass (e.g. if user chose a dark accent).
fn readable_notch_accent(c: D2D1_COLOR_F) -> D2D1_COLOR_F {
    let lum = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    if lum < 0.24 {
        D2D1_COLOR_F {
            r: (c.r + 0.35).clamp(0.0, 1.0),
            g: (c.g + 0.35).clamp(0.0, 1.0),
            b: (c.b + 0.42).clamp(0.0, 1.0),
            a: 0.98,
        }
    } else {
        color_with_alpha(c, 0.98)
    }
}

pub struct NotchIsland {
    pub view: NotchView,
    pub hovered: bool,
    pub hover_action: Option<NotchHitAction>,
    pub pressed_action: Option<NotchHitAction>,
    pub ext_h: Spring,
    pub width: Spring,
    pub content_alpha: Spring,
    pub eq_bars: [f32; 4],
    pub eq_phase: f32,
    pub beat_pulse: f32,
    pub revert_at: Option<Instant>,
    pub hover_leave_at: Option<Instant>,
    pub last_art_key: String,
    pub art_retry_after: Option<Instant>,
    pub art_bitmap: Option<IconBitmap>,
    pub camera_active: bool,
    pub last_cam_check: Instant,
    pub last_applied_rgn: Option<(i32, i32, i32, i32, i32)>,
    pub last_inline_rect: D2D_RECT_F,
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
            pressed_action: None,
            ext_h: Spring::new(0.0, NOTCH_HEIGHT_OPEN),
            width: Spring::new(220.0, NOTCH_WIDTH_OPEN),
            content_alpha: Spring::new(0.0, NOTCH_CONTENT_OPEN),
            eq_bars: [0.22; 4],
            eq_phase: 0.0,
            beat_pulse: 0.0,
            revert_at: None,
            hover_leave_at: None,
            last_art_key: String::new(),
            art_retry_after: None,
            art_bitmap: None,
            camera_active: false,
            last_cam_check: Instant::now() - Duration::from_secs(60),
            last_applied_rgn: None,
            last_inline_rect: D2D_RECT_F::default(),
            last_notch_rect: D2D_RECT_F::default(),
            hit_rects: Vec::new(),
            seek_bar_rect: None,
        }
    }

    pub fn current_ext_h_dip(&self) -> f32 {
        self.ext_h.value.max(0.0)
    }

    pub fn is_open_or_pending(&self) -> bool {
        self.ext_h.value > 0.5 || self.ext_h.target > 0.5 || !self.ext_h.is_settled()
    }

    pub fn collapse_to_resting(&mut self) {
        self.view = NotchView::Resting;
        self.hovered = false;
        self.hover_action = None;
        self.pressed_action = None;
        self.revert_at = None;
        self.hover_leave_at = None;
        self.retarget();
    }

    pub fn set_hovered(&mut self, inside: bool) -> bool {
        if inside {
            self.hover_leave_at = None;
            if self.hovered {
                return false;
            }
            self.hovered = true;
            if matches!(self.view, NotchView::Resting) {
                self.view = NotchView::HoverPeek;
                self.retarget();
                return true;
            }
            // Pause transient auto-revert while cursor rests on the notch.
            if self.revert_at.is_some() {
                self.revert_at = Some(Instant::now() + Duration::from_secs(30));
            }
            return false;
        }
        if !self.hovered && self.hover_leave_at.is_some() {
            return false;
        }
        self.hovered = false;
        self.hover_action = None;
        if matches!(self.view, NotchView::HoverPeek) {
            // Grace delay keeps HoverPeek open while gliding down from clock into the notch
            // across 1px gaps or fast animation ticks.
            self.hover_leave_at = Some(Instant::now() + HOVER_LEAVE_GRACE);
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
        false
    }

    pub fn toggle_expand(&mut self) -> bool {
        self.hover_leave_at = None;
        self.revert_at = None;
        self.view = match self.view {
            NotchView::Expanded => NotchView::Resting,
            _ => NotchView::Expanded,
        };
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

    pub fn can_fetch_artwork(&self, key: &str) -> bool {
        if self.art_bitmap.is_some() && self.last_art_key == key {
            return false;
        }
        if self.last_art_key == key {
            if let Some(after) = self.art_retry_after {
                if Instant::now() < after {
                    return false;
                }
            }
        }
        true
    }

    pub fn note_artwork_miss(&mut self, key: String) {
        self.last_art_key = key;
        self.art_retry_after = Some(Instant::now() + Duration::from_secs(3));
    }

    fn target_dims(&self) -> (f32, f32, f32) {
        match self.view {
            NotchView::Resting => (220.0, 0.0, 0.0),
            NotchView::HoverPeek => (348.0, 58.0, 1.0),
            NotchView::Expanded => (418.0, 146.0, 1.0),
            NotchView::LayoutFlash { .. } => (160.0, 36.0, 1.0),
            NotchView::HudToast { .. } => (272.0, 38.0, 1.0),
            NotchView::Notification { .. } => (376.0, 76.0, 1.0),
        }
    }

    fn retarget(&mut self) {
        let (tw, th, ta) = self.target_dims();
        let closing = matches!(self.view, NotchView::Resting);
        self.width.config = if closing {
            NOTCH_CLOSE
        } else {
            NOTCH_WIDTH_OPEN
        };
        self.ext_h.config = if closing {
            NOTCH_CLOSE
        } else {
            NOTCH_HEIGHT_OPEN
        };
        self.content_alpha.config = if closing {
            NOTCH_CONTENT_CLOSE
        } else {
            NOTCH_CONTENT_OPEN
        };
        self.width.set_target(tw);
        self.ext_h.set_target(th);
        self.content_alpha.set_target(ta);
    }

    pub fn step(&mut self, dt: f32, reduced_motion: bool, media_playing: bool) -> bool {
        let now = Instant::now();
        if let Some(leave_at) = self.hover_leave_at {
            if now >= leave_at && !self.hovered && matches!(self.view, NotchView::HoverPeek) {
                self.hover_leave_at = None;
                self.view = NotchView::Resting;
                self.retarget();
            }
        }
        if let Some(at) = self.revert_at {
            if now >= at && !self.hovered {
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

        // Real WASAPI loopback 4-band beat-synced equalizer — runs even in Resting for the
        // crisp inline TopBar EQ indicator while music is playing, stopping at 0% CPU on pause!
        if media_playing && !reduced_motion {
            let (levels, real_capture) = audio_viz_levels();
            let raw_pulse = audio_viz_beat_pulse();
            if real_capture {
                self.beat_pulse = self.beat_pulse * 0.72 + raw_pulse * 0.28;
                for i in 0..4 {
                    let target = levels[i].clamp(0.0, 1.0);
                    let rate = if target > self.eq_bars[i] { 0.68 } else { 0.34 };
                    self.eq_bars[i] += (target - self.eq_bars[i]) * rate;
                }
            } else {
                // Gentle low-amplitude fallback before first WASAPI packet arrives
                self.eq_phase = (self.eq_phase + dt * 5.2).rem_euclid(std::f32::consts::TAU);
                for i in 0..4 {
                    self.eq_bars[i] =
                        0.22 + 0.22 * ((self.eq_phase + i as f32 * 1.15).sin() * 0.5 + 0.5);
                }
                self.beat_pulse *= 0.85;
            }
            active = true;
        } else {
            let mut settling = false;
            for bar in &mut self.eq_bars {
                let target = 0.20;
                if (*bar - target).abs() > 0.015 {
                    *bar += (target - *bar) * 0.35;
                    settling = true;
                } else {
                    *bar = target;
                }
            }
            self.beat_pulse = 0.0;
            if settling {
                active = true;
            }
        }

        if self.revert_at.is_some() || self.hover_leave_at.is_some() {
            active = true;
        }
        active
    }

    pub fn point_in_notch(&self, x_dip: f32, y_dip: f32, bar_h_dip: f32) -> bool {
        if self.ext_h.value <= 0.5 {
            return false;
        }
        let r = self.last_notch_rect;
        y_dip >= bar_h_dip - 1.5
            && y_dip <= r.bottom + 4.0
            && x_dip >= r.left - REST_EAR_PAD_DIP
            && x_dip <= r.right + REST_EAR_PAD_DIP
    }

    pub fn point_in_inline_indicators(&self, x_dip: f32, y_dip: f32, bar_h_dip: f32) -> bool {
        let r = self.last_inline_rect;
        r.right > r.left && y_dip <= bar_h_dip && x_dip >= r.left - 4.0 && x_dip <= r.right + 4.0
    }

    pub fn hit_test(&self, x_dip: f32, y_dip: f32) -> Option<NotchHitAction> {
        if let Some((sr, dur)) = self.seek_bar_rect {
            if dur > 0
                && x_dip >= sr.left
                && x_dip <= sr.right
                && y_dip >= sr.top - 7.0
                && y_dip <= sr.bottom + 7.0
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

    pub fn execute_action(
        &mut self,
        act: NotchHitAction,
        media: Option<&MediaTrackInfo>,
    ) -> NotchActionResult {
        match act {
            NotchHitAction::ToggleExpand => {
                self.toggle_expand();
                NotchActionResult::Redraw
            }
            NotchHitAction::OpenCalendar => {
                self.collapse_to_resting();
                NotchActionResult::OpenCalendar
            }
            NotchHitAction::OpenNotificationCenter => {
                open_windows_notification_center();
                self.collapse_to_resting();
                NotchActionResult::Redraw
            }
            NotchHitAction::FocusMediaApp => {
                if let Some(m) = media {
                    focus_media_source_window(&m.source_app, &m.title);
                }
                NotchActionResult::None
            }
            NotchHitAction::Prev => {
                if let Some(m) = media {
                    control_media_session_async(&m.source_app, MediaControlCmd::Previous);
                }
                NotchActionResult::None
            }
            NotchHitAction::PlayPause => {
                if let Some(m) = media {
                    control_media_session_async(&m.source_app, MediaControlCmd::TogglePlayPause);
                }
                NotchActionResult::None
            }
            NotchHitAction::Next => {
                if let Some(m) = media {
                    control_media_session_async(&m.source_app, MediaControlCmd::Next);
                }
                NotchActionResult::None
            }
            NotchHitAction::SeekBack15 => {
                if let Some(m) = media {
                    let src = m.source_app.clone();
                    let next = m.position_secs.saturating_sub(15);
                    std::thread::spawn(move || seek_media_session(&src, next));
                }
                NotchActionResult::None
            }
            NotchHitAction::SeekFwd15 => {
                if let Some(m) = media {
                    let src = m.source_app.clone();
                    let next = m
                        .position_secs
                        .saturating_add(15)
                        .min(m.duration_secs.max(m.position_secs + 15));
                    std::thread::spawn(move || seek_media_session(&src, next));
                }
                NotchActionResult::None
            }
            NotchHitAction::SeekAt(sec) => {
                if let Some(m) = media {
                    let src = m.source_app.clone();
                    std::thread::spawn(move || seek_media_session(&src, sec));
                }
                NotchActionResult::None
            }
        }
    }

    /// Updates OS click-through `HRGN` so browser/IDE tabs left & right of the notch stay
    /// 100% clickable while the notch is dropped down.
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
        if right <= left {
            return;
        }
        let key = (screen_w_px, bar_h_px, left, right, ext_px);
        if self.last_applied_rgn == Some(key) {
            return;
        }
        unsafe {
            let r_bar = CreateRectRgn(0, 0, screen_w_px, bar_h_px);
            let r_notch = CreateRectRgn(left, bar_h_px - 2, right, bar_h_px + ext_px + 4);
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
        self.art_retry_after = None;
        self.art_bitmap = surface.create_icon_bitmap(w, h, bgra).ok();
    }

    pub fn clear_artwork(&mut self) {
        self.last_art_key.clear();
        self.art_retry_after = None;
        self.art_bitmap = None;
    }

    /// Renders compact inline privacy LEDs, live WASAPI equalizer, and running widget timer
    /// directly to the trailing side of TopBar's real center group bounds.
    pub fn draw_inline_indicators(
        &mut self,
        surface: &GfxSurface,
        anchor_x: f32,
        bar_h_dip: f32,
        media: Option<&MediaTrackInfo>,
        mic: &MicrophoneUsageState,
        timer: Option<&IslandTimerSnapshot>,
        tokens: &DesignTokens,
        accent_on_bar: D2D1_COLOR_F,
    ) -> f32 {
        let mut cx = anchor_x;
        let cy = bar_h_dip * 0.5;
        let eq_col = color_with_alpha(accent_on_bar, 0.98);
        let playing = media.map(|m| m.is_playing && m.has_track()).unwrap_or(false);
        unsafe {
            let ctx = &surface.d2d_ctx;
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
            if playing {
                draw_eq_bars(surface, cx + 2.0, cy, 13.0, self.eq_bars, eq_col);
                cx += 17.0;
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
                    color_with_alpha(tokens.danger, 0.88)
                } else {
                    color_with_alpha(eq_col, 0.24)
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
                let fg = if t.finished {
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.98,
                    }
                } else {
                    eq_col
                };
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
        let used = cx - anchor_x;
        self.last_inline_rect = if used > 0.5 {
            D2D_RECT_F {
                left: anchor_x,
                top: 0.0,
                right: cx,
                bottom: bar_h_dip,
            }
        } else {
            D2D_RECT_F::default()
        };
        used
    }

    /// Renders the seamless downward-flowing obsidian concave Notch attached directly below TopBar.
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
        let top = bar_h_dip - 1.0;
        let bottom = bar_h_dip + ext_h;
        self.last_notch_rect = D2D_RECT_F {
            left,
            top,
            right,
            bottom,
        };

        // Dedicated high-contrast obsidian palette (immune to neon/white tab tints!)
        let fill_col = compute_obsidian_notch_bg(bar_bg);
        let fg_primary = D2D1_COLOR_F {
            r: 0.97,
            g: 0.975,
            b: 0.99,
            a: 0.98,
        };
        let fg_secondary = D2D1_COLOR_F {
            r: 0.68,
            g: 0.71,
            b: 0.77,
            a: 0.92,
        };
        let accent = readable_notch_accent(tokens.accent);
        let glass_hover = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.14,
        };
        let glass_idle = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.08,
        };
        let glass_press = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.22,
        };

        let ear_r = (ext_h * 0.28).clamp(6.0, 14.0);
        let bot_r = (ext_h * 0.36).clamp(11.0, 22.0);
        // Fast content settle: materialize immediately as soon as the notch clears 4 DIP.
        let height_vis = ((ext_h - 4.0) / 22.0).clamp(0.0, 1.0);
        let alpha = (self.content_alpha.value * height_vis).clamp(0.0, 1.0);
        let y_settle = -5.0 * (1.0 - alpha);

        unsafe {
            let ctx = &surface.d2d_ctx;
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
                        point2: D2D_POINT_2F {
                            x: left,
                            y: top + ear_r * 0.35,
                        },
                        point3: D2D_POINT_2F {
                            x: left,
                            y: top + ear_r,
                        },
                    });
                    sink.AddLine(D2D_POINT_2F {
                        x: left,
                        y: bottom - bot_r,
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F { x: left, y: bottom },
                        point2: D2D_POINT_2F {
                            x: left + bot_r * 0.3,
                            y: bottom,
                        },
                        point3: D2D_POINT_2F {
                            x: left + bot_r,
                            y: bottom,
                        },
                    });
                    sink.AddLine(D2D_POINT_2F {
                        x: right - bot_r,
                        y: bottom,
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F {
                            x: right,
                            y: bottom,
                        },
                        point2: D2D_POINT_2F {
                            x: right,
                            y: bottom - bot_r * 0.3,
                        },
                        point3: D2D_POINT_2F {
                            x: right,
                            y: bottom - bot_r,
                        },
                    });
                    sink.AddLine(D2D_POINT_2F {
                        x: right,
                        y: top + ear_r,
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F {
                            x: right,
                            y: top + ear_r * 0.35,
                        },
                        point2: D2D_POINT_2F { x: right, y: top },
                        point3: D2D_POINT_2F {
                            x: right + ear_r,
                            y: top,
                        },
                    });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    if let Ok(fb) = surface.get_or_create_brush(fill_col) {
                        ctx.FillGeometry(&geo, &fb, None);
                    }
                }
            }

            // Crisp specular outer curve with subtle beat-synced glow when audio hits bass kick.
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
                        point1: D2D_POINT_2F {
                            x: left,
                            y: top + 0.5,
                        },
                        point2: D2D_POINT_2F {
                            x: left,
                            y: top + ear_r * 0.35,
                        },
                        point3: D2D_POINT_2F {
                            x: left,
                            y: top + ear_r,
                        },
                    });
                    sink.AddLine(D2D_POINT_2F {
                        x: left,
                        y: bottom - bot_r,
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F {
                            x: left,
                            y: bottom - 0.5,
                        },
                        point2: D2D_POINT_2F {
                            x: left + bot_r * 0.3,
                            y: bottom - 0.5,
                        },
                        point3: D2D_POINT_2F {
                            x: left + bot_r,
                            y: bottom - 0.5,
                        },
                    });
                    sink.AddLine(D2D_POINT_2F {
                        x: right - bot_r,
                        y: bottom - 0.5,
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F {
                            x: right,
                            y: bottom - 0.5,
                        },
                        point2: D2D_POINT_2F {
                            x: right,
                            y: bottom - bot_r * 0.3,
                        },
                        point3: D2D_POINT_2F {
                            x: right,
                            y: bottom - bot_r,
                        },
                    });
                    sink.AddLine(D2D_POINT_2F {
                        x: right,
                        y: top + ear_r,
                    });
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: D2D_POINT_2F {
                            x: right,
                            y: top + ear_r * 0.35,
                        },
                        point2: D2D_POINT_2F {
                            x: right,
                            y: top + 0.5,
                        },
                        point3: D2D_POINT_2F {
                            x: right + ear_r,
                            y: top + 0.5,
                        },
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    let rim_col = if self.beat_pulse > 0.08 && media.map(|m| m.is_playing).unwrap_or(false) {
                        D2D1_COLOR_F {
                            r: 0.72 + (accent.r - 0.72) * (self.beat_pulse * 0.65),
                            g: 0.75 + (accent.g - 0.75) * (self.beat_pulse * 0.65),
                            b: 0.82 + (accent.b - 0.82) * (self.beat_pulse * 0.65),
                            a: 0.16 + self.beat_pulse * 0.24,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.14,
                        }
                    };
                    if let Ok(rb) = surface.get_or_create_brush(rim_col) {
                        ctx.DrawGeometry(&rim_geo, &rb, 1.0, None);
                    }
                }
            }

            if alpha <= 0.02 {
                return;
            }
            let content = D2D_RECT_F {
                left: left + 16.0,
                top: bar_h_dip + 6.0 + y_settle,
                right: right - 16.0,
                bottom: bottom - 8.0 + y_settle,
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
                        accent,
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
                        fg_primary,
                        alpha,
                    );
                }
                NotchView::Notification {
                    app_name,
                    title,
                    body,
                    ..
                } => {
                    let dot_x = if rtl {
                        content.right - 4.0
                    } else {
                        content.left + 4.0
                    };
                    if let Ok(ab) = surface.get_or_create_brush(accent) {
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
                    let tl = if rtl {
                        content.left
                    } else {
                        content.left + 14.0
                    };
                    let tr = if rtl {
                        content.right - 14.0
                    } else {
                        content.right
                    };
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
                        fg_secondary,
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
                        fg_primary,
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
                            fg_secondary,
                            alpha,
                        );
                    }
                    self.hit_rects
                        .push((self.last_notch_rect, NotchHitAction::OpenNotificationCenter));
                }
                NotchView::HoverPeek => {
                    if let Some(m) = media.filter(|m| m.has_track()) {
                        let art_sz = 36.0;
                        let art_r = D2D_RECT_F {
                            left: content.left,
                            top: content.top + (content.bottom - content.top - art_sz) * 0.5,
                            right: content.left + art_sz,
                            bottom: content.top + (content.bottom - content.top + art_sz) * 0.5,
                        };
                        self.draw_artwork(surface, art_r, 8.5, accent, alpha);
                        self.hit_rects.push((art_r, NotchHitAction::FocusMediaApp));
                        let tx_l = art_r.right + 10.0;
                        let tx_r = content.right - 94.0;
                        draw_text_op(
                            surface,
                            &m.title,
                            12.5,
                            FontWeight::SemiBold,
                            TextAlign::Leading,
                            rtl,
                            D2D_RECT_F {
                                left: tx_l,
                                top: art_r.top + 1.0,
                                right: tx_r,
                                bottom: art_r.top + 19.0,
                            },
                            fg_primary,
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
                                top: art_r.top + 19.0,
                                right: tx_r,
                                bottom: art_r.bottom,
                            },
                            fg_secondary,
                            alpha,
                        );
                        let cy = (art_r.top + art_r.bottom) * 0.5;
                        self.draw_compact_transport(
                            surface,
                            content.right - 84.0,
                            cy,
                            m.is_playing,
                            fg_primary,
                            glass_hover,
                            glass_press,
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
                            if t.finished { tokens.danger } else { accent },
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
                            fg_primary,
                            alpha,
                        );
                    }
                }
                NotchView::Expanded => {
                    let mut y = content.top + 2.0;
                    if let Some(m) = media.filter(|m| m.has_track()) {
                        let art_sz = 50.0;
                        let pulse_grow = if m.is_playing {
                            self.beat_pulse * 1.4
                        } else {
                            0.0
                        };
                        let art_r = D2D_RECT_F {
                            left: content.left - pulse_grow * 0.5,
                            top: y - pulse_grow * 0.5,
                            right: content.left + art_sz + pulse_grow * 0.5,
                            bottom: y + art_sz + pulse_grow * 0.5,
                        };
                        self.draw_artwork(surface, art_r, 10.5, accent, alpha);
                        self.hit_rects.push((art_r, NotchHitAction::FocusMediaApp));

                        let tx_l = content.left + art_sz + 12.0;
                        let tx_r = content.right - 26.0;
                        draw_text_op(
                            surface,
                            &m.title,
                            14.0,
                            FontWeight::SemiBold,
                            TextAlign::Leading,
                            rtl,
                            D2D_RECT_F {
                                left: tx_l,
                                top: y + 4.0,
                                right: tx_r,
                                bottom: y + 25.0,
                            },
                            fg_primary,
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
                                top: y + 25.0,
                                right: tx_r,
                                bottom: y + 44.0,
                            },
                            fg_secondary,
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
                        draw_eq_bars(
                            surface,
                            content.right - 14.0,
                            y + art_sz * 0.5,
                            16.0,
                            if m.is_playing {
                                self.eq_bars
                            } else {
                                [0.18; 4]
                            },
                            color_with_alpha(accent, alpha),
                        );

                        // Seekable progress bar
                        let bar_y = y + art_sz + 14.0;
                        let pos_txt = fmt_mmss(m.position_secs);
                        let dur_txt = fmt_mmss(m.duration_secs);
                        draw_text_op(
                            surface,
                            &pos_txt,
                            10.0,
                            FontWeight::Medium,
                            TextAlign::Leading,
                            false,
                            D2D_RECT_F {
                                left: content.left,
                                top: bar_y - 6.0,
                                right: content.left + 36.0,
                                bottom: bar_y + 8.0,
                            },
                            fg_secondary,
                            alpha,
                        );
                        draw_text_op(
                            surface,
                            &dur_txt,
                            10.0,
                            FontWeight::Medium,
                            TextAlign::Trailing,
                            false,
                            D2D_RECT_F {
                                left: content.right - 36.0,
                                top: bar_y - 6.0,
                                right: content.right,
                                bottom: bar_y + 8.0,
                            },
                            fg_secondary,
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
                            surface.get_or_create_brush(D2D1_COLOR_F {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: 0.22,
                            })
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
                            if let Ok(fb) = surface.get_or_create_brush(accent) {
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

                        // 5-button transport row with instant press scale feedback
                        let btn_cy = bar_y + 25.0;
                        let mid = (content.left + content.right) * 0.5;
                        let specs: [(f32, f32, NotchHitAction); 5] = [
                            (mid - 94.0, 28.0, NotchHitAction::Prev),
                            (mid - 49.0, 34.0, NotchHitAction::SeekBack15),
                            (mid, 38.0, NotchHitAction::PlayPause),
                            (mid + 49.0, 34.0, NotchHitAction::SeekFwd15),
                            (mid + 94.0, 28.0, NotchHitAction::Next),
                        ];
                        for (bx, bw, act) in specs {
                            let pressed = self.pressed_action == Some(act);
                            let hov = self.hover_action == Some(act);
                            let press_inset = if pressed { 1.4 } else { 0.0 };
                            let br = D2D_RECT_F {
                                left: bx - bw * 0.5 + press_inset,
                                top: btn_cy - 14.0 + press_inset * 0.7,
                                right: bx + bw * 0.5 - press_inset,
                                bottom: btn_cy + 14.0 - press_inset * 0.7,
                            };
                            let is_play = act == NotchHitAction::PlayPause;
                            let bg = if is_play {
                                if pressed {
                                    color_with_alpha(accent, 0.85)
                                } else if hov {
                                    D2D1_COLOR_F {
                                        r: (accent.r + 0.08).min(1.0),
                                        g: (accent.g + 0.08).min(1.0),
                                        b: (accent.b + 0.08).min(1.0),
                                        a: 1.0,
                                    }
                                } else {
                                    accent
                                }
                            } else if pressed {
                                glass_press
                            } else if hov {
                                glass_hover
                            } else {
                                glass_idle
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
                            let fg = color_with_alpha(fg_primary, alpha);
                            match act {
                                NotchHitAction::Prev => {
                                    let _ = draw_vec_media_prev(surface, bx, btn_cy, 12.0, fg);
                                }
                                NotchHitAction::PlayPause => {
                                    if m.is_playing {
                                        let _ = draw_vec_media_pause(surface, bx, btn_cy, 12.5, fg);
                                    } else {
                                        let _ = draw_vec_media_play(surface, bx, btn_cy, 12.5, fg);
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
                                        fg_primary,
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
                                        fg_primary,
                                        alpha,
                                    );
                                }
                                _ => {}
                            }
                            self.hit_rects.push((
                                D2D_RECT_F {
                                    left: bx - bw * 0.5,
                                    top: btn_cy - 14.0,
                                    right: bx + bw * 0.5,
                                    bottom: btn_cy + 14.0,
                                },
                                act,
                            ));
                        }
                        y = btn_cy + 18.0;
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
                                top: y + 12.0,
                                right: content.right,
                                bottom: y + 36.0,
                            },
                            fg_primary,
                            alpha,
                        );
                        y += 48.0;
                    }

                    // Bottom strip: clickable Calendar pill + live timer / Mic / Camera badges
                    let strip_h = (content.bottom - y).max(18.0);
                    let cal_w = 78.0;
                    let cal_r = if rtl {
                        D2D_RECT_F {
                            left: content.left,
                            top: y + (strip_h - 20.0).max(0.0) * 0.5,
                            right: content.left + cal_w,
                            bottom: y + (strip_h + 20.0) * 0.5,
                        }
                    } else {
                        D2D_RECT_F {
                            left: content.right - cal_w,
                            top: y + (strip_h - 20.0).max(0.0) * 0.5,
                            right: content.right,
                            bottom: y + (strip_h + 20.0) * 0.5,
                        }
                    };
                    let cal_bg = if self.pressed_action == Some(NotchHitAction::OpenCalendar) {
                        glass_press
                    } else if self.hover_action == Some(NotchHitAction::OpenCalendar) {
                        glass_hover
                    } else {
                        glass_idle
                    };
                    if let Ok(cb) = surface.get_or_create_brush(cal_bg) {
                        cb.SetOpacity(alpha);
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: cal_r,
                                radiusX: 10.0,
                                radiusY: 10.0,
                            },
                            &cb,
                        );
                        cb.SetOpacity(1.0);
                    }
                    let now = LocalDateTime::now();
                    draw_text_op(
                        surface,
                        &format!("{:02}.{:02}", now.day, now.month),
                        10.5,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        false,
                        cal_r,
                        fg_primary,
                        alpha,
                    );
                    self.hit_rects.push((cal_r, NotchHitAction::OpenCalendar));

                    let info_r = if rtl {
                        D2D_RECT_F {
                            left: cal_r.right + 8.0,
                            top: y,
                            right: content.right,
                            bottom: content.bottom,
                        }
                    } else {
                        D2D_RECT_F {
                            left: content.left,
                            top: y,
                            right: cal_r.left - 8.0,
                            bottom: content.bottom,
                        }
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
                            TextAlign::Leading,
                            rtl,
                            info_r,
                            fg_secondary,
                            alpha,
                        );
                    }
                }
            }
        }
    }

    /// Uses the proven `media_banner.rs` rounded-mask pattern (`PushLayer(..., None)` +
    /// center-square crop) so album artwork is crisp and never clipped blank.
    fn draw_artwork(
        &self,
        surface: &GfxSurface,
        r: D2D_RECT_F,
        rad: f32,
        accent: D2D1_COLOR_F,
        alpha: f32,
    ) {
        let rr = D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: rad,
            radiusY: rad,
        };
        unsafe {
            let ctx = &surface.d2d_ctx;
            if let Some(ref bmp) = self.art_bitmap {
                if let Ok(clip_geom) = surface.d2d_factory.CreateRoundedRectangleGeometry(&rr) {
                    let mut layer_params = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: r,
                        geometricMask: std::mem::ManuallyDrop::new(Some(clip_geom.into())),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: alpha,
                        opacityBrush: std::mem::ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                    };
                    ctx.PushLayer(&layer_params, None);
                    let bw = bmp.width as f32;
                    let bh = bmp.height as f32;
                    let side = bw.min(bh);
                    let sx = (bw - side) * 0.5;
                    let sy = (bh - side) * 0.5;
                    let src = D2D_RECT_F {
                        left: sx,
                        top: sy,
                        right: sx + side,
                        bottom: sy + side,
                    };
                    ctx.DrawBitmap(
                        &bmp.bitmap,
                        Some(&r),
                        1.0,
                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                        Some(&src),
                        None,
                    );
                    ctx.PopLayer();
                    std::mem::ManuallyDrop::drop(&mut layer_params.geometricMask);
                    if let Ok(rb) = surface.get_or_create_brush(D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.16 * alpha,
                    }) {
                        ctx.DrawRoundedRectangle(&rr, &rb, 1.0, None);
                    }
                    return;
                }
            }
            let art_top = color_with_alpha(accent, 0.86 * alpha);
            let art_bot = D2D1_COLOR_F {
                r: accent.r * 0.35,
                g: accent.g * 0.35,
                b: accent.b * 0.45,
                a: 0.92 * alpha,
            };
            if let Ok(gb) =
                surface.get_or_create_vertical_gradient(art_top, art_bot, r.top, r.bottom)
            {
                ctx.FillRoundedRectangle(&rr, &gb);
            }
            let _ = draw_vec_music_note(
                surface,
                (r.left + r.right) * 0.5,
                (r.top + r.bottom) * 0.5,
                (r.bottom - r.top) * 0.46,
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.95 * alpha,
                },
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_compact_transport(
        &mut self,
        surface: &GfxSurface,
        start_x: f32,
        cy: f32,
        is_playing: bool,
        fg_primary: D2D1_COLOR_F,
        glass_hover: D2D1_COLOR_F,
        glass_press: D2D1_COLOR_F,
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
                let pressed = self.pressed_action == Some(act);
                let hov = self.hover_action == Some(act);
                if pressed || hov {
                    let col = if pressed { glass_press } else { glass_hover };
                    if let Ok(hb) = surface.get_or_create_brush(col) {
                        hb.SetOpacity(alpha);
                        surface.d2d_ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: if pressed { 10.5 } else { 11.5 },
                                radiusY: if pressed { 10.5 } else { 11.5 },
                            },
                            &hb,
                        );
                        hb.SetOpacity(1.0);
                    }
                }
                let fg = color_with_alpha(fg_primary, alpha);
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

unsafe fn draw_eq_bars(
    surface: &GfxSurface,
    left: f32,
    cy: f32,
    max_h: f32,
    bars: [f32; 4],
    color: D2D1_COLOR_F,
) {
    if let Ok(b) = surface.get_or_create_brush(color) {
        for (i, &lvl) in bars.iter().enumerate() {
            let bh = (max_h * lvl.clamp(0.16, 1.0)).max(2.6);
            let x = left + i as f32 * 3.2;
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: cy - bh * 0.5,
                        right: x + 2.1,
                        bottom: cy + bh * 0.5,
                    },
                    radiusX: 1.05,
                    radiusY: 1.05,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn obsidian_notch_bg_stays_dark_even_on_neon_pink_tab() {
        let neon_pink = [1.0, 0.25, 0.65, 0.95];
        let bg = compute_obsidian_notch_bg(neon_pink);
        let lum = 0.2126 * bg.r + 0.7152 * bg.g + 0.0722 * bg.b;
        assert!(lum < 0.12, "Notch must remain dark obsidian glass, got lum={lum}");
        assert!(bg.a >= 0.90);
    }
}
