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

mod events;
mod expanded;
mod header;
mod home;
mod hover_peek;
mod inline;
mod input;
mod palette;
mod parts;
mod tabs;
mod trigger;

use crate::island_common::{
    draw_compact_transport, draw_text_solid, fmt_mmss, IslandPaint, LayerMaskGuard, TrackSwap,
};
use crate::island_mixer::{self, Mixer, MixerHit, MixerStyle};
use crate::island_notice::{Notice, NoticeStrip};
use crate::island_notifications::{self, Inbox, InboxHit, InboxStyle};
use crate::lyrics_card::{LyricsBrowse, LYRICS_CARD_H};
use glass_core::{
    concentric_radius, GlassIslandConfig, LyricsPrefs, Spring, SpringConfig, UiLang,
    VisualizerPalette, R_HERO,
};
use glass_gfx::{
    color_with_alpha, contrast_ratio, contrasting_text_on, draw_beat_reactive_rim_duo_intensity,
    draw_device_chips, draw_device_glyph, draw_inset_row_divider, draw_pods_gauges,
    draw_specular_rim, draw_synchronized_soundwave, draw_vec_battery_glyph, draw_vec_bolt,
    draw_vec_control_center, draw_vec_file_doc, draw_vec_file_image, draw_vec_gear, draw_vec_mic,
    draw_vec_mic_off, draw_vec_music_note, draw_vec_progress_ring, draw_vec_search,
    draw_vec_shelf_tray, draw_vec_speaker, draw_vec_sun, draw_vec_timer, draw_vec_transfer_arrow,
    draw_vec_widgets_grid, floating_card_palette, pods_gauges_width, pulse_velocity_for_peak,
    relative_luminance, resolve_visualizer_duo_colors, DesignTokens, FontWeight, GfxSurface,
    IconBitmap, TextAlign, CARD_PULSE_PEAK_DELTA, REDUCED_MOTION_FADE_MS,
};
use glass_gfx::{ControlLight, HoverFade};
use glass_powertools::{
    draw_status_icon, get_glass_island_bt_devices_snapshot, get_glass_island_transfer_snapshot,
    glass_island_shelf_add_paths, glass_island_shelf_items, glass_island_shelf_remove,
    sanitize_layout_tag, IslandBluetoothCard, IslandEvent, IslandLevelCard, IslandNote,
    IslandNoteQueue, IslandPowerCard, IslandShelfItem, IslandTimerSnapshot, IslandToast,
    IslandTransferSnapshot,
};
use glass_win_shell::{
    audio_viz_frame, cached_mic_muted, control_media_session_async,
    control_media_session_async_notify, is_camera_event_driven_live, is_camera_in_use,
    localized_month_name, pick_next_media_source, poke_active_media_session_monitor,
    sample_viz_bars, seek_media_session, LocalDateTime, MediaControlCmd, MediaRepeatMode,
    MediaTrackInfo, MicrophoneUsageState,
};
use glass_win_shell::{lyrics_for, LyricsState};
pub(crate) use header::{draw_island_header, glyph_tip, IslandHeader};
pub(crate) use inline::{
    compute_inline_capsule_width, connected_chips, draw_inline_bt_card, draw_inline_level_card,
    draw_inline_power_card, draw_inline_toast, draw_layout_inline_badge,
    layout_inline_island_slots, safe_layout_badge_width, toast_size, InlineIslandSlotWidths,
};
use palette::readable_notch_accent_on;
pub(crate) use palette::{compute_adaptive_notch_palette, NotchPalette};
pub(crate) use parts::{
    clear_stroke_cache, draw_dashed_drop_zone, draw_flat_transfer_strip, draw_mini_transfer_bar,
    draw_quick_action_glyph, draw_shelf_file_badge, draw_transfer_card,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, ID2D1RoundedRectangleGeometry, ID2D1StrokeStyle,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_DASH, D2D1_ELLIPSE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES1,
    D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
};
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
pub const NOTCH_MAX_EXT_DIP: f32 = 372.0;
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
    HudToast(IslandToast),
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
    PlayPause,
    Next,
    CycleRepeat,
    SeekAt(u32),
    FocusMediaApp,
    OpenSpotlight,
    OpenControlCenter,
    OpenWidgets,
    OpenSettings,
    OpenNotificationCenter,
    Inbox(InboxHit),
    ShelfItem(usize),
    ShelfCopyItem(usize),
    ShelfRemove(usize),
    TimerTogglePause,
    TimerReset,
    /// Shows and controls the next media player.
    CycleSource,
    /// Between the player's page and the lyrics.
    /// Opens or closes the view with nothing but the lyrics.
    LyricsMode,
    /// A click on a line of the lyrics: the second it starts at.
    PlayLineAt(u32),
    ToggleFocus,
    Mixer(MixerHit),
    /// The strip with what has just come in.
    OpenNotice,
    DismissNotice,
    /// The running copy or download.
    OpenTransfer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotchActionResult {
    None,
    Redraw,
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
    OpenTransfer,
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
    /// The last open view: a card keeps its content while it fades away.
    shown: NotchView,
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
    /// The shared lyrics settings.
    pub lyrics: LyricsPrefs,
    /// The lyrics view takes the whole card.
    lyrics_big: bool,
    browse: LyricsBrowse,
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
    pub(crate) notice: NoticeStrip,
    pub hover_leave_at: Option<Instant>,
    pub last_art_key: String,
    pub art_retry_after: Option<Instant>,
    pub art_bitmap: Option<IconBitmap>,
    swap: TrackSwap,
    pub art_accent: Option<D2D1_COLOR_F>,
    pub camera_active: bool,
    pub last_cam_check: Option<Instant>,
    pub last_applied_rgn: Option<(i32, i32, i32, i32, i32, i32, i32)>,
    pub last_inline_rect: D2D_RECT_F,
    trigger_wave: Option<TriggerWave>,
    pub last_notch_rect: D2D_RECT_F,
    pub last_notch_radius_dip: f32,
    pub(crate) hit_rects: Vec<(D2D_RECT_F, NotchHitAction)>,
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
            shown: NotchView::Resting,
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
            lyrics_big: false,
            browse: LyricsBrowse::default(),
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
            notice: NoticeStrip::default(),
            hover_leave_at: None,
            last_art_key: String::new(),
            art_retry_after: None,
            art_bitmap: None,
            swap: TrackSwap::default(),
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
                self.notice.hide_app();
            } else if tab == IslandTab::Mixer {
                self.mixer.rewind();
                island_mixer::refresh();
            }
            self.tab_indicator_s.set_target(tab.index() as f32);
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
            && (self.lyrics_card()
                || matches!(self.active_tab, IslandTab::Notifications | IslandTab::Mixer))
            && x_dip >= card.left
            && x_dip <= card.right
            && y_dip >= card.top
            && y_dip <= card.bottom
    }

    /// Opens or closes the view that shows nothing but the lyrics.
    pub(crate) fn toggle_lyrics_card(&mut self) {
        self.lyrics_big = !self.lyrics_big;
        self.browse = LyricsBrowse::default();
        self.tab_fade_s.config = glass_gfx::paced_spring(SpringConfig::MACOS_FADE);
        self.tab_fade_s.snap(0.0);
        self.tab_fade_s.set_target(1.0);
        self.retarget();
    }

    /// The lyrics move back to the music and need frames for it.
    pub(crate) fn lyrics_returning(&self) -> bool {
        self.browse.is_returning()
    }

    /// Lyrics take the whole Home tab while a track is there.
    pub(crate) fn lyrics_card(&self) -> bool {
        self.lyrics_big && self.lyrics.enabled && self.active_tab == IslandTab::Home
    }

    pub(crate) fn scroll_list(&mut self, notches: i32, animate: bool) -> bool {
        match self.active_tab {
            IslandTab::Mixer => self.mixer.scroll_notches(notches, animate),
            IslandTab::Home => self.browse.scroll_notches(notches, animate),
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
        self.hit_rects.clear();
        self.seek_bar_rect = None;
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
            // Pause transient auto-revert while cursor rests on an open notch/toast. A new track
            // keeps its time: a pointer that only passes by does not cut it short.
            if self.revert_at.is_some() && !matches!(self.view, NotchView::HoverPeek) {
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
        // The pointer moves elsewhere: only a card it has left closes sooner.
        if !was_hovered {
            return had_rim;
        }
        if matches!(self.view, NotchView::HoverPeek) {
            if self.revert_at.is_some() {
                return true;
            }
            self.hover_leave_at = Some(Instant::now() + HOVER_LEAVE_GRACE);
            return true;
        }
        if matches!(
            self.view,
            NotchView::HudToast(_)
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
        self.pulse_scale.config = glass_gfx::paced_spring(SpringConfig::CARD_PULSE);
        let kick =
            pulse_velocity_for_peak(self.pulse_scale.config.stiffness, CARD_PULSE_PEAK_DELTA);
        self.pulse_scale.velocity = self.pulse_scale.velocity.max(0.0) + kick;
    }

    fn target_dims(&self) -> (f32, f32, f32) {
        let (width, height, alpha) = self.view_dims();
        if self.is_expanded() {
            (width, self.notice.grown(height), alpha)
        } else {
            (width, height, alpha)
        }
    }

    fn view_dims(&self) -> (f32, f32, f32) {
        self.dims_of(&self.view)
    }

    /// A card, not the opened Island, is on its way out.
    fn card_leaving(&self) -> bool {
        matches!(self.view, NotchView::Resting)
            && !matches!(self.shown, NotchView::Resting | NotchView::Expanded)
    }

    fn dims_of(&self, view: &NotchView) -> (f32, f32, f32) {
        match *view {
            NotchView::Resting => (220.0, 0.0, 0.0),
            NotchView::HoverPeek => (356.0, 58.0, 1.0),
            NotchView::Expanded => match self.active_tab {
                IslandTab::Home => {
                    if self.has_active_media && self.show_media {
                        (
                            404.0,
                            if self.lyrics_card() {
                                LYRICS_CARD_H
                            } else if self.visualizer_enabled {
                                279.0
                            } else {
                                239.0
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
            NotchView::HudToast(ref toast) => {
                let (w, h) = toast_size(toast);
                (w, h, 1.0)
            }
            NotchView::BluetoothCard(_) => (320.0, 56.0, 1.0),
            NotchView::PowerCard(_) => (284.0, 52.0, 1.0),
            NotchView::LevelCard(_) => (256.0, 44.0, 1.0),
            NotchView::Notification { .. } => (376.0, 76.0, 1.0),
        }
    }

    pub(crate) fn retarget(&mut self) {
        if !self.is_expanded() {
            self.notice.clear();
        }
        let (tw, th, ta) = self.target_dims();
        let closing = matches!(self.view, NotchView::Resting);
        if closing {
            self.inbox.rewind();
            self.mixer.rewind();
            self.browse = LyricsBrowse::default();
            self.backdrop = None;
        } else {
            self.shown = self.view.clone();
        }
        // Nobody asked a card to go, so it leaves softly.
        let soft = self.card_leaving();
        let shape = if soft {
            glass_gfx::global_motion().layout_spring
        } else {
            glass_gfx::morph_spring(!closing)
        };
        self.width.config = shape;
        self.ext_h.config = shape;
        self.content_alpha.config = glass_gfx::paced_spring(if soft {
            SpringConfig::MACOS_FADE
        } else if closing {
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
            self.notice.snap();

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
            active |= self.notice.step(dt);
            active |= self.inbox.scroll.step(dt);
            active |= self.mixer.scroll.step(dt);
        }

        active |= self.browse.step(dt, !reduced_motion);
        active |= self.swap.step(dt);

        let eq_changed = self.step_eq(dt, reduced_motion, media_playing);
        if !media_playing && eq_changed {
            active = true;
        }

        active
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
        blur.update_pill_opacity(
            lx as f32,
            ty as f32,
            w_px as f32,
            h_px as f32,
            r_px as f32,
            ca,
        );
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
        let cover = surface.create_icon_bitmap(w, h, bgra).ok();
        self.swap.set_cover(&mut self.art_bitmap, cover);
    }

    pub fn clear_artwork(&mut self) {
        self.last_art_key.clear();
        self.art_retry_after = None;
        self.art_bitmap = None;
        self.swap.drop_cover();
        self.art_accent = None;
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
        battery: Option<(u8, bool)>,
    ) {
        self.hover_fade.follow(self.hover_action, &tokens.motion);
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
        self.swap.follow(media_live);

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
        let leaving = self.card_leaving();
        let view = if leaving {
            self.shown.clone()
        } else {
            self.view.clone()
        };
        let target_rad = match view {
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
                let media_rim_scope = matches!(view, NotchView::HoverPeek)
                    || (matches!(view, NotchView::Expanded) && self.active_tab == IslandTab::Home);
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

            // A leaving card keeps its layout and is cut by the shrinking body.
            let (left, right, bottom) = if leaving {
                let (card_w, card_h, _) = self.dims_of(&view);
                let half = card_w.min(max_w) * 0.5;
                (cx - half, cx + half, top + card_h)
            } else {
                (left, right, bottom)
            };
            let content = D2D_RECT_F {
                left: left + 16.0,
                top: top + 10.0 + y_settle,
                right: right - 16.0,
                bottom: (bottom - 10.0).max(top + 14.0) + y_settle,
            };

            let paint = IslandPaint {
                surface,
                tokens: &glass_tokens,
                lang,
                rtl,
                ts,
                accent,
                fg_primary,
                fg_secondary,
                glass_idle,
                glass_hover,
                viz_start,
                viz_end,
            };
            match view {
                NotchView::Resting => {}
                NotchView::HudToast(toast) => {
                    draw_inline_toast(
                        surface,
                        content,
                        &toast,
                        fg_primary,
                        fg_secondary,
                        accent,
                        rtl,
                        ts,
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
                    self.render_hover_peek_view(
                        &paint, content, media_live, timer, tokens, clock_24h,
                    );
                }
                NotchView::Expanded => {
                    self.render_expanded_view(
                        &paint,
                        content,
                        bot_r,
                        &pal,
                        media_live,
                        timer,
                        tokens,
                        clock_24h,
                        weather_summary,
                        battery,
                    );
                }
            }
        }
        if leaving {
            // Its buttons are only a picture now.
            self.hit_rects.clear();
        }
    }

    fn draw_artwork(
        &mut self,
        surface: &GfxSurface,
        r: D2D_RECT_F,
        rad: f32,
        accent: D2D1_COLOR_F,
    ) {
        if self.swap.art_mix < 1.0 {
            let prev = self.swap.prev_art.take();
            self.paint_artwork(surface, prev.as_ref(), r, rad, accent);
            self.swap.prev_art = prev;
        }
        let cover = self.art_bitmap.take();
        let _fade = surface.push_opacity_layer(self.swap.art_mix, r);
        self.paint_artwork(surface, cover.as_ref(), r, rad, accent);
        self.art_bitmap = cover;
    }

    fn paint_artwork(
        &mut self,
        surface: &GfxSurface,
        cover: Option<&IconBitmap>,
        r: D2D_RECT_F,
        rad: f32,
        accent: D2D1_COLOR_F,
    ) {
        let rr = D2D1_ROUNDED_RECT {
            rect: r,
            radiusX: rad,
            radiusY: rad,
        };
        let clip_geom = if cover.is_some() {
            self.get_or_build_art_clip(surface, r, rad)
        } else {
            None
        };
        unsafe {
            let ctx = &surface.d2d_ctx;
            if let (Some(bmp), Some(geo)) = (cover, clip_geom) {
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
}

/// Lyrics of the track. The first call starts the lookup.
pub(crate) fn island_lyrics(m: &MediaTrackInfo) -> LyricsState {
    if m.is_live {
        LyricsState::NotAsked
    } else {
        lyrics_for(&m.source_app, &m.artist, &m.title, m.duration_secs)
    }
}

pub(crate) const WAVE_STAGE_H: f32 = 28.0;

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

/// The album, unless it only repeats the title, as that of a single does.
pub(crate) fn distinct_album(m: &MediaTrackInfo) -> Option<&str> {
    // Without what follows the name: "(feat. …)", "[Remix]", "- Single".
    let name = |s: &str| {
        let end = [" (", " [", " - "]
            .iter()
            .filter_map(|mark| s.find(mark))
            .min();
        s[..end.unwrap_or(s.len())].trim().to_lowercase()
    };
    let album = m.album.trim();
    (!album.is_empty() && name(album) != name(m.title.trim())).then_some(album)
}

/// The artist, and with `several` players the one the track comes from.
pub(crate) fn media_second_line(m: &MediaTrackInfo, several: bool) -> String {
    let artist = media_artist_display(m);
    let app = m.pretty_source_app();
    if several && artist != app {
        format!("{artist} · {app}")
    } else {
        artist
    }
}

pub(crate) fn media_artist_display(m: &MediaTrackInfo) -> String {
    let artist = m.artist.trim();
    if !artist.is_empty() {
        return artist.to_string();
    }
    distinct_album(m).map_or_else(|| m.pretty_source_app(), str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_album_that_repeats_the_title_is_left_out() {
        for (title, album, want) in [
            ("Night", "Night", None),
            ("Night", "night - Single", None),
            ("Night (feat. Someone)", "Night", None),
            ("Night", "  ", None),
            ("Night", "Night Songs", Some("Night Songs")),
        ] {
            let m = MediaTrackInfo {
                title: title.into(),
                album: album.into(),
                ..Default::default()
            };
            assert_eq!(distinct_album(&m), want);
        }
    }

    #[test]
    fn the_second_line_names_the_player_only_among_several() {
        let mut m = MediaTrackInfo {
            source_app: "Spotify.exe".into(),
            artist: "Aaliyah".into(),
            ..Default::default()
        };
        assert_eq!(media_second_line(&m, false), "Aaliyah");
        assert_eq!(media_second_line(&m, true), "Aaliyah · Spotify");
        m.artist.clear();
        assert_eq!(media_second_line(&m, true), "Spotify", "named once");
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
    fn a_new_track_stays_while_the_pointer_moves_elsewhere_or_passes_by() {
        let song = MediaTrackInfo {
            title: "Song".into(),
            is_playing: true,
            ..Default::default()
        };
        let changed = || IslandEvent::MediaUpdate {
            track_changed: true,
        };
        let mut notch = NotchIsland::new();
        notch.show_media = true;
        notch.handle_event(changed(), Some(&song));
        assert_eq!(notch.view, NotchView::HoverPeek);
        notch.set_hovered(false);
        notch.set_hovered(true);
        notch.set_hovered(false);
        assert!(notch.hover_leave_at.is_none() && notch.revert_at.is_some());

        // The pointer had just left a peek of its own when the next track came.
        let mut notch = NotchIsland::new();
        notch.show_media = true;
        notch.set_hovered(true);
        notch.set_hovered(false);
        assert!(notch.hover_leave_at.is_some(), "a plain peek closes soon");
        notch.handle_event(changed(), Some(&song));
        assert!(notch.hover_leave_at.is_none() && notch.revert_at.is_some());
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
                hc_palette: Some(glass_gfx::HighContrastPalette::default_dark()),
                ..Default::default()
            },
        );
        let hc_pal = compute_adaptive_notch_palette(neon_pink, &hc_tok);
        assert_eq!(hc_pal.fill.a, 1.0);
        assert!(contrast_ratio(hc_pal.fill, hc_pal.fg_primary) >= 4.5);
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
            notch.execute_action(NotchHitAction::OpenSettings, None)
                == NotchActionResult::OpenSettings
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
            bottom: 32.0 + NOTCH_TOP_GAP_DIP + 279.0,
        };
        let (lx, ty, w, h, r) = expanded_card_rect_px(card, R_HERO, 144.0, 1920);
        // At 150% DPI (`1.5×`): exact pixel match with zero ear overhang.
        assert_eq!(lx, (558.0_f32 * 1.5).round() as i32);
        assert_eq!(ty, (36.0_f32 * 1.5).round() as i32);
        assert_eq!(w, (404.0_f32 * 1.5).round() as i32);
        assert_eq!(h, (279.0_f32 * 1.5).round() as i32);
        assert_eq!(r, (R_HERO * 1.5).round() as i32);

        // Point directly beside top-left corner outside card is NOT inside hit region (no ear bleed).
        let mut notch = NotchIsland::new();
        notch.ext_h.snap(279.0);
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
            for (base_r, ext_h) in [(22.0_f32, 58.0_f32), (R_HERO, 279.0)] {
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
