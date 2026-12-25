//! Seamless TopBar-Integrated **Glass Island** (MacBook-style concave Notch).
//!
//! Renders directly inside TopBar's own `GfxSurface`, flowing seamlessly downward from
//! `y = bar_h` with cached cubic-Bézier concave "ear" fillets and unified Liquid Glass
//! styling derived from `DesignTokens` (respecting `glass_opacity`, adaptive TopBar tint,
//! High Contrast, and Reduced Transparency fallbacks).
//!
//! - Click-through safety: whenever `bar_hwnd` is expanded beyond `bar_h` (including Frame 0),
//!   applies an OS `HRGN` (`bRedraw = false`, skipped when unchanged) uniting `[0..w, 0..bar_h]`
//!   and the live notch rect so browser/IDE tabs left & right of the notch stay 100% clickable.
//! - Zero-idle CPU & zero per-frame COM allocations: caches invariant concave ear geometries
//!   keyed only by `(surface.generation(), ear_r_q)` and a reusable rounded-rect body mask keyed
//!   by target dimensions (transformed via `maskTransform` mid-spring), wraps content in a single
//!   masked `PushLayer` pass, schedules a single one-shot Win32 timer for revert deadlines, and
//!   sleeps WASAPI loopback capture on pause/fullscreen/disable.

use crate::island_mixer::{self, Mixer, MixerHit, MixerStyle};
use crate::island_notifications::{self, Inbox, InboxHit, InboxStyle};
use glass_core::{
    concentric_radius, GlassIslandConfig, LyricsPrefs, Spring, SpringConfig, UiLang,
    VisualizerPalette, R_HERO,
};
use glass_gfx::{
    color_with_alpha, contrast_ratio, contrasting_text_on, draw_beat_reactive_rim_duo_intensity,
    draw_device_chips, draw_device_glyph, draw_inset_row_divider, draw_lyrics, draw_pods_gauges,
    draw_specular_rim, draw_synchronized_soundwave, draw_vec_battery_glyph, draw_vec_bolt,
    draw_vec_close_x, draw_vec_control_center, draw_vec_file_doc, draw_vec_file_image,
    draw_vec_gear, draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play,
    draw_vec_media_prev, draw_vec_mic, draw_vec_mic_off, draw_vec_music_note,
    draw_vec_progress_ring, draw_vec_repeat, draw_vec_reset_ccw, draw_vec_search,
    draw_vec_shelf_tray, draw_vec_shuffle, draw_vec_speaker, draw_vec_sun, draw_vec_timer,
    draw_vec_transfer_arrow, draw_vec_widgets_grid, floating_card_palette, lyric_wake_ms,
    pods_gauges_width, pulse_velocity_for_peak, relative_luminance, resolve_visualizer_duo_colors,
    DesignTokens, FontWeight, GfxSurface, IconBitmap, LyricsStyle, TextAlign,
    CARD_PULSE_PEAK_DELTA, REDUCED_MOTION_FADE_MS,
};
use glass_gfx::{ControlLight, HoverFade};
use glass_powertools::{
    get_glass_island_bt_devices_snapshot, get_glass_island_transfer_snapshot,
    glass_island_shelf_add_paths, glass_island_shelf_clear, glass_island_shelf_items,
    glass_island_shelf_remove, sanitize_layout_tag, IslandBluetoothCard, IslandEvent,
    IslandLevelCard, IslandNote, IslandNoteQueue, IslandPowerCard, IslandShelfItem,
    IslandTimerSnapshot, IslandTransferSnapshot,
};
use glass_win_shell::{
    audio_viz_frame, cached_mic_muted, control_media_session_async,
    control_media_session_async_notify, format_media_duration, format_transfer_bytes,
    is_camera_event_driven_live, is_camera_in_use, localized_month_name, pick_next_media_source,
    poke_active_media_session_monitor, sample_viz_bars, seek_media_session, LocalDateTime,
    MediaControlCmd, MediaRepeatMode, MediaTrackInfo, MicrophoneUsageState,
};
use glass_win_shell::{lyrics_for, LyricsState};
use std::cell::RefCell;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1RoundedRectangleGeometry, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_DASH,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES1, D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn, RGN_OR,
};

pub const NOTCH_TOP_GAP_DIP: f32 = 4.0;
const MEDIA_GLANCE_TTL: Duration = Duration::from_millis(5_200);
const LAYOUT_FLASH_TTL: Duration = Duration::from_millis(1_350);
const BT_CARD_TTL: Duration = Duration::from_millis(3_800);
const POWER_CARD_TTL: Duration = Duration::from_millis(3_200);
const LEVEL_CARD_TTL: Duration = Duration::from_millis(1_850);
const HUD_TTL: Duration = Duration::from_millis(2_300);
const NOTIF_TTL: Duration = Duration::from_millis(5_500);
const HOVER_LEAVE_GRACE: Duration = Duration::from_millis(210);
pub const NOTCH_MAX_EXT_DIP: f32 = 330.0;
const EXPANDED_WAVE_BARS: usize = 28;
const MICRO_WAVE_BARS: usize = 5;

/// Computes pixel-exact `(left_px, top_px, width_px, height_px, radius_px)` shared by the
/// expanded Glass Island DComp `RoundedBlurBackdrop`, Win32 `HRGN`, and D2D rounded card
/// so all three layers match pixel-for-pixel with zero protruding corner artifacts.
pub fn expanded_card_rect_px(
    rect_dip: D2D_RECT_F,
    radius_dip: f32,
    dpi: f32,
    screen_w_px: i32,
) -> (i32, i32, i32, i32, i32) {
    let s = (dpi / 96.0).max(1.0);
    let left_px = (rect_dip.left * s).round() as i32;
    let right_px = (rect_dip.right * s).round() as i32;
    let top_px = (rect_dip.top * s).round() as i32;
    let bottom_px = (rect_dip.bottom * s).round() as i32;
    let cl_left = left_px.clamp(0, screen_w_px.max(1));
    let cl_right = right_px.clamp(cl_left, screen_w_px.max(1));
    let w_px = (cl_right - cl_left).max(0);
    let h_px = (bottom_px - top_px).max(0);
    let max_r = (w_px.min(h_px) / 2).max(0);
    let r_px = (radius_dip.max(0.0) * s).round().clamp(0.0, max_r as f32) as i32;
    (cl_left, top_px, w_px, h_px, r_px)
}

static CAM_PROBE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

/// `None` means "never probed". Do not fake it with `Instant::now() - d`: that panics
/// when the machine has been up for less than `d`.
pub(crate) fn cam_probe_due(last: Option<Instant>) -> bool {
    last.is_none_or(|t| t.elapsed() >= Duration::from_secs(5))
}
static CAM_ACTIVE_CACHED: AtomicBool = AtomicBool::new(false);

const NOTCH_CONTENT_OPEN: SpringConfig = SpringConfig::NOTCH_CONTENT_ENTER;
const NOTCH_CONTENT_CLOSE: SpringConfig = SpringConfig::NOTCH_CONTENT_EXIT;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum IslandTab {
    #[default]
    Home,
    Shelf,
    Devices,
    /// Reached through the header's bell, not through the segmented pill.
    Notifications,
    /// Volume of each app, reached through the header's speaker.
    Mixer,
}

impl IslandTab {
    pub(crate) const fn index(self) -> usize {
        match self {
            Self::Home => 0,
            Self::Shelf => 1,
            Self::Devices => 2,
            Self::Notifications => 3,
            Self::Mixer => 4,
        }
    }

    pub(crate) const fn from_index(i: usize) -> Self {
        match i {
            1 => Self::Shelf,
            2 => Self::Devices,
            3 => Self::Notifications,
            4 => Self::Mixer,
            _ => Self::Home,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum NotchView {
    Resting,
    HoverPeek,
    Expanded,
    HudToast {
        message: String,
    },
    BluetoothCard(IslandBluetoothCard),
    PowerCard(IslandPowerCard),
    LevelCard(IslandLevelCard),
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
    SelectTab(usize),
    ToggleMicMute,
    ToggleShuffle,
    Prev,
    SeekBack15,
    PlayPause,
    SeekFwd15,
    Next,
    CycleRepeat,
    SeekAt(u32),
    FocusMediaApp,
    OpenCalendar,
    OpenWeather,
    OpenSpotlight,
    OpenControlCenter,
    OpenWidgets,
    OpenSettings,
    OpenNotificationCenter,
    Inbox(InboxHit),
    ShelfItem(usize),
    ShelfCopyItem(usize),
    ShelfRemove(usize),
    ShelfCopyAll,
    ShelfClear,
    ShelfDragAll,
    TimerTogglePause,
    TimerReset,
    /// Shows and controls the next media player.
    CycleSource,
    /// Between the player's page and the lyrics.
    TurnPage,
    ToggleFocus,
    Mixer(MixerHit),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotchActionResult {
    None,
    Redraw,
    OpenCalendar,
    OpenWeather,
    OpenSpotlight,
    OpenControlCenter,
    OpenWidgets,
    OpenSettings,
    ToggleMicMute,
    CopyShelf(Vec<String>),
    OpenNotification(Option<u32>),
    FocusMediaApp { source_app: String, title: String },
    TimerTogglePause,
    TimerReset,
}

/// Synchronized adaptive Glass Island palette derived from the active TopBar color and OS theme.
#[derive(Debug, Clone, Copy)]
#[allow(dead_code)]
pub(crate) struct NotchPalette {
    pub fill: D2D1_COLOR_F,
    pub rim: D2D1_COLOR_F,
    pub fg_primary: D2D1_COLOR_F,
    pub fg_secondary: D2D1_COLOR_F,
    pub glass_idle: D2D1_COLOR_F,
    pub glass_hover: D2D1_COLOR_F,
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
            r: 0.22,
            g: 0.25,
            b: 0.32,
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
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: glass_core::FROST_LIGHT_ALPHA,
            },
            glass_hover: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: glass_core::FROST_LIGHT_HOVER_ALPHA,
            },
            seek_track: D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.17,
            },
            light_surface: true,
        }
    } else {
        let mut r = br * 0.58 + 0.055 * 0.42;
        let mut g = bg * 0.58 + 0.062 * 0.42;
        let mut b = bb * 0.58 + 0.085 * 0.42;
        let blended_lum = relative_luminance(D2D1_COLOR_F { r, g, b, a: 1.0 });
        if blended_lum > 0.24 {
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
                a: 0.075,
            },
            glass_hover: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.135,
            },
            seek_track: D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.20,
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

/// Formats `HH:MM` (24h) or `h:mm AM/PM` (12h) cleanly with tabular readability.
pub(crate) fn format_clock_hm(dt: &LocalDateTime, clock_24h: bool) -> String {
    if clock_24h {
        format!("{:02}:{:02}", dt.hour, dt.minute)
    } else {
        let am_pm = if dt.hour < 12 { "AM" } else { "PM" };
        let h12 = match dt.hour % 12 {
            0 => 12,
            h => h,
        };
        format!("{h12}:{:02} {am_pm}", dt.minute)
    }
}

/// Formats a localized weekday + day + month string reusing `localized_month_name`.
pub(crate) fn format_localized_date(dt: &LocalDateTime, lang: UiLang) -> String {
    let wd = localized_weekday_short(dt.weekday_idx, lang, dt.weekday_short);
    let mon = localized_month_name(dt.month, lang);
    match lang {
        UiLang::En => format!("{wd}, {mon} {}", dt.day),
        _ => format!("{wd}, {} {mon}", dt.day),
    }
}

fn localized_weekday_short(idx: u16, lang: UiLang, fallback: &str) -> &str {
    let d = (idx as usize).min(6);
    match lang {
        UiLang::Ru => ["Вс", "Пн", "Вт", "Ср", "Чт", "Пт", "Сб"][d],
        UiLang::Uk => ["Нд", "Пн", "Вт", "Ср", "Чт", "Пт", "Сб"][d],
        UiLang::En => ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][d],
        _ => fallback,
    }
}

struct ClipGuard<'a>(&'a ID2D1DeviceContext);

impl Drop for ClipGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: paired strictly with `PushAxisAlignedClip` on the active UI-thread D2D context.
        unsafe {
            self.0.PopAxisAlignedClip();
        }
    }
}

struct TransformGuard<'a>(&'a ID2D1DeviceContext);

impl Drop for TransformGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: restores identity transform inside active `begin_frame_guard`.
        unsafe {
            self.0.SetTransform(&Matrix3x2::identity());
        }
    }
}

struct LayerMaskGuard<'a> {
    ctx: &'a ID2D1DeviceContext,
    params: D2D1_LAYER_PARAMETERS1,
    active: bool,
}

impl<'a> LayerMaskGuard<'a> {
    unsafe fn push(
        ctx: &'a ID2D1DeviceContext,
        content_bounds: D2D_RECT_F,
        mask: Option<ID2D1RoundedRectangleGeometry>,
        mask_transform: Matrix3x2,
        opacity: f32,
    ) -> Self {
        let mut guard = Self {
            ctx,
            params: D2D1_LAYER_PARAMETERS1 {
                contentBounds: content_bounds,
                geometricMask: ManuallyDrop::new(mask.map(Into::into)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: mask_transform,
                opacity: opacity.clamp(0.0, 1.0),
                opacityBrush: ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            },
            active: true,
        };
        guard.ctx.PushLayer(&guard.params, None);
        guard.active = true;
        guard
    }
}

impl Drop for LayerMaskGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: `PopLayer()` always executes before dropping `geometricMask` so the COM
        // mask pointer remains valid for the entire active layer scope.
        unsafe {
            if self.active {
                self.ctx.PopLayer();
            }
            ManuallyDrop::drop(&mut self.params.geometricMask);
            ManuallyDrop::drop(&mut self.params.opacityBrush);
        }
    }
}

type BodyMaskKey = (u64, i32, i32, i32);
type ArtClipKey = (u64, i32, i32, i32, i32, i32);

/// Where and how the closed trigger draws its sound wave.
#[derive(Clone, Copy)]
struct TriggerWave {
    rect: D2D_RECT_F,
    playing: bool,
    start: D2D1_COLOR_F,
    end: D2D1_COLOR_F,
    idle: D2D1_COLOR_F,
}

pub struct NotchIsland {
    pub view: NotchView,
    pub hovered: bool,
    pub hover_action: Option<NotchHitAction>,
    pub pressed_action: Option<NotchHitAction>,
    pub ext_h: Spring,
    pub width: Spring,
    pub content_alpha: Spring,
    pub pulse_scale: Spring,
    pub visualizer_enabled: bool,
    pub beat_border_enabled: bool,
    pub beat_rim_intensity: f32,
    pub visualizer_palette: VisualizerPalette,
    pub visualizer_duo: Option<[[u8; 3]; 2]>,
    pub media_pos_base_secs: f64,
    pub media_pos_anchor: Instant,
    pub media_pos_track_sig: String,
    hover_fade: HoverFade<NotchHitAction>,
    hover_moving: bool,
    pub click_only_expand: bool,
    pub show_media: bool,
    pub show_timers: bool,
    /// The shared lyrics settings; `wave_page` is the island's own choice of page.
    pub lyrics: LyricsPrefs,
    wave_page: bool,
    /// Where a wheel notch turns the page, as last drawn.
    pages_zone: D2D_RECT_F,
    /// Wall time until the lyrics on screen change; the bar arms a timer with it.
    pub lyric_wake: Option<u32>,
    pub show_camera_mic: bool,
    pub show_transfers: bool,
    pub show_devices: bool,
    show_notifications: bool,
    pub(crate) inbox: Inbox,
    pub(crate) mixer: Mixer,
    /// Screen behind the open card; the outer `None` means "not read for this opening".
    backdrop: Option<Option<glass_core::BackdropLuma>>,
    pub show_shelf: bool,
    pub has_active_media: bool,
    pub(crate) active_tab: IslandTab,
    pub tab_indicator_s: Spring,
    pub tab_fade_s: Spring,
    tab_dir: f32,
    pub layout_flash: Option<(String, Instant)>,
    pub layout_pill_s: Spring,
    pub transfer_snap: Option<IslandTransferSnapshot>,
    pub transfer_progress_s: Spring,
    pub level_s: Spring,
    pub shelf_items: Vec<IslandShelfItem>,
    pub bt_devices: Vec<IslandBluetoothCard>,
    pub drag_hover: bool,
    pub eq_bars: [f32; 4],
    pub micro_bars: [f32; MICRO_WAVE_BARS],
    pub expanded_bars: [f32; EXPANDED_WAVE_BARS],
    pub eq_phase: f32,
    pub beat_pulse: f32,
    pub revert_at: Option<Instant>,
    notes: IslandNoteQueue,
    pub hover_leave_at: Option<Instant>,
    pub last_art_key: String,
    pub art_retry_after: Option<Instant>,
    pub art_bitmap: Option<IconBitmap>,
    pub art_accent: Option<D2D1_COLOR_F>,
    pub camera_active: bool,
    pub last_cam_check: Option<Instant>,
    pub last_applied_rgn: Option<(i32, i32, i32, i32, i32, i32, i32)>,
    pub last_inline_rect: D2D_RECT_F,
    trigger_wave: Option<TriggerWave>,
    pub last_notch_rect: D2D_RECT_F,
    pub last_notch_radius_dip: f32,
    hit_rects: Vec<(D2D_RECT_F, NotchHitAction)>,
    seek_bar_rect: Option<(D2D_RECT_F, u32)>,
    cached_body_mask: Option<(BodyMaskKey, ID2D1RoundedRectangleGeometry)>,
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
            ext_h: Spring::new(0.0, glass_gfx::morph_spring(true)),
            width: Spring::new(220.0, glass_gfx::morph_spring(true)),
            content_alpha: Spring::new(0.0, NOTCH_CONTENT_OPEN),
            pulse_scale: Spring::new(1.0, SpringConfig::CARD_PULSE),
            visualizer_enabled: true,
            beat_border_enabled: true,
            beat_rim_intensity: 0.85,
            visualizer_palette: VisualizerPalette::AlbumArt,
            visualizer_duo: None,
            media_pos_base_secs: 0.0,
            media_pos_anchor: Instant::now(),
            media_pos_track_sig: String::new(),
            hover_fade: HoverFade::default(),
            hover_moving: false,
            click_only_expand: false,
            show_media: true,
            show_timers: true,
            lyrics: LyricsPrefs::default(),
            wave_page: false,
            pages_zone: D2D_RECT_F::default(),
            lyric_wake: None,
            show_camera_mic: true,
            show_transfers: true,
            show_devices: true,
            show_notifications: true,
            inbox: Inbox::default(),
            mixer: Mixer::default(),
            backdrop: None,
            show_shelf: true,
            has_active_media: false,
            active_tab: IslandTab::Home,
            tab_indicator_s: Spring::new(0.0, glass_gfx::snappy_spring(true)),
            tab_fade_s: Spring::new(1.0, SpringConfig::MACOS_FADE),
            tab_dir: 1.0,
            layout_flash: None,
            layout_pill_s: Spring::new(0.0, glass_gfx::morph_spring(true)),
            transfer_snap: None,
            transfer_progress_s: Spring::new(0.0, glass_gfx::snappy_spring(true)),
            level_s: Spring::new(0.0, glass_gfx::snappy_spring(true)),
            shelf_items: Vec::new(),
            bt_devices: Vec::new(),
            drag_hover: false,
            eq_bars: [0.22; 4],
            micro_bars: [0.22; MICRO_WAVE_BARS],
            expanded_bars: [0.16; EXPANDED_WAVE_BARS],
            eq_phase: 0.0,
            beat_pulse: 0.0,
            revert_at: None,
            notes: IslandNoteQueue::default(),
            hover_leave_at: None,
            last_art_key: String::new(),
            art_retry_after: None,
            art_bitmap: None,
            art_accent: None,
            camera_active: false,
            last_cam_check: None,
            last_applied_rgn: None,
            last_inline_rect: D2D_RECT_F::default(),
            trigger_wave: None,
            last_notch_rect: D2D_RECT_F::default(),
            last_notch_radius_dip: 0.0,
            hit_rects: Vec::new(),
            seek_bar_rect: None,
            cached_body_mask: None,
            cached_art_clip: None,
        }
    }

    pub fn apply_island_config(&mut self, cfg: &GlassIslandConfig) {
        self.click_only_expand = cfg.click_only_expand;
        self.show_media = cfg.show_media;
        self.show_timers = cfg.show_timers;
        self.show_camera_mic = cfg.show_camera_mic;
        self.show_transfers = cfg.show_transfers;
        self.show_devices = cfg.show_devices;
        self.show_notifications = cfg.show_notifications;
        if !self.show_notifications && self.active_tab == IslandTab::Notifications {
            self.select_tab(IslandTab::Home);
        }
        self.show_shelf = cfg.show_shelf;
        if self.click_only_expand
            && matches!(self.view, NotchView::HoverPeek)
            && self.revert_at.is_none()
        {
            self.view = NotchView::Resting;
        }
        self.sync_external_snapshots();
        if self.is_open_or_pending() {
            self.retarget();
        }
    }

    pub fn sync_external_snapshots(&mut self) {
        self.transfer_snap = if self.show_transfers {
            get_glass_island_transfer_snapshot()
        } else {
            None
        };
        let tgt = self
            .transfer_snap
            .as_ref()
            .and_then(|t| t.percent)
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        self.transfer_progress_s.set_target(tgt);
        self.shelf_items = if self.show_shelf {
            glass_island_shelf_items()
        } else {
            Vec::new()
        };
        self.bt_devices = if self.show_devices {
            get_glass_island_bt_devices_snapshot()
        } else {
            Vec::new()
        };
    }

    pub fn set_drag_hover(&mut self, active: bool) -> bool {
        let mut changed = self.drag_hover != active;
        self.drag_hover = active;
        if active && self.show_shelf {
            if !matches!(self.view, NotchView::Expanded) {
                self.view = NotchView::Expanded;
                self.revert_at = None;
                self.hover_leave_at = None;
                changed = true;
            }
            if self.active_tab != IslandTab::Shelf {
                self.select_tab(IslandTab::Shelf);
                changed = true;
            }
            if changed {
                self.retarget();
            }
        }
        changed
    }

    pub fn handle_shelf_drop(&mut self, paths: &[String]) -> bool {
        self.drag_hover = false;
        if !self.show_shelf || paths.is_empty() {
            return false;
        }
        let added = glass_island_shelf_add_paths(paths);
        self.sync_external_snapshots();
        self.view = NotchView::Expanded;
        self.select_tab(IslandTab::Shelf);
        self.retarget();
        added > 0 || !self.shelf_items.is_empty()
    }

    pub fn shelf_paths_at(&self, act: NotchHitAction) -> Option<Vec<String>> {
        match act {
            NotchHitAction::ShelfItem(idx) => {
                self.shelf_items.get(idx).map(|it| vec![it.path.clone()])
            }
            NotchHitAction::ShelfDragAll => {
                let paths: Vec<String> = self.shelf_items.iter().map(|i| i.path.clone()).collect();
                if paths.is_empty() {
                    None
                } else {
                    Some(paths)
                }
            }
            _ => None,
        }
    }

    pub(crate) fn select_tab(&mut self, tab: IslandTab) {
        if self.active_tab != tab {
            self.tab_dir = if tab.index() > self.active_tab.index() {
                1.0
            } else {
                -1.0
            };
            self.active_tab = tab;
            if tab == IslandTab::Notifications {
                self.inbox.rewind();
                // The list shows everything that was waiting.
                self.notes.clear();
            } else if tab == IslandTab::Mixer {
                self.mixer.rewind();
                island_mixer::refresh();
            } else {
                self.tab_indicator_s.set_target(tab.index() as f32);
            }
            self.tab_fade_s.config = glass_gfx::paced_spring(SpringConfig::MACOS_FADE);
            self.tab_fade_s.snap(0.0);
            self.tab_fade_s.set_target(1.0);
            self.retarget();
        }
    }

    pub fn sync_has_active_media(&mut self, has_media: bool) {
        let effective = has_media && self.show_media;
        if self.has_active_media != effective {
            self.has_active_media = effective;
            if matches!(self.view, NotchView::Expanded) {
                self.retarget();
            }
        }
    }

    pub fn clear_gpu_caches(&mut self) {
        self.clear_artwork();
        self.cached_body_mask = None;
        self.cached_art_clip = None;
    }

    pub fn current_ext_h_dip(&self) -> f32 {
        self.ext_h.value.max(0.0)
    }

    pub fn is_open_or_pending(&self) -> bool {
        self.ext_h.value > 0.5 || self.ext_h.target > 0.5 || !self.ext_h.is_settled()
    }

    /// Size in DIP of the card about to open, until its backdrop has been read.
    pub(crate) fn wants_backdrop(&self) -> Option<(f32, f32)> {
        if self.backdrop.is_some() || matches!(self.view, NotchView::Resting) {
            return None;
        }
        let (width, height, _) = self.target_dims();
        Some((width, height))
    }

    pub(crate) fn set_backdrop(&mut self, reading: Option<glass_core::BackdropLuma>) {
        self.backdrop = Some(reading);
    }

    /// A scrollable list is under the pointer.
    pub(crate) fn scrolls_list_at(&self, x_dip: f32, y_dip: f32) -> bool {
        let card = self.last_notch_rect;
        self.is_expanded()
            && matches!(self.active_tab, IslandTab::Notifications | IslandTab::Mixer)
            && x_dip >= card.left
            && x_dip <= card.right
            && y_dip >= card.top
            && y_dip <= card.bottom
    }

    /// The words take the wave's place on a page of their own.
    pub(crate) fn lyrics_page(&self) -> bool {
        self.lyrics.enabled && !self.wave_page
    }

    pub(crate) fn turns_page_at(&self, x_dip: f32, y_dip: f32) -> bool {
        let zone = self.pages_zone;
        self.is_expanded()
            && self.active_tab == IslandTab::Home
            && zone.right > zone.left
            && x_dip >= zone.left
            && x_dip <= zone.right
            && y_dip >= zone.top
            && y_dip <= zone.bottom
    }

    pub(crate) fn turn_page(&mut self) {
        self.wave_page = !self.wave_page;
        self.retarget();
    }

    pub(crate) fn scroll_list(&mut self, notches: i32, animate: bool) -> bool {
        match self.active_tab {
            IslandTab::Mixer => self.mixer.scroll_notches(notches, animate),
            _ => self.inbox.scroll_notches(notches, animate),
        }
    }

    pub(crate) fn mixer_open(&self) -> bool {
        self.is_expanded() && self.active_tab == IslandTab::Mixer
    }

    pub fn is_expanded(&self) -> bool {
        matches!(self.view, NotchView::Expanded)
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
        self.pulse_scale.snap(1.0);
        self.last_notch_rect = D2D_RECT_F::default();
        self.last_notch_radius_dip = 0.0;
        self.pages_zone = D2D_RECT_F::default();
        self.hit_rects.clear();
        self.seek_bar_rect = None;
    }

    /// Returns milliseconds until the next revert/hover-leave deadline so TopBar can arm a
    /// single one-shot Win32 timer instead of running the display-synced loop while stationary.
    pub fn next_deadline_ms(&self) -> Option<u32> {
        let now = Instant::now();
        let layout_at = self.layout_flash.as_ref().map(|(_, t)| *t);
        // Tick once per second strictly while Expanded Home is visible & media plays (0% CPU at idle).
        let seek_tick = if self.has_active_media
            && matches!(self.view, NotchView::Expanded)
            && self.active_tab == IslandTab::Home
        {
            Some(now + Duration::from_secs(1))
        } else {
            None
        };
        let waiting_note =
            (matches!(self.view, NotchView::Resting) && !self.notes.is_empty()).then_some(now);
        let earliest = [
            self.revert_at,
            self.hover_leave_at,
            layout_at,
            seek_tick,
            waiting_note,
        ]
        .into_iter()
        .flatten()
        .min()?;
        let rem = earliest.saturating_duration_since(now).as_millis() as u32;
        Some(rem.clamp(20, 35_000))
    }

    /// Processes any elapsed revert/hover-leave/layout-flash deadlines (called from `WM_TIMER` & `step()`).
    /// Returns `true` if the notch changed target state and needs animation.
    pub fn check_deadlines(&mut self) -> bool {
        let now = Instant::now();
        let mut changed = false;
        if let Some((_, exp)) = self.layout_flash {
            if now >= exp {
                self.layout_flash = None;
                self.layout_pill_s.set_target(0.0);
                changed = true;
            }
        }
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
        if matches!(self.view, NotchView::Resting) {
            if let Some(note) = self.notes.pop() {
                let was_open = self.ext_h.value > 4.0;
                self.present_note(note);
                self.trigger_status_replace_pulse(was_open);
                changed = true;
            }
        }
        changed
    }

    fn present_note(&mut self, note: IslandNote) {
        self.view = NotchView::Notification {
            id: note.id,
            app_name: note.app_name,
            title: note.title,
            body: note.body,
        };
        self.revert_at = Some(Instant::now() + self.notes.dwell(NOTIF_TTL));
        self.retarget();
    }

    fn keep_note_for_later(&mut self) {
        if let NotchView::Notification {
            id,
            app_name,
            title,
            body,
        } = &self.view
        {
            self.notes.resume_later(IslandNote {
                id: *id,
                app_name: app_name.clone(),
                title: title.clone(),
                body: body.clone(),
            });
        }
    }

    pub fn set_hovered(&mut self, inside: bool) -> bool {
        if inside {
            self.hover_leave_at = None;
            if self.hovered {
                return false;
            }
            self.hovered = true;
            if matches!(self.view, NotchView::Resting) {
                if self.click_only_expand {
                    // Highlight the resting trigger capsule only; never open HoverPeek on hover.
                    return true;
                }
                self.view = NotchView::HoverPeek;
                self.retarget();
                return true;
            }
            // Pause transient auto-revert while cursor rests on an open notch/toast.
            if self.revert_at.is_some() {
                self.revert_at = None;
            }
            return false;
        }
        if !self.hovered && self.hover_leave_at.is_some() {
            return false;
        }
        let was_hovered = self.hovered;
        self.hovered = false;
        // A hover rim already on screen needs one repaint to disappear, whatever the view.
        let had_rim = self.hover_action.take().is_some();
        if matches!(self.view, NotchView::Resting) {
            return had_rim || (was_hovered && self.click_only_expand);
        }
        if matches!(self.view, NotchView::HoverPeek) {
            self.hover_leave_at = Some(Instant::now() + HOVER_LEAVE_GRACE);
            return true;
        }
        if matches!(
            self.view,
            NotchView::HudToast { .. }
                | NotchView::BluetoothCard(_)
                | NotchView::PowerCard(_)
                | NotchView::LevelCard(_)
                | NotchView::Notification { .. }
        ) {
            self.revert_at = Some(Instant::now() + Duration::from_millis(900));
            return true;
        }
        had_rim
    }

    pub fn toggle_expand(&mut self) -> bool {
        self.hover_leave_at = None;
        self.revert_at = None;
        self.view = match self.view {
            NotchView::Expanded => NotchView::Resting,
            _ => {
                self.sync_external_snapshots();
                NotchView::Expanded
            }
        };
        self.retarget();
        true
    }

    /// Triggers a subtle replace-in-place micro-pulse (1.0 -> 1.025 -> 1.0) and smooth content
    /// crossfade when a rapid status update replaces an active status card in the Island.
    fn trigger_status_replace_pulse(&mut self, was_open: bool) {
        if !was_open {
            return;
        }
        self.content_alpha.value = self.content_alpha.value.min(0.45);
        self.content_alpha.set_target(1.0);
        self.pulse_scale.target = 1.0;
        let kick =
            pulse_velocity_for_peak(SpringConfig::CARD_PULSE.stiffness, CARD_PULSE_PEAK_DELTA);
        self.pulse_scale.velocity = self.pulse_scale.velocity.max(0.0) + kick;
    }

    pub fn handle_event(&mut self, ev: IslandEvent, media: Option<&MediaTrackInfo>) -> bool {
        match ev {
            IslandEvent::LayoutFlash { code } => {
                // Smooth inline language switch inside Resting trigger or Expanded header
                // (never replaces the Island with a separate detached popup pill).
                if let Some(clean) = sanitize_layout_tag(&code) {
                    self.layout_flash = Some((clean, Instant::now() + LAYOUT_FLASH_TTL));
                    self.layout_pill_s.set_target(1.0);
                    return true;
                }
            }
            IslandEvent::HudToast { message } => {
                if !matches!(self.view, NotchView::Expanded) {
                    let was_open = self.ext_h.value > 4.0;
                    self.keep_note_for_later();
                    self.view = NotchView::HudToast { message };
                    self.revert_at = Some(Instant::now() + HUD_TTL);
                    self.retarget();
                    self.trigger_status_replace_pulse(was_open);
                    return true;
                }
            }
            IslandEvent::DevicesUpdated => {
                self.sync_external_snapshots();
                return true;
            }
            IslandEvent::MixerUpdated => {
                if !self.mixer_open() {
                    return false;
                }
                self.retarget();
                return true;
            }
            IslandEvent::BluetoothActivity(card) => {
                self.bt_devices = get_glass_island_bt_devices_snapshot();
                if self.show_devices && !matches!(self.view, NotchView::Expanded) {
                    let was_open = self.ext_h.value > 4.0;
                    self.keep_note_for_later();
                    self.view = NotchView::BluetoothCard(card);
                    self.revert_at = Some(Instant::now() + BT_CARD_TTL);
                    self.retarget();
                    self.trigger_status_replace_pulse(was_open);
                }
                return true;
            }
            IslandEvent::PowerActivity(card) => {
                if self.show_devices && !matches!(self.view, NotchView::Expanded) {
                    let was_open = self.ext_h.value > 4.0;
                    self.keep_note_for_later();
                    self.view = NotchView::PowerCard(card);
                    self.revert_at = Some(Instant::now() + POWER_CARD_TTL);
                    self.retarget();
                    self.trigger_status_replace_pulse(was_open);
                }
                return true;
            }
            IslandEvent::LevelActivity(card) => {
                if !matches!(self.view, NotchView::Expanded) {
                    let was_open = self.ext_h.value > 4.0;
                    let same_kind = matches!(
                        &self.view,
                        NotchView::LevelCard(prev) if prev.is_brightness == card.is_brightness
                    );
                    let target_lvl = if card.muted {
                        0.0
                    } else {
                        card.level.clamp(0.0, 1.0)
                    };
                    if !same_kind {
                        self.level_s.snap(target_lvl);
                    } else {
                        self.level_s.set_target(target_lvl);
                    }
                    self.keep_note_for_later();
                    self.view = NotchView::LevelCard(card);
                    self.revert_at = Some(Instant::now() + LEVEL_CARD_TTL);
                    self.retarget();
                    if was_open && !same_kind {
                        self.trigger_status_replace_pulse(true);
                    }
                    return true;
                }
            }
            IslandEvent::TransferUpdated => {
                self.sync_external_snapshots();
                return true;
            }
            IslandEvent::ShelfUpdated => {
                self.sync_external_snapshots();
                if matches!(self.view, NotchView::Expanded) && self.active_tab == IslandTab::Shelf {
                    self.retarget();
                }
                return true;
            }
            IslandEvent::Notification {
                id,
                app_name,
                title,
                body,
            } => {
                let note = IslandNote {
                    id,
                    app_name,
                    title,
                    body,
                };
                // An open list already shows it: queueing a card for later would repeat it.
                let listed = matches!(self.view, NotchView::Expanded)
                    && self.active_tab == IslandTab::Notifications;
                if matches!(self.view, NotchView::Resting | NotchView::HoverPeek)
                    && self.notes.is_empty()
                {
                    self.present_note(note);
                } else if !listed {
                    self.notes.push(note);
                    // The card on screen makes way sooner, unless the pointer is holding it.
                    if matches!(self.view, NotchView::Notification { .. }) {
                        let soon = Instant::now() + self.notes.dwell(NOTIF_TTL);
                        self.revert_at = self.revert_at.map(|at| at.min(soon));
                    }
                }
                return true;
            }
            IslandEvent::MediaUpdate { track_changed } => {
                self.sync_has_active_media(media.map(|m| m.has_track()).unwrap_or(false));
                if self.show_media
                    && track_changed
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
    pub fn refresh_camera_async_if_stale(&mut self) {
        if !self.show_camera_mic {
            self.camera_active = false;
            return;
        }
        if is_camera_event_driven_live() {
            let live = is_camera_in_use();
            CAM_ACTIVE_CACHED.store(live, Ordering::Relaxed);
            self.camera_active = live;
            return;
        }
        self.camera_active = CAM_ACTIVE_CACHED.load(Ordering::Relaxed);
        if !cam_probe_due(self.last_cam_check) {
            return;
        }
        if CAM_PROBE_IN_FLIGHT.swap(true, Ordering::AcqRel) {
            return;
        }
        self.last_cam_check = Some(Instant::now());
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
            NotchView::HoverPeek => (356.0, 58.0, 1.0),
            NotchView::Expanded => match self.active_tab {
                IslandTab::Home => {
                    if self.has_active_media && self.show_media {
                        (
                            404.0,
                            if self.lyrics_page() {
                                292.0 + LYRICS_EXTRA_H
                            } else if self.visualizer_enabled {
                                292.0
                            } else {
                                252.0
                            },
                            1.0,
                        )
                    } else if self.show_transfers && self.transfer_snap.is_some() {
                        (404.0, 192.0, 1.0)
                    } else {
                        (404.0, 152.0, 1.0)
                    }
                }
                IslandTab::Shelf => {
                    let has_tr = self.show_transfers && self.transfer_snap.is_some();
                    let rows = self.shelf_items.len().clamp(0, 3) as f32;
                    let list_h = if rows > 0.0 { rows * 44.0 + 4.0 } else { 0.0 };
                    let drop_h = 40.0;
                    let tr_h = if has_tr { 52.0 } else { 10.0 };
                    let h = 58.0 + list_h + drop_h + tr_h;
                    (404.0, h.clamp(160.0, 304.0), 1.0)
                }
                IslandTab::Devices => {
                    let has_tr = self.show_transfers && self.transfer_snap.is_some();
                    (404.0, if has_tr { 254.0 } else { 202.0 }, 1.0)
                }
                IslandTab::Notifications => (404.0, island_notifications::expanded_height(), 1.0),
                IslandTab::Mixer => (404.0, island_mixer::expanded_height(), 1.0),
            },
            NotchView::HudToast { .. } => (272.0, 40.0, 1.0),
            NotchView::BluetoothCard(_) => (320.0, 56.0, 1.0),
            NotchView::PowerCard(_) => (284.0, 52.0, 1.0),
            NotchView::LevelCard(_) => (256.0, 44.0, 1.0),
            NotchView::Notification { .. } => (376.0, 76.0, 1.0),
        }
    }

    pub(crate) fn retarget(&mut self) {
        let (tw, th, ta) = self.target_dims();
        let closing = matches!(self.view, NotchView::Resting);
        if closing {
            self.inbox.rewind();
            self.mixer.rewind();
            self.backdrop = None;
        }
        self.width.config = if closing {
            glass_gfx::morph_spring(false)
        } else {
            glass_gfx::morph_spring(true)
        };
        self.ext_h.config = if closing {
            glass_gfx::morph_spring(false)
        } else {
            glass_gfx::morph_spring(true)
        };
        self.content_alpha.config = glass_gfx::paced_spring(if closing {
            NOTCH_CONTENT_CLOSE
        } else {
            NOTCH_CONTENT_OPEN
        });
        self.width.set_target(tw);
        self.ext_h.set_target(th);
        self.content_alpha.set_target(ta);
    }

    /// Steps the inline 4-bar visualizer, expanded 28-bar spectrum wave, and beat pulse
    /// from the single canonical [`audio_viz_frame`] snapshot so every surface stays phase-locked.
    /// Whole seconds since the playback position anchor while the expanded player is on screen,
    /// `0` otherwise: its progress bar moves with time even when the audio levels do not.
    pub(crate) fn visible_progress_second(&self) -> u64 {
        if self.expanded_on_screen() {
            self.media_pos_anchor.elapsed().as_secs()
        } else {
            0
        }
    }

    fn expanded_on_screen(&self) -> bool {
        matches!(self.view, NotchView::Expanded) || self.ext_h.value > 64.0
    }

    pub fn step_eq(&mut self, dt: f32, reduced_motion: bool, media_playing: bool) -> bool {
        if (!self.visualizer_enabled && !self.beat_border_enabled) || !self.show_media {
            return false;
        }
        let mut changed = false;
        let step_expanded = self.expanded_on_screen();
        if media_playing && !reduced_motion {
            let vf = audio_viz_frame();
            self.eq_phase = vf.phase;
            if (vf.beat_pulse - self.beat_pulse).abs() >= 0.012 {
                changed = true;
            }
            self.beat_pulse = vf.beat_pulse;
            if !self.visualizer_enabled {
                return changed;
            }
            for (bar, &lvl) in self.eq_bars.iter_mut().zip(vf.mini_bars.iter()) {
                let target = lvl.clamp(0.0, 1.0);
                if (target - *bar).abs() >= 0.012 {
                    changed = true;
                }
                *bar = target;
            }
            let m5 = sample_viz_bars::<MICRO_WAVE_BARS>(&vf);
            for (bar, &target) in self.micro_bars.iter_mut().zip(m5.iter()) {
                if (target - *bar).abs() >= 0.012 {
                    changed = true;
                }
                *bar = target;
            }
            if step_expanded {
                let targets = sample_viz_bars::<EXPANDED_WAVE_BARS>(&vf);
                for (bar, &target) in self.expanded_bars.iter_mut().zip(targets.iter()) {
                    if (target - *bar).abs() >= 0.012 {
                        changed = true;
                    }
                    *bar = target;
                }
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
            for bar in &mut self.micro_bars {
                let target = 0.0;
                if (*bar - target).abs() > 0.015 {
                    *bar += (target - *bar) * k;
                    changed = true;
                } else {
                    *bar = target;
                }
            }
            if step_expanded {
                for bar in &mut self.expanded_bars {
                    let target = 0.14;
                    if (*bar - target).abs() > 0.015 {
                        *bar += (target - *bar) * k;
                        changed = true;
                    } else {
                        *bar = target;
                    }
                }
            }
            self.beat_pulse = 0.0;
        }
        changed
    }

    /// How the button answers the pointer now.
    fn light(&self, act: NotchHitAction) -> ControlLight {
        ControlLight {
            hover: self.hover_fade.level(act),
            pressed: self.pressed_action == Some(act) && self.hover_action == Some(act),
        }
    }

    pub fn step(&mut self, dt: f32, reduced_motion: bool, media_playing: bool) -> bool {
        let _ = self.check_deadlines();
        let mut active = false;
        self.hover_fade
            .follow(self.hover_action, &glass_gfx::global_motion());
        // One more frame after the fade, so the last one on screen is the final one.
        let fading = self.hover_fade.is_moving();
        active |= std::mem::replace(&mut self.hover_moving, fading) || fading;
        if reduced_motion {
            self.width.snap(self.width.target);
            self.pulse_scale.snap(1.0);
            self.tab_indicator_s.snap(self.tab_indicator_s.target);
            self.tab_fade_s.snap(self.tab_fade_s.target);
            self.layout_pill_s.snap(self.layout_pill_s.target);
            self.transfer_progress_s
                .snap(self.transfer_progress_s.target);
            self.level_s.snap(self.level_s.target);

            // Reduced Motion uses a clean ~105 ms opacity fade with zero slides or scales.
            let fade_step = dt / (REDUCED_MOTION_FADE_MS / 1000.0);
            let alpha_diff = self.content_alpha.target - self.content_alpha.value;
            if alpha_diff.abs() > 0.005 {
                let next_a = if alpha_diff > 0.0 {
                    (self.content_alpha.value + fade_step).min(self.content_alpha.target)
                } else {
                    (self.content_alpha.value - fade_step).max(self.content_alpha.target)
                };
                self.content_alpha.snap(next_a);
                if self.ext_h.target > 0.5 {
                    self.ext_h.snap(self.ext_h.target);
                }
                active = true;
            } else {
                self.content_alpha.snap(self.content_alpha.target);
                self.ext_h.snap(self.ext_h.target);
            }
        } else {
            active |= self.width.step(dt);
            active |= self.ext_h.step(dt);
            active |= self.content_alpha.step(dt);
            active |= self.pulse_scale.step(dt);
            active |= self.tab_indicator_s.step(dt);
            active |= self.tab_fade_s.step(dt);
            active |= self.layout_pill_s.step(dt);
            active |= self.transfer_progress_s.step(dt);
            active |= self.level_s.step(dt);
            active |= self.inbox.scroll.step(dt);
            active |= self.mixer.scroll.step(dt);
        }

        let eq_changed = self.step_eq(dt, reduced_motion, media_playing);
        if !media_playing && eq_changed {
            active = true;
        }

        active
    }

    pub fn point_in_notch(&self, x_dip: f32, y_dip: f32, _bar_h_dip: f32) -> bool {
        if self.ext_h.value <= 0.5 {
            return false;
        }
        let r = self.last_notch_rect;
        y_dip >= r.top - 1.0 && y_dip <= r.bottom + 2.0 && x_dip >= r.left && x_dip <= r.right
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
            NotchHitAction::SelectTab(i) => {
                let tab = IslandTab::from_index(i);
                // The bell and the speaker are toggles: pressing again goes back.
                if tab.index() >= 3 && self.active_tab == tab {
                    self.select_tab(IslandTab::Home);
                } else {
                    self.select_tab(tab);
                }
                NotchActionResult::Redraw
            }
            NotchHitAction::ToggleMicMute => NotchActionResult::ToggleMicMute,
            NotchHitAction::Mixer(hit) => {
                self.mixer.click(hit);
                NotchActionResult::Redraw
            }
            NotchHitAction::ToggleFocus => {
                // A new round opens its row, with pause and reset.
                if glass_powertools::toggle_focus_timer() {
                    self.select_tab(IslandTab::Devices);
                }
                NotchActionResult::Redraw
            }
            NotchHitAction::TurnPage => {
                self.turn_page();
                NotchActionResult::Redraw
            }
            NotchHitAction::CycleSource => {
                if let Some(m) = media {
                    pick_next_media_source(&m.source_app);
                }
                NotchActionResult::Redraw
            }
            NotchHitAction::Inbox(InboxHit::Open(id)) => {
                self.view = NotchView::Resting;
                self.retarget();
                NotchActionResult::OpenNotification(Some(id))
            }
            NotchHitAction::Inbox(InboxHit::Dismiss(id)) => {
                glass_win_shell::request_dismiss_bridged_notification(id);
                self.retarget();
                NotchActionResult::Redraw
            }
            NotchHitAction::Inbox(InboxHit::ClearAll) => {
                glass_win_shell::request_clear_all_bridged_notifications();
                self.retarget();
                NotchActionResult::Redraw
            }
            NotchHitAction::ShelfItem(_) | NotchHitAction::ShelfDragAll => NotchActionResult::None,
            NotchHitAction::ShelfCopyItem(idx) => {
                if let Some(item) = self.shelf_items.get(idx) {
                    NotchActionResult::CopyShelf(vec![item.path.clone()])
                } else {
                    NotchActionResult::None
                }
            }
            NotchHitAction::ShelfRemove(idx) => {
                if let Some(item) = self.shelf_items.get(idx).cloned() {
                    let _ = glass_island_shelf_remove(&item.path);
                    self.sync_external_snapshots();
                    return NotchActionResult::Redraw;
                }
                NotchActionResult::None
            }
            NotchHitAction::ShelfCopyAll => {
                let paths: Vec<String> = self.shelf_items.iter().map(|i| i.path.clone()).collect();
                if paths.is_empty() {
                    NotchActionResult::None
                } else {
                    NotchActionResult::CopyShelf(paths)
                }
            }
            NotchHitAction::ShelfClear => {
                glass_island_shelf_clear();
                self.sync_external_snapshots();
                NotchActionResult::Redraw
            }
            NotchHitAction::OpenCalendar => {
                self.collapse_to_resting();
                NotchActionResult::OpenCalendar
            }
            NotchHitAction::OpenWeather => {
                self.collapse_to_resting();
                NotchActionResult::OpenWeather
            }
            NotchHitAction::OpenSpotlight => {
                self.collapse_to_resting();
                NotchActionResult::OpenSpotlight
            }
            NotchHitAction::OpenControlCenter => {
                self.collapse_to_resting();
                NotchActionResult::OpenControlCenter
            }
            NotchHitAction::OpenWidgets => {
                self.collapse_to_resting();
                NotchActionResult::OpenWidgets
            }
            NotchHitAction::OpenSettings => {
                self.collapse_to_resting();
                NotchActionResult::OpenSettings
            }
            NotchHitAction::OpenNotificationCenter => {
                let id = if let NotchView::Notification { id, .. } = self.view {
                    Some(id)
                } else {
                    None
                };
                // The center lists everything that was waiting.
                self.notes.clear();
                self.collapse_to_resting();
                NotchActionResult::OpenNotification(id)
            }
            NotchHitAction::FocusMediaApp => {
                if let Some(m) = media {
                    NotchActionResult::FocusMediaApp {
                        source_app: m.source_app.clone(),
                        title: m.title.clone(),
                    }
                } else {
                    NotchActionResult::None
                }
            }
            NotchHitAction::ToggleShuffle => {
                if let Some(m) = media.filter(|m| m.shuffle_supported) {
                    let target = !m.is_shuffle;
                    let mut synced = m.clone();
                    synced.is_shuffle = target;
                    glass_powertools::glass_island_update_media_info(Some(synced), false);
                    control_media_session_async_notify(
                        &m.source_app,
                        MediaControlCmd::SetShuffle(target),
                        Some(Box::new(|_ok| {
                            poke_active_media_session_monitor();
                        })),
                    );
                }
                NotchActionResult::Redraw
            }
            NotchHitAction::CycleRepeat => {
                if let Some(m) = media.filter(|m| m.repeat_supported) {
                    let next_mode = match m.repeat_mode {
                        MediaRepeatMode::None => MediaRepeatMode::List,
                        MediaRepeatMode::List => MediaRepeatMode::Track,
                        MediaRepeatMode::Track => MediaRepeatMode::None,
                    };
                    let mut synced = m.clone();
                    synced.repeat_mode = next_mode;
                    glass_powertools::glass_island_update_media_info(Some(synced), false);
                    control_media_session_async_notify(
                        &m.source_app,
                        MediaControlCmd::SetRepeat(next_mode),
                        Some(Box::new(|_ok| {
                            poke_active_media_session_monitor();
                        })),
                    );
                }
                NotchActionResult::Redraw
            }
            NotchHitAction::Prev => {
                if let Some(m) = media.filter(|m| m.prev_enabled) {
                    control_media_session_async(&m.source_app, MediaControlCmd::Previous);
                }
                NotchActionResult::None
            }
            NotchHitAction::PlayPause => {
                if let Some(m) = media.filter(|m| m.play_pause_enabled) {
                    control_media_session_async(&m.source_app, MediaControlCmd::TogglePlayPause);
                }
                NotchActionResult::None
            }
            NotchHitAction::TimerTogglePause => NotchActionResult::TimerTogglePause,
            NotchHitAction::TimerReset => NotchActionResult::TimerReset,
            NotchHitAction::Next => {
                if let Some(m) = media.filter(|m| m.next_enabled) {
                    control_media_session_async(&m.source_app, MediaControlCmd::Next);
                }
                NotchActionResult::None
            }
            NotchHitAction::SeekBack15 => {
                if let Some(m) =
                    media.filter(|m| !m.is_live && m.seek_enabled && m.duration_secs > 0)
                {
                    let target = self.shown_position_secs(m).saturating_sub(15);
                    self.media_pos_base_secs = target as f64;
                    self.media_pos_anchor = Instant::now();
                    seek_media_session(&m.source_app, target);
                }
                NotchActionResult::Redraw
            }
            NotchHitAction::SeekFwd15 => {
                if let Some(m) =
                    media.filter(|m| !m.is_live && m.seek_enabled && m.duration_secs > 0)
                {
                    let target = compute_seek_forward_target(
                        self.shown_position_secs(m),
                        m.duration_secs,
                        15,
                    );
                    self.media_pos_base_secs = target as f64;
                    self.media_pos_anchor = Instant::now();
                    seek_media_session(&m.source_app, target);
                }
                NotchActionResult::Redraw
            }
            NotchHitAction::SeekAt(sec) => {
                if let Some(m) =
                    media.filter(|m| !m.is_live && m.seek_enabled && m.duration_secs > 0)
                {
                    self.media_pos_base_secs = sec.min(m.duration_secs) as f64;
                    self.media_pos_anchor = Instant::now();
                    seek_media_session(&m.source_app, sec.min(m.duration_secs));
                }
                NotchActionResult::Redraw
            }
        }
    }

    /// The position the seek bar shows now.
    fn shown_position_secs(&self, m: &MediaTrackInfo) -> u32 {
        live_media_position_secs(
            self.media_pos_base_secs,
            self.media_pos_anchor.elapsed().as_secs_f64()
                * (f64::from(m.playback_rate_x100) / 100.0).clamp(0.25, 4.0),
            m.duration_secs,
            m.is_playing,
        )
    }

    /// Syncs the optional Win11 `RoundedBlurBackdrop` on `bar_hwnd` to match the exact
    /// pixel bounds and corner radius of the expanded Glass Island card (`HRGN` + D2D parity).
    pub fn sync_notch_backdrop(
        &self,
        blur: &mut glass_gfx::RoundedBlurBackdrop,
        screen_w_px: i32,
        dpi: f32,
        effective_blur: bool,
        dark: bool,
    ) {
        if dark {
            blur.set_dark(true);
        } else {
            blur.set_window_dark(false);
        }
        let height_vis = ((self.ext_h.value - 4.0) / 22.0).clamp(0.0, 1.0);
        let ca = (self.content_alpha.value * height_vis).clamp(0.0, 1.0);
        if !effective_blur
            || self.ext_h.value <= 0.5
            || ca <= 0.02
            || self.last_notch_rect.right <= self.last_notch_rect.left
        {
            blur.set_visible(false);
            return;
        }
        let (lx, ty, w_px, h_px, r_px) = expanded_card_rect_px(
            self.last_notch_rect,
            self.last_notch_radius_dip,
            dpi,
            screen_w_px,
        );
        if w_px <= 2 || h_px <= 2 {
            blur.set_visible(false);
            return;
        }
        blur.set_opacity(ca);
        blur.update_pill(lx as f32, ty as f32, w_px as f32, h_px as f32, r_px as f32);
    }

    /// Updates OS click-through `HRGN` so browser/IDE tabs left & right of the notch stay
    /// 100% clickable on every frame. Uses `CreateRoundRectRgn` matching the card bounds and
    /// corner radius pixel-for-pixel (zero protruding corner artifacts).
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
                // SAFETY: `hwnd` is owned by TopBar on the UI thread; `bRedraw = false` avoids
                // synchronous GDI repaint stalls mid-spring.
                unsafe {
                    let _ = SetWindowRgn(hwnd, None, false);
                }
            }
            return;
        }
        let (left_px, top_px, w_px, h_px, r_px) =
            if ext_dip > 0.5 && self.last_notch_rect.right > self.last_notch_rect.left {
                expanded_card_rect_px(
                    self.last_notch_rect,
                    self.last_notch_radius_dip,
                    dpi,
                    screen_w_px,
                )
            } else {
                (0, 0, 0, 0, 0)
            };
        let key = (screen_w_px, bar_h_px, left_px, top_px, w_px, h_px, r_px);
        if self.last_applied_rgn == Some(key) {
            return;
        }
        // SAFETY: `r_bar` ownership transfers to Windows when `SetWindowRgn` returns non-zero;
        // otherwise it is immediately freed. `r_notch` is always deleted after `CombineRgn`.
        unsafe {
            let r_bar = CreateRectRgn(0, 0, screen_w_px, bar_h_px);
            if r_bar.is_invalid() {
                return;
            }
            if w_px > 2 && h_px > 2 {
                let (nl, nt, nr, nb, diam) = glass_gfx::compute_aa_window_rgn_rect(
                    left_px,
                    top_px,
                    left_px + w_px,
                    top_px + h_px,
                    r_px,
                    3,
                );
                let r_notch = CreateRoundRectRgn(nl, nt, nr, nb, diam, diam);
                if !r_notch.is_invalid() {
                    let _ = CombineRgn(r_bar, r_bar, r_notch, RGN_OR);
                    let _ = DeleteObject(r_notch);
                }
            }
            if SetWindowRgn(hwnd, r_bar, false) == 0 {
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

    /// Estimates the dedicated Island trigger capsule width so TopBar prevents overlap
    /// with Right-zone icons (or Left-zone icons in RTL). Always reserves at least the
    /// subtle frosted idle capsule handle (`28 DIP` scaled by `bar_h_dip / 28.0`).
    fn inline_slot_widths(
        &self,
        bar_h_dip: f32,
        media: Option<&MediaTrackInfo>,
        mic: &MicrophoneUsageState,
        timer: Option<&IslandTimerSnapshot>,
    ) -> InlineIslandSlotWidths {
        let s = (bar_h_dip / 28.0).clamp(0.82, 1.35);
        let layout_t = self.layout_pill_s.value.clamp(0.0, 1.0);
        let layout_badge = if self.layout_flash.is_some() && layout_t > 0.04 {
            30.0 * s * layout_t
        } else {
            0.0
        };
        InlineIslandSlotWidths {
            mic: if self.show_camera_mic && mic.active {
                6.0 * s
            } else {
                0.0
            },
            cam: if self.show_camera_mic && self.camera_active {
                6.0 * s
            } else {
                0.0
            },
            media: if self.show_media
                && self.visualizer_enabled
                && media.map(|m| m.has_track()).unwrap_or(false)
            {
                22.5 * s
            } else {
                0.0
            },
            timer: if self.show_timers && timer.is_some() {
                38.0 * s
            } else {
                0.0
            },
            transfer: if self.show_transfers && self.transfer_snap.is_some() {
                28.0 * s
            } else {
                0.0
            },
            layout_badge,
        }
    }

    pub fn estimated_trigger_width(
        &self,
        bar_h_dip: f32,
        media: Option<&MediaTrackInfo>,
        mic: &MicrophoneUsageState,
        timer: Option<&IslandTimerSnapshot>,
    ) -> f32 {
        let slots = self.inline_slot_widths(bar_h_dip, media, mic, timer);
        compute_inline_capsule_width(bar_h_dip, slots)
    }

    /// Whether the closed trigger shows a sound wave that moves with the music.
    pub fn has_trigger_wave(&self) -> bool {
        self.trigger_wave.is_some_and(|w| w.playing)
    }

    /// Paints the trigger's sound wave; called for every equalizer frame.
    pub fn draw_trigger_wave(&self, surface: &GfxSurface) {
        if let Some(w) = self.trigger_wave {
            draw_synchronized_soundwave(
                surface,
                w.rect,
                &self.micro_bars,
                1.0,
                w.playing,
                w.start,
                w.end,
                w.idle,
                1.0,
            );
        }
    }

    /// Renders a dedicated, non-overlapping Island Trigger Capsule scaled by `bar_h_dip / 28.0`.
    /// When idle, renders a subtle frosted `28×14 DIP` capsule handle so users always have a
    /// crisp, obvious click target that never collides with interactive TopBar modules.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_island_trigger(
        &mut self,
        surface: &GfxSurface,
        anchor_x: f32,
        avail_w: f32,
        bar_h_dip: f32,
        rtl: bool,
        media: Option<&MediaTrackInfo>,
        mic: &MicrophoneUsageState,
        timer: Option<&IslandTimerSnapshot>,
        tokens: &DesignTokens,
        accent_on_bar: D2D1_COLOR_F,
    ) -> f32 {
        let s = (bar_h_dip / 28.0).clamp(0.82, 1.35);
        self.trigger_wave = None;
        if avail_w < 20.0 * s {
            self.last_inline_rect = D2D_RECT_F::default();
            return 0.0;
        }
        let slots = self.inline_slot_widths(bar_h_dip, media, mic, timer);
        let lay = layout_inline_island_slots(anchor_x, avail_w, bar_h_dip, rtl, slots);
        let pill_w = lay.pill_w;
        let pr = lay.pill_rect;
        let left = pr.left;
        let right = pr.right;
        let playing = slots.media > 0.01 && media.map(|m| m.is_playing).unwrap_or(false);
        let active_timer = if self.show_timers { timer } else { None };
        let layout_t = self.layout_pill_s.value.clamp(0.0, 1.0);
        let has_indicators = lay.has_indicators;
        let cy = bar_h_dip * 0.5;
        let pr_rad = lay.pill_h * 0.5;
        let highlight = self.hovered || matches!(self.view, NotchView::Expanded);
        let eq_col = color_with_alpha(accent_on_bar, 0.98);
        let ts = tokens.text_scale.clamp(0.85, 1.25);

        unsafe {
            let ctx = &surface.d2d_ctx;
            let bg = if highlight {
                if tokens.dark {
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.16,
                    }
                } else {
                    D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.11,
                    }
                }
            } else if tokens.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.08,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.06,
                }
            };
            let rr = D2D1_ROUNDED_RECT {
                rect: pr,
                radiusX: pr_rad,
                radiusY: pr_rad,
            };
            if let Ok(bg_b) = surface.get_or_create_brush(bg) {
                ctx.FillRoundedRectangle(&rr, &bg_b);
            }
            let rim_a = if highlight { 0.45 } else { 0.24 };
            let rim_col = if tokens.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: rim_a,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: rim_a * 0.65,
                }
            };
            if let Ok(rb) = surface.get_or_create_brush(rim_col) {
                ctx.DrawRoundedRectangle(&rr, &rb, 0.75, None);
            }

            if !has_indicators {
                // Subtle frosted notch handle inside the idle 28×14 capsule.
                let bar_w = (12.0 * s).min(pill_w - 8.0).max(6.0);
                let handle_col = if highlight {
                    color_with_alpha(accent_on_bar, 0.90)
                } else {
                    color_with_alpha(tokens.muted, 0.65)
                };
                if let Ok(hb) = surface.get_or_create_brush(handle_col) {
                    let mid_x = (left + right) * 0.5;
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: mid_x - bar_w * 0.5,
                                top: cy - 1.25 * s,
                                right: mid_x + bar_w * 0.5,
                                bottom: cy + 1.25 * s,
                            },
                            radiusX: 1.25 * s,
                            radiusY: 1.25 * s,
                        },
                        &hb,
                    );
                }
            } else {
                if let Some(mr) = lay.mic {
                    let dot_r = ((mr.right - mr.left) * 0.5).min(2.8 * s);
                    if let Ok(b) = surface.get_or_create_brush(tokens.warning) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: (mr.left + mr.right) * 0.5,
                                    y: (mr.top + mr.bottom) * 0.5,
                                },
                                radiusX: dot_r,
                                radiusY: dot_r,
                            },
                            &b,
                        );
                    }
                }
                if let Some(cr) = lay.cam {
                    let dot_r = ((cr.right - cr.left) * 0.5).min(2.8 * s);
                    if let Ok(b) = surface.get_or_create_brush(tokens.success) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: (cr.left + cr.right) * 0.5,
                                    y: (cr.top + cr.bottom) * 0.5,
                                },
                                radiusX: dot_r,
                                radiusY: dot_r,
                            },
                            &b,
                        );
                    }
                }
                self.trigger_wave = lay.media.map(|rect| {
                    let (start, end) = resolve_visualizer_duo_colors(
                        self.visualizer_palette,
                        self.art_accent,
                        None,
                        accent_on_bar,
                        self.visualizer_duo,
                    );
                    TriggerWave {
                        rect,
                        playing,
                        start,
                        end,
                        idle: tokens.text,
                    }
                });
                if let (Some(t), Some(tr)) = (active_timer, lay.timer) {
                    let fg = if t.finished { tokens.danger } else { eq_col };
                    surface.draw_tabular_line(
                        &fmt_mmss(t.display_secs),
                        (glass_core::T_CAPTION * ts * s).min(12.5),
                        FontWeight::Bold,
                        TextAlign::Center,
                        rtl,
                        tr,
                        fg,
                    );
                }
                if let Some(tr_r) = lay.transfer {
                    draw_mini_transfer_bar(
                        surface,
                        tr_r.left,
                        (tr_r.top + tr_r.bottom) * 0.5,
                        tr_r.right - tr_r.left,
                        self.transfer_progress_s.value,
                        accent_on_bar,
                    );
                }
                if let (Some((ref code, _)), Some(br)) = (&self.layout_flash, lay.layout_badge) {
                    draw_layout_inline_badge(surface, br, code, layout_t, accent_on_bar, ts * s);
                }
            }
        }
        self.last_inline_rect = pr;
        pill_w
    }

    /// Cached rounded-rect body mask built once per target state (invariant during spring morph)
    /// and transformed into live bounds via `maskTransform` so zero COM allocs happen per frame.
    fn get_or_build_body_mask(
        &mut self,
        surface: &GfxSurface,
        tw: f32,
        th: f32,
        bot_r: f32,
    ) -> Option<(ID2D1RoundedRectangleGeometry, f32, f32)> {
        let tw_c = tw.max(40.0);
        let th_c = th.max(16.0);
        let br_c = bot_r.clamp(4.0, (th_c * 0.5).max(4.0));
        let key: BodyMaskKey = (
            surface.generation(),
            tw_c.round() as i32,
            th_c.round() as i32,
            br_c.round() as i32,
        );
        if let Some((k, ref geo)) = self.cached_body_mask {
            if k == key {
                return Some((geo.clone(), key.1 as f32, key.2 as f32));
            }
        }
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: key.1 as f32,
                bottom: key.2 as f32,
            },
            radiusX: key.3 as f32,
            radiusY: key.3 as f32,
        };
        let geo = unsafe {
            surface
                .d2d_factory
                .CreateRoundedRectangleGeometry(&rr)
                .ok()?
        };
        self.cached_body_mask = Some((key, geo.clone()));
        Some((geo, key.1 as f32, key.2 as f32))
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

    /// Renders the seamless downward-flowing Liquid Glass concave Notch attached directly below TopBar.
    #[allow(clippy::too_many_arguments)]
    pub fn render_notch_dropdown(
        &mut self,
        surface: &GfxSurface,
        screen_w_dip: f32,
        bar_h_dip: f32,
        bar_bg: [f32; 4],
        media: Option<&MediaTrackInfo>,
        _mic: &MicrophoneUsageState,
        timer: Option<&IslandTimerSnapshot>,
        tokens: &DesignTokens,
        lang: UiLang,
        clock_24h: bool,
        weather_summary: Option<&str>,
        battery_pct: Option<u8>,
    ) {
        self.hover_fade.follow(self.hover_action, &tokens.motion);
        self.pages_zone = D2D_RECT_F::default();
        self.hit_rects.clear();
        self.seek_bar_rect = None;
        let pulse = self.pulse_scale.value.clamp(0.96, 1.04);
        let ext_h = (self.ext_h.value.max(0.0) * pulse).max(0.0);
        if ext_h <= 0.5 {
            self.last_notch_rect = D2D_RECT_F::default();
            return;
        }
        let media_live = if self.show_media {
            media.filter(|m| m.has_track())
        } else {
            None
        };
        self.sync_has_active_media(media_live.is_some());

        let rtl = lang.is_rtl();
        let ts = tokens.text_scale.clamp(0.85, 1.25);
        let rs = tokens.radii.scale.clamp(0.40, 1.50);
        let max_w = (screen_w_dip - 32.0).max(120.0);
        let w = (self.width.value * pulse).clamp(120.0, max_w);
        let cx = screen_w_dip * 0.5;
        let left = cx - w * 0.5;
        let right = cx + w * 0.5;
        let top = bar_h_dip + NOTCH_TOP_GAP_DIP;
        let bottom = top + ext_h;
        self.last_notch_rect = D2D_RECT_F {
            left,
            top,
            right,
            bottom,
        };

        let mut glass_tokens = *tokens;
        glass_tokens.backdrop = self.backdrop.flatten();
        let pal = compute_adaptive_notch_palette(bar_bg, &glass_tokens);
        let hc = glass_tokens.effects.high_contrast;
        // Single-layer neutral `#1A1A1C` / `#F5F6F8` (`SurfaceRole::FloatingPopover`, `DESIGN.md` §2).
        let fill_col = if hc {
            glass_tokens.bg_primary
        } else {
            // Dense sheet glass: the text must not depend on what the wallpaper is.
            glass_tokens.window_glass(glass_core::SurfaceRole::ModalSheet)
        };
        let fg_primary = if hc {
            glass_tokens.text
        } else {
            contrasting_text_on(fill_col)
        };
        let fg_secondary = if hc {
            glass_tokens.muted
        } else if relative_luminance(fill_col) >= 0.52 {
            D2D1_COLOR_F {
                r: 12.0 / 255.0,
                g: 14.0 / 255.0,
                b: 18.0 / 255.0,
                a: 0.74,
            }
        } else {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.74,
            }
        };
        let accent = if hc {
            glass_tokens.accent
        } else {
            self.art_accent
                .and_then(|c| crate::media_banner::restrained_cover_accent(c, fill_col, hc))
                .unwrap_or_else(|| readable_notch_accent_on(glass_tokens.accent, fill_col))
        };
        let (viz_start, viz_end) = resolve_visualizer_duo_colors(
            self.visualizer_palette,
            self.art_accent,
            None,
            glass_tokens.accent,
            self.visualizer_duo,
        );
        let glass_hover = pal.glass_hover;
        let glass_idle = pal.glass_idle;

        let _ = pal;
        let target_rad = match self.view {
            NotchView::Expanded => R_HERO,
            NotchView::HoverPeek
            | NotchView::BluetoothCard(_)
            | NotchView::PowerCard(_)
            | NotchView::LevelCard(_) => 22.0,
            _ => 20.0,
        };
        let (bot_r, _) = compute_island_shell_and_inner_radii(target_rad, rs, ext_h, 16.0);
        self.last_notch_radius_dip = bot_r;
        let height_vis = ((ext_h - 4.0) / 22.0).clamp(0.0, 1.0);
        let alpha = (self.content_alpha.value * height_vis).clamp(0.0, 1.0);
        let y_settle = -5.0 * (1.0 - alpha);

        let (target_w, target_h, _) = self.target_dims();
        let body_mask =
            self.get_or_build_body_mask(surface, target_w.max(w), target_h.max(ext_h), bot_r);
        let body_rect = D2D_RECT_F {
            left,
            top,
            right,
            bottom,
        };
        let body_rr = D2D1_ROUNDED_RECT {
            rect: body_rect,
            radiusX: bot_r,
            radiusY: bot_r,
        };

        if alpha <= 0.02 {
            return;
        }
        let scaled_fill = color_with_alpha(fill_col, alpha);
        unsafe {
            let ctx = &surface.d2d_ctx;
            {
                // 1. Clean floating rounded Liquid Glass card matching DComp blur & HRGN pixel-for-pixel
                //    (zero protruding concave ears or cutout corner triangles).
                if let Ok(bg_b) = surface.get_or_create_brush(scaled_fill) {
                    ctx.FillRoundedRectangle(&body_rr, &bg_b);
                }

                // 2. Single crisp outer specular rim around all 4 rounded corners.
                draw_specular_rim(surface, body_rect, bot_r, &glass_tokens, 0.92 * alpha);
                // 3. Calm beat-reactive optical edge strictly on active media surfaces
                //    (Compact Media / HoverPeek / Expanded `Home` tab only - NEVER Shelf/Devices!).
                let media_rim_scope = matches!(self.view, NotchView::HoverPeek)
                    || (matches!(self.view, NotchView::Expanded)
                        && self.active_tab == IslandTab::Home);
                draw_beat_reactive_rim_duo_intensity(
                    surface,
                    body_rect,
                    bot_r,
                    viz_start,
                    viz_end,
                    self.beat_pulse,
                    media_rim_scope
                        && self.beat_border_enabled
                        && media_live.map(|m| m.is_playing).unwrap_or(false),
                    &glass_tokens,
                    self.beat_rim_intensity * alpha,
                );
            }

            // Clip animated content strictly inside the morphing rounded body mask so text/art/buttons
            // NEVER bleed outside the curve mid-spring (zero per-frame geometry allocation!).
            let (mask_opt, mask_xf) = match body_mask {
                Some((geo, mw, mh)) => {
                    let sx = (w / mw.max(1.0)).clamp(0.1, 2.5);
                    let sy = (ext_h / mh.max(1.0)).clamp(0.05, 2.5);
                    (
                        Some(geo),
                        Matrix3x2 {
                            M11: sx,
                            M12: 0.0,
                            M21: 0.0,
                            M22: sy,
                            M31: left,
                            M32: top,
                        },
                    )
                }
                None => (None, Matrix3x2::identity()),
            };
            ctx.PushAxisAlignedClip(&body_rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let _content_clip = ClipGuard(ctx);
            let _layer = LayerMaskGuard::push(ctx, self.last_notch_rect, mask_opt, mask_xf, alpha);

            let content = D2D_RECT_F {
                left: left + 16.0,
                top: top + 10.0 + y_settle,
                right: right - 16.0,
                bottom: (bottom - 10.0).max(top + 14.0) + y_settle,
            };

            let view_clone = self.view.clone();
            match view_clone {
                NotchView::Resting => {}
                NotchView::HudToast { message } => {
                    draw_text_solid(
                        surface,
                        &message,
                        (glass_core::T_BODY * ts).min(15.0),
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                        content,
                        fg_primary,
                    );
                }
                NotchView::BluetoothCard(card) => {
                    draw_inline_bt_card(
                        surface,
                        content,
                        &card,
                        lang,
                        &glass_tokens,
                        fg_primary,
                        fg_secondary,
                        accent,
                        rtl,
                        ts,
                    );
                }
                NotchView::PowerCard(card) => {
                    draw_inline_power_card(
                        surface,
                        content,
                        &card,
                        lang,
                        &glass_tokens,
                        fg_primary,
                        fg_secondary,
                        accent,
                        rtl,
                        ts,
                    );
                }
                NotchView::LevelCard(card) => {
                    draw_inline_level_card(
                        surface,
                        content,
                        &card,
                        self.level_s.value,
                        &glass_tokens,
                        fg_primary,
                        accent,
                        rtl,
                        ts,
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
                        &self.notes.header(&app_name),
                        (glass_core::T_CAPTION * ts).min(13.0),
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
                        (glass_core::T_BODY * ts).min(15.5),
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
                            (glass_core::T_SECONDARY * ts).min(13.5),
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
                    if let Some(m) = media_live {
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
                            (glass_core::T_BODY * ts).min(14.5),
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
                            &media_artist_display(m),
                            (glass_core::T_CAPTION * ts).min(13.0),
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
                            m.prev_enabled,
                            m.play_pause_enabled,
                            m.next_enabled,
                            fg_primary,
                            glass_hover,
                            &glass_tokens,
                        );
                    } else if let Some(t) = if self.show_timers { timer } else { None } {
                        let lbl = lang.t(t.label_key());
                        let txt = format!("{lbl} · {}", fmt_mmss(t.display_secs));
                        draw_text_solid(
                            surface,
                            &txt,
                            (glass_core::T_BODY * ts).min(16.0),
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            rtl,
                            content,
                            if t.finished {
                                glass_tokens.danger
                            } else {
                                accent
                            },
                        );
                    } else {
                        let now = LocalDateTime::now();
                        let time_str = format_clock_hm(&now, clock_24h);
                        let date_str = format_localized_date(&now, lang);
                        let summary = format!("{time_str} · {date_str}");
                        draw_text_solid(
                            surface,
                            &summary,
                            (glass_core::T_BODY * ts).min(15.0),
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            rtl,
                            content,
                            fg_primary,
                        );
                    }
                }
                NotchView::Expanded => {
                    let active_timer = if self.show_timers { timer } else { None };
                    let mic_muted = cached_mic_muted().unwrap_or(false);
                    let has_dev_dot = self.bt_devices.iter().any(|d| d.connected)
                        || active_timer.is_some()
                        || (self.show_transfers && self.transfer_snap.is_some());
                    let tab_light =
                        [0, 1, 2].map(|i| self.hover_fade.level(NotchHitAction::SelectTab(i)));
                    let mic_light = self.light(NotchHitAction::ToggleMicMute);
                    let bell_light =
                        self.light(NotchHitAction::SelectTab(IslandTab::Notifications.index()));

                    // Sheet 06 Cards 6C–6E: Compact 3-tab segmented pill + circular Mic button right.
                    let hdr_r = D2D_RECT_F {
                        left: content.left,
                        top: content.top + 6.0,
                        right: content.right,
                        bottom: (content.top + 34.0).min(content.bottom),
                    };
                    let mixer_tab = NotchHitAction::SelectTab(IslandTab::Mixer.index());
                    let (tab_rects, mic_btn_r, mixer_r, focus_r, bell_r) =
                        draw_island_compact_header(
                            surface,
                            hdr_r,
                            self.active_tab,
                            self.tab_indicator_s.value,
                            tab_light,
                            self.shelf_items.len(),
                            has_dev_dot,
                            mic_muted,
                            mic_light,
                            self.light(mixer_tab),
                            self.show_timers.then(|| HeaderFocus {
                                active: glass_powertools::focus_timer_active(),
                                light: self.light(NotchHitAction::ToggleFocus),
                            }),
                            self.show_notifications.then(|| HeaderBell {
                                unread: island_notifications::unread_count(),
                                light: bell_light,
                            }),
                            lang,
                            &glass_tokens,
                            fg_primary,
                            fg_secondary,
                            rtl,
                            ts,
                        );
                    for (i, r) in tab_rects.into_iter().enumerate() {
                        let act = NotchHitAction::SelectTab(i);
                        self.light(act)
                            .draw_glint(surface, r, 11.0, &glass_tokens, 1.0);
                        self.hit_rects.push((r, act));
                    }
                    self.hit_rects
                        .push((mic_btn_r, NotchHitAction::ToggleMicMute));
                    self.hit_rects.push((mixer_r, mixer_tab));
                    if let Some(r) = focus_r {
                        self.hit_rects.push((r, NotchHitAction::ToggleFocus));
                    }
                    if let Some(r) = bell_r {
                        let bell = IslandTab::Notifications.index();
                        self.hit_rects.push((r, NotchHitAction::SelectTab(bell)));
                    }
                    let _ = (weather_summary, clock_24h);

                    let body_top = hdr_r.bottom + 12.0;
                    let body_r = D2D_RECT_F {
                        left: content.left,
                        top: body_top,
                        right: content.right,
                        bottom: content.bottom.max(body_top + 10.0),
                    };
                    let fade = self.tab_fade_s.value.clamp(0.0, 1.0);
                    let slide_x = (1.0 - fade) * 9.0 * self.tab_dir * if rtl { -1.0 } else { 1.0 };
                    {
                        let _tab_op = surface.push_opacity_layer(fade, body_r);
                        let _tab_xf = if slide_x.abs() > 0.05 {
                            ctx.SetTransform(&Matrix3x2::translation(slide_x, 0.0));
                            Some(TransformGuard(ctx))
                        } else {
                            None
                        };
                        match self.active_tab {
                            IslandTab::Home => {
                                let mut y = body_r.top;
                                if let Some(m) = media_live {
                                    // Card 6D: 56×56 DIP concentric 14 DIP art + Source ↗ + bold title + muted artist (NO timestamps beside artist!).
                                    let art_sz = 56.0;
                                    let pulse_grow = if m.is_playing {
                                        self.beat_pulse * 1.2
                                    } else {
                                        0.0
                                    };
                                    let art_base_l = if rtl {
                                        body_r.right - art_sz
                                    } else {
                                        body_r.left
                                    };
                                    let art_r = D2D_RECT_F {
                                        left: art_base_l - pulse_grow * 0.5,
                                        top: y - pulse_grow * 0.5,
                                        right: art_base_l + art_sz + pulse_grow * 0.5,
                                        bottom: y + art_sz + pulse_grow * 0.5,
                                    };
                                    self.draw_artwork(surface, art_r, 14.0, viz_start);
                                    self.hit_rects.push((art_r, NotchHitAction::FocusMediaApp));

                                    let (tx_l, tx_r) = if rtl {
                                        (body_r.left + 4.0, body_r.right - art_sz - 14.0)
                                    } else {
                                        (body_r.left + art_sz + 14.0, body_r.right - 4.0)
                                    };
                                    // The page dots take the far end of this row.
                                    let dots = self
                                        .lyrics
                                        .enabled
                                        .then(|| island_page_dots_rect(body_r, y, art_sz, rtl));
                                    let tx_l = if rtl && dots.is_some() {
                                        tx_l + 12.0
                                    } else {
                                        tx_l
                                    };
                                    let tx_r = if !rtl && dots.is_some() {
                                        tx_r - 12.0
                                    } else {
                                        tx_r
                                    };
                                    let badge = source_badge(surface, ts, m, tx_l, tx_r, y, rtl);
                                    self.light(NotchHitAction::CycleSource).draw_fill(
                                        surface,
                                        badge.rect,
                                        tokens.radii.control,
                                        glass_idle,
                                        glass_hover,
                                        tokens,
                                        1.0,
                                    );
                                    glass_gfx::draw_frost_edge(
                                        surface, badge.rect, 8.5, tokens, 1.0,
                                    );
                                    draw_text_solid(
                                        surface,
                                        &badge.label,
                                        (glass_core::T_CAPTION * ts).min(12.5),
                                        FontWeight::Medium,
                                        TextAlign::Center,
                                        false,
                                        badge.rect,
                                        color_with_alpha(fg_primary, 0.85),
                                    );
                                    draw_text_solid(
                                        surface,
                                        &m.title,
                                        (glass_core::T_TITLE * ts).min(17.0),
                                        FontWeight::SemiBold,
                                        TextAlign::Leading,
                                        rtl,
                                        D2D_RECT_F {
                                            left: tx_l,
                                            top: y + 20.0,
                                            right: tx_r,
                                            bottom: y + 39.0,
                                        },
                                        fg_primary,
                                    );
                                    draw_text_solid(
                                        surface,
                                        &media_artist_display(m),
                                        (glass_core::T_SECONDARY * ts).min(13.5),
                                        FontWeight::Regular,
                                        TextAlign::Leading,
                                        rtl,
                                        D2D_RECT_F {
                                            left: tx_l,
                                            top: y + 39.0,
                                            right: tx_r,
                                            bottom: y + 56.0,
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
                                    // Pushed last: it lies on top of the title area.
                                    if let Some(area) = badge.switch_area {
                                        self.hit_rects.push((area, NotchHitAction::CycleSource));
                                    }

                                    let page = self.lyrics_page();
                                    let lyrics = island_lyrics(page, m);
                                    let stage_h = if page { LYRICS_STAGE_H } else { WAVE_STAGE_H };
                                    let stage_r = D2D_RECT_F {
                                        left: body_r.left,
                                        top: y + art_sz + 4.0,
                                        right: body_r.right,
                                        bottom: y + art_sz + 4.0 + stage_h,
                                    };
                                    if let Some(r) = dots {
                                        glass_gfx::draw_page_dots(
                                            surface,
                                            (r.left + r.right) * 0.5,
                                            (r.top + r.bottom) * 0.5,
                                            usize::from(page),
                                            2,
                                            self.hover_action == Some(NotchHitAction::TurnPage),
                                            tokens,
                                            1.0,
                                        );
                                        self.hit_rects.push((r, NotchHitAction::TurnPage));
                                        self.pages_zone = D2D_RECT_F {
                                            top: y,
                                            bottom: stage_r.bottom,
                                            ..body_r
                                        };
                                    }
                                    // The wave keeps its height, centred in a taller stage.
                                    let wave_top = stage_r.top + (stage_h - WAVE_STAGE_H) * 0.5;
                                    let wave_r = D2D_RECT_F {
                                        top: wave_top,
                                        bottom: wave_top + WAVE_STAGE_H,
                                        ..stage_r
                                    };
                                    let viz_off = if self.visualizer_enabled || page {
                                        // Lyrics of the track take the wave's place.
                                        if self.visualizer_enabled && lyrics.is_none() {
                                            let grow = ((self.ext_h.value - 64.0) / 140.0)
                                                .clamp(0.32, 1.0);
                                            draw_synchronized_soundwave(
                                                surface,
                                                wave_r,
                                                &self.expanded_bars,
                                                grow,
                                                m.is_playing,
                                                viz_start,
                                                viz_end,
                                                fg_primary,
                                                1.0,
                                            );
                                        }
                                        stage_h + 4.0
                                    } else {
                                        0.0
                                    };

                                    // Full-width gradient seek bar flush edge-to-edge with 28-bar wave + tabular timestamps directly below!
                                    let bar_y = y + art_sz + 6.0 + viz_off;
                                    let track_r = D2D_RECT_F {
                                        left: body_r.left,
                                        top: bar_y - 2.0,
                                        right: body_r.right,
                                        bottom: bar_y + 2.0,
                                    };
                                    let track_sig = format!(
                                        "{}|{}|{:?}|{}|{}|{}",
                                        m.source_app,
                                        m.title,
                                        m.position_sample,
                                        m.duration_secs,
                                        m.is_live as u8,
                                        m.playback_rate_x100
                                    );
                                    if self.media_pos_track_sig != track_sig {
                                        self.media_pos_track_sig = track_sig;
                                        (self.media_pos_base_secs, self.media_pos_anchor) =
                                            media_position_anchor(m);
                                    }
                                    let is_live = m.is_live;
                                    let can_seek =
                                        !is_live && m.seek_enabled && m.duration_secs > 0;
                                    let disp_ms = if is_live {
                                        m.position_secs.saturating_mul(1000)
                                    } else {
                                        live_media_position_ms(
                                            self.media_pos_base_secs,
                                            self.media_pos_anchor.elapsed().as_secs_f64()
                                                * (m.playback_rate_x100 as f64 / 100.0)
                                                    .clamp(0.25, 4.0),
                                            m.duration_secs,
                                            m.is_playing,
                                        )
                                    };
                                    let disp_pos = disp_ms / 1000;
                                    if let Some(key) =
                                        lyrics.as_ref().and_then(LyricsState::message_key)
                                    {
                                        self.lyric_wake =
                                            lyrics.as_ref().and_then(LyricsState::look_again_ms);
                                        draw_text_solid(
                                            surface,
                                            lang.t(key),
                                            (glass_core::T_SECONDARY * ts).min(13.5),
                                            FontWeight::Regular,
                                            TextAlign::Center,
                                            rtl,
                                            stage_r,
                                            fg_secondary,
                                        );
                                    }
                                    if let Some(LyricsState::Found(lines)) = &lyrics {
                                        let change_in = draw_lyrics(
                                            surface,
                                            stage_r,
                                            lines,
                                            disp_ms,
                                            LyricsStyle {
                                                current: fg_primary,
                                                dim: fg_secondary,
                                                text_scale: ts,
                                                motion: tokens.motion.enabled,
                                                prefs: self.lyrics,
                                            },
                                        );
                                        if m.is_playing {
                                            self.lyric_wake = change_in.map(|ms| {
                                                lyric_wake_ms(ms, m.playback_rate_x100, 10)
                                            });
                                        }
                                    }
                                    let prog = if is_live {
                                        if m.is_playing {
                                            1.0
                                        } else {
                                            0.0
                                        }
                                    } else if m.duration_secs > 0 {
                                        (disp_pos as f32 / m.duration_secs as f32).clamp(0.0, 1.0)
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
                                    if is_live {
                                        if m.is_playing {
                                            if let Ok(lb) = surface.get_or_create_brush(
                                                color_with_alpha(glass_tokens.danger, 0.85),
                                            ) {
                                                ctx.FillRoundedRectangle(
                                                    &D2D1_ROUNDED_RECT {
                                                        rect: track_r,
                                                        radiusX: 2.0,
                                                        radiusY: 2.0,
                                                    },
                                                    &lb,
                                                );
                                            }
                                        }
                                        self.seek_bar_rect = None;
                                        let live_lbl = lang.t("media.live");
                                        let live_r = D2D_RECT_F {
                                            left: body_r.left,
                                            top: bar_y + 6.0,
                                            right: body_r.right,
                                            bottom: bar_y + 20.0,
                                        };
                                        let dot_x = if rtl {
                                            live_r.right - 3.5
                                        } else {
                                            live_r.left + 3.5
                                        };
                                        let dot_c = if m.is_playing {
                                            glass_tokens.danger
                                        } else {
                                            fg_secondary
                                        };
                                        if let Ok(db) = surface.get_or_create_brush(dot_c) {
                                            ctx.FillEllipse(
                                                &D2D1_ELLIPSE {
                                                    point: D2D_POINT_2F {
                                                        x: dot_x,
                                                        y: (live_r.top + live_r.bottom) * 0.5,
                                                    },
                                                    radiusX: 3.0,
                                                    radiusY: 3.0,
                                                },
                                                &db,
                                            );
                                        }
                                        draw_text_solid(
                                            surface,
                                            live_lbl,
                                            (glass_core::T_CAPTION * ts).min(12.5),
                                            FontWeight::SemiBold,
                                            TextAlign::Leading,
                                            rtl,
                                            D2D_RECT_F {
                                                left: if rtl {
                                                    live_r.left
                                                } else {
                                                    live_r.left + 10.0
                                                },
                                                right: if rtl {
                                                    live_r.right - 10.0
                                                } else {
                                                    live_r.right
                                                },
                                                ..live_r
                                            },
                                            dot_c,
                                        );
                                    } else {
                                        if prog > 0.005 {
                                            let fill_right = track_r.left
                                                + (track_r.right - track_r.left) * prog;
                                            let fill_r = D2D_RECT_F {
                                                right: fill_right.max(track_r.left + 4.0),
                                                ..track_r
                                            };
                                            if let Ok(gb) = surface
                                                .get_or_create_horizontal_gradient(
                                                    viz_start,
                                                    viz_end,
                                                    track_r.left,
                                                    track_r.right.max(track_r.left + 1.0),
                                                )
                                            {
                                                ctx.FillRoundedRectangle(
                                                    &D2D1_ROUNDED_RECT {
                                                        rect: fill_r,
                                                        radiusX: 2.0,
                                                        radiusY: 2.0,
                                                    },
                                                    &gb,
                                                );
                                            }
                                        }
                                        self.seek_bar_rect = if can_seek {
                                            Some((track_r, m.duration_secs))
                                        } else {
                                            None
                                        };
                                        surface.draw_tabular_line(
                                            &format_media_duration(disp_pos),
                                            (glass_core::T_CAPTION * ts).min(12.5),
                                            FontWeight::Medium,
                                            TextAlign::Leading,
                                            false,
                                            D2D_RECT_F {
                                                left: body_r.left,
                                                top: bar_y + 6.0,
                                                right: body_r.left + 64.0,
                                                bottom: bar_y + 20.0,
                                            },
                                            fg_secondary,
                                        );
                                        if m.duration_secs > 0 {
                                            surface.draw_tabular_line(
                                                &format_media_duration(m.duration_secs),
                                                (glass_core::T_CAPTION * ts).min(12.5),
                                                FontWeight::Medium,
                                                TextAlign::Trailing,
                                                false,
                                                D2D_RECT_F {
                                                    left: body_r.right - 64.0,
                                                    top: bar_y + 6.0,
                                                    right: body_r.right,
                                                    bottom: bar_y + 20.0,
                                                },
                                                fg_secondary,
                                            );
                                        }
                                    }

                                    // 5-button transport row: Shuffle / ⏮ / ⏸ (36×36 frosted circle) / ⏭ / Repeat
                                    let btn_cy = bar_y + 42.0;
                                    let mid = (body_r.left + body_r.right) * 0.5;
                                    let specs: [(f32, f32, f32, NotchHitAction, bool); 5] = [
                                        (
                                            mid - 98.0,
                                            28.0,
                                            14.0,
                                            NotchHitAction::ToggleShuffle,
                                            m.shuffle_supported,
                                        ),
                                        (
                                            mid - 50.0,
                                            32.0,
                                            16.0,
                                            NotchHitAction::Prev,
                                            m.prev_enabled,
                                        ),
                                        (
                                            mid,
                                            36.0,
                                            18.0,
                                            NotchHitAction::PlayPause,
                                            m.play_pause_enabled,
                                        ),
                                        (
                                            mid + 50.0,
                                            32.0,
                                            16.0,
                                            NotchHitAction::Next,
                                            m.next_enabled,
                                        ),
                                        (
                                            mid + 98.0,
                                            28.0,
                                            14.0,
                                            NotchHitAction::CycleRepeat,
                                            m.repeat_supported,
                                        ),
                                    ];
                                    for &(bx, bw, br_h, act, enabled) in specs.iter() {
                                        let is_play = act == NotchHitAction::PlayPause;
                                        let hov = enabled && self.hover_action == Some(act);
                                        let (light, balpha) = if enabled {
                                            (self.light(act), 1.0)
                                        } else {
                                            (ControlLight::default(), 0.34)
                                        };
                                        let (idle, lit) = if !is_play {
                                            (color_with_alpha(glass_hover, 0.0), glass_hover)
                                        } else if glass_tokens.dark {
                                            let idle = D2D1_COLOR_F {
                                                r: 1.0,
                                                g: 1.0,
                                                b: 1.0,
                                                a: 0.16,
                                            };
                                            (idle, color_with_alpha(idle, 1.5))
                                        } else {
                                            let idle = D2D1_COLOR_F {
                                                r: 12.0 / 255.0,
                                                g: 14.0 / 255.0,
                                                b: 18.0 / 255.0,
                                                a: 0.10,
                                            };
                                            (idle, glass_hover)
                                        };
                                        let raw = D2D_RECT_F {
                                            left: bx - br_h,
                                            top: btn_cy - br_h,
                                            right: bx + br_h,
                                            bottom: btn_cy + br_h,
                                        };
                                        let br = light.draw_fill(
                                            surface,
                                            raw,
                                            br_h,
                                            idle,
                                            lit,
                                            &glass_tokens,
                                            balpha,
                                        );
                                        if is_play {
                                            draw_specular_rim(
                                                surface,
                                                br,
                                                (br.bottom - br.top) * 0.5,
                                                &glass_tokens,
                                                0.45 * balpha,
                                            );
                                        }
                                        light.draw_glint(surface, br, br_h, &glass_tokens, balpha);
                                        let is_shuf_on = enabled
                                            && act == NotchHitAction::ToggleShuffle
                                            && m.is_shuffle;
                                        let is_rep_on = enabled
                                            && act == NotchHitAction::CycleRepeat
                                            && m.repeat_mode
                                                != glass_win_shell::MediaRepeatMode::None;
                                        let fg = if is_shuf_on || is_rep_on {
                                            accent
                                        } else if matches!(
                                            act,
                                            NotchHitAction::ToggleShuffle
                                                | NotchHitAction::CycleRepeat
                                        ) && !hov
                                        {
                                            fg_secondary
                                        } else {
                                            fg_primary
                                        };
                                        let fga = color_with_alpha(fg, balpha);
                                        match act {
                                            NotchHitAction::ToggleShuffle => {
                                                let _ = draw_vec_shuffle(
                                                    surface, bx, btn_cy, 13.0, fga,
                                                );
                                            }
                                            NotchHitAction::Prev => {
                                                let _ = draw_vec_media_prev(
                                                    surface, bx, btn_cy, 13.0, fga,
                                                );
                                            }
                                            NotchHitAction::PlayPause => {
                                                if m.is_playing {
                                                    let _ = draw_vec_media_pause(
                                                        surface, bx, btn_cy, 13.5, fga,
                                                    );
                                                } else {
                                                    let _ = draw_vec_media_play(
                                                        surface,
                                                        bx + 0.8,
                                                        btn_cy,
                                                        13.5,
                                                        fga,
                                                    );
                                                }
                                            }
                                            NotchHitAction::Next => {
                                                let _ = draw_vec_media_next(
                                                    surface, bx, btn_cy, 13.0, fga,
                                                );
                                            }
                                            NotchHitAction::CycleRepeat => {
                                                let _ =
                                                    draw_vec_repeat(surface, bx, btn_cy, 13.0, fga);
                                                if m.repeat_mode == MediaRepeatMode::Track {
                                                    surface.draw_tabular_line(
                                                        "1",
                                                        7.5,
                                                        FontWeight::Bold,
                                                        TextAlign::Center,
                                                        false,
                                                        D2D_RECT_F {
                                                            left: bx + 3.0,
                                                            top: btn_cy - 10.0,
                                                            right: bx + 12.0,
                                                            bottom: btn_cy - 1.0,
                                                        },
                                                        fga,
                                                    );
                                                }
                                            }
                                            _ => {}
                                        }
                                        if enabled {
                                            self.hit_rects.push((
                                                D2D_RECT_F {
                                                    left: bx - bw * 0.5,
                                                    top: btn_cy - br_h,
                                                    right: bx + bw * 0.5,
                                                    bottom: btn_cy + br_h,
                                                },
                                                act,
                                            ));
                                        }
                                    }
                                    y = btn_cy + 28.0;
                                    // 1 DIP hairline divider separating transport from the quick actions.
                                    draw_inset_row_divider(
                                        surface,
                                        body_r.left,
                                        body_r.right,
                                        y,
                                        &glass_tokens,
                                        1.0,
                                    );
                                    y += 10.0;
                                } else {
                                    // No media: show active transfer / timer / BT status cleanly above quick actions.
                                    if self.show_transfers {
                                        if let Some(ref tr) = self.transfer_snap {
                                            let tr_r = D2D_RECT_F {
                                                left: body_r.left,
                                                top: y,
                                                right: body_r.right,
                                                bottom: (y + 38.0).min(body_r.bottom),
                                            };
                                            draw_transfer_card(
                                                surface,
                                                tr_r,
                                                concentric_radius(bot_r, 16.0),
                                                tr,
                                                self.transfer_progress_s.value,
                                                lang,
                                                &glass_tokens,
                                                fg_primary,
                                                fg_secondary,
                                                accent,
                                                glass_idle,
                                                rtl,
                                                ts,
                                            );
                                            y = tr_r.bottom + 8.0;
                                        }
                                    }
                                    if let Some(t) = active_timer {
                                        let lbl = lang.t(t.label_key());
                                        let tr = D2D_RECT_F {
                                            left: body_r.left,
                                            top: y,
                                            right: body_r.right,
                                            bottom: (y + 22.0).min(body_r.bottom),
                                        };
                                        surface.draw_tabular_line(
                                            &format!("{lbl} · {}", fmt_mmss(t.display_secs)),
                                            (glass_core::T_BODY * ts).min(15.0),
                                            FontWeight::SemiBold,
                                            TextAlign::Center,
                                            rtl,
                                            tr,
                                            if t.finished {
                                                glass_tokens.danger
                                            } else {
                                                accent
                                            },
                                        );
                                        y = tr.bottom + 6.0;
                                    } else if let Some(bt) =
                                        self.bt_devices.iter().find(|d| d.connected)
                                    {
                                        let bt_r = D2D_RECT_F {
                                            left: body_r.left,
                                            top: y,
                                            right: body_r.right,
                                            bottom: (y + 20.0).min(body_r.bottom),
                                        };
                                        let many = connected_chips(&self.bt_devices);
                                        if many.len() > 1 {
                                            draw_device_chips(
                                                surface,
                                                bt_r,
                                                &many,
                                                tokens,
                                                fg_secondary,
                                                ts,
                                                rtl,
                                            );
                                        } else {
                                            let gx = if rtl {
                                                bt_r.right - 10.0
                                            } else {
                                                bt_r.left + 10.0
                                            };
                                            let _ = draw_device_glyph(
                                                surface,
                                                gx,
                                                (bt_r.top + bt_r.bottom) * 0.5,
                                                13.0,
                                                accent,
                                                bt.glyph,
                                            );
                                            let summary = match bt.battery_pct {
                                                Some(p) => format!("{} · {p}%", bt.name),
                                                None => bt.name.clone(),
                                            };
                                            surface.draw_tabular_line(
                                                &summary,
                                                (glass_core::T_CAPTION * ts).min(12.5),
                                                FontWeight::Medium,
                                                TextAlign::Leading,
                                                rtl,
                                                D2D_RECT_F {
                                                    left: if rtl {
                                                        bt_r.left
                                                    } else {
                                                        bt_r.left + 22.0
                                                    },
                                                    right: if rtl {
                                                        bt_r.right - 22.0
                                                    } else {
                                                        bt_r.right
                                                    },
                                                    ..bt_r
                                                },
                                                fg_secondary,
                                            );
                                        }
                                        y = bt_r.bottom + 6.0;
                                    }
                                }

                                // 4 quick actions (`Search`, `Controls`, `Widgets`, `Settings` — never "Widgets Button"!)
                                let pill_top = y.max((body_r.bottom - 46.0).max(body_r.top));
                                let pill_bot = (pill_top + 44.0).min(body_r.bottom);
                                if pill_bot > pill_top + 22.0 {
                                    let gap = 8.0_f32;
                                    let pw =
                                        ((body_r.right - body_r.left) - gap * 3.0).max(40.0) / 4.0;
                                    let mut actions = [
                                        (lang.t("common.search"), NotchHitAction::OpenSpotlight),
                                        (
                                            lang.t("mod.control_center"),
                                            NotchHitAction::OpenControlCenter,
                                        ),
                                        (
                                            lang.t("island.quick_widgets"),
                                            NotchHitAction::OpenWidgets,
                                        ),
                                        (lang.t("common.settings"), NotchHitAction::OpenSettings),
                                    ];
                                    if rtl {
                                        actions.reverse();
                                    }
                                    let rad = concentric_radius(R_HERO, 16.0);
                                    for (i, (label, act)) in actions.iter().enumerate() {
                                        let hov = self.hover_action == Some(*act);
                                        let light = self.light(*act);
                                        let base_l = body_r.left + i as f32 * (pw + gap);
                                        let hit_r = D2D_RECT_F {
                                            left: base_l,
                                            top: pill_top,
                                            right: base_l + pw,
                                            bottom: pill_bot,
                                        };
                                        let cx_b = (hit_r.left + hit_r.right) * 0.5;
                                        let cy_b = (hit_r.top + hit_r.bottom) * 0.5;
                                        let br = light.draw_fill(
                                            surface,
                                            hit_r,
                                            rad,
                                            glass_idle,
                                            glass_hover,
                                            &glass_tokens,
                                            1.0,
                                        );
                                        glass_gfx::draw_frost_edge(
                                            surface,
                                            br,
                                            rad,
                                            &glass_tokens,
                                            1.0,
                                        );
                                        light.draw_glint(surface, br, rad, &glass_tokens, 1.0);
                                        let ic_c = if hov {
                                            fg_primary
                                        } else {
                                            color_with_alpha(fg_primary, 0.85)
                                        };
                                        draw_quick_action_glyph(
                                            surface,
                                            *act,
                                            cx_b,
                                            cy_b - 7.0,
                                            13.5,
                                            ic_c,
                                        );
                                        draw_text_solid(
                                            surface,
                                            label,
                                            (glass_core::T_CAPTION * ts).min(12.5),
                                            if hov {
                                                FontWeight::Medium
                                            } else {
                                                FontWeight::Regular
                                            },
                                            TextAlign::Center,
                                            rtl,
                                            D2D_RECT_F {
                                                left: br.left + 3.0,
                                                top: cy_b + 2.5,
                                                right: br.right - 3.0,
                                                bottom: br.bottom - 2.0,
                                            },
                                            color_with_alpha(fg_primary, 0.84),
                                        );
                                        self.hit_rects.push((hit_r, *act));
                                    }
                                }
                            }
                            IslandTab::Shelf => {
                                self.render_shelf_tab(
                                    surface,
                                    body_r,
                                    lang,
                                    &glass_tokens,
                                    fg_primary,
                                    fg_secondary,
                                    accent,
                                    glass_idle,
                                    glass_hover,
                                    rtl,
                                    ts,
                                );
                            }
                            IslandTab::Notifications => {
                                let (fade, pressed, hovered) =
                                    (&self.hover_fade, self.pressed_action, self.hover_action);
                                let light = |hit| {
                                    let act = NotchHitAction::Inbox(hit);
                                    ControlLight {
                                        hover: fade.level(act),
                                        pressed: pressed == Some(act) && hovered == Some(act),
                                    }
                                };
                                let style = InboxStyle {
                                    tokens: &glass_tokens,
                                    lang,
                                    fg: fg_primary,
                                    fg_secondary,
                                    card: glass_idle,
                                    card_hover: glass_hover,
                                    light: &light,
                                };
                                for (r, hit) in self.inbox.draw(surface, body_r, &style) {
                                    self.hit_rects.push((r, NotchHitAction::Inbox(hit)));
                                }
                            }
                            IslandTab::Mixer => {
                                let (fade, pressed, hovered) =
                                    (&self.hover_fade, self.pressed_action, self.hover_action);
                                let light = |hit| {
                                    let act = NotchHitAction::Mixer(hit);
                                    ControlLight {
                                        hover: fade.level(act),
                                        pressed: pressed == Some(act) && hovered == Some(act),
                                    }
                                };
                                let style = MixerStyle {
                                    tokens: &glass_tokens,
                                    lang,
                                    fg: fg_primary,
                                    fg_secondary,
                                    card: glass_idle,
                                    card_hover: glass_hover,
                                    light: &light,
                                };
                                for (r, hit) in self.mixer.draw(surface, body_r, &style) {
                                    self.hit_rects.push((r, NotchHitAction::Mixer(hit)));
                                }
                            }
                            IslandTab::Devices => {
                                self.render_devices_tab(
                                    surface,
                                    body_r,
                                    active_timer,
                                    battery_pct,
                                    lang,
                                    &glass_tokens,
                                    fg_primary,
                                    fg_secondary,
                                    accent,
                                    glass_idle,
                                    glass_hover,
                                    rtl,
                                    ts,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn render_shelf_tab(
        &mut self,
        surface: &GfxSurface,
        body_r: D2D_RECT_F,
        lang: UiLang,
        tokens: &DesignTokens,
        fg_primary: D2D1_COLOR_F,
        fg_secondary: D2D1_COLOR_F,
        accent: D2D1_COLOR_F,
        glass_idle: D2D1_COLOR_F,
        glass_hover: D2D1_COLOR_F,
        rtl: bool,
        ts: f32,
    ) {
        let ctx = &surface.d2d_ctx;
        let has_tr = self.show_transfers && self.transfer_snap.is_some();
        let tr_reserve = if has_tr { 48.0 } else { 0.0 };
        let drop_h = 36.0;
        let work_bot = (body_r.bottom - tr_reserve).max(body_r.top + drop_h);

        let mut y = body_r.top;
        let row_h = 38.0;
        let gap = 6.0;
        let avail_for_rows = (work_bot - drop_h - gap - y).max(0.0);
        let max_rows = if self.shelf_items.is_empty() {
            0
        } else {
            (((avail_for_rows + gap) / (row_h + gap)).floor() as usize).clamp(1, 3)
        };

        for (idx, item) in self.shelf_items.iter().take(max_rows).enumerate() {
            let ry = y + idx as f32 * (row_h + gap);
            let rr_box = D2D_RECT_F {
                left: body_r.left,
                top: ry,
                right: body_r.right,
                bottom: ry + row_h,
            };
            let item_act = NotchHitAction::ShelfItem(idx);
            let copy_act = NotchHitAction::ShelfCopyItem(idx);
            let rm_act = NotchHitAction::ShelfRemove(idx);
            let row_light = self.light(item_act);
            let row_r =
                row_light.draw_fill(surface, rr_box, 12.0, glass_idle, glass_hover, tokens, 1.0);
            let rr = D2D1_ROUNDED_RECT {
                rect: row_r,
                radiusX: 12.0,
                radiusY: 12.0,
            };
            let border_col = if tokens.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.10,
                }
            } else {
                D2D1_COLOR_F {
                    r: 12.0 / 255.0,
                    g: 14.0 / 255.0,
                    b: 18.0 / 255.0,
                    a: 0.10,
                }
            };
            if let Ok(rb) = surface.get_or_create_brush(border_col) {
                ctx.DrawRoundedRectangle(&rr, &rb, 1.0, None);
            }
            row_light.draw_glint(surface, rr.rect, 12.0, tokens, 1.0);

            let cy = ry + row_h * 0.5;
            let badge_r = if rtl {
                D2D_RECT_F {
                    left: rr_box.right - 34.0,
                    top: cy - 12.0,
                    right: rr_box.right - 10.0,
                    bottom: cy + 12.0,
                }
            } else {
                D2D_RECT_F {
                    left: rr_box.left + 10.0,
                    top: cy - 12.0,
                    right: rr_box.left + 34.0,
                    bottom: cy + 12.0,
                }
            };
            draw_shelf_file_badge(
                surface,
                badge_r,
                &item.name,
                item.is_dir,
                tokens,
                fg_primary,
            );

            let rm_r = if rtl {
                D2D_RECT_F {
                    left: rr_box.left + 8.0,
                    top: cy - 10.0,
                    right: rr_box.left + 28.0,
                    bottom: cy + 10.0,
                }
            } else {
                D2D_RECT_F {
                    left: rr_box.right - 28.0,
                    top: cy - 10.0,
                    right: rr_box.right - 8.0,
                    bottom: cy + 10.0,
                }
            };
            let copy_lbl = lang.t("island.shelf_copy");
            let copy_w = surface
                .create_font_ex(
                    (glass_core::T_CAPTION * ts).min(11.2),
                    FontWeight::Medium,
                    TextAlign::Center,
                    false,
                )
                .ok()
                .map(|f| (surface.measure_text_width(copy_lbl, &f) + 16.0).clamp(40.0, 68.0))
                .unwrap_or(44.0);
            let copy_r = if rtl {
                D2D_RECT_F {
                    left: rm_r.right + 6.0,
                    top: cy - 10.0,
                    right: rm_r.right + 6.0 + copy_w,
                    bottom: cy + 10.0,
                }
            } else {
                D2D_RECT_F {
                    left: rm_r.left - 6.0 - copy_w,
                    top: cy - 10.0,
                    right: rm_r.left - 6.0,
                    bottom: cy + 10.0,
                }
            };
            let (tx_l, tx_r) = if rtl {
                (copy_r.right + 8.0, badge_r.left - 8.0)
            } else {
                (badge_r.right + 8.0, copy_r.left - 8.0)
            };
            let size_str = if !item.is_dir && item.size_bytes > 0 {
                format!(" · {}", format_transfer_bytes(item.size_bytes))
            } else {
                String::new()
            };
            if !size_str.is_empty() && tx_r - tx_l > 96.0 {
                let sz_w = surface
                    .create_font_ex(
                        (glass_core::T_CAPTION * ts).min(12.0),
                        FontWeight::Regular,
                        TextAlign::Trailing,
                        false,
                    )
                    .ok()
                    .map(|f| (surface.measure_text_width(&size_str, &f) + 6.0).clamp(44.0, 82.0))
                    .unwrap_or(56.0);
                let (name_l, name_r, sz_l, sz_r) = if rtl {
                    (tx_l + sz_w, tx_r, tx_l, tx_l + sz_w)
                } else {
                    (tx_l, tx_r - sz_w, tx_r - sz_w, tx_r)
                };
                draw_text_solid(
                    surface,
                    &item.name,
                    (glass_core::T_SECONDARY * ts).min(13.5),
                    FontWeight::Medium,
                    TextAlign::Leading,
                    rtl,
                    D2D_RECT_F {
                        left: name_l,
                        top: ry,
                        right: name_r.max(name_l + 20.0),
                        bottom: ry + row_h,
                    },
                    fg_primary,
                );
                glass_gfx::draw_frost_edge(surface, rr.rect, rr.radiusX, tokens, 1.0);
                surface.draw_tabular_line(
                    &size_str,
                    (glass_core::T_CAPTION * ts).min(12.5),
                    FontWeight::Regular,
                    if rtl {
                        TextAlign::Leading
                    } else {
                        TextAlign::Trailing
                    },
                    false,
                    D2D_RECT_F {
                        left: sz_l,
                        top: ry,
                        right: sz_r,
                        bottom: ry + row_h,
                    },
                    fg_secondary,
                );
            } else {
                draw_text_solid(
                    surface,
                    &item.name,
                    (glass_core::T_SECONDARY * ts).min(13.5),
                    FontWeight::Medium,
                    TextAlign::Leading,
                    rtl,
                    D2D_RECT_F {
                        left: tx_l,
                        top: ry,
                        right: tx_r.max(tx_l + 20.0),
                        bottom: ry + row_h,
                    },
                    fg_primary,
                );
            }

            let copy_light = self.light(copy_act);
            let copy_bg = if tokens.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.10,
                }
            } else {
                D2D1_COLOR_F {
                    r: 12.0 / 255.0,
                    g: 14.0 / 255.0,
                    b: 18.0 / 255.0,
                    a: 0.08,
                }
            };
            let drawn = copy_light.draw_fill(
                surface,
                copy_r,
                tokens.radii.control,
                copy_bg,
                glass_hover,
                tokens,
                1.0,
            );
            copy_light.draw_glint(surface, drawn, tokens.radii.control, tokens, 1.0);
            draw_text_solid(
                surface,
                copy_lbl,
                (glass_core::T_CAPTION * ts).min(12.5),
                FontWeight::Medium,
                TextAlign::Center,
                rtl,
                copy_r,
                fg_primary,
            );

            let rm_light = self.light(rm_act);
            let rm_bg = if tokens.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.08,
                }
            } else {
                D2D1_COLOR_F {
                    r: 12.0 / 255.0,
                    g: 14.0 / 255.0,
                    b: 18.0 / 255.0,
                    a: 0.07,
                }
            };
            let drawn = rm_light.draw_fill(
                surface,
                rm_r,
                (rm_r.bottom - rm_r.top) * 0.5,
                rm_bg,
                color_with_alpha(tokens.danger, 0.22),
                tokens,
                1.0,
            );
            rm_light.draw_glint(surface, drawn, (rm_r.bottom - rm_r.top) * 0.5, tokens, 1.0);
            let _ = draw_vec_close_x(
                surface,
                (rm_r.left + rm_r.right) * 0.5,
                cy,
                9.5,
                if self.hover_action == Some(rm_act) {
                    tokens.danger
                } else {
                    fg_secondary
                },
            );
            self.hit_rects.push((rr_box, item_act));
            self.hit_rects.push((copy_r, copy_act));
            self.hit_rects.push((rm_r, rm_act));
        }

        if max_rows > 0 {
            y += max_rows as f32 * (row_h + gap);
        }

        // Card 6E dashed drop zone (`↑ Drop files to hold or drag out`).
        let drop_r = D2D_RECT_F {
            left: body_r.left,
            top: y,
            right: body_r.right,
            bottom: (if max_rows == 0 {
                (work_bot - 6.0).max(y + drop_h)
            } else {
                y + drop_h
            })
            .min(work_bot),
        };
        if drop_r.bottom > drop_r.top + 18.0 {
            draw_dashed_drop_zone(
                surface,
                drop_r,
                lang.t("island.shelf_drop_hint"),
                self.drag_hover,
                tokens,
                fg_secondary,
                accent,
                rtl,
                ts,
            );
        }

        // 1 DIP hairline + active borderless transfer progress strip (68% tabular).
        if has_tr {
            if let Some(ref tr) = self.transfer_snap {
                let div_y = work_bot + 4.0;
                draw_inset_row_divider(surface, body_r.left, body_r.right, div_y, tokens, 1.0);
                let tr_r = D2D_RECT_F {
                    left: body_r.left,
                    top: div_y + 4.0,
                    right: body_r.right,
                    bottom: body_r.bottom,
                };
                draw_flat_transfer_strip(
                    surface,
                    tr_r,
                    tr,
                    self.transfer_progress_s.value,
                    lang,
                    tokens,
                    fg_primary,
                    fg_secondary,
                    accent,
                    rtl,
                    ts,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn render_devices_tab(
        &mut self,
        surface: &GfxSurface,
        body_r: D2D_RECT_F,
        timer: Option<&IslandTimerSnapshot>,
        battery_pct: Option<u8>,
        lang: UiLang,
        tokens: &DesignTokens,
        fg_primary: D2D1_COLOR_F,
        fg_secondary: D2D1_COLOR_F,
        accent: D2D1_COLOR_F,
        glass_idle: D2D1_COLOR_F,
        glass_hover: D2D1_COLOR_F,
        rtl: bool,
        ts: f32,
    ) {
        let ctx = &surface.d2d_ctx;
        let row_h = 44.0;
        let draw_row_badge = |cx: f32, cy: f32, tint_fill: Option<D2D1_COLOR_F>| {
            let bg = tint_fill.unwrap_or(if tokens.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.08,
                }
            } else {
                D2D1_COLOR_F {
                    r: 12.0 / 255.0,
                    g: 14.0 / 255.0,
                    b: 18.0 / 255.0,
                    a: 0.07,
                }
            });
            let rim = if tokens.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.12,
                }
            } else {
                D2D1_COLOR_F {
                    r: 12.0 / 255.0,
                    g: 14.0 / 255.0,
                    b: 18.0 / 255.0,
                    a: 0.11,
                }
            };
            if let Ok(bb) = surface.get_or_create_brush(bg) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy },
                        radiusX: 12.0,
                        radiusY: 12.0,
                    },
                    &bb,
                );
            }
            if let Ok(rb) = surface.get_or_create_brush(rim) {
                ctx.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy },
                        radiusX: 12.0,
                        radiusY: 12.0,
                    },
                    &rb,
                    1.0,
                    None,
                );
            }
        };

        let mut y = body_r.top;

        // Row 1: Headphones / Bluetooth device (`Headphones · Connected` + green `#30D158` tabular `%`)
        draw_inset_row_divider(surface, body_r.left, body_r.right, y, tokens, 1.0);
        let r1 = D2D_RECT_F {
            left: body_r.left,
            top: y,
            right: body_r.right,
            bottom: (y + row_h).min(body_r.bottom),
        };
        let cy1 = (r1.top + r1.bottom) * 0.5;
        let ix = if rtl { r1.right - 12.0 } else { r1.left + 12.0 };
        let (tl, tr) = if rtl {
            (r1.left + 64.0, r1.right - 34.0)
        } else {
            (r1.left + 34.0, r1.right - 64.0)
        };
        let bt_opt = self.bt_devices.iter().find(|d| d.connected);
        draw_row_badge(ix, cy1, None);
        let _ = draw_device_glyph(
            surface,
            ix,
            cy1,
            12.5,
            if bt_opt.map(|b| b.connected).unwrap_or(false) {
                fg_primary
            } else {
                fg_secondary
            },
            glass_core::DeviceGlyph::Other,
        );
        let (bt_text, bt_pct_opt, bt_col) = if let Some(bt) = bt_opt {
            let status = if bt.connected {
                lang.t("island.bt_connected")
            } else {
                lang.t("island.bt_disconnected")
            };
            let pct_c = if bt.battery_pct.unwrap_or(100) <= 20 {
                tokens.danger
            } else if bt.connected {
                tokens.success
            } else {
                fg_secondary
            };
            match bt.pods.filter(|_| bt.connected) {
                Some(p) => (
                    format!("{} · {}", bt.name, p.summary(lang.t("bt.case"))),
                    None,
                    pct_c,
                ),
                None => (format!("{} · {status}", bt.name), bt.battery_pct, pct_c),
            }
        } else {
            (lang.t("island.bt_none").to_string(), None, fg_secondary)
        };
        let many = connected_chips(&self.bt_devices);
        if many.len() > 1 {
            let chips = D2D_RECT_F {
                left: if rtl { r1.left } else { tl },
                right: if rtl { tr } else { r1.right },
                ..r1
            };
            draw_device_chips(surface, chips, &many, tokens, fg_primary, ts, rtl);
        } else {
            draw_text_solid(
                surface,
                &bt_text,
                (glass_core::T_SECONDARY * ts).min(13.5),
                FontWeight::Medium,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F {
                    left: tl,
                    right: tr,
                    ..r1
                },
                fg_primary,
            );
            if let Some(pct) = bt_pct_opt {
                surface.draw_tabular_line(
                    &format!("{pct}%"),
                    (glass_core::T_SECONDARY * ts).min(13.5),
                    FontWeight::SemiBold,
                    if rtl {
                        TextAlign::Leading
                    } else {
                        TextAlign::Trailing
                    },
                    false,
                    D2D_RECT_F {
                        left: if rtl { r1.left } else { tr + 4.0 },
                        right: if rtl { tl - 4.0 } else { r1.right },
                        ..r1
                    },
                    bt_col,
                );
            }
        }
        y = r1.bottom;

        // Row 2: Live Timer / Stopwatch (when active) OR Battery fallback (zero dead buttons!).
        draw_inset_row_divider(surface, body_r.left, body_r.right, y, tokens, 1.0);
        let r2 = D2D_RECT_F {
            left: body_r.left,
            top: y,
            right: body_r.right,
            bottom: (y + row_h).min(body_r.bottom),
        };
        let cy2 = (r2.top + r2.bottom) * 0.5;
        if let Some(t) = timer {
            let tint = if t.finished {
                Some(color_with_alpha(tokens.danger, 0.22))
            } else {
                Some(color_with_alpha(tokens.warning, 0.18))
            };
            let ic_col = if t.finished {
                tokens.danger
            } else {
                tokens.warning
            };
            draw_row_badge(ix, cy2, tint);
            let _ = draw_vec_timer(surface, ix, cy2, 12.5, ic_col);
            let lbl = lang.t(t.label_key());
            surface.draw_tabular_line(
                &format!("{lbl} · {}", fmt_mmss(t.display_secs)),
                (glass_core::T_SECONDARY * ts).min(13.5),
                FontWeight::Medium,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F {
                    left: if rtl { r2.left + 64.0 } else { tl },
                    right: if rtl {
                        tr
                    } else {
                        (r2.right - 64.0).max(tl + 20.0)
                    },
                    ..r2
                },
                fg_primary,
            );
            // Live interactive Pause/Resume & Reset circular buttons wired to Clock widget bus.
            let btn_sz = 24.0;
            let btn_gap = 6.0;
            let by = cy2 - btn_sz * 0.5;
            let (toggle_r, reset_r) = if rtl {
                (
                    D2D_RECT_F {
                        left: r2.left + btn_sz + btn_gap,
                        top: by,
                        right: r2.left + btn_sz * 2.0 + btn_gap,
                        bottom: by + btn_sz,
                    },
                    D2D_RECT_F {
                        left: r2.left,
                        top: by,
                        right: r2.left + btn_sz,
                        bottom: by + btn_sz,
                    },
                )
            } else {
                (
                    D2D_RECT_F {
                        left: r2.right - btn_sz * 2.0 - btn_gap,
                        top: by,
                        right: r2.right - btn_sz - btn_gap,
                        bottom: by + btn_sz,
                    },
                    D2D_RECT_F {
                        left: r2.right - btn_sz,
                        top: by,
                        right: r2.right,
                        bottom: by + btn_sz,
                    },
                )
            };
            for (br, act) in [
                (toggle_r, NotchHitAction::TimerTogglePause),
                (reset_r, NotchHitAction::TimerReset),
            ] {
                let light = self.light(act);
                let drawn = light.draw_fill(
                    surface,
                    br,
                    btn_sz * 0.5,
                    glass_idle,
                    glass_hover,
                    tokens,
                    1.0,
                );
                glass_gfx::draw_frost_edge(
                    surface,
                    drawn,
                    (drawn.bottom - drawn.top) * 0.5,
                    tokens,
                    1.0,
                );
                light.draw_glint(surface, drawn, btn_sz * 0.5, tokens, 1.0);
                let ic = if self.hover_action == Some(act) {
                    fg_primary
                } else {
                    fg_secondary
                };
                let cx_b = (br.left + br.right) * 0.5;
                if act == NotchHitAction::TimerTogglePause {
                    if t.running {
                        let _ = draw_vec_media_pause(surface, cx_b, cy2, 9.5, ic);
                    } else {
                        let _ = draw_vec_media_play(surface, cx_b + 0.6, cy2, 9.5, ic);
                    }
                } else {
                    let _ = draw_vec_reset_ccw(surface, cx_b, cy2, 10.5, ic);
                }
                self.hit_rects.push((br, act));
            }
        } else {
            let pct = battery_pct.unwrap_or(100);
            let col = if pct <= 20 {
                tokens.danger
            } else {
                tokens.success
            };
            draw_row_badge(ix, cy2, None);
            let _ = draw_vec_battery_glyph(surface, ix, cy2, 12.5, col);
            draw_text_solid(
                surface,
                lang.t("island.on_battery"),
                (glass_core::T_SECONDARY * ts).min(13.5),
                FontWeight::Medium,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F {
                    left: tl,
                    right: tr,
                    ..r2
                },
                fg_primary,
            );
            surface.draw_tabular_line(
                &format!("{pct}%"),
                (glass_core::T_SECONDARY * ts).min(13.5),
                FontWeight::SemiBold,
                if rtl {
                    TextAlign::Leading
                } else {
                    TextAlign::Trailing
                },
                false,
                D2D_RECT_F {
                    left: if rtl { r2.left } else { tr + 4.0 },
                    right: if rtl { tl - 4.0 } else { r2.right },
                    ..r2
                },
                col,
            );
        }
        y = r2.bottom;

        // Row 3: Microphone (`Microphone · Active`/`Muted` + `Mute`/`Unmute` capsule pill)
        draw_inset_row_divider(surface, body_r.left, body_r.right, y, tokens, 1.0);
        let r3 = D2D_RECT_F {
            left: body_r.left,
            top: y,
            right: body_r.right,
            bottom: (y + row_h).min(body_r.bottom),
        };
        let cy3 = (r3.top + r3.bottom) * 0.5;
        let mic_muted = cached_mic_muted().unwrap_or(false);
        let mic_badge_tint = if mic_muted {
            Some(color_with_alpha(tokens.danger, 0.22))
        } else {
            None
        };
        draw_row_badge(ix, cy3, mic_badge_tint);
        if mic_muted {
            let _ = draw_vec_mic_off(surface, ix, cy3, 12.5, tokens.danger);
        } else {
            let _ = draw_vec_mic(surface, ix, cy3, 12.5, fg_primary, false);
        }
        let mic_lbl = format!(
            "{} · {}",
            lang.t("tb.microphone_label"),
            if mic_muted {
                lang.t("island.mic_muted")
            } else {
                lang.t("island.mic_live")
            }
        );
        let pill_lbl = lang.t(mic_action_button_label_key(mic_muted));
        let pill_w = surface
            .create_font_ex(
                (glass_core::T_CAPTION * ts).min(11.4),
                FontWeight::Medium,
                TextAlign::Center,
                false,
            )
            .ok()
            .map(|f| (surface.measure_text_width(pill_lbl, &f) + 20.0).clamp(52.0, 92.0))
            .unwrap_or(62.0);
        let mic_pill_r = if rtl {
            D2D_RECT_F {
                left: r3.left,
                top: cy3 - 11.0,
                right: r3.left + pill_w,
                bottom: cy3 + 11.0,
            }
        } else {
            D2D_RECT_F {
                left: r3.right - pill_w,
                top: cy3 - 11.0,
                right: r3.right,
                bottom: cy3 + 11.0,
            }
        };
        let (mtl, mtr) = if rtl {
            (mic_pill_r.right + 8.0, r3.right - 34.0)
        } else {
            (r3.left + 34.0, mic_pill_r.left - 8.0)
        };
        draw_text_solid(
            surface,
            &mic_lbl,
            (glass_core::T_SECONDARY * ts).min(13.5),
            FontWeight::Medium,
            TextAlign::Leading,
            rtl,
            D2D_RECT_F {
                left: mtl,
                right: mtr,
                ..r3
            },
            if mic_muted { tokens.danger } else { fg_primary },
        );
        let mic_light = self.light(NotchHitAction::ToggleMicMute);
        let (mic_idle, mic_lit) = if mic_muted {
            let danger = color_with_alpha(tokens.danger, 0.25);
            (danger, danger)
        } else {
            (glass_idle, glass_hover)
        };
        let mic_drawn =
            mic_light.draw_fill(surface, mic_pill_r, 11.0, mic_idle, mic_lit, tokens, 1.0);
        let m_border = if mic_muted {
            color_with_alpha(tokens.danger, 0.45)
        } else if tokens.dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.14,
            }
        } else {
            D2D1_COLOR_F {
                r: 12.0 / 255.0,
                g: 14.0 / 255.0,
                b: 18.0 / 255.0,
                a: 0.12,
            }
        };
        if let Ok(rb) = surface.get_or_create_brush(m_border) {
            let shape = D2D1_ROUNDED_RECT {
                rect: mic_drawn,
                radiusX: 11.0,
                radiusY: 11.0,
            };
            ctx.DrawRoundedRectangle(&shape, &rb, 1.0, None);
        }
        mic_light.draw_glint(surface, mic_drawn, 11.0, tokens, 1.0);
        draw_text_solid(
            surface,
            pill_lbl,
            (glass_core::T_CAPTION * ts).min(12.5),
            FontWeight::Medium,
            TextAlign::Center,
            rtl,
            mic_pill_r,
            if mic_muted { tokens.danger } else { fg_primary },
        );
        self.hit_rects
            .push((mic_pill_r, NotchHitAction::ToggleMicMute));
        y = r3.bottom;

        // Optional active file transfer strip below hairline.
        if self.show_transfers {
            if let Some(ref tr) = self.transfer_snap {
                if body_r.bottom > y + 26.0 {
                    draw_inset_row_divider(surface, body_r.left, body_r.right, y, tokens, 1.0);
                    draw_flat_transfer_strip(
                        surface,
                        D2D_RECT_F {
                            left: body_r.left,
                            top: y + 4.0,
                            right: body_r.right,
                            bottom: body_r.bottom,
                        },
                        tr,
                        self.transfer_progress_s.value,
                        lang,
                        tokens,
                        fg_primary,
                        fg_secondary,
                        accent,
                        rtl,
                        ts,
                    );
                }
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
                {
                    let _layer =
                        LayerMaskGuard::push(ctx, r, Some(geo), Matrix3x2::identity(), 1.0);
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
                }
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
        prev_enabled: bool,
        play_pause_enabled: bool,
        next_enabled: bool,
        fg_primary: D2D1_COLOR_F,
        glass_hover: D2D1_COLOR_F,
        tokens: &DesignTokens,
    ) {
        let items = [
            (NotchHitAction::Prev, start_x + 12.0, prev_enabled),
            (
                NotchHitAction::PlayPause,
                start_x + 40.0,
                play_pause_enabled,
            ),
            (NotchHitAction::Next, start_x + 68.0, next_enabled),
        ];
        for (act, cx, enabled) in items {
            let br = D2D_RECT_F {
                left: cx - 12.0,
                top: cy - 12.0,
                right: cx + 12.0,
                bottom: cy + 12.0,
            };
            if enabled {
                let light = self.light(act);
                let idle = color_with_alpha(glass_hover, 0.0);
                let drawn = light.draw_fill(surface, br, 12.0, idle, glass_hover, tokens, 1.0);
                light.draw_glint(surface, drawn, 12.0, tokens, 1.0);
            }
            let fg = if enabled {
                fg_primary
            } else {
                color_with_alpha(fg_primary, 0.34)
            };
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
            if enabled {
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

thread_local! {
    static DASH_STROKE_CACHE: RefCell<Option<(u64, ID2D1StrokeStyle)>> = const { RefCell::new(None) };
}

/// Drops the cached stroke style, on the UI thread before the graphics shut down.
pub(crate) fn clear_stroke_cache() {
    DASH_STROKE_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = None;
        }
    });
}

unsafe fn get_or_create_dashed_stroke(surface: &GfxSurface) -> Option<ID2D1StrokeStyle> {
    let gen = surface.generation();
    let cached = DASH_STROKE_CACHE.with(|cell| {
        cell.try_borrow().ok().and_then(|g| match *g {
            Some((k, ref st)) if k == gen => Some(st.clone()),
            _ => None,
        })
    });
    if cached.is_some() {
        return cached;
    }
    let props = D2D1_STROKE_STYLE_PROPERTIES1 {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        dashStyle: D2D1_DASH_STYLE_DASH,
        transformType: D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
        ..Default::default()
    };
    let st: ID2D1StrokeStyle = surface
        .d2d_factory
        .CreateStrokeStyle(&props, None)
        .ok()?
        .into();
    DASH_STROKE_CACHE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = Some((gen, st.clone()));
        }
    });
    Some(st)
}

/// Sheet 06 Cards 6C–6E: Compact 3-tab segmented pill (`Home | Shelf N | Devices •`) + circular `28×28` Mic button.
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_island_compact_header(
    surface: &GfxSurface,
    hdr_r: D2D_RECT_F,
    active_tab: IslandTab,
    indicator_pos: f32,
    tab_light: [f32; 3],
    shelf_count: usize,
    devices_dot: bool,
    mic_muted: bool,
    mic_light: ControlLight,
    mixer_light: ControlLight,
    focus: Option<HeaderFocus>,
    bell: Option<HeaderBell>,
    lang: UiLang,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
    fg_secondary: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) -> (
    [D2D_RECT_F; 3],
    D2D_RECT_F,
    D2D_RECT_F,
    Option<D2D_RECT_F>,
    Option<D2D_RECT_F>,
) {
    let ctx = &surface.d2d_ctx;
    let h = (hdr_r.bottom - hdr_r.top).max(24.0);
    let cy = (hdr_r.top + hdr_r.bottom) * 0.5;
    let btn_sz = 28.0_f32.min(h);
    let mic_r = if rtl {
        D2D_RECT_F {
            left: hdr_r.left,
            top: cy - btn_sz * 0.5,
            right: hdr_r.left + btn_sz,
            bottom: cy + btn_sz * 0.5,
        }
    } else {
        D2D_RECT_F {
            left: hdr_r.right - btn_sz,
            top: cy - btn_sz * 0.5,
            right: hdr_r.right,
            bottom: cy + btn_sz * 0.5,
        }
    };
    let (mic_idle, mic_lit) = if mic_muted {
        let danger = color_with_alpha(tokens.danger, 0.25);
        (danger, danger)
    } else if tokens.dark {
        let idle = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.10,
        };
        (idle, color_with_alpha(idle, 1.6))
    } else {
        let idle = D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.08,
        };
        (idle, color_with_alpha(idle, 1.5))
    };
    let mic_border = if mic_muted {
        color_with_alpha(tokens.danger, 0.45)
    } else if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.14,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.12,
        }
    };
    let mcx = (mic_r.left + mic_r.right) * 0.5;
    let mic_drawn =
        mic_light.draw_fill(surface, mic_r, btn_sz * 0.5, mic_idle, mic_lit, tokens, 1.0);
    let mic_radius = (mic_drawn.bottom - mic_drawn.top) * 0.5;
    if let Ok(rb) = surface.get_or_create_brush(mic_border) {
        ctx.DrawEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: mcx, y: cy },
                radiusX: mic_radius,
                radiusY: mic_radius,
            },
            &rb,
            1.0,
            None,
        );
    }
    mic_light.draw_glint(surface, mic_drawn, mic_radius, tokens, 1.0);
    if mic_muted {
        let _ = draw_vec_mic_off(surface, mcx, cy, 13.0, tokens.danger);
    } else {
        let _ = draw_vec_mic(surface, mcx, cy, 13.0, fg_primary, false);
    }

    // The focus button takes the place next to the speaker and pushes the bell further.
    let focus_slots = if focus.is_some() { 1.0 } else { 0.0 };
    let bell_r = bell.map(|bell| {
        let step = (2.0 + focus_slots) * (btn_sz + 6.0);
        let left = if rtl {
            mic_r.left + step
        } else {
            mic_r.left - step
        };
        let r = D2D_RECT_F {
            left,
            top: mic_r.top,
            right: left + btn_sz,
            bottom: mic_r.bottom,
        };
        let selected = active_tab == IslandTab::Notifications;
        draw_header_bell(surface, r, &bell, selected, tokens, fg_primary);
        r
    });

    // The volume list sits next to the mic; the bell moves one place further.
    let step = btn_sz + 6.0;
    let shift = if rtl { step } else { -step };
    let mixer_r = D2D_RECT_F {
        left: mic_r.left + shift,
        right: mic_r.right + shift,
        ..mic_r
    };
    draw_header_toggle(
        surface,
        mixer_r,
        active_tab == IslandTab::Mixer,
        mixer_light,
        tokens,
        fg_primary,
    );
    if let Err(e) = glass_gfx::draw_vec_speaker(
        surface,
        (mixer_r.left + mixer_r.right) * 0.5,
        cy,
        14.0,
        fg_primary,
        false,
    ) {
        glass_core::logging::log_msg(
            glass_core::LogLevel::Debug,
            "island",
            &format!("speaker glyph failed: {e}"),
        );
    }

    let focus_r = focus.map(|focus| {
        let r = D2D_RECT_F {
            left: mixer_r.left + shift,
            right: mixer_r.right + shift,
            ..mixer_r
        };
        draw_header_toggle(surface, r, focus.active, focus.light, tokens, fg_primary);
        if let Err(e) = draw_vec_timer(
            surface,
            (r.left + r.right) * 0.5,
            cy,
            14.0,
            if focus.active {
                tokens.warning
            } else {
                fg_primary
            },
        ) {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Debug,
                "island",
                &format!("focus glyph failed: {e}"),
            );
        }
        r
    });

    let bell_w = if bell_r.is_some() { step } else { 0.0 };
    let max_tab_w =
        (hdr_r.right - hdr_r.left - btn_sz - step * (1.0 + focus_slots) - bell_w - 12.0).max(160.0);
    let tab_w = max_tab_w.min(248.0);
    let tab_r = if rtl {
        D2D_RECT_F {
            left: hdr_r.right - tab_w,
            top: cy - 13.5,
            right: hdr_r.right,
            bottom: cy + 13.5,
        }
    } else {
        D2D_RECT_F {
            left: hdr_r.left,
            top: cy - 13.5,
            right: hdr_r.left + tab_w,
            bottom: cy + 13.5,
        }
    };
    let tabs = draw_island_tab_bar(
        surface,
        tab_r,
        active_tab,
        indicator_pos,
        tab_light,
        shelf_count,
        devices_dot,
        lang,
        tokens,
        fg_primary,
        fg_secondary,
        tokens.success,
        rtl,
        ts,
    );
    (tabs, mic_r, mixer_r, focus_r, bell_r)
}

/// Crisp `24×24 DIP` file-type icon badge for Shelf items (`sheets_fixed/06.html` Card 6E).
/// The header's way into the notification list.
pub(crate) struct HeaderBell {
    pub unread: usize,
    pub light: ControlLight,
}

/// The header's start and stop of a focus round.
pub(crate) struct HeaderFocus {
    pub active: bool,
    pub light: ControlLight,
}

/// Lyrics of the track while their page is shown. The first call starts the lookup.
pub(crate) fn island_lyrics(page: bool, m: &MediaTrackInfo) -> Option<LyricsState> {
    page.then(|| {
        if m.is_live {
            LyricsState::NotAsked
        } else {
            lyrics_for(&m.source_app, &m.artist, &m.title, m.duration_secs)
        }
    })
}

/// The name of the player above the title. With a second player it switches between them.
pub(crate) struct SourceBadge {
    pub label: String,
    pub rect: D2D_RECT_F,
    /// Where a click switches the player; `None` while there is only one.
    pub switch_area: Option<D2D_RECT_F>,
}

/// The badge of both Islands, in the row that starts at `top` between `left` and `right`.
pub(crate) fn source_badge(
    surface: &GfxSurface,
    text_scale: f32,
    m: &MediaTrackInfo,
    left: f32,
    right: f32,
    top: f32,
    rtl: bool,
) -> SourceBadge {
    let switchable = glass_win_shell::media_source_count() > 1;
    let label = source_badge_label(&m.pretty_source_app(), switchable);
    let text_w = surface
        .create_font_ex(
            (glass_core::T_CAPTION * text_scale).min(11.5),
            FontWeight::Medium,
            TextAlign::Center,
            false,
        )
        .ok()
        .map(|f| surface.measure_text_width(&label, &f));
    let rect = source_badge_rect(text_w, left, right, top, rtl);
    SourceBadge {
        label,
        rect,
        switch_area: switchable.then_some(D2D_RECT_F {
            top: rect.top - 4.0,
            bottom: rect.bottom + 2.0,
            ..rect
        }),
    }
}

fn source_badge_label(app: &str, switchable: bool) -> String {
    format!("{app}{}", if switchable { "  ‹ ›" } else { " ↗" })
}

fn source_badge_rect(
    text_w: Option<f32>,
    left: f32,
    right: f32,
    top: f32,
    rtl: bool,
) -> D2D_RECT_F {
    let room = (right - left).max(0.0);
    let w = if room < 16.0 {
        0.0
    } else {
        text_w.map_or(68.0_f32.min(room), |w| {
            (w + 16.0).clamp(52.0_f32.min(room), room)
        })
    };
    let left = if rtl { right - w } else { left };
    D2D_RECT_F {
        left,
        top: top + 1.0,
        right: left + w,
        bottom: top + 18.0,
    }
}

/// The page dots at the far end of the art row: the player, and the lyrics.
pub(crate) fn island_page_dots_rect(
    body: D2D_RECT_F,
    top: f32,
    art_sz: f32,
    rtl: bool,
) -> D2D_RECT_F {
    let left = if rtl {
        body.left - 4.0
    } else {
        body.right - 12.0
    };
    let middle = top + art_sz * 0.5;
    D2D_RECT_F {
        left,
        top: middle - 16.0,
        right: left + 16.0,
        bottom: middle + 16.0,
    }
}

/// Height of the lyrics stage; the wave it replaces is lower.
pub(crate) const LYRICS_STAGE_H: f32 = 46.0;
/// How much taller the island is with lyrics on.
pub(crate) const LYRICS_EXTRA_H: f32 = LYRICS_STAGE_H - WAVE_STAGE_H;
pub(crate) const WAVE_STAGE_H: f32 = 28.0;
/// Round header button that stays lit while its page is open.
fn draw_header_toggle(
    surface: &GfxSurface,
    r: D2D_RECT_F,
    selected: bool,
    light: ControlLight,
    tokens: &DesignTokens,
    fg: D2D1_COLOR_F,
) {
    let radius = (r.right - r.left) * 0.5;
    let (idle, lit) = if selected {
        (color_with_alpha(fg, 0.24), color_with_alpha(fg, 0.24))
    } else {
        (color_with_alpha(fg, 0.09), color_with_alpha(fg, 0.16))
    };
    let drawn = light.draw_fill(surface, r, radius, idle, lit, tokens, 1.0);
    light.draw_glint(surface, drawn, radius, tokens, 1.0);
}

unsafe fn draw_header_bell(
    surface: &GfxSurface,
    r: D2D_RECT_F,
    bell: &HeaderBell,
    selected: bool,
    tokens: &DesignTokens,
    fg: D2D1_COLOR_F,
) {
    let centre = D2D_POINT_2F {
        x: (r.left + r.right) * 0.5,
        y: (r.top + r.bottom) * 0.5,
    };
    draw_header_toggle(surface, r, selected, bell.light, tokens, fg);
    if let Err(e) = glass_gfx::draw_vec_bell(surface, centre.x, centre.y, 14.0, fg) {
        glass_core::logging::log_msg(
            glass_core::LogLevel::Debug,
            "island",
            &format!("bell glyph failed: {e}"),
        );
    }
    if bell.unread == 0 {
        return;
    }
    let label = if bell.unread > 9 {
        "9+".to_string()
    } else {
        bell.unread.to_string()
    };
    let badge = D2D_RECT_F {
        left: r.right - 11.0,
        top: r.top - 3.0,
        right: r.right + 4.0,
        bottom: r.top + 10.0,
    };
    if let Ok(brush) = surface.get_or_create_brush(tokens.danger) {
        surface.d2d_ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: badge,
                radiusX: tokens.radii.sm,
                radiusY: tokens.radii.sm,
            },
            &brush,
        );
    }
    draw_text_solid(
        surface,
        &label,
        tokens.typography.caption - 1.5,
        FontWeight::Bold,
        TextAlign::Center,
        false,
        badge,
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        },
    );
}

pub(crate) unsafe fn draw_shelf_file_badge(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    name: &str,
    is_dir: bool,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
) {
    let ctx = &surface.d2d_ctx;
    let bg = if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.08,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.06,
        }
    };
    let rim = if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.10,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.10,
        }
    };
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: tokens.radii.control,
        radiusY: tokens.radii.control,
    };
    if let Ok(bb) = surface.get_or_create_brush(bg) {
        ctx.FillRoundedRectangle(&rr, &bb);
    }
    if let Ok(rb) = surface.get_or_create_brush(rim) {
        ctx.DrawRoundedRectangle(&rr, &rb, 1.0, None);
    }
    let cx = (rect.left + rect.right) * 0.5;
    let cy = (rect.top + rect.bottom) * 0.5;
    let lower = name.to_ascii_lowercase();
    let is_image = lower.ends_with(".png")
        || lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".webp")
        || lower.ends_with(".gif")
        || lower.ends_with(".bmp")
        || lower.ends_with(".svg");
    let is_archive = lower.ends_with(".zip")
        || lower.ends_with(".rar")
        || lower.ends_with(".7z")
        || lower.ends_with(".tar")
        || lower.ends_with(".gz");
    let ic = color_with_alpha(fg_primary, 0.85);
    if is_dir {
        let _ = draw_vec_shelf_tray(surface, cx, cy, 12.5, ic);
    } else if is_image {
        let _ = draw_vec_file_image(surface, cx, cy, 13.0, ic);
    } else {
        let _ = draw_vec_file_doc(surface, cx, cy, 13.0, ic, is_archive);
    }
}

/// Dashed rounded drop zone (`sheets_fixed/06.html` Card 6E — `↑ Drop files to hold or drag out`).
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_dashed_drop_zone(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    hint: &str,
    drag_hover: bool,
    tokens: &DesignTokens,
    fg_secondary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) {
    let ctx = &surface.d2d_ctx;
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: 14.0,
        radiusY: 14.0,
    };
    if drag_hover {
        if let Ok(fb) = surface.get_or_create_brush(color_with_alpha(accent, 0.14)) {
            ctx.FillRoundedRectangle(&rr, &fb);
        }
    }
    let stroke_col = if drag_hover {
        color_with_alpha(accent, 0.78)
    } else if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.18,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.18,
        }
    };
    let dash = get_or_create_dashed_stroke(surface);
    if let Ok(sb) = surface.get_or_create_brush(stroke_col) {
        ctx.DrawRoundedRectangle(&rr, &sb, if drag_hover { 1.4 } else { 1.0 }, dash.as_ref());
    }
    let label = if hint.starts_with('↑') {
        hint.to_string()
    } else {
        format!("↑ {hint}")
    };
    draw_text_solid(
        surface,
        &label,
        (glass_core::T_CAPTION * ts).min(12.5),
        if drag_hover {
            FontWeight::SemiBold
        } else {
            FontWeight::Regular
        },
        TextAlign::Center,
        rtl,
        rect,
        if drag_hover { accent } else { fg_secondary },
    );
}

/// Borderless active transfer strip for Shelf/Devices tabs (`sheets_fixed/06.html` Card 6E).
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_flat_transfer_strip(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    tr: &IslandTransferSnapshot,
    progress: f32,
    lang: UiLang,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
    fg_secondary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) {
    let ctx = &surface.d2d_ctx;
    let col = if tr.completed { tokens.success } else { accent };
    let title = if tr.completed {
        lang.t("island.transfer_complete")
    } else if tr.is_download {
        lang.t("island.transfer_downloading")
    } else {
        lang.t("island.transfer_copying")
    };
    let left_txt = if tr.label.is_empty() {
        title.to_string()
    } else {
        format!("{title} {}", tr.label)
    };
    let frac = if tr.completed {
        1.0
    } else {
        tr.percent.unwrap_or(progress).clamp(0.0, 1.0)
    };
    let pct_txt = format!("{}%", (frac * 100.0).round() as u32);
    let top_row = D2D_RECT_F {
        left: rect.left,
        top: rect.top + 2.0,
        right: rect.right,
        bottom: rect.top + 20.0,
    };
    draw_text_solid(
        surface,
        &left_txt,
        (glass_core::T_CAPTION * ts).min(12.5),
        FontWeight::Regular,
        TextAlign::Leading,
        rtl,
        D2D_RECT_F {
            left: if rtl {
                top_row.left + 44.0
            } else {
                top_row.left
            },
            right: if rtl {
                top_row.right
            } else {
                top_row.right - 44.0
            },
            ..top_row
        },
        color_with_alpha(fg_primary, 0.86),
    );
    surface.draw_tabular_line(
        &pct_txt,
        (glass_core::T_CAPTION * ts).min(12.5),
        FontWeight::Medium,
        if rtl {
            TextAlign::Leading
        } else {
            TextAlign::Trailing
        },
        false,
        D2D_RECT_F {
            left: if rtl {
                top_row.left
            } else {
                top_row.right - 44.0
            },
            right: if rtl {
                top_row.left + 44.0
            } else {
                top_row.right
            },
            ..top_row
        },
        fg_secondary,
    );
    let bar = D2D_RECT_F {
        left: rect.left,
        top: (top_row.bottom + 6.0).min(rect.bottom - 5.0),
        right: rect.right,
        bottom: (top_row.bottom + 10.0).min(rect.bottom - 1.0),
    };
    let track_col = if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.10,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.10,
        }
    };
    if let Ok(tb) = surface.get_or_create_brush(track_col) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: bar,
                radiusX: 2.0,
                radiusY: 2.0,
            },
            &tb,
        );
    }
    if let Ok(fb) = surface.get_or_create_brush(col) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    right: bar.left + (bar.right - bar.left) * frac.clamp(0.04, 1.0),
                    ..bar
                },
                radiusX: 2.0,
                radiusY: 2.0,
            },
            &fb,
        );
    }
}

/// Draws the 3-segment Glass Island tab bar (`Home` / `Shelf` / `Devices`) with a gliding
/// frosted glass active pill (`indicator_pos` in `0.0..=2.0`) and subtle hover highlight.
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_island_tab_bar(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    active_tab: IslandTab,
    indicator_pos: f32,
    tab_light: [f32; 3],
    shelf_count: usize,
    devices_dot: bool,
    lang: UiLang,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
    fg_secondary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) -> [D2D_RECT_F; 3] {
    let ctx = &surface.d2d_ctx;
    let h = (rect.bottom - rect.top).max(16.0);
    let r = (h * 0.5).min(13.0);
    let track_bg = if tokens.effects.high_contrast {
        tokens.surface_elevated
    } else if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.055,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.06,
        }
    };
    if let Ok(tb) = surface.get_or_create_brush(track_bg) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: r,
                radiusY: r,
            },
            &tb,
        );
    }
    let pad = 2.0;
    let inner_w = (rect.right - rect.left - pad * 2.0).max(60.0);
    let seg_w = inner_w / 3.0;
    let visual_pos = |logical: f32| if rtl { 2.0 - logical } else { logical };

    // No segment is active while the bell's list is open.
    let segment_active = active_tab.index() < 3;
    let gx = rect.left + pad + visual_pos(indicator_pos.clamp(0.0, 2.0)) * seg_w;
    let pill_r = D2D_RECT_F {
        left: gx,
        top: rect.top + pad,
        right: gx + seg_w,
        bottom: rect.bottom - pad,
    };
    let active_pill_bg = if tokens.effects.high_contrast {
        tokens.control_pressed
    } else if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.16,
        }
    } else {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.92,
        }
    };
    let active_pill_rr = D2D1_ROUNDED_RECT {
        rect: pill_r,
        radiusX: (r - 2.0).max(4.0),
        radiusY: (r - 2.0).max(4.0),
    };
    if segment_active && !tokens.dark && !tokens.effects.high_contrast {
        if let Ok(sh_b) = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.08,
        }) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: pill_r.left,
                        top: pill_r.top + 0.9,
                        right: pill_r.right,
                        bottom: pill_r.bottom + 1.5,
                    },
                    radiusX: (r - 2.0).max(4.0),
                    radiusY: (r - 2.0).max(4.0),
                },
                &sh_b,
            );
        }
    }
    if let Some(Ok(pb)) = segment_active.then(|| surface.get_or_create_brush(active_pill_bg)) {
        ctx.FillRoundedRectangle(&active_pill_rr, &pb);
    }
    let active_rim = if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.16,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.08,
        }
    };
    if let Some(Ok(rb)) = segment_active.then(|| surface.get_or_create_brush(active_rim)) {
        ctx.DrawRoundedRectangle(&active_pill_rr, &rb, 0.85, None);
    }

    let labels = [
        lang.t("island.tab_home"),
        lang.t("island.tab_shelf"),
        lang.t("island.tab_devices"),
    ];
    let mut out = [D2D_RECT_F::default(); 3];
    for (i, label) in labels.iter().enumerate() {
        let vx = rect.left + pad + visual_pos(i as f32) * seg_w;
        let sr = D2D_RECT_F {
            left: vx,
            top: rect.top + pad,
            right: vx + seg_w,
            bottom: rect.bottom - pad,
        };
        out[i] = sr;
        if tab_light[i] > 0.0 && active_tab.index() != i {
            let hc = if tokens.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.06,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.05,
                }
            };
            if let Ok(hb) = surface.get_or_create_brush(hc) {
                let _light = GfxSurface::with_brush_opacity(&hb, tab_light[i]);
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: sr,
                        radiusX: (r - 2.0).max(4.0),
                        radiusY: (r - 2.0).max(4.0),
                    },
                    &hb,
                );
            }
        }
        let txt = if i == 1 && shelf_count > 0 {
            format!("{label} {shelf_count}")
        } else {
            (*label).to_string()
        };
        let fg = if active_tab.index() == i {
            fg_primary
        } else {
            fg_secondary
        };
        draw_text_solid(
            surface,
            &txt,
            (glass_core::T_CAPTION * ts).min(12.5),
            if active_tab.index() == i {
                FontWeight::SemiBold
            } else {
                FontWeight::Medium
            },
            TextAlign::Center,
            rtl,
            sr,
            fg,
        );
        if i == 2 && devices_dot {
            let dx = if rtl { sr.left + 10.0 } else { sr.right - 10.0 };
            let dy = (sr.top + sr.bottom) * 0.5;
            if let Ok(db) = surface.get_or_create_brush(accent) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: dx, y: dy },
                        radiusX: 2.6,
                        radiusY: 2.6,
                    },
                    &db,
                );
            }
        }
    }
    out
}

pub(crate) unsafe fn draw_quick_action_glyph(
    surface: &GfxSurface,
    act: NotchHitAction,
    cx: f32,
    cy: f32,
    sz: f32,
    color: D2D1_COLOR_F,
) {
    match act {
        NotchHitAction::OpenSpotlight => {
            let _ = draw_vec_search(surface, cx, cy, sz, color);
        }
        NotchHitAction::OpenControlCenter => {
            let _ = draw_vec_control_center(surface, cx, cy, sz, color);
        }
        NotchHitAction::OpenWidgets => {
            let _ = draw_vec_widgets_grid(surface, cx, cy, sz, color);
        }
        NotchHitAction::OpenSettings => {
            let _ = draw_vec_gear(surface, cx, cy, sz, color);
        }
        _ => {}
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct InlineIslandSlotWidths {
    pub mic: f32,
    pub cam: f32,
    pub media: f32,
    pub timer: f32,
    pub transfer: f32,
    pub layout_badge: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct InlineIslandLayout {
    pub pill_rect: D2D_RECT_F,
    pub pill_w: f32,
    pub pill_h: f32,
    pub has_indicators: bool,
    pub mic: Option<D2D_RECT_F>,
    pub cam: Option<D2D_RECT_F>,
    pub media: Option<D2D_RECT_F>,
    pub timer: Option<D2D_RECT_F>,
    pub transfer: Option<D2D_RECT_F>,
    pub layout_badge: Option<D2D_RECT_F>,
    pub content_left: f32,
    pub content_right: f32,
}

/// Computes symmetric capsule width for the inline Top Bar Island trigger.
pub(crate) fn compute_inline_capsule_width(bar_h_dip: f32, slots: InlineIslandSlotWidths) -> f32 {
    let s = (bar_h_dip / 28.0).clamp(0.82, 1.35);
    let pad_x = 6.0 * s;
    let gap = 4.0 * s;
    let ws = [
        slots.mic,
        slots.cam,
        slots.media,
        slots.timer,
        slots.transfer,
        slots.layout_badge,
    ];
    let mut count = 0usize;
    let mut sum = 0.0_f32;
    for w in ws {
        if w > 0.01 {
            sum += w;
            count += 1;
        }
    }
    if count == 0 {
        28.0 * s
    } else {
        let group_w = sum + gap * (count.saturating_sub(1) as f32);
        (group_w + pad_x * 2.0).max(32.0 * s)
    }
}

/// Lays out all active inline Top Bar Island slots strictly symmetrically inside the outer capsule
/// (`|left_pad - right_pad| <= 0.5 DIP`, `|top_pad - bottom_pad| <= 0.5 DIP`, honoring `rtl`).
pub(crate) fn layout_inline_island_slots(
    anchor_x: f32,
    avail_w: f32,
    bar_h_dip: f32,
    rtl: bool,
    slots: InlineIslandSlotWidths,
) -> InlineIslandLayout {
    let s = (bar_h_dip / 28.0).clamp(0.82, 1.35);
    let pad_x = 6.0 * s;
    let gap = 4.0 * s;
    let raw_ws = [
        slots.mic,
        slots.cam,
        slots.media,
        slots.timer,
        slots.transfer,
        slots.layout_badge,
    ];
    let mut count = 0usize;
    let mut sum = 0.0_f32;
    for w in raw_ws {
        if w > 0.01 {
            sum += w;
            count += 1;
        }
    }
    let has_indicators = count > 0;
    let need_w = compute_inline_capsule_width(bar_h_dip, slots);
    let pill_w = need_w.min(avail_w.max(0.0));
    let pill_h = if has_indicators {
        (18.0 * s).min((bar_h_dip - 4.0).max(12.0))
    } else {
        (14.0 * s).min((bar_h_dip - 6.0).max(10.0))
    };
    let cy = bar_h_dip * 0.5;
    let (left, right) = if rtl {
        (anchor_x - pill_w, anchor_x)
    } else {
        (anchor_x, anchor_x + pill_w)
    };
    let pill_rect = D2D_RECT_F {
        left,
        top: cy - pill_h * 0.5,
        right,
        bottom: cy + pill_h * 0.5,
    };
    if !has_indicators {
        let mid = (left + right) * 0.5;
        return InlineIslandLayout {
            pill_rect,
            pill_w,
            pill_h,
            has_indicators: false,
            mic: None,
            cam: None,
            media: None,
            timer: None,
            transfer: None,
            layout_badge: None,
            content_left: mid,
            content_right: mid,
        };
    }
    let inner_max = (pill_w - pad_x * 2.0).max(0.0);
    let raw_group = sum + gap * (count.saturating_sub(1) as f32);
    let shrink = if raw_group > inner_max && raw_group > 0.01 {
        inner_max / raw_group
    } else {
        1.0
    };
    let eff_gap = gap * shrink;
    let eff_ws = raw_ws.map(|w| if w > 0.01 { w * shrink } else { 0.0 });
    let eff_sum: f32 = eff_ws.iter().sum();
    let group_w = eff_sum + eff_gap * (count.saturating_sub(1) as f32);
    let content_left = left + (pill_w - group_w) * 0.5;
    let content_right = content_left + group_w;
    let heights = [
        6.0 * s,
        6.0 * s,
        12.0 * s,
        (pill_h - 2.0).max(10.0),
        10.0 * s,
        13.6 * s,
    ];
    let mut rects: [Option<D2D_RECT_F>; 6] = [None; 6];
    let mut cursor = if rtl { content_right } else { content_left };
    for i in 0..6 {
        let w = eff_ws[i];
        if w <= 0.01 {
            continue;
        }
        let sh = heights[i].min(pill_h - 2.0).max(4.0);
        let (sl, sr) = if rtl {
            (cursor - w, cursor)
        } else {
            (cursor, cursor + w)
        };
        rects[i] = Some(D2D_RECT_F {
            left: sl,
            top: cy - sh * 0.5,
            right: sr,
            bottom: cy + sh * 0.5,
        });
        cursor = if rtl { sl - eff_gap } else { sr + eff_gap };
    }
    InlineIslandLayout {
        pill_rect,
        pill_w,
        pill_h,
        has_indicators: true,
        mic: rects[0],
        cam: rects[1],
        media: rects[2],
        timer: rects[3],
        transfer: rects[4],
        layout_badge: rects[5],
        content_left,
        content_right,
    }
}

pub(crate) unsafe fn draw_mini_transfer_bar(
    surface: &GfxSurface,
    left: f32,
    cy: f32,
    width: f32,
    progress: f32,
    accent: D2D1_COLOR_F,
) {
    let ctx = &surface.d2d_ctx;
    let s = (width / 28.0).clamp(0.75, 1.35);
    let _ = draw_vec_transfer_arrow(surface, left + 4.8 * s, cy, 9.2 * s, accent);
    let track = D2D_RECT_F {
        left: left + 11.5 * s,
        top: cy - 2.0 * s,
        right: left + width,
        bottom: cy + 2.0 * s,
    };
    if let Ok(tb) = surface.get_or_create_brush(color_with_alpha(accent, 0.25)) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: track,
                radiusX: 2.0,
                radiusY: 2.0,
            },
            &tb,
        );
    }
    let fill_w = (track.right - track.left) * progress.clamp(0.08, 1.0);
    if let Ok(fb) = surface.get_or_create_brush(accent) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    right: track.left + fill_w,
                    ..track
                },
                radiusX: 2.0,
                radiusY: 2.0,
            },
            &fb,
        );
    }
}

/// Returns the i18n key for the Devices tab microphone action button
/// (`"Mute"` when live, `"Unmute"` when muted).
pub fn mic_action_button_label_key(mic_muted: bool) -> &'static str {
    if mic_muted {
        "island.mic_unmute_btn"
    } else {
        "island.mic_mute_btn"
    }
}

/// Computes live seek timestamp progression anchored on the latest SMTC snapshot or scrub.
pub fn live_media_position_secs(
    base_secs: f64,
    elapsed_secs: f64,
    duration_secs: u32,
    is_playing: bool,
) -> u32 {
    live_media_position_ms(base_secs, elapsed_secs, duration_secs, is_playing) / 1000
}

/// Same, to the millisecond: lyric lines change between whole seconds.
pub fn live_media_position_ms(
    base_secs: f64,
    elapsed_secs: f64,
    duration_secs: u32,
    is_playing: bool,
) -> u32 {
    let raw = if is_playing && elapsed_secs.is_finite() && elapsed_secs > 0.0 {
        base_secs + elapsed_secs
    } else {
        base_secs
    };
    let clamped = if raw.is_finite() { raw.max(0.0) } else { 0.0 };
    let clamped = if duration_secs > 0 {
        clamped.min(duration_secs as f64)
    } else {
        clamped
    };
    (clamped * 1000.0) as u32
}

/// Where the track was in the latest sample, and when that was true.
pub(crate) fn media_position_anchor(m: &MediaTrackInfo) -> (f64, Instant) {
    m.position_sample.map_or_else(
        || (f64::from(m.position_secs), Instant::now()),
        |(ms, at)| (f64::from(ms) / 1000.0, at),
    )
}

pub(crate) fn safe_layout_badge_width(s: f32, layout_t: f32, avail_w: f32) -> Option<f32> {
    if !s.is_finite() || s <= 0.0 || !layout_t.is_finite() || layout_t <= 0.04 {
        return None;
    }
    if !avail_w.is_finite() || avail_w < 8.0 * s {
        return None;
    }
    let min_w = (10.0 * s).min(avail_w);
    let bw = (30.0 * s * layout_t).clamp(min_w, avail_w);
    if bw >= 14.0 * s {
        Some(bw)
    } else {
        None
    }
}

pub(crate) fn compute_island_shell_and_inner_radii(
    view_base_r: f32,
    radius_scale: f32,
    height_dip: f32,
    inset_dip: f32,
) -> (f32, f32) {
    let outer =
        (view_base_r * radius_scale).clamp(6.0, (R_HERO * 1.35).min(height_dip * 0.48).max(6.0));
    let inner = concentric_radius(outer, inset_dip);
    (outer, inner)
}

pub(crate) fn media_artist_display(m: &MediaTrackInfo) -> String {
    let artist = m.artist.trim();
    if !artist.is_empty() {
        return artist.to_string();
    }
    let album = m.album.trim();
    if !album.is_empty() {
        return album.to_string();
    }
    m.pretty_source_app()
}

pub(crate) unsafe fn draw_layout_inline_badge(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    code: &str,
    alpha: f32,
    accent: D2D1_COLOR_F,
    ts: f32,
) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.03 || rect.right <= rect.left || rect.bottom <= rect.top {
        return;
    }
    let Some(clean) = sanitize_layout_tag(code) else {
        return;
    };
    // Single-shell design: draw crisp centered tag text directly inside the host capsule
    // without nesting a second filled rounded pill inside it.
    draw_text_solid(
        surface,
        &clean,
        (glass_core::T_CAPTION * ts).clamp(8.8, 12.5),
        FontWeight::Bold,
        TextAlign::Center,
        false,
        rect,
        color_with_alpha(accent, a),
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_transfer_card(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    tr: &IslandTransferSnapshot,
    progress: f32,
    lang: UiLang,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
    fg_secondary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    card_bg: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) {
    let ctx = &surface.d2d_ctx;
    let r = radius.clamp(6.0, ((rect.bottom - rect.top) * 0.5).max(6.0));
    if let Ok(bb) = surface.get_or_create_brush(card_bg) {
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect,
                radiusX: r,
                radiusY: r,
            },
            &bb,
        );
    }
    let col = if tr.completed { tokens.success } else { accent };
    let ix = if rtl {
        rect.right - 16.0
    } else {
        rect.left + 16.0
    };
    let _ = draw_vec_transfer_arrow(surface, ix, (rect.top + rect.bottom) * 0.5, 14.0, col);
    let title = if tr.completed {
        lang.t("island.transfer_complete")
    } else if tr.is_download {
        lang.t("island.transfer_downloading")
    } else {
        lang.t("island.transfer_copying")
    };
    let frac = if tr.completed {
        1.0
    } else {
        tr.percent.unwrap_or(progress).clamp(0.0, 1.0)
    };
    let ring_cx = if rtl {
        rect.left + 20.0
    } else {
        rect.right - 20.0
    };
    let cy = (rect.top + rect.bottom) * 0.5;
    let text_l = if rtl {
        rect.left + 38.0
    } else {
        rect.left + 32.0
    };
    let text_r = if rtl {
        rect.right - 32.0
    } else {
        rect.right - 38.0
    };
    let label_line = if tr.label.is_empty() {
        title.to_string()
    } else {
        format!("{title} • {}", tr.label)
    };
    draw_text_solid(
        surface,
        &label_line,
        (glass_core::T_CAPTION * ts).min(12.5),
        FontWeight::SemiBold,
        TextAlign::Leading,
        rtl,
        D2D_RECT_F {
            left: text_l,
            top: rect.top + 3.0,
            right: text_r,
            bottom: cy + 1.0,
        },
        fg_primary,
    );
    if !tr.detail.is_empty() {
        surface.draw_tabular_line(
            &tr.detail,
            (glass_core::T_CAPTION * ts).min(12.5),
            FontWeight::Regular,
            TextAlign::Leading,
            rtl,
            D2D_RECT_F {
                left: text_l,
                top: cy,
                right: text_r,
                bottom: rect.bottom - 3.0,
            },
            fg_secondary,
        );
    }
    let track_col = if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.14,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: 0.14,
        }
    };
    let _ = draw_vec_progress_ring(surface, ring_cx, cy, 10.0, frac, 2.2, track_col, col);
    surface.draw_tabular_line(
        &format!("{}%", (frac * 100.0).round() as u32),
        (7.4 * ts).clamp(6.8, 8.8),
        FontWeight::SemiBold,
        TextAlign::Center,
        false,
        D2D_RECT_F {
            left: ring_cx - 12.0,
            top: cy - 6.0,
            right: ring_cx + 12.0,
            bottom: cy + 6.0,
        },
        fg_primary,
    );
}

/// Connected devices as icon and charge pairs.
pub(crate) fn connected_chips(
    devices: &[IslandBluetoothCard],
) -> Vec<(glass_core::DeviceGlyph, Option<u8>)> {
    devices
        .iter()
        .filter(|d| d.connected)
        .map(|d| (d.glyph, d.battery_pct))
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_inline_bt_card(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    card: &IslandBluetoothCard,
    lang: UiLang,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
    fg_secondary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) {
    // Single outer Liquid Glass toast shell — never draw a nested filled card inside the pill.
    let tint = if card.connected { accent } else { fg_secondary };
    let ix = if rtl {
        rect.right - 18.0
    } else {
        rect.left + 18.0
    };
    let pods = card.pods.filter(|_| card.connected);
    let mid = (rect.top + rect.bottom) * 0.5;
    let _ = draw_device_glyph(surface, ix, mid, 16.5, tint, card.glyph);
    let badge_w = match &pods {
        Some(p) => pods_gauges_width(p) + 6.0,
        None if card.battery_pct.is_some() => 42.0,
        None => 0.0,
    };
    let (tl, tr) = if rtl {
        (rect.left + badge_w + 8.0, rect.right - 34.0)
    } else {
        (rect.left + 34.0, rect.right - badge_w - 8.0)
    };
    draw_text_solid(
        surface,
        &card.name,
        (glass_core::T_SECONDARY * ts).min(13.5),
        FontWeight::SemiBold,
        TextAlign::Leading,
        rtl,
        D2D_RECT_F {
            left: tl,
            top: rect.top + 3.0,
            right: tr,
            bottom: (rect.top + rect.bottom) * 0.5 + 1.0,
        },
        fg_primary,
    );
    draw_text_solid(
        surface,
        if card.connected {
            lang.t("island.bt_connected")
        } else {
            lang.t("island.bt_disconnected")
        },
        (glass_core::T_CAPTION * ts).min(12.5),
        FontWeight::Medium,
        TextAlign::Leading,
        rtl,
        D2D_RECT_F {
            left: tl,
            top: (rect.top + rect.bottom) * 0.5 - 1.0,
            right: tr,
            bottom: rect.bottom - 3.0,
        },
        if card.connected {
            tokens.success
        } else {
            fg_secondary
        },
    );
    if let Some(p) = &pods {
        let left = if rtl {
            rect.left + 4.0
        } else {
            rect.right - pods_gauges_width(p) - 4.0
        };
        draw_pods_gauges(surface, left, mid, p, tokens, fg_primary, ts);
    } else if let Some(pct) = card.battery_pct {
        let cy = (rect.top + rect.bottom) * 0.5;
        let rcx = if rtl {
            rect.left + 20.0
        } else {
            rect.right - 20.0
        };
        let track_col = if tokens.dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.14,
            }
        } else {
            D2D1_COLOR_F {
                r: 12.0 / 255.0,
                g: 14.0 / 255.0,
                b: 18.0 / 255.0,
                a: 0.14,
            }
        };
        let ring_col = if pct <= 20 {
            tokens.danger
        } else if card.connected {
            tokens.success
        } else {
            accent
        };
        let _ = draw_vec_progress_ring(
            surface,
            rcx,
            cy,
            10.0,
            (pct as f32 / 100.0).clamp(0.0, 1.0),
            2.2,
            track_col,
            ring_col,
        );
        surface.draw_tabular_line(
            &format!("{pct}%"),
            (7.4 * ts).clamp(6.8, 8.8),
            FontWeight::SemiBold,
            TextAlign::Center,
            false,
            D2D_RECT_F {
                left: rcx - 12.0,
                top: cy - 6.0,
                right: rcx + 12.0,
                bottom: cy + 6.0,
            },
            fg_primary,
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_inline_power_card(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    card: &IslandPowerCard,
    lang: UiLang,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
    fg_secondary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) {
    let col = if card.charging || card.ac_online {
        tokens.success
    } else if card.battery_pct <= 20 {
        tokens.danger
    } else {
        accent
    };
    let ix = if rtl {
        rect.right - 18.0
    } else {
        rect.left + 18.0
    };
    if card.charging || card.ac_online {
        let _ = draw_vec_bolt(surface, ix, (rect.top + rect.bottom) * 0.5, 16.0, col);
    } else {
        let _ = draw_vec_battery_glyph(surface, ix, (rect.top + rect.bottom) * 0.5, 17.0, col);
    }
    let lbl = if card.charging || card.ac_online {
        lang.t("island.charging")
    } else {
        lang.t("island.on_battery")
    };
    let (tl, tr) = if rtl {
        (rect.left + 44.0, rect.right - 34.0)
    } else {
        (rect.left + 34.0, rect.right - 44.0)
    };
    draw_text_solid(
        surface,
        lbl,
        (glass_core::T_SECONDARY * ts).min(13.5),
        FontWeight::SemiBold,
        TextAlign::Leading,
        rtl,
        D2D_RECT_F {
            left: tl,
            top: rect.top,
            right: tr,
            bottom: rect.bottom,
        },
        fg_primary,
    );
    surface.draw_tabular_line(
        &format!("{}%", card.battery_pct),
        (glass_core::T_SECONDARY * ts).min(13.5),
        FontWeight::Bold,
        if rtl {
            TextAlign::Leading
        } else {
            TextAlign::Trailing
        },
        rtl,
        D2D_RECT_F {
            left: if rtl { rect.left + 8.0 } else { tr },
            top: rect.top,
            right: if rtl { tl } else { rect.right - 8.0 },
            bottom: rect.bottom,
        },
        if card.ac_online || card.battery_pct > 20 {
            col
        } else {
            fg_secondary
        },
    );
}

/// Draws a compact volume or brightness level bar with icon and tabular percentage
/// using shared GlassShell design tokens (matched to Control Center and Glass Banners).
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn draw_inline_level_card(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    card: &IslandLevelCard,
    animated_level: f32,
    tokens: &DesignTokens,
    fg_primary: D2D1_COLOR_F,
    accent: D2D1_COLOR_F,
    rtl: bool,
    ts: f32,
) {
    let ctx = &surface.d2d_ctx;
    let pal = floating_card_palette(tokens);
    let cy = (rect.top + rect.bottom) * 0.5;
    let icon_col = if card.muted {
        tokens.danger
    } else if card.is_brightness {
        tokens.warning
    } else {
        accent
    };
    let ix = if rtl {
        rect.right - 14.0
    } else {
        rect.left + 14.0
    };
    if card.is_brightness {
        let _ = draw_vec_sun(surface, ix, cy, 16.0, icon_col);
    } else {
        let _ = draw_vec_speaker(surface, ix, cy, 16.0, icon_col, card.muted);
    }
    let pct_w = 42.0_f32;
    let (bar_l, bar_r, pct_l, pct_r) = if rtl {
        (
            rect.left + pct_w + 8.0,
            rect.right - 30.0,
            rect.left + 2.0,
            rect.left + pct_w,
        )
    } else {
        (
            rect.left + 30.0,
            rect.right - pct_w - 8.0,
            rect.right - pct_w,
            rect.right - 2.0,
        )
    };
    let bar_h = 6.0_f32;
    let bar_rect = D2D_RECT_F {
        left: bar_l,
        top: cy - bar_h * 0.5,
        right: bar_r.max(bar_l + 24.0),
        bottom: cy + bar_h * 0.5,
    };
    let rr = D2D1_ROUNDED_RECT {
        rect: bar_rect,
        radiusX: bar_h * 0.5,
        radiusY: bar_h * 0.5,
    };
    if let Ok(tb) = surface.get_or_create_brush(pal.track_bg) {
        ctx.FillRoundedRectangle(&rr, &tb);
    }
    let frac = if card.muted {
        0.0
    } else {
        animated_level.clamp(0.0, 1.0)
    };
    if frac > 0.005 {
        let fill_w = ((bar_rect.right - bar_rect.left) * frac).max(bar_h);
        let fill_rect = if rtl {
            D2D_RECT_F {
                left: (bar_rect.right - fill_w).max(bar_rect.left),
                ..bar_rect
            }
        } else {
            D2D_RECT_F {
                right: (bar_rect.left + fill_w).min(bar_rect.right),
                ..bar_rect
            }
        };
        if let Ok(fb) = surface.get_or_create_brush(icon_col) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: fill_rect,
                    radiusX: bar_h * 0.5,
                    radiusY: bar_h * 0.5,
                },
                &fb,
            );
        }
    }
    let val_txt = if card.muted && !card.label.trim().is_empty() {
        card.label.clone()
    } else {
        format!("{}%", (card.level.clamp(0.0, 1.0) * 100.0).round() as u8)
    };
    surface.draw_tabular_line(
        &val_txt,
        (glass_core::T_SECONDARY * ts).min(13.5),
        FontWeight::SemiBold,
        if rtl {
            TextAlign::Leading
        } else {
            TextAlign::Trailing
        },
        rtl,
        D2D_RECT_F {
            left: pct_l,
            top: rect.top,
            right: pct_r,
            bottom: rect.bottom,
        },
        if card.muted { icon_col } else { fg_primary },
    );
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
    fn the_source_badge_stays_in_its_row() {
        for rtl in [false, true] {
            for (text_w, room, want) in [
                (Some(100.0), 300.0, 116.0),
                (Some(10.0), 300.0, 52.0),
                (Some(500.0), 120.0, 120.0),
                (None, 300.0, 68.0),
                (Some(100.0), 10.0, 0.0),
            ] {
                let r = source_badge_rect(text_w, 40.0, 40.0 + room, 8.0, rtl);
                assert_eq!(r.right - r.left, want);
                let edge = if rtl { r.right - room } else { r.left };
                assert_eq!(edge, 40.0, "starts at its side of the row");
                assert_eq!((r.top, r.bottom), (9.0, 26.0));
            }
        }
        assert_ne!(
            source_badge_label("Player", true),
            source_badge_label("Player", false)
        );
    }

    #[test]
    fn leaving_an_expanded_island_repaints_away_the_hover_rim() {
        let mut notch = NotchIsland::new();
        notch.toggle_expand();
        assert!(notch.set_hovered(true) || notch.hovered);
        notch.hover_action = Some(NotchHitAction::SelectTab(0));
        assert!(notch.set_hovered(false), "the painted rim needs a frame");
        assert_eq!(notch.hover_action, None);
        assert!(!notch.set_hovered(false), "nothing left to repaint");
    }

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

    #[test]
    fn click_only_expand_highlights_without_opening_hover_peek() {
        let mut notch = NotchIsland::new();
        notch.click_only_expand = true;
        assert!(notch.set_hovered(true));
        assert_eq!(notch.view, NotchView::Resting);
        assert!(notch.hovered);
        assert!(notch.set_hovered(false));
        assert!(!notch.hovered);

        assert!(notch.toggle_expand());
        assert_eq!(notch.view, NotchView::Expanded);
        assert!(
            notch.execute_action(NotchHitAction::OpenCalendar, None)
                == NotchActionResult::OpenCalendar
        );
        // Animated collapse: view returns to Resting while ext_h targets 0 (not snapped if animating).
        assert_eq!(notch.view, NotchView::Resting);
        assert_eq!(notch.ext_h.target, 0.0);
    }

    #[test]
    fn idle_expanded_is_compact_and_media_expanded_uses_full_height() {
        let mut notch = NotchIsland::new();
        notch.has_active_media = false;
        notch.view = NotchView::Expanded;
        let (_, idle_h, _) = notch.target_dims();
        assert!((idle_h - 152.0).abs() < 0.1);

        notch.has_active_media = true;
        let (_, media_h, _) = notch.target_dims();
        assert!(media_h > idle_h && media_h <= NOTCH_MAX_EXT_DIP);
    }

    #[test]
    fn format_clock_hm_supports_24h_and_12h() {
        let base = LocalDateTime {
            year: 2026,
            month: 12,
            month_short: "Dec",
            day: 20,
            weekday_idx: 0,
            weekday_short: "Sun",
            hour: 0,
            minute: 5,
            second: 0,
        };
        assert_eq!(format_clock_hm(&base, true), "00:05");
        assert_eq!(format_clock_hm(&base, false), "12:05 AM");
        let pm = LocalDateTime { hour: 15, ..base };
        assert_eq!(format_clock_hm(&pm, true), "15:05");
        assert_eq!(format_clock_hm(&pm, false), "3:05 PM");
    }

    #[test]
    fn expanded_card_rect_px_matches_backdrop_hrgn_and_d2d_bounds() {
        let card = D2D_RECT_F {
            left: 558.0,
            top: 32.0 + NOTCH_TOP_GAP_DIP,
            right: 558.0 + 404.0,
            bottom: 32.0 + NOTCH_TOP_GAP_DIP + 292.0,
        };
        let (lx, ty, w, h, r) = expanded_card_rect_px(card, R_HERO, 144.0, 1920);
        // At 150% DPI (`1.5×`): exact pixel match with zero ear overhang.
        assert_eq!(lx, (558.0_f32 * 1.5).round() as i32);
        assert_eq!(ty, (36.0_f32 * 1.5).round() as i32);
        assert_eq!(w, (404.0_f32 * 1.5).round() as i32);
        assert_eq!(h, (292.0_f32 * 1.5).round() as i32);
        assert_eq!(r, (R_HERO * 1.5).round() as i32);

        // Point directly beside top-left corner outside card is NOT inside hit region (no ear bleed).
        let mut notch = NotchIsland::new();
        notch.ext_h.snap(292.0);
        notch.last_notch_rect = card;
        assert!(!notch.point_in_notch(card.left - 4.0, card.top + 4.0, 32.0));
        assert!(notch.point_in_notch(card.left + 8.0, card.top + 8.0, 32.0));
        assert!(!notch.point_in_notch(card.left + 8.0, 32.0 + 1.0, 32.0));
    }

    #[test]
    fn rapid_layout_switch_flashes_never_panic_on_notch_island() {
        let mut notch = NotchIsland::new();
        let tags = [
            "",
            "   ",
            "\n\t",
            "EN",
            "RU",
            "UK",
            "日本語レイアウト長い",
            "🌐🔥LONG_TAG_12345",
        ];
        for i in 0..128 {
            let tag = tags[i % tags.len()];
            let _ = notch.handle_event(
                IslandEvent::LayoutFlash {
                    code: tag.to_string(),
                },
                None,
            );
            for step in 0..=20 {
                let t = step as f32 / 20.0;
                for s in [0.82_f32, 1.0, 1.35] {
                    for avail in [-20.0_f32, 0.0, 4.04, 8.0, 12.0, 20.0, 60.0] {
                        let _ = safe_layout_badge_width(s, t, avail);
                    }
                }
            }
            if let Some(ref fl) = notch.layout_flash {
                assert!(!fl.0.trim().is_empty());
                assert!(fl.0.chars().count() <= 6);
            }
        }
        assert!(safe_layout_badge_width(1.0, 0.15, 4.04).is_none());
        assert!(safe_layout_badge_width(1.0, 0.5, f32::NAN).is_none());
        assert!(safe_layout_badge_width(1.0, 1.0, 32.0).is_some());
    }

    #[test]
    fn devices_mic_button_label_matches_live_or_muted_state() {
        assert_eq!(mic_action_button_label_key(false), "island.mic_mute_btn");
        assert_eq!(mic_action_button_label_key(true), "island.mic_unmute_btn");
        assert_eq!(UiLang::En.t(mic_action_button_label_key(false)), "Mute");
        assert_eq!(UiLang::En.t(mic_action_button_label_key(true)), "Unmute");
    }

    #[test]
    fn live_media_position_advances_when_playing_and_clamps_to_duration() {
        assert_eq!(live_media_position_secs(0.0, 12.6, 134, true), 12);
        assert_eq!(live_media_position_secs(40.0, 12.6, 134, false), 40);
        assert_eq!(live_media_position_secs(130.0, 20.0, 134, true), 134);
        assert_eq!(live_media_position_secs(f64::NAN, 5.0, 134, true), 0);
    }

    #[test]
    fn inline_island_pills_are_strictly_centered_ltr_and_rtl() {
        for bar_h in [24.0_f32, 28.0, 32.0, 36.0, 42.0] {
            let s = (bar_h / 28.0).clamp(0.82, 1.35);
            let cases = [
                // Solo layout flash pill (RU/EN/UK)
                InlineIslandSlotWidths {
                    mic: 0.0,
                    cam: 0.0,
                    media: 0.0,
                    timer: 0.0,
                    transfer: 0.0,
                    layout_badge: 30.0 * s,
                },
                // Solo timer pill
                InlineIslandSlotWidths {
                    mic: 0.0,
                    cam: 0.0,
                    media: 0.0,
                    timer: 38.0 * s,
                    transfer: 0.0,
                    layout_badge: 0.0,
                },
                // Solo transfer ring/bar
                InlineIslandSlotWidths {
                    mic: 0.0,
                    cam: 0.0,
                    media: 0.0,
                    timer: 0.0,
                    transfer: 28.0 * s,
                    layout_badge: 0.0,
                },
                // Multi-slot: mic + media + timer + layout badge
                InlineIslandSlotWidths {
                    mic: 6.0 * s,
                    cam: 0.0,
                    media: 22.5 * s,
                    timer: 38.0 * s,
                    transfer: 0.0,
                    layout_badge: 30.0 * s,
                },
                // All slots active simultaneously
                InlineIslandSlotWidths {
                    mic: 6.0 * s,
                    cam: 6.0 * s,
                    media: 22.5 * s,
                    timer: 38.0 * s,
                    transfer: 28.0 * s,
                    layout_badge: 30.0 * s,
                },
            ];
            for slots in cases {
                for rtl in [false, true] {
                    let lay = layout_inline_island_slots(200.0, 400.0, bar_h, rtl, slots);
                    assert!(lay.has_indicators);
                    let lp = lay.content_left - lay.pill_rect.left;
                    let rp = lay.pill_rect.right - lay.content_right;
                    assert!(
                        (lp - rp).abs() <= 0.5,
                        "horizontal asymmetry {lp} vs {rp} (bar_h={bar_h}, rtl={rtl})"
                    );
                    for sr in [
                        lay.mic,
                        lay.cam,
                        lay.media,
                        lay.timer,
                        lay.transfer,
                        lay.layout_badge,
                    ]
                    .into_iter()
                    .flatten()
                    {
                        let tp = sr.top - lay.pill_rect.top;
                        let bp = lay.pill_rect.bottom - sr.bottom;
                        assert!(
                            (tp - bp).abs() <= 0.5,
                            "vertical asymmetry {tp} vs {bp} (bar_h={bar_h}, rtl={rtl})"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn island_toast_and_compact_media_single_shell_concentric_geometry() {
        for rs in [0.35_f32, 0.72, 1.0, 1.18, 1.5] {
            for (base_r, ext_h) in [(22.0_f32, 58.0_f32), (R_HERO, 292.0)] {
                let (outer_r, inner_r) =
                    compute_island_shell_and_inner_radii(base_r, rs, ext_h, 16.0);
                assert!((inner_r - concentric_radius(outer_r, 16.0)).abs() <= 0.01);
                assert!(inner_r >= 6.0 && outer_r >= inner_r);
                let card = D2D_RECT_F {
                    left: 500.0,
                    top: 32.0 + NOTCH_TOP_GAP_DIP,
                    right: 500.0 + 356.0,
                    bottom: 32.0 + NOTCH_TOP_GAP_DIP + ext_h,
                };
                for dpi in [96.0_f32, 120.0, 144.0, 192.0] {
                    let s = dpi / 96.0;
                    let (_lx, _ty, w_px, h_px, r_px) =
                        expanded_card_rect_px(card, outer_r, dpi, 2560);
                    let d2d_w_dip = w_px as f32 / s;
                    let d2d_h_dip = h_px as f32 / s;
                    let d2d_r_dip = r_px as f32 / s;
                    assert!((d2d_w_dip - 356.0).abs() <= 0.5);
                    assert!((d2d_h_dip - ext_h).abs() <= 0.5);
                    assert!((d2d_r_dip - outer_r).abs() <= 0.5);
                }
            }
        }
        // Artist fallback uses album then friendly source app name.
        let mut m = MediaTrackInfo {
            source_app: "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into(),
            ..Default::default()
        };
        assert_eq!(media_artist_display(&m), "Spotify");
        m.album = "Evening Mix".into();
        assert_eq!(media_artist_display(&m), "Evening Mix");
        m.artist = "Artist Name".into();
        assert_eq!(media_artist_display(&m), "Artist Name");
    }

    #[test]
    fn cam_probe_is_due_when_never_probed_and_throttled_right_after() {
        assert!(cam_probe_due(None));
        assert!(!cam_probe_due(Some(Instant::now())));
    }
}
