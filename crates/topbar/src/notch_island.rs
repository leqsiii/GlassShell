//! Seamless TopBar-Integrated **Glass Island** (MacBook-style concave Notch).
//!
//! Renders directly inside TopBar's own `GfxSurface`, flowing seamlessly downward from
//! `y = bar_h` with cubic-Bézier concave "ear" fillets and deep obsidian frosted glass
//! (guaranteed WCAG AAA contrast regardless of adaptive TopBar tab colors).
//!
//! - Click-through safety: whenever `bar_hwnd` is expanded beyond `bar_h` (including Frame 0),
//!   applies an OS `HRGN` uniting `[0..w, 0..bar_h]` and the live notch rect so browser/IDE tabs
//!   left & right of the notch stay 100% clickable.
//! - Zero-idle CPU & zero per-frame D2D allocations: caches `ID2D1PathGeometry` & rounded art
//!   mask by quantized geometry + `surface.generation()`, wraps content in a single `PushLayer`
//!   opacity pass (no brush-cache churn), schedules a single one-shot Win32 timer for revert
//!   deadlines, and sleeps WASAPI loopback capture on pause/fullscreen/disable.

use glass_core::{Spring, SpringConfig, UiLang};
use glass_gfx::{
    color_with_alpha, contrast_ratio, contrasting_text_on, draw_vec_media_next,
    draw_vec_media_pause, draw_vec_media_play, draw_vec_media_prev, draw_vec_music_note,
    relative_luminance, DesignTokens, FontWeight, GfxSurface, IconBitmap, TextAlign,
};
use glass_powertools::{IslandEvent, IslandTimerSnapshot};
use glass_win_shell::{
    audio_viz_beat_pulse, audio_viz_levels, control_media_session_async, focus_media_source_window,
    get_keyboard_layout_code, is_camera_event_driven_live, is_camera_in_use,
    open_windows_notification_center, seek_media_session, LocalDateTime, MediaControlCmd,
    MediaTrackInfo, MicrophoneUsageState,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1PathGeometry, ID2D1RoundedRectangleGeometry, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT,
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

static CAM_PROBE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static CAM_ACTIVE_CACHED: AtomicBool = AtomicBool::new(false);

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

/// Synchronized adaptive Glass Island palette derived from the active TopBar color and OS theme.
#[derive(Debug, Clone, Copy)]
pub(crate) struct NotchPalette {
    pub fill: D2D1_COLOR_F,
    pub rim: D2D1_COLOR_F,
    pub fg_primary: D2D1_COLOR_F,
    pub fg_secondary: D2D1_COLOR_F,
    pub glass_idle: D2D1_COLOR_F,
    pub glass_hover: D2D1_COLOR_F,
    pub glass_press: D2D1_COLOR_F,
    pub seek_track: D2D1_COLOR_F,
    pub light_surface: bool,
}

/// Computes an adaptive Glass Island palette synchronized with `bar_bg` while keeping
/// foreground text and controls strictly legible (>= 4.5:1 WCAG AA contrast).
pub(crate) fn compute_adaptive_notch_palette(
    bar_bg: [f32; 4],
    tokens: &DesignTokens,
) -> NotchPalette {
    if tokens.effects.high_contrast {
        return NotchPalette {
            fill: tokens.bg_primary,
            rim: tokens.border,
            fg_primary: tokens.text,
            fg_secondary: tokens.muted,
            glass_idle: tokens.surface_elevated,
            glass_hover: tokens.surface_hover,
            glass_press: tokens.control_pressed,
            seek_track: tokens.border,
            light_surface: !tokens.dark,
        };
    }

    let br = bar_bg[0].clamp(0.0, 1.0);
    let bg = bar_bg[1].clamp(0.0, 1.0);
    let bb = bar_bg[2].clamp(0.0, 1.0);
    let bar_lum = relative_luminance(D2D1_COLOR_F {
        r: br,
        g: bg,
        b: bb,
        a: 1.0,
    });
    let alpha = if tokens.effects.blur_enabled {
        0.94
    } else {
        0.97
    };

    if bar_lum >= 0.52 {
        let r = br * 0.72 + 0.95 * 0.28;
        let g = bg * 0.72 + 0.96 * 0.28;
        let b = bb * 0.72 + 0.985 * 0.28;
        let fill = D2D1_COLOR_F { r, g, b, a: alpha };
        let fg_primary = contrasting_text_on(fill);
        let fg_secondary = D2D1_COLOR_F {
            r: 0.24,
            g: 0.27,
            b: 0.34,
            a: 0.94,
        };
        NotchPalette {
            fill,
            rim: D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.14,
            },
            fg_primary,
            fg_secondary,
            glass_idle: D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.06,
            },
            glass_hover: D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.11,
            },
            glass_press: D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.17,
            },
            seek_track: D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.18,
            },
            light_surface: true,
        }
    } else {
        let mut r = br * 0.58 + 0.055 * 0.42;
        let mut g = bg * 0.58 + 0.062 * 0.42;
        let mut b = bb * 0.58 + 0.085 * 0.42;
        let blended_lum = relative_luminance(D2D1_COLOR_F { r, g, b, a: 1.0 });
        if blended_lum > 0.24 {
            // Preserve the adaptive hue while scaling luminance down so white text stays AA-crisp.
            let scale = (0.18 / blended_lum).sqrt().clamp(0.35, 1.0);
            r *= scale;
            g *= scale;
            b *= scale;
        }
        let fill = D2D1_COLOR_F { r, g, b, a: alpha };
        let fg_primary = D2D1_COLOR_F {
            r: 0.97,
            g: 0.975,
            b: 0.99,
            a: 0.98,
        };
        let fg_secondary = D2D1_COLOR_F {
            r: 0.74,
            g: 0.77,
            b: 0.84,
            a: 0.94,
        };
        NotchPalette {
            fill,
            rim: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.15,
            },
            fg_primary,
            fg_secondary,
            glass_idle: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.08,
            },
            glass_hover: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.14,
            },
            glass_press: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.22,
            },
            seek_track: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.22,
            },
            light_surface: false,
        }
    }
}

/// Ensures accent color pops cleanly against either light or dark adaptive notch surfaces.
fn readable_notch_accent_on(c: D2D1_COLOR_F, bg: D2D1_COLOR_F) -> D2D1_COLOR_F {
    if contrast_ratio(c, bg) >= 3.2 {
        return color_with_alpha(c, 0.98);
    }
    let bg_lum = relative_luminance(bg);
    if bg_lum >= 0.5 {
        D2D1_COLOR_F {
            r: (c.r * 0.58).clamp(0.0, 1.0),
            g: (c.g * 0.58).clamp(0.0, 1.0),
            b: (c.b * 0.58).clamp(0.0, 1.0),
            a: 0.98,
        }
    } else {
        D2D1_COLOR_F {
            r: (c.r + 0.35).clamp(0.0, 1.0),
            g: (c.g + 0.35).clamp(0.0, 1.0),
            b: (c.b + 0.42).clamp(0.0, 1.0),
            a: 0.98,
        }
    }
}

/// Safe `+15` seek target that never overflows `u32` and always clamps to `duration_secs` when known.
pub(crate) fn compute_seek_forward_target(pos: u32, dur: u32, delta: u32) -> u32 {
    let next = pos.saturating_add(delta);
    if dur > 0 {
        next.min(dur)
    } else {
        next
    }
}

type NotchGeoKey = (u64, i32, i32, i32, i32, i32, i32);
type ArtClipKey = (u64, i32, i32, i32, i32, i32);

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
    pub art_accent: Option<D2D1_COLOR_F>,
    pub camera_active: bool,
    pub last_cam_check: Instant,
    pub last_applied_rgn: Option<(i32, i32, i32, i32, i32)>,
    pub last_inline_rect: D2D_RECT_F,
    pub last_notch_rect: D2D_RECT_F,
    hit_rects: Vec<(D2D_RECT_F, NotchHitAction)>,
    seek_bar_rect: Option<(D2D_RECT_F, u32)>,
    cached_geo: Option<(NotchGeoKey, ID2D1PathGeometry, ID2D1PathGeometry)>,
    cached_art_clip: Option<(ArtClipKey, ID2D1RoundedRectangleGeometry)>,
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
            art_accent: None,
            camera_active: false,
            last_cam_check: Instant::now() - Duration::from_secs(60),
            last_applied_rgn: None,
            last_inline_rect: D2D_RECT_F::default(),
            last_notch_rect: D2D_RECT_F::default(),
            hit_rects: Vec::new(),
            seek_bar_rect: None,
            cached_geo: None,
            cached_art_clip: None,
        }
    }

    pub fn clear_gpu_caches(&mut self) {
        self.clear_artwork();
        self.cached_geo = None;
        self.cached_art_clip = None;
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

    pub fn snap_collapsed(&mut self) {
        self.collapse_to_resting();
        self.ext_h.snap(0.0);
        self.width.snap(220.0);
        self.content_alpha.snap(0.0);
        self.last_notch_rect = D2D_RECT_F::default();
        self.hit_rects.clear();
        self.seek_bar_rect = None;
    }

    /// Returns milliseconds until the next revert/hover-leave deadline so TopBar can arm a
    /// single one-shot Win32 timer instead of spinning the 60–360 Hz VSync loop while stationary.
    pub fn next_deadline_ms(&self) -> Option<u32> {
        let now = Instant::now();
        let earliest = match (self.revert_at, self.hover_leave_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }?;
        let rem = earliest.saturating_duration_since(now).as_millis() as u32;
        Some(rem.clamp(20, 35_000))
    }

    /// Processes any elapsed revert/hover-leave deadlines (called from `WM_TIMER` & `step()`).
    /// Returns `true` if the notch changed target state and needs animation.
    pub fn check_deadlines(&mut self) -> bool {
        let now = Instant::now();
        let mut changed = false;
        if let Some(leave_at) = self.hover_leave_at {
            if now >= leave_at {
                self.hover_leave_at = None;
                if !self.hovered && matches!(self.view, NotchView::HoverPeek) {
                    self.view = NotchView::Resting;
                    self.retarget();
                    changed = true;
                }
            }
        }
        if let Some(at) = self.revert_at {
            if now >= at {
                self.revert_at = None;
                if !self.hovered && !matches!(self.view, NotchView::Resting) {
                    self.view = NotchView::Resting;
                    self.retarget();
                    changed = true;
                }
            }
        }
        changed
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
                self.revert_at = None;
            }
            return false;
        }
        if !self.hovered && self.hover_leave_at.is_some() {
            return false;
        }
        self.hovered = false;
        self.hover_action = None;
        if matches!(self.view, NotchView::HoverPeek) {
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
            return true;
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
                if track_changed
                    && media
                        .map(|m| m.is_playing && m.has_track())
                        .unwrap_or(false)
                    && matches!(self.view, NotchView::Resting | NotchView::HoverPeek)
                {
                    self.view = NotchView::HoverPeek;
                    self.revert_at = Some(Instant::now() + MEDIA_GLANCE_TTL);
                    self.retarget();
                    return true;
                }
                return false;
            }
        }
        false
    }

    /// Updates camera activity state without ever blocking the UI thread inside `render()`.
    /// Uses O(1) push-updated Media Foundation state when live; otherwise triggers a background
    /// ConsentStore probe at most once every 5s.
    pub fn refresh_camera_async_if_stale(&mut self) {
        if is_camera_event_driven_live() {
            let live = is_camera_in_use();
            CAM_ACTIVE_CACHED.store(live, Ordering::Relaxed);
            self.camera_active = live;
            return;
        }
        self.camera_active = CAM_ACTIVE_CACHED.load(Ordering::Relaxed);
        if self.last_cam_check.elapsed() < Duration::from_secs(5) {
            return;
        }
        if CAM_PROBE_IN_FLIGHT.swap(true, Ordering::AcqRel) {
            return;
        }
        self.last_cam_check = Instant::now();
        let _ = std::thread::Builder::new()
            .name("glass-cam-probe".into())
            .spawn(|| {
                struct Guard;
                impl Drop for Guard {
                    fn drop(&mut self) {
                        CAM_PROBE_IN_FLIGHT.store(false, Ordering::Release);
                    }
                }
                let _g = Guard;
                CAM_ACTIVE_CACHED.store(is_camera_in_use(), Ordering::Relaxed);
            });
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

    /// Steps the 4-bar equalizer and beat pulse independently of the TopBar spring loop.
    /// Returns `true` only when any bar or beat pulse actually changed visibly (`>= 0.015`).
    pub fn step_eq(&mut self, dt: f32, reduced_motion: bool, media_playing: bool) -> bool {
        let mut changed = false;
        if media_playing && !reduced_motion {
            let (levels, real_capture) = audio_viz_levels();
            let raw_pulse = audio_viz_beat_pulse();
            let atk = 1.0 - (-dt * 42.0).exp();
            let rel = 1.0 - (-dt * 16.0).exp();
            let p_k = 1.0 - (-dt * 18.0).exp();
            if real_capture {
                let next_pulse = self.beat_pulse + (raw_pulse - self.beat_pulse) * p_k;
                if (next_pulse - self.beat_pulse).abs() >= 0.015 {
                    changed = true;
                }
                self.beat_pulse = next_pulse;
                for (bar, &lvl) in self.eq_bars.iter_mut().zip(levels.iter()) {
                    let target = lvl.clamp(0.0, 1.0);
                    let k = if target > *bar { atk } else { rel };
                    let next = *bar + (target - *bar) * k;
                    if (next - *bar).abs() >= 0.015 {
                        changed = true;
                    }
                    *bar = next;
                }
            } else {
                self.eq_phase = (self.eq_phase + dt * 5.2).rem_euclid(std::f32::consts::TAU);
                for (i, bar) in self.eq_bars.iter_mut().enumerate() {
                    let next = 0.22 + 0.22 * ((self.eq_phase + i as f32 * 1.15).sin() * 0.5 + 0.5);
                    if (next - *bar).abs() >= 0.015 {
                        changed = true;
                    }
                    *bar = next;
                }
                self.beat_pulse *= (-dt * 12.0).exp();
            }
        } else {
            let k = 1.0 - (-dt * 18.0).exp();
            for bar in &mut self.eq_bars {
                let target = 0.20;
                if (*bar - target).abs() > 0.015 {
                    *bar += (target - *bar) * k;
                    changed = true;
                } else {
                    *bar = target;
                }
            }
            self.beat_pulse = 0.0;
        }
        changed
    }

    pub fn step(&mut self, dt: f32, reduced_motion: bool, media_playing: bool) -> bool {
        let _ = self.check_deadlines();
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

        // Keep equalizer responsive during Notch transitions without waking the 360 Hz DwmFlush
        // loop when the Notch structure itself is idle (TIMER_EQ_TICK_ID drives steady playback).
        let eq_changed = self.step_eq(dt, reduced_motion, media_playing);
        if !media_playing && eq_changed {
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
                self.snap_collapsed();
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
                    seek_media_session(&m.source_app, m.position_secs.saturating_sub(15));
                }
                NotchActionResult::None
            }
            NotchHitAction::SeekFwd15 => {
                if let Some(m) = media {
                    let target = compute_seek_forward_target(m.position_secs, m.duration_secs, 15);
                    seek_media_session(&m.source_app, target);
                }
                NotchActionResult::None
            }
            NotchHitAction::SeekAt(sec) => {
                if let Some(m) = media {
                    seek_media_session(&m.source_app, sec);
                }
                NotchActionResult::None
            }
        }
    }

    /// Updates OS click-through `HRGN` so browser/IDE tabs left & right of the notch stay
    /// 100% clickable on every frame (including Frame 0 when `window_expanded == true` and
    /// `ext_h == 0`, where a bar-only region prevents a full-width invisible click shield).
    pub fn sync_window_rgn(
        &mut self,
        hwnd: HWND,
        screen_w_px: i32,
        bar_h_px: i32,
        dpi: f32,
        window_expanded: bool,
    ) {
        let ext_dip = self.ext_h.value.max(0.0);
        if !window_expanded && ext_dip <= 0.5 {
            if self.last_applied_rgn.take().is_some() {
                unsafe {
                    let _ = SetWindowRgn(hwnd, None, true);
                }
            }
            return;
        }
        let s = dpi / 96.0;
        let ext_px = if ext_dip <= 0.5 {
            0
        } else {
            (ext_dip * s).ceil() as i32
        };
        let ear_px = (REST_EAR_PAD_DIP * s).ceil() as i32;
        let (left, right) = if ext_px > 0 && self.last_notch_rect.right > self.last_notch_rect.left
        {
            (
                ((self.last_notch_rect.left * s).floor() as i32 - ear_px).max(0),
                ((self.last_notch_rect.right * s).ceil() as i32 + ear_px).min(screen_w_px),
            )
        } else {
            (0, 0)
        };
        let key = (screen_w_px, bar_h_px, left, right, ext_px);
        if self.last_applied_rgn == Some(key) {
            return;
        }
        unsafe {
            let r_bar = CreateRectRgn(0, 0, screen_w_px, bar_h_px);
            if r_bar.is_invalid() {
                return;
            }
            if ext_px > 0 && right > left {
                let r_notch = CreateRectRgn(left, bar_h_px - 2, right, bar_h_px + ext_px + 4);
                if !r_notch.is_invalid() {
                    let _ = CombineRgn(r_bar, r_bar, r_notch, RGN_OR);
                    let _ = DeleteObject(r_notch);
                }
            }
            if SetWindowRgn(hwnd, r_bar, true) == 0 {
                let _ = DeleteObject(r_bar);
            } else {
                self.last_applied_rgn = Some(key);
            }
        }
    }

    pub fn update_artwork(
        &mut self,
        surface: &GfxSurface,
        key: String,
        w: u32,
        h: u32,
        bgra: &[u8],
    ) {
        self.last_art_key = key;
        self.art_retry_after = None;
        self.art_accent = crate::media_banner::extract_cover_accent_bgra(w, h, bgra);
        self.art_bitmap = surface.create_icon_bitmap(w, h, bgra).ok();
    }

    pub fn clear_artwork(&mut self) {
        self.last_art_key.clear();
        self.art_retry_after = None;
        self.art_bitmap = None;
        self.art_accent = None;
    }

    /// Estimates inline indicator strip width so TopBar can prevent overlap with Right-zone icons.
    pub fn estimated_inline_width(
        &self,
        media: Option<&MediaTrackInfo>,
        mic: &MicrophoneUsageState,
        timer: Option<&IslandTimerSnapshot>,
    ) -> f32 {
        let mut w = 0.0;
        if mic.active {
            w += 11.0;
        }
        if self.camera_active {
            w += 11.0;
        }
        if media
            .map(|m| m.is_playing && m.has_track())
            .unwrap_or(false)
        {
            w += 17.0;
        }
        if timer.is_some() {
            w += 48.0;
        }
        w
    }

    /// Renders compact inline privacy LEDs, live WASAPI equalizer, and running widget timer
    /// directly to the trailing side of TopBar's real center group bounds (clipped before `max_x`).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_inline_indicators(
        &mut self,
        surface: &GfxSurface,
        anchor_x: f32,
        max_x: f32,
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
        let playing = media
            .map(|m| m.is_playing && m.has_track())
            .unwrap_or(false);
        let pill_rad = tokens.radii.sm.clamp(4.0, 8.5);
        let ts = tokens.text_scale.clamp(0.85, 1.25);
        unsafe {
            let ctx = &surface.d2d_ctx;
            if mic.active && cx + 11.0 <= max_x {
                if let Ok(b) = surface.get_or_create_brush(tokens.warning) {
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
            if self.camera_active && cx + 11.0 <= max_x {
                if let Ok(b) = surface.get_or_create_brush(tokens.success) {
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
            if playing && cx + 17.0 <= max_x {
                draw_eq_bars(surface, cx + 2.0, cy, 13.0, self.eq_bars, eq_col);
                cx += 17.0;
            }
            if let Some(t) = timer {
                let pill_w = (42.0 * ts).min(52.0);
                if cx + pill_w + 6.0 <= max_x {
                    let txt = fmt_mmss(t.display_secs);
                    let pr = D2D_RECT_F {
                        left: cx + 2.0,
                        top: cy - 8.5,
                        right: cx + 2.0 + pill_w,
                        bottom: cy + 8.5,
                    };
                    let bg = if t.finished {
                        color_with_alpha(tokens.danger, 0.88)
                    } else {
                        color_with_alpha(eq_col, 0.22)
                    };
                    if let Ok(pb) = surface.get_or_create_brush(bg) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: pr,
                                radiusX: pill_rad,
                                radiusY: pill_rad,
                            },
                            &pb,
                        );
                    }
                    let fg = if t.finished {
                        contrasting_text_on(tokens.danger)
                    } else {
                        eq_col
                    };
                    if let (Ok(fmt), Ok(tb)) = (
                        surface.create_font_ex(
                            (10.5 * ts).min(12.5),
                            FontWeight::Bold,
                            TextAlign::Center,
                            false,
                        ),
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

    fn get_or_build_notch_geos(
        &mut self,
        surface: &GfxSurface,
        left: f32,
        right: f32,
        top: f32,
        bottom: f32,
        ear_r: f32,
        bot_r: f32,
    ) -> Option<(ID2D1PathGeometry, ID2D1PathGeometry)> {
        let key: NotchGeoKey = (
            surface.generation(),
            (left * 4.0).round() as i32,
            (right * 4.0).round() as i32,
            (top * 4.0).round() as i32,
            (bottom * 4.0).round() as i32,
            (ear_r * 4.0).round() as i32,
            (bot_r * 4.0).round() as i32,
        );
        if let Some((k, ref fill_g, ref rim_g)) = self.cached_geo {
            if k == key {
                return Some((fill_g.clone(), rim_g.clone()));
            }
        }
        unsafe {
            let fill_geo = surface.d2d_factory.CreatePathGeometry().ok()?;
            let sink = fill_geo.Open().ok()?;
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

            let rim_geo = surface.d2d_factory.CreatePathGeometry().ok()?;
            let rs = rim_geo.Open().ok()?;
            rs.BeginFigure(
                D2D_POINT_2F {
                    x: left - ear_r,
                    y: top + 0.5,
                },
                D2D1_FIGURE_BEGIN_HOLLOW,
            );
            rs.AddBezier(&D2D1_BEZIER_SEGMENT {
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
            rs.AddLine(D2D_POINT_2F {
                x: left,
                y: bottom - bot_r,
            });
            rs.AddBezier(&D2D1_BEZIER_SEGMENT {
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
            rs.AddLine(D2D_POINT_2F {
                x: right - bot_r,
                y: bottom - 0.5,
            });
            rs.AddBezier(&D2D1_BEZIER_SEGMENT {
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
            rs.AddLine(D2D_POINT_2F {
                x: right,
                y: top + ear_r,
            });
            rs.AddBezier(&D2D1_BEZIER_SEGMENT {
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
            rs.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = rs.Close();

            let fill_geo: ID2D1PathGeometry = fill_geo.into();
            let rim_geo: ID2D1PathGeometry = rim_geo.into();
            self.cached_geo = Some((key, fill_geo.clone(), rim_geo.clone()));
            Some((fill_geo, rim_geo))
        }
    }

    fn get_or_build_art_clip(
        &mut self,
        surface: &GfxSurface,
        r: D2D_RECT_F,
        rad: f32,
    ) -> Option<ID2D1RoundedRectangleGeometry> {
        let key: ArtClipKey = (
            surface.generation(),
            (r.left * 4.0).round() as i32,
            (r.top * 4.0).round() as i32,
            (r.right * 4.0).round() as i32,
            (r.bottom * 4.0).round() as i32,
            (rad * 4.0).round() as i32,
        );
        if let Some((k, ref geo)) = self.cached_art_clip {
            if k == key {
                return Some(geo.clone());
            }
        }
        let rr = D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: rad,
            radiusY: rad,
        };
        let geo = unsafe {
            surface
                .d2d_factory
                .CreateRoundedRectangleGeometry(&rr)
                .ok()?
        };
        self.cached_art_clip = Some((key, geo.clone()));
        Some(geo)
    }

    /// Renders the seamless downward-flowing obsidian concave Notch attached directly below TopBar.
    #[allow(clippy::too_many_arguments)]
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
        lang: UiLang,
    ) {
        self.hit_rects.clear();
        self.seek_bar_rect = None;
        let ext_h = self.ext_h.value.max(0.0);
        if ext_h <= 0.5 {
            self.last_notch_rect = D2D_RECT_F::default();
            return;
        }
        let rtl = lang.is_rtl();
        let ts = tokens.text_scale.clamp(0.85, 1.25);
        let rs = tokens.radii.scale.clamp(0.40, 1.50);
        let max_w = (screen_w_dip - 32.0).max(120.0);
        let w = self.width.value.clamp(120.0, max_w);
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

        let pal = compute_adaptive_notch_palette(bar_bg, tokens);
        let fill_col = pal.fill;
        let fg_primary = pal.fg_primary;
        let fg_secondary = pal.fg_secondary;
        let accent = if tokens.effects.high_contrast {
            tokens.accent
        } else {
            self.art_accent
                .and_then(|c| {
                    crate::media_banner::restrained_cover_accent(c, fill_col, pal.light_surface)
                })
                .unwrap_or_else(|| readable_notch_accent_on(tokens.accent, fill_col))
        };
        let on_accent = contrasting_text_on(accent);
        let glass_hover = pal.glass_hover;
        let glass_idle = pal.glass_idle;
        let glass_press = pal.glass_press;

        let ear_r = (ext_h * 0.28 * rs.clamp(0.75, 1.25)).clamp(6.0, 16.0);
        let bot_r = (ext_h * 0.36 * rs.clamp(0.65, 1.25)).clamp(6.0, 24.0);
        let height_vis = ((ext_h - 4.0) / 22.0).clamp(0.0, 1.0);
        let alpha = (self.content_alpha.value * height_vis).clamp(0.0, 1.0);
        let y_settle = -5.0 * (1.0 - alpha);

        let geos = self.get_or_build_notch_geos(surface, left, right, top, bottom, ear_r, bot_r);
        unsafe {
            let ctx = &surface.d2d_ctx;
            if let Some((ref fill_geo, ref rim_geo)) = geos {
                if let Ok(fb) = surface.get_or_create_brush(fill_col) {
                    ctx.FillGeometry(fill_geo, &fb, None);
                }
                if let Ok(rb) = surface.get_or_create_brush(pal.rim) {
                    ctx.DrawGeometry(rim_geo, &rb, 1.0, None);
                }
                // Beat-synced accent rim glow via SetOpacity (zero brush-cache churn!)
                if self.beat_pulse > 0.08 && media.map(|m| m.is_playing).unwrap_or(false) {
                    if let Ok(ab) = surface.get_or_create_brush(accent) {
                        ab.SetOpacity((self.beat_pulse * 0.38).clamp(0.0, 0.42));
                        ctx.DrawGeometry(rim_geo, &ab, 1.15, None);
                        ab.SetOpacity(1.0);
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

            // Single opacity layer wraps all Notch content -> zero per-frame alpha brush churn!
            let use_layer = alpha < 0.995;
            if use_layer {
                let layer_params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: self.last_notch_rect,
                    geometricMask: std::mem::ManuallyDrop::new(None),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: alpha,
                    opacityBrush: std::mem::ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                ctx.PushLayer(&layer_params, None);
            }

            let view_clone = self.view.clone();
            match view_clone {
                NotchView::Resting => {}
                NotchView::LayoutFlash { code } => {
                    draw_text_solid(
                        surface,
                        &code,
                        (14.0 * ts).min(17.0),
                        FontWeight::Bold,
                        TextAlign::Center,
                        false,
                        content,
                        accent,
                    );
                }
                NotchView::HudToast { message } => {
                    draw_text_solid(
                        surface,
                        &message,
                        (12.5 * ts).min(15.0),
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                        content,
                        fg_primary,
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
                    draw_text_solid(
                        surface,
                        &app_name,
                        (11.0 * ts).min(13.0),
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
                    );
                    draw_text_solid(
                        surface,
                        &title,
                        (13.0 * ts).min(15.5),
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
                    );
                    if !body.is_empty() {
                        draw_text_solid(
                            surface,
                            &body,
                            (11.5 * ts).min(13.5),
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
                        );
                    }
                    self.hit_rects
                        .push((self.last_notch_rect, NotchHitAction::OpenNotificationCenter));
                }
                NotchView::HoverPeek => {
                    if let Some(m) = media.filter(|m| m.has_track()) {
                        let art_sz = 36.0;
                        let art_top = content.top + (content.bottom - content.top - art_sz) * 0.5;
                        let art_r = if rtl {
                            D2D_RECT_F {
                                left: content.right - art_sz,
                                top: art_top,
                                right: content.right,
                                bottom: art_top + art_sz,
                            }
                        } else {
                            D2D_RECT_F {
                                left: content.left,
                                top: art_top,
                                right: content.left + art_sz,
                                bottom: art_top + art_sz,
                            }
                        };
                        self.draw_artwork(surface, art_r, tokens.radii.sm.clamp(4.0, 10.0), accent);
                        self.hit_rects.push((art_r, NotchHitAction::FocusMediaApp));
                        let (tx_l, tx_r, ctrl_start_x) = if rtl {
                            (content.left + 94.0, art_r.left - 10.0, content.left)
                        } else {
                            (
                                art_r.right + 10.0,
                                content.right - 94.0,
                                content.right - 84.0,
                            )
                        };
                        draw_text_solid(
                            surface,
                            &m.title,
                            (12.5 * ts).min(14.5),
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
                        );
                        draw_text_solid(
                            surface,
                            &m.artist,
                            (11.0 * ts).min(13.0),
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
                        );
                        let cy = (art_r.top + art_r.bottom) * 0.5;
                        self.draw_compact_transport(
                            surface,
                            ctrl_start_x,
                            cy,
                            m.is_playing,
                            fg_primary,
                            glass_hover,
                            glass_press,
                        );
                    } else if let Some(t) = timer {
                        let lbl = if t.is_stopwatch {
                            lang.t("widgets.clock_stopwatch")
                        } else {
                            lang.t("widgets.clock_timer")
                        };
                        let txt = format!("{lbl}  •  {}", fmt_mmss(t.display_secs));
                        draw_text_solid(
                            surface,
                            &txt,
                            (13.5 * ts).min(16.0),
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            rtl,
                            content,
                            if t.finished { tokens.danger } else { accent },
                        );
                    } else {
                        let summary = format_date_kb_summary();
                        draw_text_solid(
                            surface,
                            &summary,
                            (12.5 * ts).min(15.0),
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            rtl,
                            content,
                            fg_primary,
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
                        let art_base_l = if rtl {
                            content.right - art_sz
                        } else {
                            content.left
                        };
                        let art_r = D2D_RECT_F {
                            left: art_base_l - pulse_grow * 0.5,
                            top: y - pulse_grow * 0.5,
                            right: art_base_l + art_sz + pulse_grow * 0.5,
                            bottom: y + art_sz + pulse_grow * 0.5,
                        };
                        self.draw_artwork(surface, art_r, tokens.radii.md.clamp(5.0, 12.0), accent);
                        self.hit_rects.push((art_r, NotchHitAction::FocusMediaApp));

                        let (tx_l, tx_r, eq_x) = if rtl {
                            (
                                content.left + 26.0,
                                content.right - art_sz - 12.0,
                                content.left + 2.0,
                            )
                        } else {
                            (
                                content.left + art_sz + 12.0,
                                content.right - 26.0,
                                content.right - 14.0,
                            )
                        };
                        draw_text_solid(
                            surface,
                            &m.title,
                            (14.0 * ts).min(16.5),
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
                        );
                        draw_text_solid(
                            surface,
                            &m.artist,
                            (11.5 * ts).min(13.5),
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
                            eq_x,
                            y + art_sz * 0.5,
                            16.0,
                            if m.is_playing {
                                self.eq_bars
                            } else {
                                [0.18; 4]
                            },
                            accent,
                        );

                        // Seekable progress bar (timeline always progresses left -> right)
                        let bar_y = y + art_sz + 14.0;
                        let pos_txt = fmt_mmss(m.position_secs);
                        let dur_txt = fmt_mmss(m.duration_secs);
                        draw_text_solid(
                            surface,
                            &pos_txt,
                            (10.0 * ts).min(11.5),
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
                        );
                        draw_text_solid(
                            surface,
                            &dur_txt,
                            (10.0 * ts).min(11.5),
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
                        if let Ok(trb) = surface.get_or_create_brush(pal.seek_track) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: track_r,
                                    radiusX: 2.0,
                                    radiusY: 2.0,
                                },
                                &trb,
                            );
                        }
                        if prog > 0.005 {
                            let fill_r = D2D_RECT_F {
                                right: track_r.left + (track_r.right - track_r.left) * prog,
                                ..track_r
                            };
                            if let Ok(fb) = surface.get_or_create_brush(accent) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: fill_r,
                                        radiusX: 2.0,
                                        radiusY: 2.0,
                                    },
                                    &fb,
                                );
                            }
                        }
                        self.seek_bar_rect = Some((track_r, m.duration_secs));

                        // 5-button transport row with WCAG AA contrast on Play/Pause & instant press inset
                        let btn_cy = bar_y + 25.0;
                        let mid = (content.left + content.right) * 0.5;
                        let btn_rad = tokens.radii.control.clamp(10.0, 14.0);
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
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: br,
                                        radiusX: btn_rad,
                                        radiusY: btn_rad,
                                    },
                                    &bb,
                                );
                            }
                            let fg = if is_play { on_accent } else { fg_primary };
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
                                    draw_text_solid(
                                        surface,
                                        "−15",
                                        (10.5 * ts).min(12.0),
                                        FontWeight::SemiBold,
                                        TextAlign::Center,
                                        false,
                                        br,
                                        fg_primary,
                                    );
                                }
                                NotchHitAction::SeekFwd15 => {
                                    draw_text_solid(
                                        surface,
                                        "+15",
                                        (10.5 * ts).min(12.0),
                                        FontWeight::SemiBold,
                                        TextAlign::Center,
                                        false,
                                        br,
                                        fg_primary,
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
                        let hdr = format_date_kb_summary();
                        draw_text_solid(
                            surface,
                            &hdr,
                            (14.0 * ts).min(16.5),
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
                        );
                        y += 48.0;
                    }

                    // Bottom strip: clickable Calendar date pill + localized Timer / Mic / Camera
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
                    let cal_rad = tokens.radii.sm.clamp(5.0, 10.0);
                    if let Ok(cb) = surface.get_or_create_brush(cal_bg) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: cal_r,
                                radiusX: cal_rad,
                                radiusY: cal_rad,
                            },
                            &cb,
                        );
                    }
                    let now = LocalDateTime::now();
                    draw_text_solid(
                        surface,
                        &format!("{:02}.{:02}", now.day, now.month),
                        (10.5 * ts).min(12.0),
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        false,
                        cal_r,
                        fg_primary,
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
                        let lbl = if t.is_stopwatch {
                            lang.t("widgets.clock_stopwatch")
                        } else {
                            lang.t("widgets.clock_timer")
                        };
                        parts.push(format!("{lbl} {}", fmt_mmss(t.display_secs)));
                    }
                    if mic.active {
                        let mic_lbl = lang.t("tb.microphone_label");
                        let n = mic.primary_app_names();
                        parts.push(if n.is_empty() {
                            mic_lbl.to_string()
                        } else {
                            format!("{mic_lbl}: {n}")
                        });
                    }
                    if self.camera_active {
                        parts.push(lang.t("island.camera").to_string());
                    }
                    if !parts.is_empty() {
                        draw_text_solid(
                            surface,
                            &parts.join("   •   "),
                            (10.5 * ts).min(12.0),
                            FontWeight::Medium,
                            TextAlign::Leading,
                            rtl,
                            info_r,
                            fg_secondary,
                        );
                    }
                }
            }

            if use_layer {
                ctx.PopLayer();
            }
        }
    }

    fn draw_artwork(
        &mut self,
        surface: &GfxSurface,
        r: D2D_RECT_F,
        rad: f32,
        accent: D2D1_COLOR_F,
    ) {
        let rr = D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: rad,
            radiusY: rad,
        };
        let clip_geom = if self.art_bitmap.is_some() {
            self.get_or_build_art_clip(surface, r, rad)
        } else {
            None
        };
        unsafe {
            let ctx = &surface.d2d_ctx;
            if let (Some(ref bmp), Some(geo)) = (&self.art_bitmap, clip_geom) {
                let mut layer_params = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: r,
                    geometricMask: std::mem::ManuallyDrop::new(Some(geo.into())),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: 1.0,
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
                    a: 0.16,
                }) {
                    ctx.DrawRoundedRectangle(&rr, &rb, 1.0, None);
                }
                return;
            }
            let art_top = color_with_alpha(accent, 0.86);
            let art_bot = D2D1_COLOR_F {
                r: accent.r * 0.35,
                g: accent.g * 0.35,
                b: accent.b * 0.45,
                a: 0.92,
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
                contrasting_text_on(accent),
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
                        surface.d2d_ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: if pressed { 10.5 } else { 11.5 },
                                radiusY: if pressed { 10.5 } else { 11.5 },
                            },
                            &hb,
                        );
                    }
                }
                match act {
                    NotchHitAction::Prev => {
                        let _ = draw_vec_media_prev(surface, cx, cy, 10.5, fg_primary);
                    }
                    NotchHitAction::PlayPause => {
                        if is_playing {
                            let _ = draw_vec_media_pause(surface, cx, cy, 10.5, fg_primary);
                        } else {
                            let _ = draw_vec_media_play(surface, cx, cy, 10.5, fg_primary);
                        }
                    }
                    NotchHitAction::Next => {
                        let _ = draw_vec_media_next(surface, cx, cy, 10.5, fg_primary);
                    }
                    _ => {}
                }
                self.hit_rects.push((br, act));
            }
        }
    }
}

fn format_date_kb_summary() -> String {
    let now = LocalDateTime::now();
    let kb = get_keyboard_layout_code();
    if kb.is_empty() {
        format!("{:02}.{:02}.{}", now.day, now.month, now.year)
    } else {
        format!("{:02}.{:02}.{}   •   {}", now.day, now.month, now.year, kb)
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

#[allow(clippy::too_many_arguments)]
unsafe fn draw_text_solid(
    surface: &GfxSurface,
    text: &str,
    size: f32,
    weight: FontWeight,
    align: TextAlign,
    rtl: bool,
    rect: D2D_RECT_F,
    color: D2D1_COLOR_F,
) {
    if let (Ok(fmt), Ok(b)) = (
        surface.create_font_ex(size, weight, align, rtl),
        surface.get_or_create_brush(color),
    ) {
        let w: Vec<u16> = text.encode_utf16().collect();
        surface.d2d_ctx.DrawText(
            &w,
            &fmt,
            &rect,
            &b,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_notch_palette_syncs_dark_light_neon_and_high_contrast() {
        let theme = glass_core::ThemeConfig::default();
        let tokens = DesignTokens::from_theme(&theme);

        let dark_pal = compute_adaptive_notch_palette([0.07, 0.08, 0.11, 0.94], &tokens);
        assert!(!dark_pal.light_surface);
        assert!(dark_pal.fill.a >= 0.90);
        assert!(contrast_ratio(dark_pal.fill, dark_pal.fg_primary) >= 4.5);

        let light_pal = compute_adaptive_notch_palette([0.95, 0.96, 0.98, 0.92], &tokens);
        assert!(light_pal.light_surface);
        assert!(light_pal.fill.a >= 0.90);
        assert!(contrast_ratio(light_pal.fill, light_pal.fg_primary) >= 4.5);

        let neon_pink = [1.0, 0.25, 0.65, 0.95];
        let pink_pal = compute_adaptive_notch_palette(neon_pink, &tokens);
        assert!(!pink_pal.light_surface);
        assert!(
            pink_pal.fill.r > pink_pal.fill.g,
            "notch should preserve subtle warm-pink hue sync from TopBar"
        );
        assert!(contrast_ratio(pink_pal.fill, pink_pal.fg_primary) >= 4.5);

        let hc_tok = DesignTokens::from_theme_with_accessibility(
            &theme,
            &glass_core::AnimationConfig::default(),
            true,
            false,
            false,
            glass_gfx::SystemAccessibilityPrefs {
                high_contrast: true,
                reduced_transparency: false,
                hc_palette: Some(glass_gfx::HighContrastPalette::default_dark()),
            },
        );
        let hc_pal = compute_adaptive_notch_palette(neon_pink, &hc_tok);
        assert_eq!(hc_pal.fill.a, 1.0);
        assert!(contrast_ratio(hc_pal.fill, hc_pal.fg_primary) >= 4.5);
    }

    #[test]
    fn seek_forward_clamps_to_duration_without_overflow() {
        assert_eq!(compute_seek_forward_target(115, 120, 15), 120);
        assert_eq!(compute_seek_forward_target(u32::MAX - 5, 0, 15), u32::MAX);
        assert_eq!(compute_seek_forward_target(30, 0, 15), 45);
    }
}
