//! Unified Liquid Glass notification banner stack & compact status pills.
//!
//! Hosts all three top-right Glass Banner layers inside a single collision-free,
//! display-synced compositor stack:
//! 1. **Pinned Action Offer** (Channel 3, e.g. update offer pill): pinned above transient cards,
//!    longer dwell, hover-pause, interactive primary/secondary/close buttons.
//! 2. **Replaceable Single System Status Slot** (Channel 1 when Glass Island is inactive):
//!    content-hugging compact pill right-aligned to the top-right anchor (`UK`, `EN`, `RU`,
//!    `Energy Saver disabled`, Bluetooth connect/disconnect, animated volume/brightness level bar)
//!    that replaces in place with smooth width morphing, crossfade, and micro-pulse
//!    (`1.0 -> 1.025 -> 1.0`).
//! 3. **Bounded App & OS Notification Cards** (Channel 2 from `wpndatabase.db` + WAL):
//!    bounded visible count (`MAX_VISIBLE_BANNERS = 3`) plus bounded pending queue
//!    (`MAX_PENDING_QUEUE = 32`) with same-app `+N` coalescing and drop-oldest flood protection.
//!
//! Hard invariants & smoothness guarantees:
//! - Explicit lifecycle state machine:
//!   `Hidden -> Preparing -> Entering -> Visible -> Replacing -> Dragging -> Exiting -> Cooldown -> Released`.
//! - Blank-card prevention: payloads are validated non-empty (or structured level bar), painted and
//!   presented cleanly BEFORE any visual or backdrop becomes visible, and rejected payloads increment
//!   an atomic debug counter.
//! - Monotonic `generation: u64` per slot/card prevents stale async or rapid Bluetooth bounce updates
//!   from overwriting or blanking a newer card.
//! - Windows 11 uses a bounded pool (`<= 5`) of atomic `CompositionCardLayer` groups (backdrop blur
//!   strictly behind swapchain content inside one `ContainerVisual`) on a fixed padded HWND, so
//!   enter/reflow/drag/exit animate purely in DirectComposition with zero per-frame `SetWindowPos`,
//!   zero per-frame `SetWindowRgn`, and zero backdrop lag.
//! - Idle GPU trim is deferred to a single `~12 s` one-shot cooldown timer (`Cooldown -> Released`)
//!   so back-to-back alerts are stutter-free while idle RAM returns to `~50 MB` at `0%` idle CPU.

use crate::layout_indicator::{current_obstacles_excluding, BannerObstacleSource};
use crate::toast::{wake_overlay_frame_clock, StatusEventKind};
use glass_core::{
    NotificationBannerPosition, SemanticBadgeTone, Spring, SpringConfig, ThemeConfig, UiLang,
};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, dpi_from_wm_dpichanged, draw_button,
    draw_specular_rim, draw_vec_bluetooth, draw_vec_bolt, draw_vec_close_x, draw_vec_copy,
    draw_vec_earbuds, draw_vec_glass_emblem, draw_vec_headphones, draw_vec_keyboard, draw_vec_leaf,
    draw_vec_mouse, draw_vec_speaker, draw_vec_sun, draw_vec_timer, draw_vec_wifi,
    floating_card_palette, monitor_from_cursor, os_backdrop_tier, semantic_icon_badge_colors,
    snap_dip_to_physical_px, AnchorSlideAxis, ButtonVariant, CardLifecycleState, CardMotion,
    CompositionCardLayer, ControlState, DesignTokens, FloatingCardPalette, FontWeight, FrameClock,
    GfxSurface, GlassBackdropWindow, IconBitmap, MonitorBounds, OsBackdropTier, PopupAlignX,
    PopupAlignY, TextAlign,
};
use glass_win_shell::{category_dwell_ms, NotificationCategory};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_INTERPOLATION_MODE_LINEAR, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRoundRectRgn, DeleteObject, SetWindowRgn, HRGN, RGN_OR,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BeginDeferWindowPos, CreateWindowExW, DefWindowProcW, DeferWindowPos, DestroyWindow,
    EndDeferWindowPos, GetWindowLongPtrW, IsWindow, KillTimer, LoadCursorW, RegisterClassExW,
    SetCursor, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HMENU, HTCLIENT,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, IDC_SIZEWE, MA_NOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE,
    WM_ACTIVATEAPP, WM_CANCELMODE, WM_CAPTURECHANGED, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_SETCURSOR, WM_TIMER,
    WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

const TIMER_BANNER_TICK: usize = 519;
const TIMER_BANNER_COOLDOWN: usize = 520;
const BANNER_COOLDOWN_MS: u32 = 12_000;
const MAX_VISIBLE_BANNERS: usize = 3;
const MAX_PENDING_QUEUE: usize = 32;
const MAX_CARD_POOL: usize = 5;

const BANNER_W_DIP: f32 = 340.0;
const COMPACT_STATUS_MIN_W_DIP: f32 = 72.0;
const BASE_BANNER_H_DIP: f32 = 66.0;
const STATUS_LAYOUT_H_DIP: f32 = 34.0;
const STATUS_COMPACT_H_DIP: f32 = 42.0;
const STATUS_LEVEL_H_DIP: f32 = 44.0;
const STATUS_TWO_LINE_H_DIP: f32 = 50.0;
const BANNER_GAP_DIP: f32 = 7.0;
const BANNER_MARGIN_DIP: f32 = 12.0;
/// Clean vertical gap below Top Bar for `TopRight` and `TopCenter` banners.
const TOP_RIGHT_GAP_DIP: f32 = 10.0;
const TOP_CENTER_GAP_DIP: f32 = 8.0;
const BADGE_SIZE_DIP: f32 = 34.0;
const STATUS_BADGE_LAYOUT_DIP: f32 = 22.0;
const STATUS_BADGE_COMPACT_DIP: f32 = 24.0;
const STATUS_BADGE_TWOLINE_DIP: f32 = 28.0;
const LEVEL_BAR_W_DIP: f32 = 104.0;
const LEVEL_BAR_H_DIP: f32 = 5.5;

/// Generous fixed transparent gutter inside the host HWND so enter/exit slides, micro-pulse,
/// and 1:1 horizontal swipe-to-dismiss never clip or trigger `SetWindowPos` while animating.
const SWIPE_PAD_X_DIP: f32 = 136.0;
const MAX_STACK_CANVAS_H_DIP: f32 = 496.0;
const SHADOW_PAD_TOP: f32 = 6.0;
const SHADOW_PAD_BOT: f32 = 10.0;
const CARD_SURF_PAD_DIP: f32 = 6.0;

const HOVER_LEAVE_GRACE: Duration = Duration::from_millis(900);
const CLICK_ARM_GRACE: Duration = Duration::from_millis(150);
const DRAG_DEADZONE_DIP: f32 = 6.0;
const CLICK_MAX_TRAVEL_DIP: f32 = 7.0;

static DROPPED_INVALID_CARDS: AtomicU64 = AtomicU64::new(0);

/// Returns the debug count of empty/invalid banner payloads safely dropped by the blank-card guard.
pub fn dropped_invalid_banner_count() -> u64 {
    DROPPED_INVALID_CARDS.load(Ordering::Relaxed)
}

/// Hard blank-card invariant: a card is valid ONLY if it carries visible non-control text
/// (title or subtitle) OR a structured level bar (`Volume` / `Brightness`).
pub fn validate_card_payload(title: &str, subtitle: &str, has_level_bar: bool) -> bool {
    if has_level_bar {
        return true;
    }
    let has_visible = |s: &str| s.chars().any(|c| !c.is_control() && !c.is_whitespace());
    has_visible(title) || has_visible(subtitle)
}

/// Monotonic generation guard: returns `true` only when `incoming_gen >= current_gen` so delayed
/// async updates or rapid Bluetooth bounce sequences cannot overwrite or blank out a newer card.
#[inline]
pub const fn apply_generation_guard(current_gen: u64, incoming_gen: u64) -> bool {
    incoming_gen >= current_gen
}

/// Pure click-vs-swipe + 150 ms reflow misclick guard.
#[allow(clippy::too_many_arguments)]
pub fn is_valid_card_click(
    start_x_dip: f32,
    start_y_dip: f32,
    end_x_dip: f32,
    end_y_dip: f32,
    drag_active: bool,
    same_target: bool,
    same_generation: bool,
    now: Instant,
    click_armed_at: Instant,
) -> bool {
    if drag_active || !same_target || !same_generation || now < click_armed_at {
        return false;
    }
    let dx = end_x_dip - start_x_dip;
    let dy = end_y_dip - start_y_dip;
    if !dx.is_finite() || !dy.is_finite() {
        return false;
    }
    (dx * dx + dy * dy).sqrt() < CLICK_MAX_TRAVEL_DIP
}

/// Resolves the semantic icon tone for a Channel 1 status pill strictly from GlassShell's palette.
/// Reserves `Success` (green) strictly for enabled/charging states and uses warm `Amber` (or
/// `Neutral`) for disabled Energy Saver / on-battery / disconnected states.
pub fn resolve_status_semantic_tone(
    kind: StatusEventKind,
    explicit: Option<SemanticBadgeTone>,
    title: &str,
    subtitle: &str,
    level_muted: bool,
) -> SemanticBadgeTone {
    if let Some(tone) = explicit {
        return tone;
    }
    let combined = format!("{title} {subtitle}").to_ascii_lowercase();
    match kind {
        StatusEventKind::Power => {
            if combined.contains("disabled")
                || combined.contains(" off")
                || combined.ends_with("off")
                || combined.contains("вимкн")
                || combined.contains("выкл")
                || combined.contains("on battery")
                || combined.contains("від батаре")
                || combined.contains("от батаре")
            {
                SemanticBadgeTone::Amber
            } else if combined.contains("low")
                || combined.contains("critical")
                || combined.contains("низьк")
                || combined.contains("низк")
            {
                SemanticBadgeTone::Destructive
            } else if combined.contains("enabled")
                || combined.contains("charging")
                || combined.contains("plugged")
                || combined.contains("увімкн")
                || combined.contains("вкл")
                || combined.contains("заряд")
            {
                SemanticBadgeTone::Success
            } else {
                SemanticBadgeTone::Amber
            }
        }
        StatusEventKind::Bluetooth => {
            if combined.contains("disconnected")
                || combined.contains("відключ")
                || combined.contains("отключ")
            {
                SemanticBadgeTone::Neutral
            } else {
                SemanticBadgeTone::Accent
            }
        }
        StatusEventKind::Volume => {
            if level_muted
                || combined.contains("mute")
                || combined.contains("вимкн")
                || combined.contains("без звук")
                || combined.contains("выкл")
            {
                SemanticBadgeTone::Neutral
            } else {
                SemanticBadgeTone::Accent
            }
        }
        StatusEventKind::Brightness => SemanticBadgeTone::Amber,
        StatusEventKind::CapsLock | StatusEventKind::Layout => SemanticBadgeTone::Neutral,
        StatusEventKind::Network | StatusEventKind::Timer => SemanticBadgeTone::Accent,
        StatusEventKind::Clipboard | StatusEventKind::WindowAction | StatusEventKind::System => {
            SemanticBadgeTone::Accent
        }
    }
}

/// Computes content-hugging compact status pill width in DIPs using shared spacing tokens,
/// clamped to `[COMPACT_STATUS_MIN_W_DIP, BANNER_W_DIP]`.
pub fn compute_status_pill_width_dip(
    title: &str,
    subtitle: &str,
    has_level_bar: bool,
    measured_text_w_dip: Option<f32>,
    tokens: &DesignTokens,
) -> f32 {
    let pad_x = tokens.space.md; // 12 DIP symmetrical padding
    let gap = tokens.space.sm; // 8 DIP icon-to-content gap
    let ts = tokens.text_scale.clamp(0.85, 1.25);

    if has_level_bar {
        // Icon badge + gap + animated level bar + gap + tabular `%` readout + symmetrical padding.
        let value_w = measured_text_w_dip
            .filter(|w| w.is_finite() && *w > 0.0)
            .unwrap_or(36.0 * ts)
            .clamp(30.0 * ts, 76.0 * ts);
        let raw = pad_x * 2.0 + STATUS_BADGE_COMPACT_DIP + gap + LEVEL_BAR_W_DIP + gap + value_w;
        return raw.clamp(192.0, BANNER_W_DIP).round();
    }

    let has_sub = !subtitle.trim().is_empty();
    let badge_sz = if has_sub {
        STATUS_BADGE_TWOLINE_DIP
    } else {
        STATUS_BADGE_COMPACT_DIP
    };
    let text_w = measured_text_w_dip
        .filter(|w| w.is_finite() && *w > 0.0)
        .unwrap_or_else(|| {
            let t_w = estimate_text_width_dip(title.trim(), tokens.typography.body);
            let s_w = estimate_text_width_dip(subtitle.trim(), tokens.typography.secondary);
            t_w.max(s_w)
        });
    let raw = pad_x + badge_sz + gap + text_w + (pad_x + 2.0);
    raw.clamp(COMPACT_STATUS_MIN_W_DIP, BANNER_W_DIP).round()
}

fn estimate_text_width_dip(text: &str, font_size: f32) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let avg_char = font_size * 0.56;
    text.chars().count() as f32 * avg_char
}

/// Extended payload for pushing a categorized, optionally thumbnailed App/OS banner card.
pub struct BannerPayload<'a> {
    pub id: u32,
    pub app_name: &'a str,
    pub aumid: &'a str,
    pub launch_arg: Option<&'a str>,
    pub category: NotificationCategory,
    pub title: &'a str,
    pub body: &'a str,
    pub thumbnail_rgba: Option<(u32, u32, Vec<u8>)>,
    pub position: NotificationBannerPosition,
    pub theme: &'a ThemeConfig,
    pub rtl: bool,
    pub lang: UiLang,
}

/// Request payload for Channel 1 replaceable single system status pill.
pub struct StatusBannerRequest<'a> {
    pub kind: StatusEventKind,
    pub semantic_tone: Option<SemanticBadgeTone>,
    pub title: &'a str,
    pub subtitle: &'a str,
    /// Optional normalized level (`0.0..=1.0`) for animated volume/brightness level bar pills.
    pub level: Option<f32>,
    pub level_muted: bool,
    pub dwell_ms: u32,
    pub position: NotificationBannerPosition,
    pub theme: &'a ThemeConfig,
    pub rtl: bool,
    pub lang: UiLang,
}

/// Request payload for Channel 3 pinned interactive action offer card (e.g. update offer).
pub struct ActionOfferRequest<'a> {
    pub title: &'a str,
    pub subtitle: &'a str,
    pub action_label: &'a str,
    pub later_label: &'a str,
    pub timeout_ms: u32,
    pub position: NotificationBannerPosition,
    pub theme: &'a ThemeConfig,
    pub rtl: bool,
    pub lang: UiLang,
    pub on_action: Box<dyn FnOnce()>,
    pub on_dismiss: Option<Box<dyn FnOnce()>>,
}

/// Full metadata delivered to the banner click callback so clicks can safely focus/launch the app
/// or handle Snipping Tool / allowlisted Toast XML `launch` URIs.
#[derive(Debug, Clone)]
pub struct BannerClickInfo {
    pub id: u32,
    pub app_name: String,
    pub aumid: String,
    pub title: String,
    pub body: String,
    pub launch_arg: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CardTarget {
    Offer,
    Status,
    App(usize),
}

struct PooledCardSlot {
    surface: GfxSurface,
    layer: CompositionCardLayer,
    w_px: u32,
    h_px: u32,
    dpi: f32,
    in_use: bool,
}

struct ActionOfferItem {
    generation: u64,
    title: String,
    subtitle: String,
    action_label: String,
    later_label: String,
    height_dip: f32,
    remaining: Duration,
    last_tick: Instant,
    click_armed_at: Instant,
    motion: CardMotion,
    pool_idx: Option<usize>,
    painted_ready: bool,
    dirty: bool,
    hover_btn: bool,
    hover_later: bool,
    hover_close: bool,
    pressed_btn: bool,
    pressed_later: bool,
    on_action: Option<Box<dyn FnOnce()>>,
    on_dismiss: Option<Box<dyn FnOnce()>>,
}

struct StatusBannerItem {
    generation: u64,
    kind: StatusEventKind,
    tone: SemanticBadgeTone,
    title: String,
    subtitle: String,
    prev_title: Option<String>,
    prev_subtitle: Option<String>,
    has_level_bar: bool,
    level_muted: bool,
    level_s: Spring,
    height_dip: f32,
    width_s: Spring,
    remaining: Duration,
    last_tick: Instant,
    click_armed_at: Instant,
    motion: CardMotion,
    pool_idx: Option<usize>,
    painted_ready: bool,
    dirty: bool,
    hover_close: bool,
}

struct BannerItem {
    generation: u64,
    id: u32,
    app_name: String,
    aumid: String,
    launch_arg: Option<String>,
    category: NotificationCategory,
    title: String,
    body: String,
    thumbnail_rgba: Option<(u32, u32, Vec<u8>)>,
    thumbnail_bmp: Option<IconBitmap>,
    remaining: Duration,
    last_tick: Instant,
    click_armed_at: Instant,
    motion: CardMotion,
    pool_idx: Option<usize>,
    painted_ready: bool,
    dirty: bool,
    stack_count: u32,
}

/// Pending overflow entry stored in the bounded anti-spam queue (`<= MAX_PENDING_QUEUE`).
#[derive(Debug, Clone)]
struct PendingAppBanner {
    id: u32,
    app_name: String,
    aumid: String,
    launch_arg: Option<String>,
    category: NotificationCategory,
    title: String,
    body: String,
    thumbnail_rgba: Option<(u32, u32, Vec<u8>)>,
    stack_count: u32,
}

struct PointerCaptureState {
    target: CardTarget,
    generation: u64,
    start_x_dip: f32,
    start_y_dip: f32,
    drag_active: bool,
    started_on_button: bool,
}

/// Pure cooldown pool tracker verifying bounded pools stay warm across bursts and release after 12 s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CooldownPoolState {
    pub lifecycle: CardLifecycleState,
    pub pool_len: usize,
    pub cooldown_started_at: Option<Instant>,
}

impl CooldownPoolState {
    pub const fn new() -> Self {
        Self {
            lifecycle: CardLifecycleState::Hidden,
            pool_len: 0,
            cooldown_started_at: None,
        }
    }

    pub fn on_card_active(&mut self, pool_len: usize) {
        self.lifecycle = CardLifecycleState::Visible;
        self.pool_len = pool_len.min(MAX_CARD_POOL);
        self.cooldown_started_at = None;
    }

    pub fn on_all_exited(&mut self, now: Instant) {
        self.lifecycle = CardLifecycleState::Cooldown;
        self.cooldown_started_at = Some(now);
    }

    pub fn should_release(&self, now: Instant) -> bool {
        self.lifecycle == CardLifecycleState::Cooldown
            && self
                .cooldown_started_at
                .map(|t| {
                    now.saturating_duration_since(t)
                        >= Duration::from_millis(BANNER_COOLDOWN_MS as u64)
                })
                .unwrap_or(false)
    }

    pub fn on_released(&mut self) {
        self.lifecycle = CardLifecycleState::Released;
        self.pool_len = 0;
        self.cooldown_started_at = None;
    }
}

impl Default for CooldownPoolState {
    fn default() -> Self {
        Self::new()
    }
}

struct BannerHost {
    /// Read when the column appears; every card of that appearance shares it.
    backdrop_luma: Option<glass_core::BackdropLuma>,
    theme: ThemeConfig,
    hwnd: HWND,
    use_win11_card_layers: bool,
    /// Bounded Win11 per-card atomic `(GfxSurface, CompositionCardLayer)` pool (`<= MAX_CARD_POOL`).
    card_pool: Vec<PooledCardSlot>,
    /// Win10 legacy single-surface fallback + companion blur window.
    backdrop: Option<GlassBackdropWindow>,
    fallback_surface: Option<GfxSurface>,
    locked_monitor: Option<MonitorBounds>,
    dpi: f32,
    w_dip: f32,
    h_dip: f32,
    last_x_px: i32,
    last_y_px: i32,
    last_w_px: i32,
    last_h_px: i32,
    last_rgn_key: Vec<(i32, i32, i32, i32, i32)>,
    next_generation: u64,
    host_state: CardLifecycleState,
    pinned_offer: Option<ActionOfferItem>,
    status_slot: Option<StatusBannerItem>,
    items: VecDeque<BannerItem>,
    pending_queue: VecDeque<PendingAppBanner>,
    position: NotificationBannerPosition,
    tokens: DesignTokens,
    rtl: bool,
    lang: UiLang,
    fullscreen_hidden: bool,
    session_locked: bool,
    stack_hovered: bool,
    hovered_target: Option<CardTarget>,
    hover_close_app_idx: Option<usize>,
    capture: Option<PointerCaptureState>,
    tracking_mouse: bool,
    window_shown: bool,
    frame_clock: FrameClock,
}

type BannerClickInfoCb = Arc<dyn Fn(BannerClickInfo) + Send + Sync>;

thread_local! {
    static BANNER_HOST: RefCell<Option<BannerHost>> = const { RefCell::new(None) };
    static BANNER_REG: Cell<bool> = const { Cell::new(false) };
    static BANNER_ON_CLICK: RefCell<Option<Arc<dyn Fn(u32) + Send + Sync>>> = const { RefCell::new(None) };
    static BANNER_ON_CLICK_INFO: RefCell<Option<BannerClickInfoCb>> = const { RefCell::new(None) };
    static BANNER_ON_DISMISS: RefCell<Option<Arc<dyn Fn(u32) + Send + Sync>>> = const { RefCell::new(None) };
}

fn next_gen(st: &mut BannerHost) -> u64 {
    st.next_generation = st.next_generation.saturating_add(1).max(1);
    st.next_generation
}

fn card_h_dip(tokens: &DesignTokens) -> f32 {
    (BASE_BANNER_H_DIP * tokens.text_scale.clamp(0.92, 1.25)).round()
}

fn offer_h_dip(has_sub: bool, tokens: &DesignTokens) -> f32 {
    let base = if has_sub { 104.0 } else { 88.0 };
    (base * tokens.text_scale.clamp(0.92, 1.22)).round()
}

fn status_h_dip(
    kind: StatusEventKind,
    has_sub: bool,
    has_level_bar: bool,
    tokens: &DesignTokens,
) -> f32 {
    let base = if has_level_bar {
        STATUS_LEVEL_H_DIP
    } else if has_sub {
        STATUS_TWO_LINE_H_DIP
    } else if kind == StatusEventKind::Layout {
        STATUS_LAYOUT_H_DIP
    } else {
        STATUS_COMPACT_H_DIP
    };
    (base * tokens.text_scale.clamp(0.92, 1.20)).round()
}

fn anchor_slide_axis(pos: NotificationBannerPosition, rtl: bool) -> AnchorSlideAxis {
    match pos {
        NotificationBannerPosition::TopRight | NotificationBannerPosition::BottomRight => {
            if rtl {
                AnchorSlideAxis::FromLeft
            } else {
                AnchorSlideAxis::FromRight
            }
        }
        NotificationBannerPosition::BottomLeft => {
            if rtl {
                AnchorSlideAxis::FromRight
            } else {
                AnchorSlideAxis::FromLeft
            }
        }
        NotificationBannerPosition::TopCenter => AnchorSlideAxis::FromTop,
        NotificationBannerPosition::BottomCenter => AnchorSlideAxis::FromBottom,
    }
}

/// Computes horizontal `(left_dip, right_dip)` inside the fixed padded canvas so compact status
/// pills right-align cleanly to the top-right anchor edge (or left-align in RTL / bottom-left).
pub fn align_card_x(
    card_w: f32,
    pos: NotificationBannerPosition,
    rtl: bool,
    dx_dip: f32,
    dpi: f32,
) -> (f32, f32) {
    let base_left = match pos {
        NotificationBannerPosition::TopCenter | NotificationBannerPosition::BottomCenter => {
            SWIPE_PAD_X_DIP + (BANNER_W_DIP - card_w) * 0.5
        }
        NotificationBannerPosition::BottomLeft => {
            if rtl {
                SWIPE_PAD_X_DIP + (BANNER_W_DIP - card_w)
            } else {
                SWIPE_PAD_X_DIP
            }
        }
        NotificationBannerPosition::TopRight | NotificationBannerPosition::BottomRight => {
            if rtl {
                SWIPE_PAD_X_DIP
            } else {
                SWIPE_PAD_X_DIP + (BANNER_W_DIP - card_w)
            }
        }
    };
    let safe_dx = if dx_dip.is_finite() { dx_dip } else { 0.0 };
    let left = if safe_dx.abs() < 0.01 {
        snap_dip_to_physical_px(base_left, dpi)
    } else {
        base_left + safe_dx
    };
    (left, left + card_w)
}

fn card_rect_at(top: f32, card_w: f32, card_h: f32, left: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right: left + card_w,
        bottom: top + card_h,
    }
}

/// Shared frosted glass fill + ink colors for Glass Banners, delegated directly to
/// `glass_gfx::floating_card_palette` so every GlassShell surface speaks one design system.
pub fn banner_surface_and_ink(
    tokens: &DesignTokens,
) -> (D2D1_COLOR_F, D2D1_COLOR_F, D2D1_COLOR_F, D2D1_COLOR_F) {
    let pal = floating_card_palette(tokens);
    (pal.fill, pal.title_ink, pal.secondary_ink, pal.meta_ink)
}

fn localized_now_label(lang: UiLang) -> &'static str {
    match lang {
        UiLang::Ru | UiLang::Uk => "сейчас",
        UiLang::De => "jetzt",
        UiLang::Fr => "maint.",
        UiLang::Es => "ahora",
        UiLang::It => "ora",
        UiLang::Pt | UiLang::PtBr => "agora",
        UiLang::ZhCn | UiLang::ZhTw => "刚刚",
        UiLang::Ja => "今",
        UiLang::Ko => "지금",
        UiLang::Ar => "الآن",
        UiLang::Tr => "şimdi",
        UiLang::Pl => "teraz",
        UiLang::Nl => "nu",
        _ => "now",
    }
}

/// Converts unpremultiplied RGBA8 pixels to premultiplied BGRA8 for `GfxSurface::create_icon_bitmap`.
fn rgba_to_bgra_premul(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || w > 96 || h > 96 {
        return None;
    }
    let expected = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
    if rgba.len() < expected {
        return None;
    }
    let mut out = Vec::with_capacity(expected);
    for px in rgba[..expected].as_chunks::<4>().0 {
        let a = px[3] as u32;
        let r = (px[0] as u32 * a + 127) / 255;
        let g = (px[1] as u32 * a + 127) / 255;
        let b = (px[2] as u32 * a + 127) / 255;
        out.push(b as u8);
        out.push(g as u8);
        out.push(r as u8);
        out.push(px[3]);
    }
    Some(out)
}

/// Pure anchor resolver mirroring horizontal corners cleanly in RTL for ALL 5 banner positions.
pub fn compute_banner_anchor(
    position: NotificationBannerPosition,
    rtl: bool,
    work: RECT,
    margin_px: i32,
    extra_top_px: i32,
    dock_offset_px: i32,
) -> (i32, i32, PopupAlignX, PopupAlignY) {
    let top_y = work.top + margin_px + extra_top_px;
    let bot_y = work.bottom - margin_px - dock_offset_px;
    match position {
        NotificationBannerPosition::TopRight => {
            if rtl {
                (
                    work.left + margin_px,
                    top_y,
                    PopupAlignX::AlignLeftToAnchor,
                    PopupAlignY::BelowAnchor,
                )
            } else {
                (
                    work.right - margin_px,
                    top_y,
                    PopupAlignX::AlignRightToAnchor,
                    PopupAlignY::BelowAnchor,
                )
            }
        }
        NotificationBannerPosition::TopCenter => (
            (work.left + work.right) / 2,
            top_y,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::BelowAnchor,
        ),
        NotificationBannerPosition::BottomRight => {
            if rtl {
                (
                    work.left + margin_px,
                    bot_y,
                    PopupAlignX::AlignLeftToAnchor,
                    PopupAlignY::AboveAnchor,
                )
            } else {
                (
                    work.right - margin_px,
                    bot_y,
                    PopupAlignX::AlignRightToAnchor,
                    PopupAlignY::AboveAnchor,
                )
            }
        }
        NotificationBannerPosition::BottomLeft => {
            if rtl {
                (
                    work.right - margin_px,
                    bot_y,
                    PopupAlignX::AlignRightToAnchor,
                    PopupAlignY::AboveAnchor,
                )
            } else {
                (
                    work.left + margin_px,
                    bot_y,
                    PopupAlignX::AlignLeftToAnchor,
                    PopupAlignY::AboveAnchor,
                )
            }
        }
        NotificationBannerPosition::BottomCenter => (
            (work.left + work.right) / 2,
            bot_y,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::AboveAnchor,
        ),
    }
}

fn rects_overlap(a: RECT, b: RECT) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

fn avoid_banner_obstacles(
    mut y_px: i32,
    x_px: i32,
    w_px: i32,
    h_px: i32,
    work: RECT,
    margin_px: i32,
    is_bottom: bool,
    obstacles: &[RECT],
) -> i32 {
    let gap = margin_px.clamp(6, 16);
    for _ in 0..3 {
        let mine = RECT {
            left: x_px,
            top: y_px,
            right: x_px + w_px,
            bottom: y_px + h_px,
        };
        let mut shifted = false;
        for obs in obstacles {
            if rects_overlap(mine, *obs) {
                let next_y = if is_bottom {
                    obs.top - gap - h_px
                } else {
                    obs.bottom + gap
                };
                let clamped = next_y.clamp(
                    work.top + margin_px,
                    (work.bottom - margin_px - h_px).max(work.top + margin_px),
                );
                if clamped != y_px {
                    y_px = clamped;
                    shifted = true;
                }
            }
        }
        if !shifted {
            break;
        }
    }
    y_px
}

fn app_badge_color(
    app_name: &str,
    category: NotificationCategory,
    tokens: &DesignTokens,
) -> (D2D1_COLOR_F, D2D1_COLOR_F) {
    let l = app_name.to_ascii_lowercase();
    let tone = if l.contains("whatsapp") || l.contains("spotify") || l.contains("xbox") {
        SemanticBadgeTone::Success
    } else if l.contains("gmail") || l.contains("youtube") || l.contains("error") {
        SemanticBadgeTone::Destructive
    } else if l.contains("reminder") || l.contains("alarm") || l.contains("clock") {
        SemanticBadgeTone::Amber
    } else {
        match category {
            NotificationCategory::Messenger | NotificationCategory::BrowserWebApp => {
                SemanticBadgeTone::Accent
            }
            NotificationCategory::MediaPlayer => SemanticBadgeTone::Success,
            NotificationCategory::ReminderCalendar => SemanticBadgeTone::Amber,
            NotificationCategory::GamingLauncher
            | NotificationCategory::SystemUtility
            | NotificationCategory::General => SemanticBadgeTone::Accent,
        }
    };
    semantic_icon_badge_colors(tone, tokens)
}

fn point_in(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn close_rect(card: D2D_RECT_F, rtl: bool) -> D2D_RECT_F {
    let sz = 20.0;
    let cx = if rtl {
        card.left + 8.0 + sz * 0.5
    } else {
        card.right - 8.0 - sz * 0.5
    };
    let cy = card.top + 8.0 + sz * 0.5;
    D2D_RECT_F {
        left: cx - sz * 0.5,
        top: cy - sz * 0.5,
        right: cx + sz * 0.5,
        bottom: cy + sz * 0.5,
    }
}

fn close_hit_circle(card: D2D_RECT_F, rtl: bool, x: f32, y: f32) -> bool {
    let cr = close_rect(card, rtl);
    let cx = (cr.left + cr.right) * 0.5;
    let cy = (cr.top + cr.bottom) * 0.5;
    let dx = x - cx;
    let dy = y - cy;
    dx * dx + dy * dy <= 13.0 * 13.0
}

fn offer_button_rects(
    card: D2D_RECT_F,
    has_later: bool,
    rtl: bool,
    tokens: &DesignTokens,
) -> (D2D_RECT_F, D2D_RECT_F, D2D_RECT_F) {
    let pad = tokens.space.md + 2.0;
    let btn_h = (tokens.metrics.button_height - 4.0).clamp(26.0, 32.0);
    let btn_y = card.bottom - pad - btn_h;
    let primary_w = 104.0;
    let later_w = if has_later { 82.0 } else { 0.0 };
    let gap = tokens.space.sm;
    let (primary, later) = if rtl {
        let p = D2D_RECT_F {
            left: card.left + pad,
            top: btn_y,
            right: card.left + pad + primary_w,
            bottom: btn_y + btn_h,
        };
        let l = D2D_RECT_F {
            left: p.right + gap,
            top: btn_y,
            right: p.right + gap + later_w,
            bottom: btn_y + btn_h,
        };
        (p, l)
    } else {
        let p = D2D_RECT_F {
            left: card.right - pad - primary_w,
            top: btn_y,
            right: card.right - pad,
            bottom: btn_y + btn_h,
        };
        let l = D2D_RECT_F {
            left: p.left - gap - later_w,
            top: btn_y,
            right: p.left - gap,
            bottom: btn_y + btn_h,
        };
        (p, l)
    };
    (primary, later, close_rect(card, rtl))
}

fn advance_item_timers(items: &mut VecDeque<BannerItem>, now: Instant, paused: bool) {
    for it in items.iter_mut() {
        let elapsed = now.saturating_duration_since(it.last_tick);
        it.last_tick = now;
        if !paused && it.motion.state != CardLifecycleState::Exiting {
            it.remaining = it.remaining.saturating_sub(elapsed);
        }
    }
}

fn advance_all_timers(st: &mut BannerHost, now: Instant, paused: bool) {
    if let Some(ref mut o) = st.pinned_offer {
        let el = now.saturating_duration_since(o.last_tick);
        o.last_tick = now;
        if !paused && o.motion.state != CardLifecycleState::Exiting {
            o.remaining = o.remaining.saturating_sub(el);
        }
    }
    if let Some(ref mut s) = st.status_slot {
        let el = now.saturating_duration_since(s.last_tick);
        s.last_tick = now;
        if !paused && s.motion.state != CardLifecycleState::Exiting {
            s.remaining = s.remaining.saturating_sub(el);
        }
    }
    advance_item_timers(&mut st.items, now, paused);
}

fn apply_leave_grace(items: &mut VecDeque<BannerItem>, now: Instant) {
    for it in items.iter_mut() {
        it.last_tick = now;
        if it.motion.state != CardLifecycleState::Exiting && it.remaining < HOVER_LEAVE_GRACE {
            it.remaining = HOVER_LEAVE_GRACE;
        }
    }
}

fn apply_all_leave_grace(st: &mut BannerHost, now: Instant) {
    if let Some(ref mut o) = st.pinned_offer {
        o.last_tick = now;
        if o.motion.state != CardLifecycleState::Exiting && o.remaining < HOVER_LEAVE_GRACE {
            o.remaining = HOVER_LEAVE_GRACE;
        }
    }
    if let Some(ref mut s) = st.status_slot {
        s.last_tick = now;
        if s.motion.state != CardLifecycleState::Exiting && s.remaining < HOVER_LEAVE_GRACE {
            s.remaining = HOVER_LEAVE_GRACE;
        }
    }
    apply_leave_grace(&mut st.items, now);
}

#[inline]
const fn is_bottom_position(pos: NotificationBannerPosition) -> bool {
    matches!(
        pos,
        NotificationBannerPosition::BottomRight
            | NotificationBannerPosition::BottomLeft
            | NotificationBannerPosition::BottomCenter
    )
}

/// Computes canonical per-card `top_dip` slot coordinates inside the fixed host canvas:
/// - `TopRight` / `TopCenter`: stack top-down starting at `SHADOW_PAD_TOP`.
/// - `BottomRight` / `BottomLeft` / `BottomCenter`: stack bottom-up anchored at `canvas_h_dip - SHADOW_PAD_BOT`
///   so cards hug the bottom edge (or dock clearance) instead of floating near screen center.
pub fn compute_slot_tops_dip(
    position: NotificationBannerPosition,
    canvas_h_dip: f32,
    heights_dip: &[f32],
) -> Vec<f32> {
    let mut out = Vec::with_capacity(heights_dip.len());
    if is_bottom_position(position) {
        let mut bottom_edge = (canvas_h_dip - SHADOW_PAD_BOT).max(SHADOW_PAD_TOP);
        for &h in heights_dip {
            let top = (bottom_edge - h).max(SHADOW_PAD_TOP);
            out.push(top);
            bottom_edge = (top - BANNER_GAP_DIP).max(SHADOW_PAD_TOP);
        }
    } else {
        let mut y = SHADOW_PAD_TOP;
        for &h in heights_dip {
            out.push(y);
            y += h + BANNER_GAP_DIP;
        }
    }
    out
}

/// Computes the initial spawn `slot_y_dip` for a newly added card given the height of
/// higher-priority live cards already occupying slots ahead of it.
fn initial_slot_y_dip(
    position: NotificationBannerPosition,
    canvas_h_dip: f32,
    preceding_h_dip: f32,
    card_h_dip: f32,
) -> f32 {
    if is_bottom_position(position) {
        (canvas_h_dip - SHADOW_PAD_BOT - preceding_h_dip - card_h_dip).max(SHADOW_PAD_TOP)
    } else {
        SHADOW_PAD_TOP + preceding_h_dip
    }
}

/// Computes the occupied vertical stack height in DIPs across all non-exiting cards.
fn occupied_stack_height_dip(st: &BannerHost) -> f32 {
    let ch = card_h_dip(&st.tokens);
    let mut total = 0.0_f32;
    let mut count = 0usize;
    let mut add = |h: f32| {
        if count > 0 {
            total += BANNER_GAP_DIP;
        }
        total += h;
        count += 1;
    };
    if let Some(ref o) = st.pinned_offer {
        if o.motion.state != CardLifecycleState::Exiting {
            add(o.height_dip);
        }
    }
    if let Some(ref s) = st.status_slot {
        if s.motion.state != CardLifecycleState::Exiting {
            add(s.height_dip);
        }
    }
    let mut live_app = 0usize;
    for it in &st.items {
        if it.motion.state != CardLifecycleState::Exiting && live_app < MAX_VISIBLE_BANNERS {
            add(ch);
            live_app += 1;
        }
    }
    total.max(STATUS_LAYOUT_H_DIP)
}

/// Recomputes smooth vertical slot targets for all live cards (top-down for `Top*`,
/// bottom-up for `Bottom*`) and arms the 150 ms reflow click-arm grace when a slot moves.
fn reflow_slot_targets_ex(st: &mut BannerHost, now: Instant, snap_immediately: bool) {
    let reduced = !st.tokens.motion.enabled || snap_immediately;
    let ch = card_h_dip(&st.tokens);
    let mut heights = Vec::with_capacity(MAX_CARD_POOL);
    let has_offer = st
        .pinned_offer
        .as_ref()
        .is_some_and(|o| o.motion.state != CardLifecycleState::Exiting);
    if has_offer {
        if let Some(ref o) = st.pinned_offer {
            heights.push(o.height_dip);
        }
    }
    let has_status = st
        .status_slot
        .as_ref()
        .is_some_and(|s| s.motion.state != CardLifecycleState::Exiting);
    if has_status {
        if let Some(ref s) = st.status_slot {
            heights.push(s.height_dip);
        }
    }
    let mut live_app_indices = Vec::with_capacity(MAX_VISIBLE_BANNERS);
    for (i, it) in st.items.iter().enumerate() {
        if it.motion.state != CardLifecycleState::Exiting
            && live_app_indices.len() < MAX_VISIBLE_BANNERS
        {
            heights.push(ch);
            live_app_indices.push(i);
        }
    }
    let slots = compute_slot_tops_dip(st.position, st.h_dip, &heights);
    let mut cursor = 0usize;

    if has_offer {
        if let Some(ref mut offer) = st.pinned_offer {
            if let Some(&y) = slots.get(cursor) {
                if offer.motion.set_slot_y(y, reduced) {
                    offer.click_armed_at = offer.click_armed_at.max(now + CLICK_ARM_GRACE);
                }
            }
            cursor += 1;
        }
    }

    if has_status {
        if let Some(ref mut status) = st.status_slot {
            if let Some(&y) = slots.get(cursor) {
                if status.motion.set_slot_y(y, reduced) {
                    status.click_armed_at = status.click_armed_at.max(now + CLICK_ARM_GRACE);
                }
            }
            cursor += 1;
        }
    }

    for idx in live_app_indices {
        if let Some(it) = st.items.get_mut(idx) {
            if let Some(&y) = slots.get(cursor) {
                if it.motion.set_slot_y(y, reduced) {
                    it.click_armed_at = it.click_armed_at.max(now + CLICK_ARM_GRACE);
                }
            }
            cursor += 1;
        }
    }
}

fn reflow_slot_targets(st: &mut BannerHost, now: Instant) {
    reflow_slot_targets_ex(st, now, false);
}

fn has_any_card(st: &BannerHost) -> bool {
    st.pinned_offer.is_some() || st.status_slot.is_some() || !st.items.is_empty()
}

fn has_any_animating_card(st: &BannerHost) -> bool {
    if let Some(ref o) = st.pinned_offer {
        if o.motion.is_animating() {
            return true;
        }
    }
    if let Some(ref s) = st.status_slot {
        if s.motion.is_animating()
            || !s.width_s.is_settled()
            || (s.has_level_bar && !s.level_s.is_settled())
        {
            return true;
        }
    }
    st.items.iter().any(|it| it.motion.is_animating())
}

fn arm_frame_clock(st: &mut BannerHost) {
    if has_any_card(st) && !st.fullscreen_hidden && !st.session_locked {
        st.frame_clock.arm(Instant::now());
        wake_overlay_frame_clock();
    }
}

fn release_pool_slot(pool: &mut [PooledCardSlot], idx_opt: &mut Option<usize>) {
    if let Some(idx) = idx_opt.take() {
        if let Some(slot) = pool.get_mut(idx) {
            slot.layer.hide();
            slot.in_use = false;
        }
    }
}

fn acquire_or_resize_pool_slot(
    hwnd: HWND,
    pool: &mut Vec<PooledCardSlot>,
    existing_idx: Option<usize>,
    w_px: u32,
    h_px: u32,
    dpi: f32,
    blur_sigma: f32,
) -> Option<usize> {
    let w = w_px.max(16);
    let h = h_px.max(16);
    let sigma = if blur_sigma.is_finite() && blur_sigma > 0.5 {
        blur_sigma
    } else {
        36.0
    };

    if let Some(idx) = existing_idx {
        if let Some(slot) = pool.get_mut(idx) {
            if slot.surface.is_device_lost() {
                let (surface, layer) =
                    GfxSurface::new_for_card_layer(hwnd, w, h, dpi, sigma).ok()?;
                slot.surface = surface;
                slot.layer = layer;
                slot.w_px = w;
                slot.h_px = h;
                slot.dpi = dpi;
                slot.in_use = true;
                return Some(idx);
            }
            if slot.w_px != w || slot.h_px != h || (slot.dpi - dpi).abs() > 0.5 {
                if slot.surface.resize(w, h, dpi).is_err() {
                    let (surface, layer) =
                        GfxSurface::new_for_card_layer(hwnd, w, h, dpi, sigma).ok()?;
                    slot.surface = surface;
                    slot.layer = layer;
                }
                slot.w_px = w;
                slot.h_px = h;
                slot.dpi = dpi;
            }
            slot.in_use = true;
            return Some(idx);
        }
    }

    // Reuse a free warm slot from the bounded pool (`<= MAX_CARD_POOL`).
    if let Some(free_idx) = pool.iter().position(|s| !s.in_use) {
        let slot = &mut pool[free_idx];
        let needs_recreate = slot.surface.is_device_lost()
            || ((slot.w_px != w || slot.h_px != h || (slot.dpi - dpi).abs() > 0.5)
                && slot.surface.resize(w, h, dpi).is_err());
        if needs_recreate {
            let (surface, layer) = GfxSurface::new_for_card_layer(hwnd, w, h, dpi, sigma).ok()?;
            slot.surface = surface;
            slot.layer = layer;
        }
        slot.w_px = w;
        slot.h_px = h;
        slot.dpi = dpi;
        slot.in_use = true;
        return Some(free_idx);
    }

    if pool.len() >= MAX_CARD_POOL {
        return None;
    }
    let (surface, layer) = GfxSurface::new_for_card_layer(hwnd, w, h, dpi, sigma).ok()?;
    pool.push(PooledCardSlot {
        surface,
        layer,
        w_px: w,
        h_px: h,
        dpi,
        in_use: true,
    });
    Some(pool.len() - 1)
}

/// Computes the maximum number of simultaneously visible app notification cards for the
/// current banner position. Centered positions (`TopCenter`/`BottomCenter`) stay tighter so
/// banners never form a tall wall covering active content in the middle of the screen.
fn max_visible_app_banners(
    position: NotificationBannerPosition,
    has_active_status_or_offer: bool,
) -> usize {
    match position {
        NotificationBannerPosition::TopCenter | NotificationBannerPosition::BottomCenter => {
            if has_active_status_or_offer {
                1
            } else {
                2
            }
        }
        NotificationBannerPosition::TopRight
        | NotificationBannerPosition::BottomRight
        | NotificationBannerPosition::BottomLeft => MAX_VISIBLE_BANNERS,
    }
}

/// Returns `true` when an app/OS banner describes AC/battery/power-mode transitions that are
/// superseded by GlassShell's own authoritative `StatusEventKind::Power` pill.
fn is_power_state_app_banner(category: NotificationCategory, title: &str, body: &str) -> bool {
    if !matches!(
        category,
        NotificationCategory::SystemUtility | NotificationCategory::General
    ) {
        return false;
    }
    let combined = format!("{} {}", title, body).to_ascii_lowercase();
    [
        "battery power",
        "on battery",
        "ac plugged",
        "plugged in",
        "charging",
        "power mode",
        "system mode",
        "живлення",
        "батаре",
        "питан",
    ]
    .iter()
    .any(|kw| combined.contains(kw))
}

/// Pure bounded anti-spam enqueue/coalesce logic for Channel 2 App & OS notifications.
///
/// Coalesces same-app alerts in place (suppressing bogus `+N` counters for state-replacement
/// utilities and exact duplicates), bounds visible items to `max_visible`, and caps
/// `pending_queue` to `MAX_PENDING_QUEUE` using drop-oldest flood protection.
#[allow(clippy::too_many_arguments)]
fn push_or_coalesce_app_banner_with_limit(
    items: &mut VecDeque<BannerItem>,
    pending_queue: &mut VecDeque<PendingAppBanner>,
    next_generation: &mut u64,
    id: u32,
    app_name: &str,
    aumid: &str,
    launch_arg: Option<&str>,
    category: NotificationCategory,
    title: &str,
    body: &str,
    thumbnail_rgba: Option<(u32, u32, Vec<u8>)>,
    start_y_dip: f32,
    axis: AnchorSlideAxis,
    reduced_motion: bool,
    now: Instant,
    max_visible: usize,
) -> bool {
    let clean_title = title.trim();
    let clean_body = body.trim();
    let clean_app = app_name.trim();
    if !validate_card_payload(clean_title, clean_body, false)
        && !validate_card_payload(clean_app, "", false)
    {
        DROPPED_INVALID_CARDS.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    let dwell = Duration::from_millis(category_dwell_ms(category));
    let clean_aumid = aumid.trim();
    let is_state_replacement = matches!(
        category,
        NotificationCategory::SystemUtility | NotificationCategory::MediaPlayer
    );

    // 1. Coalesce into an already-visible card for the same app/AUMID cleanly in place.
    if let Some(existing) = items.iter_mut().find(|it| {
        it.motion.state != CardLifecycleState::Exiting
            && ((!clean_app.is_empty() && it.app_name.eq_ignore_ascii_case(clean_app))
                || (!clean_aumid.is_empty() && it.aumid.eq_ignore_ascii_case(clean_aumid)))
    }) {
        let exact_dup = existing.title.eq_ignore_ascii_case(clean_title)
            && existing.body.eq_ignore_ascii_case(clean_body);
        *next_generation = next_generation.saturating_add(1).max(1);
        existing.generation = *next_generation;
        existing.id = id;
        existing.aumid = aumid.to_string();
        existing.launch_arg = launch_arg.map(|s| s.to_string());
        existing.title = clean_title.to_string();
        existing.body = clean_body.to_string();
        if let Some(th) = thumbnail_rgba {
            existing.thumbnail_rgba = Some(th);
            existing.thumbnail_bmp = None;
        }
        // Only increment `+N` unread counter for additive alerts (chats/mail/general), never for
        // exact duplicates or state-replacement utilities (e.g. PredatorSense AC/Battery switches).
        if !exact_dup && !is_state_replacement {
            existing.stack_count = existing.stack_count.saturating_add(1);
        }
        existing.remaining = dwell;
        existing.last_tick = now;
        existing.dirty = true;
        existing.motion.trigger_replace_pulse(reduced_motion);
        return true;
    }

    // 2. If visible stack is at capacity (`max_visible`), enqueue into bounded `pending_queue`.
    let cap = max_visible.clamp(1, MAX_VISIBLE_BANNERS);
    let live_visible = items
        .iter()
        .filter(|it| it.motion.state != CardLifecycleState::Exiting)
        .count();
    if live_visible >= cap {
        if let Some(q_existing) = pending_queue.iter_mut().find(|q| {
            (!clean_app.is_empty() && q.app_name.eq_ignore_ascii_case(clean_app))
                || (!clean_aumid.is_empty() && q.aumid.eq_ignore_ascii_case(clean_aumid))
        }) {
            let exact_dup = q_existing.title.eq_ignore_ascii_case(clean_title)
                && q_existing.body.eq_ignore_ascii_case(clean_body);
            q_existing.id = id;
            q_existing.aumid = aumid.to_string();
            q_existing.launch_arg = launch_arg.map(|s| s.to_string());
            q_existing.title = clean_title.to_string();
            q_existing.body = clean_body.to_string();
            if thumbnail_rgba.is_some() {
                q_existing.thumbnail_rgba = thumbnail_rgba;
            }
            if !exact_dup && !is_state_replacement {
                q_existing.stack_count = q_existing.stack_count.saturating_add(1);
            }
            return true;
        }
        while pending_queue.len() >= MAX_PENDING_QUEUE {
            // Drop-oldest flood protection.
            pending_queue.pop_front();
        }
        pending_queue.push_back(PendingAppBanner {
            id,
            app_name: clean_app.to_string(),
            aumid: aumid.to_string(),
            launch_arg: launch_arg.map(|s| s.to_string()),
            category,
            title: clean_title.to_string(),
            body: clean_body.to_string(),
            thumbnail_rgba,
            stack_count: 1,
        });
        return true;
    }

    // 3. Push directly into the visible stack in `Preparing` state until first painted frame succeeds.
    *next_generation = next_generation.saturating_add(1).max(1);
    items.push_front(BannerItem {
        generation: *next_generation,
        id,
        app_name: clean_app.to_string(),
        aumid: aumid.to_string(),
        launch_arg: launch_arg.map(|s| s.to_string()),
        category,
        title: clean_title.to_string(),
        body: clean_body.to_string(),
        thumbnail_rgba,
        thumbnail_bmp: None,
        remaining: dwell,
        last_tick: now,
        click_armed_at: now + CLICK_ARM_GRACE,
        motion: CardMotion::new_preparing(start_y_dip, axis, reduced_motion),
        pool_idx: None,
        painted_ready: false,
        dirty: true,
        stack_count: 1,
    });
    true
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn push_or_coalesce_app_banner(
    items: &mut VecDeque<BannerItem>,
    pending_queue: &mut VecDeque<PendingAppBanner>,
    next_generation: &mut u64,
    id: u32,
    app_name: &str,
    aumid: &str,
    launch_arg: Option<&str>,
    category: NotificationCategory,
    title: &str,
    body: &str,
    thumbnail_rgba: Option<(u32, u32, Vec<u8>)>,
    start_y_dip: f32,
    axis: AnchorSlideAxis,
    reduced_motion: bool,
    now: Instant,
) -> bool {
    push_or_coalesce_app_banner_with_limit(
        items,
        pending_queue,
        next_generation,
        id,
        app_name,
        aumid,
        launch_arg,
        category,
        title,
        body,
        thumbnail_rgba,
        start_y_dip,
        axis,
        reduced_motion,
        now,
        MAX_VISIBLE_BANNERS,
    )
}

fn promote_pending_if_space(st: &mut BannerHost, now: Instant) -> bool {
    let reduced = !st.tokens.motion.enabled;
    let axis = anchor_slide_axis(st.position, st.rtl);
    let has_top_card = st
        .pinned_offer
        .as_ref()
        .is_some_and(|o| o.motion.state != CardLifecycleState::Exiting)
        || st
            .status_slot
            .as_ref()
            .is_some_and(|s| s.motion.state != CardLifecycleState::Exiting);
    let cap = max_visible_app_banners(st.position, has_top_card);
    let mut promoted = false;
    while !st.pending_queue.is_empty() {
        let live_visible = st
            .items
            .iter()
            .filter(|it| it.motion.state != CardLifecycleState::Exiting)
            .count();
        if live_visible >= cap {
            break;
        }
        let Some(next) = st.pending_queue.pop_front() else {
            break;
        };
        let dwell = Duration::from_millis(category_dwell_ms(next.category));
        let gen = next_gen(st);
        let mut preceding = 0.0_f32;
        if let Some(ref o) = st.pinned_offer {
            if o.motion.state != CardLifecycleState::Exiting {
                preceding += o.height_dip + BANNER_GAP_DIP;
            }
        }
        if let Some(ref s) = st.status_slot {
            if s.motion.state != CardLifecycleState::Exiting {
                preceding += s.height_dip + BANNER_GAP_DIP;
            }
        }
        let ch = card_h_dip(&st.tokens);
        let start_y = initial_slot_y_dip(st.position, st.h_dip, preceding, ch);
        st.items.push_back(BannerItem {
            generation: gen,
            id: next.id,
            app_name: next.app_name,
            aumid: next.aumid,
            launch_arg: next.launch_arg,
            category: next.category,
            title: next.title,
            body: next.body,
            thumbnail_rgba: next.thumbnail_rgba,
            thumbnail_bmp: None,
            remaining: dwell,
            last_tick: now,
            click_armed_at: now + CLICK_ARM_GRACE,
            motion: CardMotion::new_preparing(start_y, axis, reduced),
            pool_idx: None,
            painted_ready: false,
            dirty: true,
            stack_count: next.stack_count,
        });
        promoted = true;
    }
    promoted
}

fn schedule_next_expiry_timer(st: &BannerHost) {
    // SAFETY: `st.hwnd` is an owned UI-thread window.
    unsafe {
        if st.fullscreen_hidden
            || st.session_locked
            || !has_any_card(st)
            || st.stack_hovered
            || st.capture.is_some()
        {
            let _ = KillTimer(st.hwnd, TIMER_BANNER_TICK);
            return;
        }
        let mut earliest: Option<Duration> = None;
        let mut consider = |rem: Duration| {
            earliest = Some(match earliest {
                Some(cur) => cur.min(rem),
                None => rem,
            });
        };
        if let Some(ref o) = st.pinned_offer {
            if o.motion.state != CardLifecycleState::Exiting {
                consider(o.remaining);
            }
        }
        if let Some(ref s) = st.status_slot {
            if s.motion.state != CardLifecycleState::Exiting {
                consider(s.remaining);
            }
        }
        for it in &st.items {
            if it.motion.state != CardLifecycleState::Exiting {
                consider(it.remaining);
            }
        }
        if let Some(rem) = earliest {
            let ms = (rem.as_millis() as u32).clamp(40, 30_000);
            let _ = SetTimer(st.hwnd, TIMER_BANNER_TICK, ms, None);
        } else {
            let _ = KillTimer(st.hwnd, TIMER_BANNER_TICK);
        }
    }
}

fn draw_frosted_banner_shell(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    radius: f32,
    pal: &FloatingCardPalette,
    tokens: &DesignTokens,
    hover_t: f32,
) {
    let h = rect.bottom - rect.top;
    let r = radius.clamp(0.0, (h * 0.5).max(0.0));
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: r,
        radiusY: r,
    };
    let ctx = &surface.d2d_ctx;
    // SAFETY: Active D2D draw session inside `begin_frame_guard`.
    unsafe {
        if !tokens.effects.high_contrast {
            let sh_mult = if tokens.dark { 0.65 } else { 0.40 };
            let sh_a = (tokens.effects.shadow_opacity * sh_mult).clamp(0.0, 0.36);
            let reach = glass_gfx::theme::ShadowReach {
                side: 0.5,
                top: 1.4,
                bottom: 3.0,
            };
            glass_gfx::theme::draw_ambient_shadow(surface, rect, r, reach, sh_a, tokens);
        }
        if let Ok(fb) = surface.get_or_create_brush(pal.fill) {
            ctx.FillRoundedRectangle(&rr, &fb);
        }
        if hover_t > 0.01 && !tokens.effects.high_contrast {
            if let Ok(hb) = surface.get_or_create_brush(color_with_alpha(pal.hover_sheen, hover_t))
            {
                ctx.FillRoundedRectangle(&rr, &hb);
            }
        }
    }
    draw_specular_rim(surface, rect, r, tokens, 1.0);
    if hover_t > 0.01 {
        let border_col = if tokens.effects.high_contrast {
            pal.hover_border
        } else {
            color_with_alpha(pal.hover_border, hover_t)
        };
        if let Ok(bb) = surface.get_or_create_brush(border_col) {
            // SAFETY: Active D2D draw session inside `begin_frame_guard`.
            unsafe {
                ctx.DrawRoundedRectangle(&rr, &bb, 1.15, None);
            }
        }
    }
}

fn draw_status_kind_icon(
    surface: &GfxSurface,
    kind: StatusEventKind,
    cx: f32,
    cy: f32,
    size: f32,
    color: D2D1_COLOR_F,
    title_hint: &str,
    level_muted: bool,
) {
    match kind {
        StatusEventKind::Bluetooth => {
            let l = title_hint.to_ascii_lowercase();
            if glass_win_shell::dongle_mice()
                .iter()
                .any(|m| m.name == title_hint)
            {
                let _ = draw_vec_mouse(surface, cx, cy, size, color);
            } else if (l.contains("airpods") && !l.contains("max")) || l.contains("buds") {
                let _ = draw_vec_earbuds(surface, cx, cy, size, color);
            } else if l.contains("airpods")
                || l.contains("headphone")
                || l.contains("earbud")
                || l.contains("headset")
                || l.contains("wh-")
                || l.contains("wf-")
            {
                let _ = draw_vec_headphones(surface, cx, cy, size, color);
            } else {
                let _ = draw_vec_bluetooth(surface, cx, cy, size, color);
            }
        }
        StatusEventKind::Power => {
            let l = title_hint.to_ascii_lowercase();
            if l.contains("energy")
                || l.contains("saver")
                || l.contains("енерго")
                || l.contains("энерго")
            {
                let _ = draw_vec_leaf(surface, cx, cy, size, color);
            } else {
                let _ = draw_vec_bolt(surface, cx, cy, size, color);
            }
        }
        StatusEventKind::Volume => {
            let l = title_hint.to_ascii_lowercase();
            let muted = level_muted
                || l.contains("mute")
                || l.contains("0%")
                || l.contains("вимкн")
                || l.contains("без звук")
                || l.contains("выкл");
            let _ = draw_vec_speaker(surface, cx, cy, size, color, muted);
        }
        StatusEventKind::Brightness => {
            let _ = draw_vec_sun(surface, cx, cy, size, color);
        }
        StatusEventKind::CapsLock | StatusEventKind::Layout => {
            let _ = draw_vec_keyboard(surface, cx, cy, size, color);
        }
        StatusEventKind::Network => {
            let _ = draw_vec_wifi(surface, cx, cy, size, color);
        }
        StatusEventKind::Timer => {
            let _ = draw_vec_timer(surface, cx, cy, size, color);
        }
        StatusEventKind::Clipboard => {
            let _ = draw_vec_copy(surface, cx, cy, size, color);
        }
        StatusEventKind::WindowAction | StatusEventKind::System => {
            let _ = draw_vec_glass_emblem(surface, cx, cy, size, color);
        }
    }
}

fn draw_close_pill(
    surface: &GfxSurface,
    card: D2D_RECT_F,
    rtl: bool,
    hover_close: bool,
    tokens: &DesignTokens,
) {
    let cr = close_rect(card, rtl);
    let cx = (cr.left + cr.right) * 0.5;
    let cy = (cr.top + cr.bottom) * 0.5;
    let close_fill = if hover_close {
        tokens.control_pressed
    } else {
        tokens.surface_hover
    };
    // SAFETY: Active D2D draw session inside `begin_frame_guard`.
    unsafe {
        if let Ok(hb) = surface.get_or_create_brush(close_fill) {
            surface.d2d_ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: tokens.radii.control,
                    radiusY: tokens.radii.control,
                },
                &hb,
            );
        }
        if let Ok(rb) = surface.get_or_create_brush(tokens.border) {
            surface.d2d_ctx.DrawEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: tokens.radii.control,
                    radiusY: tokens.radii.control,
                },
                &rb,
                0.9,
                None,
            );
        }
    }
    let x_col = color_with_alpha(
        if hover_close {
            tokens.text
        } else {
            tokens.text_secondary
        },
        0.96,
    );
    let _ = draw_vec_close_x(surface, cx, cy, 10.0, x_col);
}

fn draw_offer_card_into(
    surface: &GfxSurface,
    r: D2D_RECT_F,
    offer: &ActionOfferItem,
    pal: &FloatingCardPalette,
    t: &DesignTokens,
    rtl: bool,
) {
    let pad_x = t.space.md + 2.0;
    let ctx = &surface.d2d_ctx;
    draw_frosted_banner_shell(
        surface,
        r,
        pal.card_radius,
        pal,
        t,
        offer.motion.hover_t.value,
    );

    let badge_sz = 34.0;
    let badge_x = if rtl {
        r.right - pad_x - badge_sz
    } else {
        r.left + pad_x
    };
    let badge_y = r.top + 14.0;
    let badge_r = D2D_RECT_F {
        left: badge_x,
        top: badge_y,
        right: badge_x + badge_sz,
        bottom: badge_y + badge_sz,
    };
    let (badge_bg, badge_ink) = semantic_icon_badge_colors(SemanticBadgeTone::Accent, t);
    // SAFETY: Active D2D draw session inside `begin_frame_guard`.
    unsafe {
        if let Ok(bb) = surface.get_or_create_brush(badge_bg) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: badge_r,
                    radiusX: pal.badge_radius_card,
                    radiusY: pal.badge_radius_card,
                },
                &bb,
            );
        }
    }
    let _ = draw_vec_glass_emblem(
        surface,
        badge_x + badge_sz * 0.5,
        badge_y + badge_sz * 0.5,
        18.0,
        badge_ink,
    );

    let text_left = if rtl {
        r.left + pad_x + 26.0
    } else {
        badge_x + badge_sz + t.space.md
    };
    let text_right = if rtl {
        badge_x - t.space.md
    } else {
        r.right - pad_x - 26.0
    };
    if let (Ok(tf), Ok(tb)) = (
        surface.create_font_ex(
            t.typography.body,
            FontWeight::SemiBold,
            TextAlign::Leading,
            rtl,
        ),
        surface.get_or_create_brush(pal.title_ink),
    ) {
        let tr = D2D_RECT_F {
            left: text_left,
            top: r.top + 13.0,
            right: text_right.max(text_left + 12.0),
            bottom: r.top + 33.0,
        };
        surface.draw_text_wrapped_ellipsis(&offer.title, &tf, tr, &tb);
    }
    if !offer.subtitle.is_empty() {
        if let (Ok(bf), Ok(sb)) = (
            surface.create_font_ex(
                t.typography.secondary,
                FontWeight::Regular,
                TextAlign::Leading,
                rtl,
            ),
            surface.get_or_create_brush(pal.secondary_ink),
        ) {
            let sr = D2D_RECT_F {
                left: text_left,
                top: r.top + 34.0,
                right: text_right.max(text_left + 12.0),
                bottom: r.top + 56.0,
            };
            surface.draw_text_wrapped_ellipsis(&offer.subtitle, &bf, sr, &sb);
        }
    }

    let has_later = !offer.later_label.is_empty();
    let (btn_r, later_r, _) = offer_button_rects(r, has_later, rtl, t);
    if has_later {
        draw_button(
            surface,
            later_r,
            &offer.later_label,
            ButtonVariant::Secondary,
            ControlState {
                hovered: offer.hover_later,
                pressed: offer.pressed_later,
                ..ControlState::default()
            },
            t,
            1.0,
            rtl,
        );
    }
    draw_button(
        surface,
        btn_r,
        &offer.action_label,
        ButtonVariant::Primary,
        ControlState {
            hovered: offer.hover_btn,
            pressed: offer.pressed_btn,
            ..ControlState::default()
        },
        t,
        1.0,
        rtl,
    );
    draw_close_pill(surface, r, rtl, offer.hover_close, t);
}

fn draw_status_card_into(
    surface: &GfxSurface,
    r: D2D_RECT_F,
    status: &StatusBannerItem,
    pal: &FloatingCardPalette,
    t: &DesignTokens,
    rtl: bool,
    is_hov: bool,
) {
    let ctx = &surface.d2d_ctx;
    let h = r.bottom - r.top;
    let has_sub = !status.subtitle.is_empty() && !status.has_level_bar;
    let is_layout_pill =
        status.kind == StatusEventKind::Layout && !has_sub && !status.has_level_bar;
    let rad_s = if is_layout_pill {
        h * 0.5
    } else {
        pal.compact_radius.min(h * 0.5)
    };
    draw_frosted_banner_shell(
        surface,
        r,
        rad_s,
        pal,
        t,
        status.motion.hover_t.value * 0.65,
    );

    let badge_sz = if has_sub {
        STATUS_BADGE_TWOLINE_DIP
    } else if is_layout_pill {
        (h - 12.0).clamp(20.0, STATUS_BADGE_LAYOUT_DIP + 4.0)
    } else {
        STATUS_BADGE_COMPACT_DIP
    };
    // Concentric optical inset for sleek layout pill: `(h - badge_sz) * 0.5` matches top/bottom
    // and outer capsule radius (`outer_r - inset == inner_r`), giving textbook Liquid Glass balance.
    let pad_leading = if is_layout_pill {
        ((h - badge_sz) * 0.5).max(5.0)
    } else {
        t.space.md
    };
    let pad_trailing = t.space.md;
    let gap = if is_layout_pill { 7.5 } else { t.space.sm };
    let badge_rad = if has_sub {
        pal.badge_radius_card
    } else if is_layout_pill {
        badge_sz * 0.5
    } else {
        pal.badge_radius_compact
    };
    let badge_x = if rtl {
        r.right - pad_leading - badge_sz
    } else {
        r.left + pad_leading
    };
    let badge_cy = (r.top + r.bottom) * 0.5;
    let badge_y = badge_cy - badge_sz * 0.5;
    let badge_r = D2D_RECT_F {
        left: badge_x,
        top: badge_y,
        right: badge_x + badge_sz,
        bottom: badge_y + badge_sz,
    };
    let (badge_col, glyph_ink) = semantic_icon_badge_colors(status.tone, t);
    let badge_rr = D2D1_ROUNDED_RECT {
        rect: badge_r,
        radiusX: badge_rad,
        radiusY: badge_rad,
    };
    // SAFETY: Active D2D draw session inside `begin_frame_guard`.
    unsafe {
        if let Ok(bb) = surface.get_or_create_brush(badge_col) {
            ctx.FillRoundedRectangle(&badge_rr, &bb);
        }
        if matches!(status.tone, SemanticBadgeTone::Neutral) && !t.effects.high_contrast {
            let rim_col = color_with_alpha(t.border, if t.dark { 0.55 } else { 0.45 });
            if let Ok(rb) = surface.get_or_create_brush(rim_col) {
                ctx.DrawRoundedRectangle(&badge_rr, &rb, 0.75, None);
            }
        }
    }
    let icon_sz = if is_layout_pill {
        (badge_sz * 0.60).clamp(12.0, 15.0)
    } else {
        (badge_sz * 0.54).clamp(13.0, 17.5)
    };
    draw_status_kind_icon(
        surface,
        status.kind,
        badge_x + badge_sz * 0.5,
        badge_cy,
        icon_sz,
        glyph_ink,
        &status.title,
        status.level_muted,
    );

    let pad_x = pad_leading;

    if status.has_level_bar {
        let lvl = if status.level_muted {
            0.0
        } else {
            status.level_s.value.clamp(0.0, 1.0)
        };
        let pct = (status.level_s.target.clamp(0.0, 1.0) * 100.0).round() as u8;
        let pct_txt = if status.level_muted {
            if status.title.is_empty() || status.title.ends_with('%') {
                "0%".to_string()
            } else {
                status.title.clone()
            }
        } else {
            format!("{pct}%")
        };

        let track_y = badge_cy - LEVEL_BAR_H_DIP * 0.5;
        let (bar_left, bar_right, val_rect) = if rtl {
            let br = badge_x - gap;
            let bl = (br - LEVEL_BAR_W_DIP).max(r.left + pad_x + 36.0);
            let vr = D2D_RECT_F {
                left: r.left + pad_x,
                top: r.top + 6.0,
                right: (bl - gap).max(r.left + pad_x + 12.0),
                bottom: r.bottom - 6.0,
            };
            (bl, br, vr)
        } else {
            let bl = badge_x + badge_sz + gap;
            let br = (bl + LEVEL_BAR_W_DIP).min(r.right - pad_x - 36.0);
            let vr = D2D_RECT_F {
                left: br + gap,
                top: r.top + 6.0,
                right: (r.right - pad_x).max(br + gap + 12.0),
                bottom: r.bottom - 6.0,
            };
            (bl, br, vr)
        };

        let track_r = D2D_RECT_F {
            left: bar_left,
            top: track_y,
            right: bar_right.max(bar_left + 12.0),
            bottom: track_y + LEVEL_BAR_H_DIP,
        };
        let track_rad = LEVEL_BAR_H_DIP * 0.5;
        // SAFETY: Active D2D draw session inside `begin_frame_guard`.
        unsafe {
            if let Ok(tb) = surface.get_or_create_brush(pal.track_bg) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: track_r,
                        radiusX: track_rad,
                        radiusY: track_rad,
                    },
                    &tb,
                );
            }
            let fill_w = (track_r.right - track_r.left) * lvl;
            if fill_w >= 1.5 {
                let fill_r = if rtl {
                    D2D_RECT_F {
                        left: track_r.right - fill_w,
                        top: track_r.top,
                        right: track_r.right,
                        bottom: track_r.bottom,
                    }
                } else {
                    D2D_RECT_F {
                        left: track_r.left,
                        top: track_r.top,
                        right: track_r.left + fill_w,
                        bottom: track_r.bottom,
                    }
                };
                if let Ok(fb) = surface.get_or_create_brush(badge_col) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: fill_r,
                            radiusX: track_rad,
                            radiusY: track_rad,
                        },
                        &fb,
                    );
                }
            }
        }
        surface.draw_tabular_line(
            &pct_txt,
            t.typography.numeric,
            FontWeight::SemiBold,
            if rtl {
                TextAlign::Leading
            } else {
                TextAlign::Trailing
            },
            false,
            val_rect,
            pal.title_ink,
        );
        return;
    }

    let close_pad = if is_hov && (r.right - r.left) >= 132.0 {
        22.0
    } else {
        0.0
    };
    let text_left = if rtl {
        r.left + pad_trailing + close_pad
    } else {
        badge_x + badge_sz + gap
    };
    let text_right = if rtl {
        badge_x - gap
    } else {
        r.right - pad_trailing - close_pad
    };
    let cf = status.motion.content_fade.value.clamp(0.0, 1.0);
    let title_font = surface.create_font_ex(
        t.typography.body,
        FontWeight::SemiBold,
        TextAlign::Leading,
        rtl,
    );
    let body_font = surface.create_font_ex(
        t.typography.secondary,
        FontWeight::Regular,
        TextAlign::Leading,
        rtl,
    );

    if cf < 0.96 {
        if let Some(ref prev_t) = status.prev_title {
            let old_a = (1.0 - cf).clamp(0.0, 1.0);
            if old_a > 0.02 {
                let prev_has_sub = status
                    .prev_subtitle
                    .as_ref()
                    .map(|s| !s.is_empty())
                    .unwrap_or(false);
                if let (Ok(ref tf), Ok(tb)) = (
                    &title_font,
                    surface.get_or_create_brush(color_with_alpha(pal.title_ink, old_a)),
                ) {
                    if prev_has_sub {
                        let tr = D2D_RECT_F {
                            left: text_left,
                            top: (badge_cy - 17.5).max(r.top + 4.0),
                            right: text_right.max(text_left + 10.0),
                            bottom: badge_cy + 1.0,
                        };
                        surface.draw_text_single_line_centered_ellipsis(prev_t, tf, tr, &tb);
                    } else {
                        let tr = D2D_RECT_F {
                            left: text_left,
                            top: r.top,
                            right: text_right.max(text_left + 10.0),
                            bottom: r.bottom,
                        };
                        surface.draw_text_single_line_centered_ellipsis(prev_t, tf, tr, &tb);
                    }
                }
            }
        }
    }

    if let (Ok(ref tf), Ok(tb)) = (
        &title_font,
        surface.get_or_create_brush(color_with_alpha(pal.title_ink, cf)),
    ) {
        if has_sub {
            let tr = D2D_RECT_F {
                left: text_left,
                top: (badge_cy - 17.5).max(r.top + 4.0),
                right: text_right.max(text_left + 10.0),
                bottom: badge_cy + 1.0,
            };
            surface.draw_text_single_line_centered_ellipsis(&status.title, tf, tr, &tb);
        } else {
            let tr = D2D_RECT_F {
                left: text_left,
                top: r.top,
                right: text_right.max(text_left + 10.0),
                bottom: r.bottom,
            };
            surface.draw_text_single_line_centered_ellipsis(&status.title, tf, tr, &tb);
        }
    }
    if has_sub {
        if let (Ok(ref bf), Ok(sb)) = (
            &body_font,
            surface.get_or_create_brush(color_with_alpha(pal.secondary_ink, cf)),
        ) {
            let sr = D2D_RECT_F {
                left: text_left,
                top: badge_cy + 0.5,
                right: text_right.max(text_left + 10.0),
                bottom: (badge_cy + 17.5).min(r.bottom - 4.0),
            };
            surface.draw_text_single_line_centered_ellipsis(&status.subtitle, bf, sr, &sb);
        }
    }
    if is_hov && (r.right - r.left) >= 132.0 {
        draw_close_pill(surface, r, rtl, status.hover_close, t);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_app_card_into(
    surface: &GfxSurface,
    r: D2D_RECT_F,
    item: &mut BannerItem,
    pal: &FloatingCardPalette,
    t: &DesignTokens,
    rtl: bool,
    lang: UiLang,
    is_hov: bool,
    hover_close: bool,
) {
    if item.thumbnail_bmp.is_none() {
        if let Some((w, h, ref rgba)) = item.thumbnail_rgba {
            if let Some(bgra) = rgba_to_bgra_premul(w, h, rgba) {
                item.thumbnail_bmp = surface.create_icon_bitmap(w, h, &bgra).ok();
            }
        }
    }
    let ctx = &surface.d2d_ctx;
    let ts = t.text_scale.clamp(0.92, 1.25);
    let pad_x = t.space.md + 1.0;
    let pad_y = 10.0_f32;

    draw_frosted_banner_shell(
        surface,
        r,
        pal.card_radius,
        pal,
        t,
        item.motion.hover_t.value,
    );

    let badge_sz = BADGE_SIZE_DIP;
    let badge_x = if rtl {
        r.right - pad_x - badge_sz
    } else {
        r.left + pad_x
    };
    let badge_cy = (r.top + r.bottom) * 0.5;
    let badge_y = badge_cy - badge_sz * 0.5;
    let badge_r = D2D_RECT_F {
        left: badge_x,
        top: badge_y,
        right: badge_x + badge_sz,
        bottom: badge_y + badge_sz,
    };
    let badge_rr = D2D1_ROUNDED_RECT {
        rect: badge_r,
        radiusX: pal.badge_radius_card,
        radiusY: pal.badge_radius_card,
    };

    // SAFETY: Active D2D draw session inside `begin_frame_guard`.
    unsafe {
        if let Some(ref bmp) = item.thumbnail_bmp {
            ctx.DrawBitmap(
                &bmp.bitmap,
                Some(&badge_r),
                1.0,
                D2D1_INTERPOLATION_MODE_LINEAR,
                None,
                None,
            );
        } else {
            let (badge_col, badge_ink) = app_badge_color(&item.app_name, item.category, t);
            if let Ok(bb) = surface.get_or_create_brush(badge_col) {
                ctx.FillRoundedRectangle(&badge_rr, &bb);
            }
            let initial: String = item
                .app_name
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "G".to_string());
            if let (Ok(init_f), Ok(wb)) = (
                surface.create_font_ex(
                    glass_core::T_TITLE,
                    FontWeight::Bold,
                    TextAlign::Center,
                    false,
                ),
                surface.get_or_create_brush(badge_ink),
            ) {
                let iw: Vec<u16> = initial.encode_utf16().collect();
                ctx.DrawText(
                    &iw,
                    &init_f,
                    &badge_r,
                    &wb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }

    let close_pad = if is_hov { 24.0 } else { 0.0 };
    let ts_w = 34.0;
    let extra_pill_w = if item.stack_count > 1 { 28.0 } else { 0.0 };
    let text_gap = 10.0_f32;
    let text_left = if rtl {
        r.left + pad_x + close_pad + ts_w + extra_pill_w + 6.0
    } else {
        badge_x + badge_sz + text_gap
    };
    let text_right = if rtl {
        badge_x - text_gap
    } else {
        r.right - pad_x - close_pad - ts_w - extra_pill_w - 6.0
    };
    let body_line = if item.body.is_empty() {
        item.app_name.as_str()
    } else {
        item.body.as_str()
    };
    let body_left = if rtl {
        r.left + pad_x
    } else {
        badge_x + badge_sz + text_gap
    };
    let body_right = if rtl {
        badge_x - text_gap
    } else {
        r.right - pad_x
    };
    let body_w_avail = (body_right - body_left).max(12.0);
    let body_font = surface.create_font_ex(
        (t.typography.secondary + 0.3).clamp(11.5, 14.5),
        FontWeight::Regular,
        TextAlign::Leading,
        rtl,
    );
    let body_single_line = body_font
        .as_ref()
        .ok()
        .map(|bf| surface.measure_text_width(body_line, bf) <= body_w_avail + 1.0)
        .unwrap_or(false);
    let title_h = (18.5 * ts).round();
    let title_top = if body_single_line {
        (badge_cy - title_h - 0.5).max(r.top + pad_y)
    } else {
        r.top + pad_y
    };
    let title_bot = title_top + title_h;
    let body_top = title_bot + 2.0;
    let heading = if item.title.is_empty() {
        item.app_name.as_str()
    } else {
        item.title.as_str()
    };

    if let (Ok(tf), Ok(tb)) = (
        surface.create_font_ex(
            (t.typography.body + 0.2).clamp(12.8, 16.0),
            FontWeight::SemiBold,
            TextAlign::Leading,
            rtl,
        ),
        surface.get_or_create_brush(pal.title_ink),
    ) {
        surface.draw_text_single_line_centered_ellipsis(
            heading,
            &tf,
            D2D_RECT_F {
                left: text_left,
                top: title_top,
                right: text_right.max(text_left + 12.0),
                bottom: title_bot,
            },
            &tb,
        );
    }

    let ts_rect = if rtl {
        D2D_RECT_F {
            left: r.left + pad_x + close_pad,
            top: title_top,
            right: r.left + pad_x + close_pad + ts_w,
            bottom: title_bot,
        }
    } else {
        D2D_RECT_F {
            left: r.right - pad_x - close_pad - ts_w,
            top: title_top,
            right: r.right - pad_x - close_pad,
            bottom: title_bot,
        }
    };
    surface.draw_tabular_line(
        localized_now_label(lang),
        t.typography.caption,
        FontWeight::Regular,
        if rtl {
            TextAlign::Leading
        } else {
            TextAlign::Trailing
        },
        false,
        ts_rect,
        pal.meta_ink,
    );

    if item.stack_count > 1 {
        let lbl = format!("+{}", item.stack_count - 1);
        let pr = if rtl {
            D2D_RECT_F {
                left: ts_rect.right + 4.0,
                top: title_top + 1.0,
                right: ts_rect.right + 26.0,
                bottom: title_top + 16.5,
            }
        } else {
            D2D_RECT_F {
                left: ts_rect.left - 26.0,
                top: title_top + 1.0,
                right: ts_rect.left - 4.0,
                bottom: title_top + 16.5,
            }
        };
        // SAFETY: Active D2D draw session inside `begin_frame_guard`.
        unsafe {
            if let Ok(pb) = surface.get_or_create_brush(t.pill_glass_bg) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: pr,
                        radiusX: (pr.bottom - pr.top) * 0.5,
                        radiusY: (pr.bottom - pr.top) * 0.5,
                    },
                    &pb,
                );
            }
        }
        surface.draw_tabular_line(
            &lbl,
            t.typography.badge,
            FontWeight::SemiBold,
            TextAlign::Center,
            false,
            pr,
            pal.secondary_ink,
        );
    }

    if let (Ok(ref bf), Ok(sb)) = (&body_font, surface.get_or_create_brush(pal.secondary_ink)) {
        let body_rect = D2D_RECT_F {
            left: body_left,
            top: body_top,
            right: body_right.max(body_left + 12.0),
            bottom: (r.bottom - pad_y + 2.0).max(body_top + 14.0),
        };
        if body_single_line {
            surface.draw_text_single_line_centered_ellipsis(
                body_line,
                bf,
                D2D_RECT_F {
                    bottom: (body_top + (17.5 * ts).round()).min(body_rect.bottom),
                    ..body_rect
                },
                &sb,
            );
        } else {
            surface.draw_text_wrapped_ellipsis(body_line, bf, body_rect, &sb);
        }
    }

    if is_hov {
        draw_close_pill(surface, r, rtl, hover_close, t);
    }
}

/// Paints only dirty Win11 per-card pooled surfaces and updates ALL active `CompositionCardLayer`
/// transforms/opacities atomically (zero D2D redraws on pure slide/reflow/drag/exit frames!).
fn sync_win11_card_layers(st: &mut BannerHost) -> bool {
    let scale = (st.dpi / 96.0).max(1.0);
    let pal = floating_card_palette(&st.tokens);
    let blur_on = st.tokens.effects.blur_enabled && !st.tokens.effects.high_contrast;
    let ch = card_h_dip(&st.tokens);
    let mut any_visible_ready = false;

    // 1. Pinned Action Offer (Layer 1)
    if let Some(ref mut offer) = st.pinned_offer {
        let surf_w_dip = BANNER_W_DIP + CARD_SURF_PAD_DIP * 2.0;
        let surf_h_dip = offer.height_dip + CARD_SURF_PAD_DIP * 2.0;
        let surf_w_px = (surf_w_dip * scale).round().max(16.0) as u32;
        let surf_h_px = (surf_h_dip * scale).round().max(16.0) as u32;
        if offer.dirty || offer.pool_idx.is_none() || !offer.painted_ready {
            if let Some(pidx) = acquire_or_resize_pool_slot(
                st.hwnd,
                &mut st.card_pool,
                offer.pool_idx,
                surf_w_px,
                surf_h_px,
                st.dpi,
                pal.blur_dip,
            ) {
                offer.pool_idx = Some(pidx);
                let slot = &mut st.card_pool[pidx];
                let local_r = D2D_RECT_F {
                    left: CARD_SURF_PAD_DIP,
                    top: CARD_SURF_PAD_DIP,
                    right: CARD_SURF_PAD_DIP + BANNER_W_DIP,
                    bottom: CARD_SURF_PAD_DIP + offer.height_dip,
                };
                let frame = slot.surface.begin_frame_guard();
                unsafe {
                    slot.surface
                        .d2d_ctx
                        .SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
                draw_offer_card_into(&slot.surface, local_r, offer, &pal, &st.tokens, st.rtl);
                match frame.finish_immediate(&slot.surface) {
                    Ok(()) => {
                        offer.painted_ready = true;
                        offer.dirty = false;
                        offer.motion.mark_prepared_entering();
                        let pad_px = (CARD_SURF_PAD_DIP * scale).round();
                        slot.layer.set_dark(st.tokens.dark);
                        slot.layer.set_card_geometry_with_inset(
                            surf_w_px as f32,
                            surf_h_px as f32,
                            pad_px,
                            pad_px,
                            (BANNER_W_DIP * scale).round(),
                            (offer.height_dip * scale).round(),
                            (pal.card_radius * scale).round(),
                            blur_on,
                        );
                    }
                    Err(e) => {
                        let _ = slot.surface.recover_after_error(st.hwnd, e.code().0);
                        slot.layer.hide();
                        offer.painted_ready = false;
                    }
                }
            }
        }
        if offer.painted_ready {
            if let Some(pidx) = offer.pool_idx {
                let op = offer.motion.effective_opacity(BANNER_W_DIP);
                let sc = offer.motion.effective_scale();
                let (dx, dy) = offer.motion.offset_dip(st.dpi);
                let top = offer.motion.slot_y_dip(st.dpi) + dy;
                let (left, _) = align_card_x(BANNER_W_DIP, st.position, st.rtl, dx, st.dpi);
                st.card_pool[pidx].layer.set_transform_and_opacity(
                    (left - CARD_SURF_PAD_DIP) * scale,
                    (top - CARD_SURF_PAD_DIP) * scale,
                    sc,
                    op,
                    true,
                );
                any_visible_ready = true;
            }
        }
    }

    // 2. Replaceable Single Status Pill (Layer 2)
    if let Some(ref mut status) = st.status_slot {
        let w = status
            .width_s
            .value
            .clamp(COMPACT_STATUS_MIN_W_DIP, BANNER_W_DIP);
        let surf_w_dip = w + CARD_SURF_PAD_DIP * 2.0;
        let surf_h_dip = status.height_dip + CARD_SURF_PAD_DIP * 2.0;
        let surf_w_px = (surf_w_dip * scale).round().max(16.0) as u32;
        let surf_h_px = (surf_h_dip * scale).round().max(16.0) as u32;
        let animating_content = !status.width_s.is_settled()
            || (status.has_level_bar && !status.level_s.is_settled())
            || !status.motion.content_fade.is_settled();
        if status.dirty || animating_content || status.pool_idx.is_none() || !status.painted_ready {
            if let Some(pidx) = acquire_or_resize_pool_slot(
                st.hwnd,
                &mut st.card_pool,
                status.pool_idx,
                surf_w_px,
                surf_h_px,
                st.dpi,
                pal.blur_dip,
            ) {
                status.pool_idx = Some(pidx);
                let slot = &mut st.card_pool[pidx];
                let local_r = D2D_RECT_F {
                    left: CARD_SURF_PAD_DIP,
                    top: CARD_SURF_PAD_DIP,
                    right: CARD_SURF_PAD_DIP + w,
                    bottom: CARD_SURF_PAD_DIP + status.height_dip,
                };
                let is_hov = st.hovered_target == Some(CardTarget::Status);
                let frame = slot.surface.begin_frame_guard();
                unsafe {
                    slot.surface
                        .d2d_ctx
                        .SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
                draw_status_card_into(
                    &slot.surface,
                    local_r,
                    status,
                    &pal,
                    &st.tokens,
                    st.rtl,
                    is_hov,
                );
                match frame.finish_immediate(&slot.surface) {
                    Ok(()) => {
                        status.painted_ready = true;
                        status.dirty = false;
                        status.motion.mark_prepared_entering();
                        let is_layout = status.kind == StatusEventKind::Layout
                            && status.subtitle.is_empty()
                            && !status.has_level_bar;
                        let rad_s = if is_layout {
                            status.height_dip * 0.5
                        } else {
                            pal.compact_radius.min(status.height_dip * 0.5)
                        };
                        let pad_px = (CARD_SURF_PAD_DIP * scale).round();
                        slot.layer.set_dark(st.tokens.dark);
                        slot.layer.set_card_geometry_with_inset(
                            surf_w_px as f32,
                            surf_h_px as f32,
                            pad_px,
                            pad_px,
                            (w * scale).round(),
                            (status.height_dip * scale).round(),
                            (rad_s * scale).round(),
                            blur_on,
                        );
                    }
                    Err(e) => {
                        let _ = slot.surface.recover_after_error(st.hwnd, e.code().0);
                        slot.layer.hide();
                        status.painted_ready = false;
                    }
                }
            }
        }
        if status.painted_ready {
            if let Some(pidx) = status.pool_idx {
                let op = status.motion.effective_opacity(w);
                let sc = status.motion.effective_scale();
                let (dx, dy) = status.motion.offset_dip(st.dpi);
                let top = status.motion.slot_y_dip(st.dpi) + dy;
                let (left, _) = align_card_x(w, st.position, st.rtl, dx, st.dpi);
                st.card_pool[pidx].layer.set_transform_and_opacity(
                    (left - CARD_SURF_PAD_DIP) * scale,
                    (top - CARD_SURF_PAD_DIP) * scale,
                    sc,
                    op,
                    true,
                );
                any_visible_ready = true;
            }
        }
    }

    // 3. Bounded App & OS Notification Stack (Layer 3)
    let hovered_target = st.hovered_target;
    let hover_close_app = st.hover_close_app_idx;
    let surf_w_dip = BANNER_W_DIP + CARD_SURF_PAD_DIP * 2.0;
    let surf_h_dip = ch + CARD_SURF_PAD_DIP * 2.0;
    let surf_w_px = (surf_w_dip * scale).round().max(16.0) as u32;
    let surf_h_px = (surf_h_dip * scale).round().max(16.0) as u32;
    for (i, item) in st.items.iter_mut().enumerate() {
        if item.dirty || item.pool_idx.is_none() || !item.painted_ready {
            if let Some(pidx) = acquire_or_resize_pool_slot(
                st.hwnd,
                &mut st.card_pool,
                item.pool_idx,
                surf_w_px,
                surf_h_px,
                st.dpi,
                pal.blur_dip,
            ) {
                item.pool_idx = Some(pidx);
                let slot = &mut st.card_pool[pidx];
                let local_r = D2D_RECT_F {
                    left: CARD_SURF_PAD_DIP,
                    top: CARD_SURF_PAD_DIP,
                    right: CARD_SURF_PAD_DIP + BANNER_W_DIP,
                    bottom: CARD_SURF_PAD_DIP + ch,
                };
                let is_hov =
                    hovered_target == Some(CardTarget::App(i)) || hover_close_app == Some(i);
                let frame = slot.surface.begin_frame_guard();
                unsafe {
                    slot.surface
                        .d2d_ctx
                        .SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                }
                draw_app_card_into(
                    &slot.surface,
                    local_r,
                    item,
                    &pal,
                    &st.tokens,
                    st.rtl,
                    st.lang,
                    is_hov,
                    hover_close_app == Some(i),
                );
                match frame.finish_immediate(&slot.surface) {
                    Ok(()) => {
                        item.painted_ready = true;
                        item.dirty = false;
                        item.motion.mark_prepared_entering();
                        let pad_px = (CARD_SURF_PAD_DIP * scale).round();
                        slot.layer.set_dark(st.tokens.dark);
                        slot.layer.set_card_geometry_with_inset(
                            surf_w_px as f32,
                            surf_h_px as f32,
                            pad_px,
                            pad_px,
                            (BANNER_W_DIP * scale).round(),
                            (ch * scale).round(),
                            (pal.card_radius * scale).round(),
                            blur_on,
                        );
                    }
                    Err(e) => {
                        let _ = slot.surface.recover_after_error(st.hwnd, e.code().0);
                        slot.layer.hide();
                        item.painted_ready = false;
                    }
                }
            }
        }
        if item.painted_ready {
            if let Some(pidx) = item.pool_idx {
                let op = item.motion.effective_opacity(BANNER_W_DIP);
                let sc = item.motion.effective_scale();
                let (dx, dy) = item.motion.offset_dip(st.dpi);
                let top = item.motion.slot_y_dip(st.dpi) + dy;
                let (left, _) = align_card_x(BANNER_W_DIP, st.position, st.rtl, dx, st.dpi);
                st.card_pool[pidx].layer.set_transform_and_opacity(
                    (left - CARD_SURF_PAD_DIP) * scale,
                    (top - CARD_SURF_PAD_DIP) * scale,
                    sc,
                    op,
                    true,
                );
                any_visible_ready = true;
            }
        }
    }

    any_visible_ready
}

struct TransformReset<'a>(
    &'a windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
    bool,
);
impl Drop for TransformReset<'_> {
    fn drop(&mut self) {
        if self.1 {
            // SAFETY: Active D2D device context inside `begin_frame_guard`.
            unsafe {
                self.0.SetTransform(&Matrix3x2::identity());
            }
        }
    }
}

/// Win10 legacy single-surface fallback renderer with identical blank-card and atomic Commit invariants.
fn render_win10_fallback(st: &mut BannerHost) -> bool {
    let recreate = match st.fallback_surface {
        None => true,
        Some(ref s) => s.is_device_lost(),
    };
    if recreate {
        st.fallback_surface = None;
        st.fallback_surface = GfxSurface::new(
            st.hwnd,
            st.last_w_px.max(16) as u32,
            st.last_h_px.max(16) as u32,
            st.dpi,
        )
        .ok();
    }
    let Some(ref surface) = st.fallback_surface else {
        return false;
    };
    let pal = floating_card_palette(&st.tokens);
    let ch = card_h_dip(&st.tokens);
    let ctx = &surface.d2d_ctx;
    let frame = surface.begin_frame_guard();
    unsafe {
        ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }

    if let Some(ref mut offer) = st.pinned_offer {
        offer.motion.mark_prepared_entering();
        let op = offer.motion.effective_opacity(BANNER_W_DIP);
        if op > 0.01 {
            let sc = offer.motion.effective_scale();
            let (dx, dy) = offer.motion.offset_dip(st.dpi);
            let top = offer.motion.slot_y_dip(st.dpi) + dy;
            let (left, _) = align_card_x(BANNER_W_DIP, st.position, st.rtl, dx, st.dpi);
            let r = card_rect_at(top, BANNER_W_DIP, offer.height_dip, left);
            let pad_b = D2D_RECT_F {
                left: r.left - 8.0,
                top: r.top - 8.0,
                right: r.right + 8.0,
                bottom: r.bottom + 8.0,
            };
            let _op = surface.push_opacity_layer(op, pad_b);
            let need_xf = (sc - 1.0).abs() > 0.0005;
            let _xf = TransformReset(ctx, need_xf);
            if need_xf {
                let cx = (r.left + r.right) * 0.5;
                let cy = (r.top + r.bottom) * 0.5;
                let s_xf = Matrix3x2 {
                    M11: sc,
                    M12: 0.0,
                    M21: 0.0,
                    M22: sc,
                    M31: 0.0,
                    M32: 0.0,
                };
                unsafe {
                    ctx.SetTransform(
                        &(Matrix3x2::translation(-cx, -cy) * s_xf * Matrix3x2::translation(cx, cy)),
                    );
                }
            }
            draw_offer_card_into(surface, r, offer, &pal, &st.tokens, st.rtl);
            offer.painted_ready = true;
            offer.dirty = false;
        }
    }

    if let Some(ref mut status) = st.status_slot {
        status.motion.mark_prepared_entering();
        let w = status
            .width_s
            .value
            .clamp(COMPACT_STATUS_MIN_W_DIP, BANNER_W_DIP);
        let op = status.motion.effective_opacity(w);
        if op > 0.01 {
            let sc = status.motion.effective_scale();
            let (dx, dy) = status.motion.offset_dip(st.dpi);
            let top = status.motion.slot_y_dip(st.dpi) + dy;
            let (left, _) = align_card_x(w, st.position, st.rtl, dx, st.dpi);
            let r = card_rect_at(top, w, status.height_dip, left);
            let pad_b = D2D_RECT_F {
                left: r.left - 8.0,
                top: r.top - 8.0,
                right: r.right + 8.0,
                bottom: r.bottom + 8.0,
            };
            let _op = surface.push_opacity_layer(op, pad_b);
            let need_xf = (sc - 1.0).abs() > 0.0005;
            let _xf = TransformReset(ctx, need_xf);
            if need_xf {
                let cx = (r.left + r.right) * 0.5;
                let cy = (r.top + r.bottom) * 0.5;
                let s_xf = Matrix3x2 {
                    M11: sc,
                    M12: 0.0,
                    M21: 0.0,
                    M22: sc,
                    M31: 0.0,
                    M32: 0.0,
                };
                unsafe {
                    ctx.SetTransform(
                        &(Matrix3x2::translation(-cx, -cy) * s_xf * Matrix3x2::translation(cx, cy)),
                    );
                }
            }
            let is_hov = st.hovered_target == Some(CardTarget::Status);
            draw_status_card_into(surface, r, status, &pal, &st.tokens, st.rtl, is_hov);
            status.painted_ready = true;
            status.dirty = false;
        }
    }

    let hovered_target = st.hovered_target;
    let hover_close_app = st.hover_close_app_idx;
    for (i, item) in st.items.iter_mut().enumerate() {
        item.motion.mark_prepared_entering();
        let op = item.motion.effective_opacity(BANNER_W_DIP);
        if op <= 0.01 {
            continue;
        }
        let sc = item.motion.effective_scale();
        let (dx, dy) = item.motion.offset_dip(st.dpi);
        let top = item.motion.slot_y_dip(st.dpi) + dy;
        let (left, _) = align_card_x(BANNER_W_DIP, st.position, st.rtl, dx, st.dpi);
        let r = card_rect_at(top, BANNER_W_DIP, ch, left);
        let pad_b = D2D_RECT_F {
            left: r.left - 8.0,
            top: r.top - 8.0,
            right: r.right + 8.0,
            bottom: r.bottom + 8.0,
        };
        let _op = surface.push_opacity_layer(op, pad_b);
        let need_xf = (sc - 1.0).abs() > 0.0005;
        let _xf = TransformReset(ctx, need_xf);
        if need_xf {
            let cx = (r.left + r.right) * 0.5;
            let cy = (r.top + r.bottom) * 0.5;
            let s_xf = Matrix3x2 {
                M11: sc,
                M12: 0.0,
                M21: 0.0,
                M22: sc,
                M31: 0.0,
                M32: 0.0,
            };
            unsafe {
                ctx.SetTransform(
                    &(Matrix3x2::translation(-cx, -cy) * s_xf * Matrix3x2::translation(cx, cy)),
                );
            }
        }
        let is_hov = hovered_target == Some(CardTarget::App(i)) || hover_close_app == Some(i);
        draw_app_card_into(
            surface,
            r,
            item,
            &pal,
            &st.tokens,
            st.rtl,
            st.lang,
            is_hov,
            hover_close_app == Some(i),
        );
        item.painted_ready = true;
        item.dirty = false;
    }

    match frame.finish_immediate(surface) {
        Ok(()) => true,
        Err(e) => {
            if let Some(ref mut s) = st.fallback_surface {
                let _ = s.recover_after_error(st.hwnd, e.code().0);
            }
            false
        }
    }
}

/// Updates the host window's hit-test `HRGN` strictly on discrete layout settles (add, remove, or
/// animation settle), NEVER inside the per-frame spring step loop.
fn sync_settled_hit_region(st: &mut BannerHost) {
    let scale = (st.dpi / 96.0).max(1.0);
    let pal = floating_card_palette(&st.tokens);
    let ch = card_h_dip(&st.tokens);
    let mut keys: Vec<(i32, i32, i32, i32, i32)> = Vec::with_capacity(MAX_CARD_POOL);

    let mut push_rect = |r: D2D_RECT_F, rad_dip: f32| {
        let r_px = (rad_dip * scale).round().max(1.0) as i32;
        keys.push(glass_gfx::compute_aa_window_rgn_rect(
            ((r.left - 2.0) * scale).round() as i32,
            ((r.top - 2.0) * scale).round() as i32,
            ((r.right + 2.0) * scale).round() as i32,
            ((r.bottom + 2.0) * scale).round() as i32,
            r_px,
            4,
        ));
    };

    if let Some(ref o) = st.pinned_offer {
        if o.motion.state != CardLifecycleState::Exiting {
            let (left, _) = align_card_x(BANNER_W_DIP, st.position, st.rtl, 0.0, st.dpi);
            push_rect(
                card_rect_at(o.motion.slot_y.target, BANNER_W_DIP, o.height_dip, left),
                pal.card_radius,
            );
        }
    }
    if let Some(ref s) = st.status_slot {
        if s.motion.state != CardLifecycleState::Exiting {
            let w = s
                .width_s
                .target
                .clamp(COMPACT_STATUS_MIN_W_DIP, BANNER_W_DIP);
            let (left, _) = align_card_x(w, st.position, st.rtl, 0.0, st.dpi);
            let rad_s = pal.compact_radius.min(s.height_dip * 0.5);
            push_rect(
                card_rect_at(s.motion.slot_y.target, w, s.height_dip, left),
                rad_s,
            );
        }
    }
    for it in &st.items {
        if it.motion.state != CardLifecycleState::Exiting {
            let (left, _) = align_card_x(BANNER_W_DIP, st.position, st.rtl, 0.0, st.dpi);
            push_rect(
                card_rect_at(it.motion.slot_y.target, BANNER_W_DIP, ch, left),
                pal.card_radius,
            );
        }
    }

    if keys == st.last_rgn_key {
        return;
    }

    let build_rgn = |ks: &[(i32, i32, i32, i32, i32)]| -> Option<HRGN> {
        if ks.is_empty() {
            return None;
        }
        // SAFETY: Builds GDI `HRGN` union; intermediate regions are deleted immediately.
        unsafe {
            let mut acc: Option<HRGN> = None;
            for &(cl, ct, cr_x, cb, rad2) in ks {
                let cr = CreateRoundRectRgn(cl, ct, cr_x, cb, rad2, rad2);
                if cr.is_invalid() {
                    continue;
                }
                if let Some(existing) = acc {
                    let _ = CombineRgn(existing, existing, cr, RGN_OR);
                    let _ = DeleteObject(cr);
                } else {
                    acc = Some(cr);
                }
            }
            acc
        }
    };

    if let Some(rgn) = build_rgn(&keys) {
        // SAFETY: `SetWindowRgn` assumes ownership on non-zero return; delete on 0.
        unsafe {
            if SetWindowRgn(st.hwnd, rgn, false) == 0 {
                let _ = DeleteObject(rgn);
            }
        }
    }

    let blur_enabled = st.tokens.effects.blur_enabled && !st.tokens.effects.high_contrast;
    let want_companion = !st.use_win11_card_layers && blur_enabled && !keys.is_empty();
    if want_companion {
        if let Some(ref mut bd) = st.backdrop {
            bd.set_blur_enabled(true, st.tokens.dark);
            if let Some(rgn) = build_rgn(&keys) {
                unsafe {
                    if let Ok(hdwp) = BeginDeferWindowPos(2) {
                        if let Ok(hdwp) = DeferWindowPos(
                            hdwp,
                            st.hwnd,
                            HWND_TOPMOST,
                            st.last_x_px,
                            st.last_y_px,
                            st.last_w_px,
                            st.last_h_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        ) {
                            if let Ok(hdwp) = DeferWindowPos(
                                hdwp,
                                bd.hwnd,
                                st.hwnd,
                                st.last_x_px,
                                st.last_y_px,
                                st.last_w_px,
                                st.last_h_px,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            ) {
                                let _ = EndDeferWindowPos(hdwp);
                            }
                        }
                    }
                    if SetWindowRgn(bd.hwnd, rgn, true) == 0 {
                        let _ = DeleteObject(rgn);
                    }
                }
            }
        }
    } else if let Some(ref mut bd) = st.backdrop {
        bd.set_blur_enabled(false, st.tokens.dark);
        bd.hide();
    }

    st.last_rgn_key = keys;
}

/// Transitions the banner host to `Cooldown` after all cards exit: hides the HWND and all card
/// visuals, disarms `FrameClock` (0% idle CPU), clears sensitive payload strings, keeps the small
/// surface pool (`<= 5`) warm for ~12 s, and schedules a single one-shot release timer.
fn hide_to_cooldown(st: &mut BannerHost) {
    // SAFETY: `st.hwnd` is an owned UI-thread HWND.
    unsafe {
        let _ = KillTimer(st.hwnd, TIMER_BANNER_TICK);
        if st.capture.is_some() {
            let _ = ReleaseCapture();
        }
        let _ = ShowWindow(st.hwnd, SW_HIDE);
        let _ = SetTimer(st.hwnd, TIMER_BANNER_COOLDOWN, BANNER_COOLDOWN_MS, None);
    }
    st.window_shown = false;
    st.host_state = CardLifecycleState::Cooldown;
    st.frame_clock.disarm();
    st.capture = None;
    for slot in &mut st.card_pool {
        slot.layer.hide();
        slot.in_use = false;
    }
    if let Some(ref mut bd) = st.backdrop {
        bd.hide();
    }
    st.stack_hovered = false;
    st.hovered_target = None;
    st.hover_close_app_idx = None;
    st.tracking_mouse = false;
    st.locked_monitor = None;
    st.last_rgn_key.clear();
    crate::layout_indicator::report_banner_obstacle(BannerObstacleSource::NotificationBanner, None);
}

/// Releases all pooled GPU surfaces/backdrops after the 12-second idle cooldown expires and trims
/// GPU memory ONCE so idle RAM settles back near ~50 MB.
fn release_cooldown_pool(st: &mut BannerHost) {
    // SAFETY: `st.hwnd` is an owned UI-thread HWND.
    unsafe {
        let _ = KillTimer(st.hwnd, TIMER_BANNER_COOLDOWN);
    }
    let had_gpu = !st.card_pool.is_empty() || st.fallback_surface.is_some();
    st.card_pool.clear();
    st.fallback_surface = None;
    st.host_state = CardLifecycleState::Released;
    if had_gpu {
        glass_gfx::trim_gpu_memory();
    }
}

/// Computes the fixed host HWND origin `(x_px, y_px)` and card anchor column `card_x_px`
/// for any of the 5 `NotificationBannerPosition` presets so visible cards always sit tightly
/// near their screen edge (never pushed down toward screen center).
#[allow(clippy::too_many_arguments)]
pub fn compute_host_window_origin_px(
    position: NotificationBannerPosition,
    rtl: bool,
    work: RECT,
    mon_rect: RECT,
    scale: f32,
    h_px: i32,
    occupied_h_px: i32,
    topbar_clearance_dip: f32,
    dock_clearance_dip: f32,
    obstacles: &[RECT],
) -> (i32, i32, i32, i32) {
    let m_px = (BANNER_MARGIN_DIP * scale).round() as i32;
    let gutter_px = (SWIPE_PAD_X_DIP * scale).round() as i32;
    let shadow_top_px = (SHADOW_PAD_TOP * scale).round() as i32;
    let shadow_bot_px = (SHADOW_PAD_BOT * scale).round() as i32;
    let card_w_px = (BANNER_W_DIP * scale).round() as i32;
    let is_bottom = is_bottom_position(position);

    // If Top Bar does not reserve work area, clear its height cleanly.
    let topbar_extra_px = if work.top <= mon_rect.top + 2 {
        (topbar_clearance_dip.max(0.0) * scale).round() as i32
    } else {
        0
    };
    let top_gap_px = match position {
        NotificationBannerPosition::TopCenter => (TOP_CENTER_GAP_DIP * scale).round() as i32,
        NotificationBannerPosition::TopRight => (TOP_RIGHT_GAP_DIP * scale).round() as i32,
        _ => m_px,
    };
    // Only `BottomCenter` sits directly above the centered Dock; corner placements sit cleanly in
    // their bottom corner just above the work-area edge (matching Windows notifications).
    let dock_offset_px = if position == NotificationBannerPosition::BottomCenter {
        (dock_clearance_dip.max(0.0) * scale).round() as i32
    } else {
        0
    };

    let (raw_x, raw_y, align_x, align_y) =
        compute_banner_anchor(position, rtl, work, m_px, topbar_extra_px, dock_offset_px);
    let (card_x_px, _, _, clamped_h_px) =
        clamp_popup_rect_in_work_area(raw_x, raw_y, card_w_px, h_px, work, m_px, align_x, align_y);

    // Compensate for transparent shadow padding so the visible card edge sits exactly at
    // `top_gap_px` below Top Bar (for `Top*`) or `m_px` above bottom/dock (for `Bottom*`).
    let min_host_y = work.top + topbar_extra_px;
    let max_host_y = (work.bottom - clamped_h_px).max(min_host_y);
    let base_y_px = if is_bottom {
        (raw_y + shadow_bot_px - clamped_h_px).clamp(min_host_y, max_host_y)
    } else {
        (work.top + topbar_extra_px + top_gap_px - shadow_top_px).clamp(min_host_y, max_host_y)
    };

    // Dodge active obstacles using ONLY the actual occupied card band (never the empty portion
    // of the fixed 496 DIP animation canvas).
    let band_h_px = occupied_h_px.clamp((STATUS_LAYOUT_H_DIP * scale).round() as i32, clamped_h_px);
    let y_px = if is_bottom {
        let band_top = base_y_px + clamped_h_px - shadow_bot_px - band_h_px;
        let dodged_top = avoid_banner_obstacles(
            band_top, card_x_px, card_w_px, band_h_px, work, m_px, true, obstacles,
        );
        let delta = dodged_top - band_top;
        (base_y_px + delta).clamp(min_host_y, max_host_y)
    } else {
        let band_top = base_y_px + shadow_top_px;
        let dodged_top = avoid_banner_obstacles(
            band_top, card_x_px, card_w_px, band_h_px, work, m_px, false, obstacles,
        );
        let delta = dodged_top - band_top;
        (base_y_px + delta).clamp(min_host_y, max_host_y)
    };

    (card_x_px - gutter_px, y_px, card_x_px, clamped_h_px)
}

fn ensure_fixed_host_window_bounds(st: &mut BannerHost, force_reposition: bool) {
    let mon = *st.locked_monitor.get_or_insert_with(monitor_from_cursor);
    let dpi = mon.dpi.max(96.0);
    st.dpi = dpi;
    let scale = dpi / 96.0;
    let w_dip = BANNER_W_DIP + SWIPE_PAD_X_DIP * 2.0;
    let max_work_h_dip =
        ((mon.work_height() as f32 / scale) - 24.0).clamp(160.0, MAX_STACK_CANVAS_H_DIP);
    st.w_dip = w_dip;
    st.h_dip = max_work_h_dip;

    let w_px = (st.w_dip * scale).round().max(16.0) as i32;
    let h_px = (st.h_dip * scale).round().max(16.0) as i32;
    let occupied_h_px = (occupied_stack_height_dip(st) * scale).round().max(40.0) as i32;
    let obstacles = current_obstacles_excluding(BannerObstacleSource::NotificationBanner);
    let (x_px, y_px, card_x_px, h_px) = compute_host_window_origin_px(
        st.position,
        st.rtl,
        mon.work_rect,
        mon.rect,
        scale,
        h_px,
        occupied_h_px,
        crate::glass_island::glass_island_top_clearance(),
        crate::glass_island::glass_island_dock_clearance(),
        &obstacles,
    );
    let card_w_px = (BANNER_W_DIP * scale).round() as i32;
    let shadow_top_px = (SHADOW_PAD_TOP * scale).round() as i32;
    let shadow_bot_px = (SHADOW_PAD_BOT * scale).round() as i32;
    let geom_changed = force_reposition
        || x_px != st.last_x_px
        || y_px != st.last_y_px
        || w_px != st.last_w_px
        || h_px != st.last_h_px;
    if geom_changed {
        st.last_x_px = x_px;
        st.last_y_px = y_px;
        st.last_w_px = w_px;
        st.last_h_px = h_px;
        if !st.use_win11_card_layers {
            if let Some(ref mut s) = st.fallback_surface {
                if s.resize(w_px as u32, h_px as u32, dpi).is_err() {
                    st.fallback_surface = None;
                }
            }
        }
        // SAFETY: Standard Win32 positioning on owned `WS_EX_NOACTIVATE` UI-thread popup HWND.
        // Do NOT pass `SWP_SHOWWINDOW` before Frame 0 paints (`ShowWindow` reveals after commit).
        unsafe {
            let ex = GetWindowLongPtrW(st.hwnd, GWL_EXSTYLE);
            if (ex & WS_EX_TRANSPARENT.0 as isize) != 0 {
                let _ =
                    SetWindowLongPtrW(st.hwnd, GWL_EXSTYLE, ex & !(WS_EX_TRANSPARENT.0 as isize));
                let _ = SetWindowPos(
                    st.hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
            let swp_flags = if st.window_shown {
                SWP_NOACTIVATE | SWP_SHOWWINDOW
            } else {
                SWP_NOACTIVATE
            };
            let _ = SetWindowPos(st.hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, swp_flags);
        }
    }
    let (obs_top, obs_bot) = if is_bottom_position(st.position) {
        let bot = y_px + h_px - shadow_bot_px;
        (bot - occupied_h_px, bot)
    } else {
        let top = y_px + shadow_top_px;
        (top, top + occupied_h_px)
    };
    if !st.window_shown {
        st.backdrop_luma = glass_gfx::backdrop_luma::sample_screen(
            card_x_px,
            obs_top,
            card_w_px,
            obs_bot - obs_top,
        );
    }
    crate::layout_indicator::report_banner_obstacle(
        BannerObstacleSource::NotificationBanner,
        Some(RECT {
            left: card_x_px,
            top: obs_top,
            right: card_x_px + card_w_px,
            bottom: obs_bot,
        }),
    );
}

fn layout_and_show(st: &mut BannerHost, force_reposition: bool) {
    if !has_any_card(st) || st.fullscreen_hidden || st.session_locked {
        hide_to_cooldown(st);
        return;
    }
    // Cancel any active idle cooldown timer immediately when cards become active.
    unsafe {
        let _ = KillTimer(st.hwnd, TIMER_BANNER_COOLDOWN);
    }
    st.host_state = CardLifecycleState::Visible;

    // Ensure `st.h_dip` matches the target monitor BEFORE computing bottom-up/top-down slots!
    let snap_slots = force_reposition || !st.window_shown;
    if !st.window_shown || force_reposition {
        ensure_fixed_host_window_bounds(st, force_reposition);
    }
    let now = Instant::now();
    reflow_slot_targets_ex(st, now, snap_slots);

    // Hard blank-card invariant: paint & Present cleanly BEFORE revealing the HWND or layers!
    st.tokens = DesignTokens::over_backdrop(&st.theme, st.backdrop_luma);
    let painted_ok = if st.use_win11_card_layers {
        sync_win11_card_layers(st)
    } else {
        render_win10_fallback(st)
    };
    if !painted_ok {
        // Abort cleanly without ever revealing an unpainted/blank dark card.
        if !st.window_shown {
            hide_to_cooldown(st);
        }
        return;
    }
    if !st.window_shown {
        // SAFETY: `SW_SHOWNOACTIVATE` guarantees transient overlays never steal window focus.
        unsafe {
            let _ = ShowWindow(st.hwnd, SW_SHOWNOACTIVATE);
        }
        st.window_shown = true;
    }
    sync_settled_hit_region(st);
    schedule_next_expiry_timer(st);
}

fn measure_status_text_dip(
    st: &BannerHost,
    title: &str,
    subtitle: &str,
    has_level_bar: bool,
) -> Option<f32> {
    let surface = if st.use_win11_card_layers {
        st.card_pool.first().map(|s| &s.surface)
    } else {
        st.fallback_surface.as_ref()
    }?;
    if has_level_bar {
        let f = surface
            .create_font_ex(
                st.tokens.typography.numeric,
                FontWeight::SemiBold,
                TextAlign::Trailing,
                false,
            )
            .ok()?;
        return Some(surface.measure_text_width("100%", &f));
    }
    let tf = surface
        .create_font_ex(
            st.tokens.typography.body,
            FontWeight::SemiBold,
            TextAlign::Leading,
            st.rtl,
        )
        .ok()?;
    let tw = surface.measure_text_width(title.trim(), &tf);
    let sw = if !subtitle.trim().is_empty() {
        surface
            .create_font_ex(
                st.tokens.typography.secondary,
                FontWeight::Regular,
                TextAlign::Leading,
                st.rtl,
            )
            .ok()
            .map(|bf| surface.measure_text_width(subtitle.trim(), &bf))
            .unwrap_or(0.0)
    } else {
        0.0
    };
    Some(tw.max(sw))
}

fn ensure_host_created(
    slot: &mut Option<BannerHost>,
    position: NotificationBannerPosition,
    tokens: DesignTokens,
    rtl: bool,
    lang: UiLang,
) -> Option<&mut BannerHost> {
    if slot.is_none() {
        // SAFETY: Registers window class once and creates top-level `WS_EX_NOACTIVATE` popup HWND.
        unsafe {
            let hinstance = GetModuleHandleW(None).ok()?;
            BANNER_REG.with(|r| {
                if !r.get() {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(banner_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellNotifBanner"),
                        ..Default::default()
                    };
                    if RegisterClassExW(&wc) != 0 {
                        r.set(true);
                    }
                }
            });
            let hwnd = CreateWindowExW(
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
            )
            .ok()?;
            let use_win11 = os_backdrop_tier() == OsBackdropTier::Win11RoundedBlur;
            let backdrop = if use_win11 {
                None
            } else {
                GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled)
            };
            *slot = Some(BannerHost {
                backdrop_luma: None,
                theme: ThemeConfig::default(),
                hwnd,
                use_win11_card_layers: use_win11,
                card_pool: Vec::with_capacity(MAX_CARD_POOL),
                backdrop,
                fallback_surface: None,
                locked_monitor: None,
                dpi: 96.0,
                w_dip: BANNER_W_DIP + SWIPE_PAD_X_DIP * 2.0,
                h_dip: MAX_STACK_CANVAS_H_DIP,
                last_x_px: 0,
                last_y_px: 0,
                last_w_px: 0,
                last_h_px: 0,
                last_rgn_key: Vec::new(),
                next_generation: 0,
                host_state: CardLifecycleState::Hidden,
                pinned_offer: None,
                status_slot: None,
                items: VecDeque::new(),
                pending_queue: VecDeque::new(),
                position,
                tokens,
                rtl,
                lang,
                fullscreen_hidden: false,
                session_locked: false,
                stack_hovered: false,
                hovered_target: None,
                hover_close_app_idx: None,
                capture: None,
                tracking_mouse: false,
                window_shown: false,
                frame_clock: FrameClock::new(),
            });
        }
    }
    slot.as_mut()
}

fn hit_test_card(st: &BannerHost, x: f32, y: f32) -> Option<(CardTarget, u64, D2D_RECT_F)> {
    let ch = card_h_dip(&st.tokens);
    let dpi = st.dpi;
    if let Some(ref o) = st.pinned_offer {
        if o.painted_ready && o.motion.state != CardLifecycleState::Exiting {
            let (dx, dy) = o.motion.offset_dip(dpi);
            let top = o.motion.slot_y_dip(dpi) + dy;
            let (left, _) = align_card_x(BANNER_W_DIP, st.position, st.rtl, dx, dpi);
            let r = card_rect_at(top, BANNER_W_DIP, o.height_dip, left);
            if point_in(r, x, y) {
                return Some((CardTarget::Offer, o.generation, r));
            }
        }
    }
    if let Some(ref s) = st.status_slot {
        if s.painted_ready && s.motion.state != CardLifecycleState::Exiting {
            let w = s
                .width_s
                .value
                .clamp(COMPACT_STATUS_MIN_W_DIP, BANNER_W_DIP);
            let (dx, dy) = s.motion.offset_dip(dpi);
            let top = s.motion.slot_y_dip(dpi) + dy;
            let (left, _) = align_card_x(w, st.position, st.rtl, dx, dpi);
            let r = card_rect_at(top, w, s.height_dip, left);
            if point_in(r, x, y) {
                return Some((CardTarget::Status, s.generation, r));
            }
        }
    }
    for (i, it) in st.items.iter().enumerate() {
        if !it.painted_ready || it.motion.state == CardLifecycleState::Exiting {
            continue;
        }
        let (dx, dy) = it.motion.offset_dip(dpi);
        let top = it.motion.slot_y_dip(dpi) + dy;
        let (left, _) = align_card_x(BANNER_W_DIP, st.position, st.rtl, dx, dpi);
        let r = card_rect_at(top, BANNER_W_DIP, ch, left);
        if point_in(r, x, y) {
            return Some((CardTarget::App(i), it.generation, r));
        }
    }
    None
}

fn card_motion_mut(st: &mut BannerHost, target: CardTarget) -> Option<&mut CardMotion> {
    match target {
        CardTarget::Offer => st.pinned_offer.as_mut().map(|o| &mut o.motion),
        CardTarget::Status => st.status_slot.as_mut().map(|s| &mut s.motion),
        CardTarget::App(idx) => st.items.get_mut(idx).map(|it| &mut it.motion),
    }
}

fn card_width_dip(st: &BannerHost, target: CardTarget) -> f32 {
    match target {
        CardTarget::Status => st
            .status_slot
            .as_ref()
            .map(|s| {
                s.width_s
                    .value
                    .clamp(COMPACT_STATUS_MIN_W_DIP, BANNER_W_DIP)
            })
            .unwrap_or(BANNER_W_DIP),
        _ => BANNER_W_DIP,
    }
}

fn mark_all_cards_dirty(st: &mut BannerHost) {
    if let Some(ref mut o) = st.pinned_offer {
        o.dirty = true;
    }
    if let Some(ref mut s) = st.status_slot {
        s.dirty = true;
    }
    for it in &mut st.items {
        it.dirty = true;
    }
}

fn cancel_active_capture_and_drag(st: &mut BannerHost) {
    let Some(cap) = st.capture.take() else {
        return;
    };
    let reduced = !st.tokens.motion.enabled;
    if let Some(ref mut o) = st.pinned_offer {
        o.pressed_btn = false;
        o.pressed_later = false;
        o.dirty = true;
    }
    if let Some(m) = card_motion_mut(st, cap.target) {
        m.set_pressed(false, reduced);
        m.cancel_drag(reduced);
    }
    arm_frame_clock(st);
    schedule_next_expiry_timer(st);
}

enum DeferredBannerCallback {
    AppClick(BannerClickInfo),
    AppDismiss(u32),
    OfferOnce(Box<dyn FnOnce()>),
}

fn run_deferred_callback(cb: DeferredBannerCallback) {
    match cb {
        DeferredBannerCallback::AppClick(info) => {
            let handled = BANNER_ON_CLICK_INFO
                .with(|c| c.try_borrow().ok().and_then(|g| g.clone()))
                .map(|f| {
                    f(info.clone());
                    true
                })
                .unwrap_or(false);
            if !handled {
                if let Some(f) =
                    BANNER_ON_CLICK.with(|c| c.try_borrow().ok().and_then(|g| g.clone()))
                {
                    f(info.id);
                }
            }
        }
        DeferredBannerCallback::AppDismiss(id) => {
            if let Some(f) = BANNER_ON_DISMISS.with(|c| c.try_borrow().ok().and_then(|g| g.clone()))
            {
                f(id);
            }
        }
        DeferredBannerCallback::OfferOnce(f) => {
            f();
        }
    }
}

unsafe extern "system" fn banner_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        match msg {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_SETCURSOR => {
                if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                    let cursor_id = BANNER_HOST.with(|cell| {
                        cell.try_borrow()
                            .ok()
                            .and_then(|g| {
                                g.as_ref().map(|st| {
                                    if st.capture.as_ref().map(|c| c.drag_active).unwrap_or(false) {
                                        IDC_SIZEWE
                                    } else if st.hovered_target.is_some() {
                                        IDC_HAND
                                    } else {
                                        IDC_ARROW
                                    }
                                })
                            })
                            .unwrap_or(IDC_ARROW)
                    });
                    if let Ok(cur) = LoadCursorW(None, cursor_id) {
                        let _ = SetCursor(cur);
                    }
                    return LRESULT(1);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_DPICHANGED => {
                if let Some((new_dpi, _)) = dpi_from_wm_dpichanged(wparam, lparam) {
                    BANNER_HOST.with(|cell| {
                        if let Ok(mut g) = cell.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                cancel_active_capture_and_drag(st);
                                if let Some(ref mut m) = st.locked_monitor {
                                    m.dpi = new_dpi;
                                }
                                st.dpi = new_dpi;
                                mark_all_cards_dirty(st);
                                if has_any_card(st) && !st.fullscreen_hidden && !st.session_locked {
                                    layout_and_show(st, true);
                                }
                            }
                        }
                    });
                }
                LRESULT(0)
            }
            WM_DISPLAYCHANGE => {
                handle_banner_display_change();
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == TIMER_BANNER_COOLDOWN => {
                let _ = KillTimer(hwnd, TIMER_BANNER_COOLDOWN);
                BANNER_HOST.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if !has_any_card(st) && !st.window_shown {
                                release_cooldown_pool(st);
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == TIMER_BANNER_TICK => {
                let _ = KillTimer(hwnd, TIMER_BANNER_TICK);
                let mut deferred: Vec<DeferredBannerCallback> = Vec::new();
                BANNER_HOST.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if !st.stack_hovered
                                && st.capture.is_none()
                                && !st.fullscreen_hidden
                                && !st.session_locked
                            {
                                let now = Instant::now();
                                let reduced = !st.tokens.motion.enabled;
                                advance_all_timers(st, now, false);
                                let mut any_expired = false;
                                if let Some(ref mut offer) = st.pinned_offer {
                                    if offer.motion.state != CardLifecycleState::Exiting
                                        && offer.remaining == Duration::ZERO
                                    {
                                        offer.motion.begin_exit(reduced);
                                        if let Some(dis) = offer.on_dismiss.take() {
                                            deferred.push(DeferredBannerCallback::OfferOnce(dis));
                                        }
                                        offer.on_action = None;
                                        any_expired = true;
                                    }
                                }
                                if let Some(ref mut status) = st.status_slot {
                                    if status.motion.state != CardLifecycleState::Exiting
                                        && status.remaining == Duration::ZERO
                                    {
                                        status.motion.begin_exit(reduced);
                                        any_expired = true;
                                    }
                                }
                                for it in &mut st.items {
                                    if it.motion.state != CardLifecycleState::Exiting
                                        && it.remaining == Duration::ZERO
                                    {
                                        it.motion.begin_exit(reduced);
                                        any_expired = true;
                                    }
                                }
                                if any_expired {
                                    reflow_slot_targets(st, now);
                                    arm_frame_clock(st);
                                }
                                schedule_next_expiry_timer(st);
                            }
                        }
                    }
                });
                for cb in deferred {
                    run_deferred_callback(cb);
                }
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
                            let reduced = !st.tokens.motion.enabled;

                            // Active pointer capture: 1:1 horizontal swipe-to-dismiss purely via DComp!
                            if let Some(mut cap) = st.capture.take() {
                                let dx = x - cap.start_x_dip;
                                if !cap.started_on_button
                                    && !cap.drag_active
                                    && dx.abs() >= DRAG_DEADZONE_DIP
                                {
                                    cap.drag_active = true;
                                    if let Some(m) = card_motion_mut(st, cap.target) {
                                        m.set_pressed(false, reduced);
                                        m.begin_drag(cap.start_x_dip, Instant::now());
                                    }
                                }
                                if cap.drag_active {
                                    if let Some(m) = card_motion_mut(st, cap.target) {
                                        m.update_drag(dx, x, Instant::now());
                                    }
                                    st.frame_clock.refresh_watchdog(Instant::now());
                                    if st.use_win11_card_layers {
                                        let _ = sync_win11_card_layers(st);
                                    } else {
                                        let _ = render_win10_fallback(st);
                                    }
                                }
                                st.capture = Some(cap);
                                return;
                            }

                            let hit = hit_test_card(st, x, y);
                            let next_stack = hit.is_some();
                            let next_target = hit.map(|(t, _, _)| t);

                            let mut visual_changed = false;
                            if next_stack != st.stack_hovered {
                                let now = Instant::now();
                                advance_all_timers(st, now, st.stack_hovered);
                                st.stack_hovered = next_stack;
                                schedule_next_expiry_timer(st);
                            }

                            if let Some(ref mut o) = st.pinned_offer {
                                let is_o = next_target == Some(CardTarget::Offer);
                                let prev_hov = o.motion.hover_t.target > 0.5;
                                o.motion.set_hovered(is_o, reduced);
                                let (nb, nl, nc) = if let Some((CardTarget::Offer, _, r)) = hit {
                                    let has_later = !o.later_label.is_empty();
                                    let (br, lr, _) =
                                        offer_button_rects(r, has_later, st.rtl, &st.tokens);
                                    let hc = close_hit_circle(r, st.rtl, x, y);
                                    let hb = !hc && point_in(br, x, y);
                                    let hl = !hc && !hb && has_later && point_in(lr, x, y);
                                    (hb, hl, hc)
                                } else {
                                    (false, false, false)
                                };
                                if is_o != prev_hov
                                    || nb != o.hover_btn
                                    || nl != o.hover_later
                                    || nc != o.hover_close
                                {
                                    o.hover_btn = nb;
                                    o.hover_later = nl;
                                    o.hover_close = nc;
                                    o.dirty = true;
                                    visual_changed = true;
                                }
                            }
                            if let Some(ref mut s) = st.status_slot {
                                let is_s = next_target == Some(CardTarget::Status);
                                let prev_hov = s.motion.hover_t.target > 0.5;
                                s.motion.set_hovered(is_s, reduced);
                                let nc = if let Some((CardTarget::Status, _, r)) = hit {
                                    close_hit_circle(r, st.rtl, x, y)
                                } else {
                                    false
                                };
                                if is_s != prev_hov || nc != s.hover_close {
                                    s.hover_close = nc;
                                    s.dirty = true;
                                    visual_changed = true;
                                }
                            }
                            let mut next_close_app = None;
                            for (i, it) in st.items.iter_mut().enumerate() {
                                let is_i = next_target == Some(CardTarget::App(i));
                                let prev_hov = it.motion.hover_t.target > 0.5;
                                it.motion.set_hovered(is_i, reduced);
                                if let Some((CardTarget::App(hi), _, r)) = hit {
                                    if hi == i && close_hit_circle(r, st.rtl, x, y) {
                                        next_close_app = Some(i);
                                    }
                                }
                                if is_i != prev_hov {
                                    it.dirty = true;
                                    visual_changed = true;
                                }
                            }

                            if next_target != st.hovered_target
                                || next_close_app != st.hover_close_app_idx
                            {
                                if let Some(prev_i) = st.hover_close_app_idx {
                                    if let Some(it) = st.items.get_mut(prev_i) {
                                        it.dirty = true;
                                    }
                                }
                                if let Some(next_i) = next_close_app {
                                    if let Some(it) = st.items.get_mut(next_i) {
                                        it.dirty = true;
                                    }
                                }
                                st.hovered_target = next_target;
                                st.hover_close_app_idx = next_close_app;
                                visual_changed = true;
                            }
                            if visual_changed {
                                if has_any_animating_card(st) {
                                    arm_frame_clock(st);
                                }
                                if st.use_win11_card_layers {
                                    let _ = sync_win11_card_layers(st);
                                } else {
                                    let _ = render_win10_fallback(st);
                                }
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
                            let reduced = !st.tokens.motion.enabled;
                            let had_hover = st.stack_hovered
                                || st.hovered_target.is_some()
                                || st.hover_close_app_idx.is_some();
                            if had_hover {
                                st.stack_hovered = false;
                                st.hovered_target = None;
                                st.hover_close_app_idx = None;
                                if let Some(ref mut o) = st.pinned_offer {
                                    o.hover_btn = false;
                                    o.hover_later = false;
                                    o.hover_close = false;
                                    o.dirty = true;
                                    o.motion.set_hovered(false, reduced);
                                }
                                if let Some(ref mut s) = st.status_slot {
                                    s.hover_close = false;
                                    s.dirty = true;
                                    s.motion.set_hovered(false, reduced);
                                }
                                for it in &mut st.items {
                                    it.dirty = true;
                                    it.motion.set_hovered(false, reduced);
                                }
                                apply_all_leave_grace(st, Instant::now());
                                schedule_next_expiry_timer(st);
                                if has_any_animating_card(st) {
                                    arm_frame_clock(st);
                                }
                                if st.use_win11_card_layers {
                                    let _ = sync_win11_card_layers(st);
                                } else {
                                    let _ = render_win10_fallback(st);
                                }
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let px = (lparam.0 & 0xFFFF) as i16 as f32;
                let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                let mut should_capture = false;
                BANNER_HOST.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let scale = (st.dpi / 96.0).max(1.0);
                            let x = px / scale;
                            let y = py / scale;
                            let reduced = !st.tokens.motion.enabled;
                            if let Some((target, generation, r)) = hit_test_card(st, x, y) {
                                let mut on_btn = close_hit_circle(r, st.rtl, x, y);
                                if let CardTarget::Offer = target {
                                    if let Some(ref mut o) = st.pinned_offer {
                                        let has_later = !o.later_label.is_empty();
                                        let (br, lr, _) =
                                            offer_button_rects(r, has_later, st.rtl, &st.tokens);
                                        if !on_btn && point_in(br, x, y) {
                                            o.pressed_btn = true;
                                            o.dirty = true;
                                            on_btn = true;
                                        } else if !on_btn && has_later && point_in(lr, x, y) {
                                            o.pressed_later = true;
                                            o.dirty = true;
                                            on_btn = true;
                                        }
                                    }
                                }
                                if !on_btn {
                                    if let Some(m) = card_motion_mut(st, target) {
                                        m.set_pressed(true, reduced);
                                    }
                                }
                                st.capture = Some(PointerCaptureState {
                                    target,
                                    generation,
                                    start_x_dip: x,
                                    start_y_dip: y,
                                    drag_active: false,
                                    started_on_button: on_btn,
                                });
                                should_capture = true;
                                schedule_next_expiry_timer(st);
                                arm_frame_clock(st);
                                if st.use_win11_card_layers {
                                    let _ = sync_win11_card_layers(st);
                                } else {
                                    let _ = render_win10_fallback(st);
                                }
                            }
                        }
                    }
                });
                if should_capture {
                    let _ = SetCapture(hwnd);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let px = (lparam.0 & 0xFFFF) as i16 as f32;
                let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                let mut deferred: Option<DeferredBannerCallback> = None;
                let mut had_capture = false;
                BANNER_HOST.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let Some(cap) = st.capture.take() else {
                                return;
                            };
                            had_capture = true;
                            let scale = (st.dpi / 96.0).max(1.0);
                            let x = px / scale;
                            let y = py / scale;
                            let reduced = !st.tokens.motion.enabled;
                            let now = Instant::now();

                            if let Some(ref mut o) = st.pinned_offer {
                                if o.pressed_btn || o.pressed_later {
                                    o.pressed_btn = false;
                                    o.pressed_later = false;
                                    o.dirty = true;
                                }
                            }

                            if cap.drag_active {
                                let w = card_width_dip(st, cap.target);
                                let dismissed = card_motion_mut(st, cap.target)
                                    .map(|m| m.end_drag(w, now, reduced))
                                    .unwrap_or(false);
                                if dismissed {
                                    match cap.target {
                                        CardTarget::Offer => {
                                            if let Some(ref mut o) = st.pinned_offer {
                                                o.on_action = None;
                                                if let Some(dis) = o.on_dismiss.take() {
                                                    deferred = Some(
                                                        DeferredBannerCallback::OfferOnce(dis),
                                                    );
                                                }
                                            }
                                        }
                                        CardTarget::Status => {}
                                        CardTarget::App(idx) => {
                                            if let Some(it) = st.items.get(idx) {
                                                deferred =
                                                    Some(DeferredBannerCallback::AppDismiss(it.id));
                                            }
                                        }
                                    }
                                    reflow_slot_targets(st, now);
                                }
                                arm_frame_clock(st);
                                schedule_next_expiry_timer(st);
                                if st.use_win11_card_layers {
                                    let _ = sync_win11_card_layers(st);
                                } else {
                                    let _ = render_win10_fallback(st);
                                }
                                return;
                            }

                            if let Some(m) = card_motion_mut(st, cap.target) {
                                m.set_pressed(false, reduced);
                            }
                            if let Some((hit_target, hit_gen, r)) = hit_test_card(st, x, y) {
                                let click_armed_at = match hit_target {
                                    CardTarget::Offer => st
                                        .pinned_offer
                                        .as_ref()
                                        .map(|o| o.click_armed_at)
                                        .unwrap_or(now),
                                    CardTarget::Status => st
                                        .status_slot
                                        .as_ref()
                                        .map(|s| s.click_armed_at)
                                        .unwrap_or(now),
                                    CardTarget::App(idx) => {
                                        st.items.get(idx).map(|it| it.click_armed_at).unwrap_or(now)
                                    }
                                };
                                let valid_click = is_valid_card_click(
                                    cap.start_x_dip,
                                    cap.start_y_dip,
                                    x,
                                    y,
                                    cap.drag_active,
                                    hit_target == cap.target,
                                    hit_gen == cap.generation,
                                    now,
                                    click_armed_at,
                                );
                                if valid_click {
                                    let is_close = close_hit_circle(r, st.rtl, x, y);
                                    match hit_target {
                                        CardTarget::Offer => {
                                            if let Some(ref mut o) = st.pinned_offer {
                                                let has_later = !o.later_label.is_empty();
                                                let (br, lr, _) = offer_button_rects(
                                                    r, has_later, st.rtl, &st.tokens,
                                                );
                                                let hit_later = has_later && point_in(lr, x, y);
                                                let hit_btn = point_in(br, x, y);
                                                if is_close || hit_later {
                                                    o.motion.begin_exit(reduced);
                                                    o.on_action = None;
                                                    if let Some(dis) = o.on_dismiss.take() {
                                                        deferred = Some(
                                                            DeferredBannerCallback::OfferOnce(dis),
                                                        );
                                                    }
                                                } else if hit_btn || o.subtitle.is_empty() {
                                                    o.motion.begin_exit(reduced);
                                                    o.on_dismiss = None;
                                                    if let Some(act) = o.on_action.take() {
                                                        deferred = Some(
                                                            DeferredBannerCallback::OfferOnce(act),
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                        CardTarget::Status => {
                                            if let Some(ref mut s) = st.status_slot {
                                                s.motion.begin_exit(reduced);
                                            }
                                        }
                                        CardTarget::App(idx) => {
                                            if let Some(it) = st.items.get_mut(idx) {
                                                it.motion.begin_exit(reduced);
                                                if is_close {
                                                    deferred = Some(
                                                        DeferredBannerCallback::AppDismiss(it.id),
                                                    );
                                                } else {
                                                    deferred =
                                                        Some(DeferredBannerCallback::AppClick(
                                                            BannerClickInfo {
                                                                id: it.id,
                                                                app_name: it.app_name.clone(),
                                                                aumid: it.aumid.clone(),
                                                                title: it.title.clone(),
                                                                body: it.body.clone(),
                                                                launch_arg: it.launch_arg.clone(),
                                                            },
                                                        ));
                                                }
                                            }
                                        }
                                    }
                                    reflow_slot_targets(st, now);
                                }
                            }
                            arm_frame_clock(st);
                            schedule_next_expiry_timer(st);
                            if st.use_win11_card_layers {
                                let _ = sync_win11_card_layers(st);
                            } else {
                                let _ = render_win10_fallback(st);
                            }
                        }
                    }
                });
                if had_capture {
                    let _ = ReleaseCapture();
                }
                if let Some(cb) = deferred {
                    run_deferred_callback(cb);
                }
                LRESULT(0)
            }
            WM_CAPTURECHANGED | WM_CANCELMODE => {
                BANNER_HOST.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            cancel_active_capture_and_drag(st);
                        }
                    }
                });
                LRESULT(0)
            }
            WM_ACTIVATEAPP if wparam.0 == 0 => {
                // Alt+Tab / app switch: release any active drag capture cleanly so a card never sticks.
                let had_cap = BANNER_HOST.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let had = st.capture.is_some();
                            cancel_active_capture_and_drag(st);
                            return had;
                        }
                    }
                    false
                });
                if had_cap {
                    let _ = ReleaseCapture();
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

/// Registers legacy ID-based notification click & dismiss callbacks.
pub fn set_notification_banner_callbacks(
    on_click: Box<dyn Fn(u32) + Send + Sync>,
    on_dismiss: Box<dyn Fn(u32) + Send + Sync>,
) {
    let click_arc: Arc<dyn Fn(u32) + Send + Sync> = Arc::from(on_click);
    let dismiss_arc: Arc<dyn Fn(u32) + Send + Sync> = Arc::from(on_dismiss);
    BANNER_ON_CLICK.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            *g = Some(click_arc);
        }
    });
    BANNER_ON_DISMISS.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            *g = Some(dismiss_arc);
        }
    });
}

/// Registers the rich click callback receiving full notification metadata (app, AUMID, title,
/// body, validated `launch_arg`) for safe click-to-open.
pub fn set_notification_banner_click_info_callback(
    on_click: Box<dyn Fn(BannerClickInfo) + Send + Sync>,
) {
    let arc: BannerClickInfoCb = Arc::from(on_click);
    BANNER_ON_CLICK_INFO.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            *g = Some(arc);
        }
    });
}

/// Suppresses or restores Glass Banners during fullscreen game silence.
pub fn set_notification_banner_fullscreen_hidden(hidden: bool) {
    BANNER_HOST.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                if st.fullscreen_hidden == hidden {
                    return;
                }
                st.fullscreen_hidden = hidden;
                if hidden {
                    hide_to_cooldown(st);
                } else if has_any_card(st) && !st.session_locked {
                    layout_and_show(st, false);
                    arm_frame_clock(st);
                }
            }
        }
    });
}

/// Handles `WTS_SESSION_LOCK` / unlock cleanly: cancels any active pointer drag/capture, hides
/// overlays on lock without leaking handles, and resumes cleanly on unlock.
pub fn handle_banner_session_lock(locked: bool) {
    BANNER_HOST.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                st.session_locked = locked;
                if locked {
                    cancel_active_capture_and_drag(st);
                    hide_to_cooldown(st);
                } else if has_any_card(st) && !st.fullscreen_hidden {
                    layout_and_show(st, true);
                    arm_frame_clock(st);
                }
            }
        }
    });
}

/// Handles `WM_DISPLAYCHANGE` / monitor unplug cleanly: cancels capture, refreshes target monitor
/// geometry, marks surfaces dirty for new DPI, and repositions safely inside the new work area.
pub fn handle_banner_display_change() {
    BANNER_HOST.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                cancel_active_capture_and_drag(st);
                st.locked_monitor = None;
                st.last_rgn_key.clear();
                mark_all_cards_dirty(st);
                if has_any_card(st) && !st.fullscreen_hidden && !st.session_locked {
                    layout_and_show(st, true);
                    arm_frame_clock(st);
                }
            }
        }
    });
}

/// Live-updates open banner styling/position/RTL when Settings or OS theme changes.
pub fn update_notification_banner_style(
    position: NotificationBannerPosition,
    theme: &ThemeConfig,
    rtl: bool,
) {
    BANNER_HOST.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                let pos_changed = st.position != position || st.rtl != rtl;
                st.position = position;
                st.theme = theme.clone();
                st.tokens = DesignTokens::over_backdrop(theme, st.backdrop_luma);
                st.rtl = rtl;
                mark_all_cards_dirty(st);
                if has_any_card(st) && !st.fullscreen_hidden && !st.session_locked {
                    layout_and_show(st, pos_changed);
                }
            }
        }
    });
}

/// Pushes or updates the Channel 3 pinned interactive action offer at the top of the stack.
pub fn show_action_offer_banner(req: ActionOfferRequest<'_>) {
    if !validate_card_payload(req.title, req.subtitle, false) {
        DROPPED_INVALID_CARDS.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let tokens = DesignTokens::from_theme(req.theme);
    let reduced = !tokens.motion.enabled;
    let has_sub = !req.subtitle.trim().is_empty();
    let h_dip = offer_h_dip(has_sub, &tokens);
    let axis = anchor_slide_axis(req.position, req.rtl);

    BANNER_HOST.with(|cell| {
        let Ok(mut g) = cell.try_borrow_mut() else {
            return;
        };
        let Some(st) = ensure_host_created(&mut g, req.position, tokens, req.rtl, req.lang) else {
            return;
        };
        let pos_changed = st.position != req.position || st.rtl != req.rtl;
        st.position = req.position;
        st.theme = req.theme.clone();
        st.tokens = DesignTokens::over_backdrop(req.theme, st.backdrop_luma);
        st.rtl = req.rtl;
        st.lang = req.lang;
        if st.fullscreen_hidden || st.session_locked {
            return;
        }
        let now = Instant::now();
        let dwell = Duration::from_millis(req.timeout_ms.clamp(4_000, 30_000) as u64);
        let gen = next_gen(st);
        if let Some(ref mut existing) = st.pinned_offer {
            existing.generation = gen;
            existing.title = req.title.trim().to_string();
            existing.subtitle = req.subtitle.trim().to_string();
            existing.action_label = req.action_label.trim().to_string();
            existing.later_label = req.later_label.trim().to_string();
            existing.height_dip = h_dip;
            existing.remaining = dwell;
            existing.last_tick = now;
            existing.dirty = true;
            existing.on_action = Some(req.on_action);
            existing.on_dismiss = req.on_dismiss;
            existing.motion.begin_enter(axis, reduced);
            existing.motion.trigger_replace_pulse(reduced);
        } else {
            let offer_start_y = initial_slot_y_dip(st.position, st.h_dip, 0.0, h_dip);
            st.pinned_offer = Some(ActionOfferItem {
                generation: gen,
                title: req.title.trim().to_string(),
                subtitle: req.subtitle.trim().to_string(),
                action_label: req.action_label.trim().to_string(),
                later_label: req.later_label.trim().to_string(),
                height_dip: h_dip,
                remaining: dwell,
                last_tick: now,
                click_armed_at: now + CLICK_ARM_GRACE,
                motion: CardMotion::new_preparing(offer_start_y, axis, reduced),
                pool_idx: None,
                painted_ready: false,
                dirty: true,
                hover_btn: false,
                hover_later: false,
                hover_close: false,
                pressed_btn: false,
                pressed_later: false,
                on_action: Some(req.on_action),
                on_dismiss: req.on_dismiss,
            });
        }
        layout_and_show(st, pos_changed);
        arm_frame_clock(st);
    });
}

/// Dismisses any active Channel 3 pinned action offer cleanly.
pub fn dismiss_action_offer_banner() {
    BANNER_HOST.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                if let Some(ref mut o) = st.pinned_offer {
                    o.on_action = None;
                    o.on_dismiss = None;
                    let reduced = !st.tokens.motion.enabled;
                    o.motion.begin_exit(reduced);
                    reflow_slot_targets(st, Instant::now());
                    arm_frame_clock(st);
                }
            }
        }
    });
}

/// Pushes or replaces IN PLACE the Channel 1 compact right-aligned system status pill.
/// Rapid updates (volume/brightness keys, Bluetooth connect/disconnect, Energy Saver, layout)
/// smoothly morph width, crossfade, and micro-pulse in place with a monotonic generation guard.
pub fn show_status_banner(req: StatusBannerRequest<'_>) {
    let clean_title = req.title.trim();
    let clean_sub = req.subtitle.trim();
    let has_level_bar = req.level.is_some();
    if !validate_card_payload(clean_title, clean_sub, has_level_bar) {
        DROPPED_INVALID_CARDS.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let tokens = DesignTokens::from_theme(req.theme);
    let reduced = !tokens.motion.enabled;
    let has_sub = !clean_sub.is_empty() && !has_level_bar;
    let h_dip = status_h_dip(req.kind, has_sub, has_level_bar, &tokens);
    let axis = anchor_slide_axis(req.position, req.rtl);
    let tone = resolve_status_semantic_tone(
        req.kind,
        req.semantic_tone,
        clean_title,
        clean_sub,
        req.level_muted,
    );
    let target_level = req
        .level
        .map(|v| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        })
        .unwrap_or(0.0);

    BANNER_HOST.with(|cell| {
        let Ok(mut g) = cell.try_borrow_mut() else {
            return;
        };
        let Some(st) = ensure_host_created(&mut g, req.position, tokens, req.rtl, req.lang) else {
            return;
        };
        let pos_changed = st.position != req.position || st.rtl != req.rtl;
        st.position = req.position;
        st.theme = req.theme.clone();
        st.tokens = DesignTokens::over_backdrop(req.theme, st.backdrop_luma);
        st.rtl = req.rtl;
        st.lang = req.lang;
        if st.fullscreen_hidden || st.session_locked {
            return;
        }

        let measured_w = measure_status_text_dip(st, clean_title, clean_sub, has_level_bar);
        let desired_w = if req.kind == StatusEventKind::Layout && !has_sub && !has_level_bar {
            let badge_sz = (h_dip - 12.0).clamp(20.0, STATUS_BADGE_LAYOUT_DIP + 4.0);
            let pad_lead = ((h_dip - badge_sz) * 0.5).max(5.0);
            let pad_trail = st.tokens.space.md;
            let text_w = measured_w
                .filter(|w| w.is_finite() && *w > 0.0)
                .unwrap_or_else(|| estimate_text_width_dip(clean_title, st.tokens.typography.body));
            (pad_lead + badge_sz + 7.5 + text_w + pad_trail + 2.0)
                .clamp(66.0, 128.0)
                .round()
        } else {
            compute_status_pill_width_dip(
                clean_title,
                clean_sub,
                has_level_bar,
                measured_w,
                &st.tokens,
            )
        };
        let now = Instant::now();
        // When GlassShell emits an authoritative Power status pill (e.g. "Charging (AC)"),
        // cleanly dismiss stale OEM power/battery banners (e.g. "Using Battery Power") so
        // contradictory power notices never appear stacked on screen simultaneously.
        if req.kind == StatusEventKind::Power {
            for it in &mut st.items {
                if it.motion.state != CardLifecycleState::Exiting
                    && is_power_state_app_banner(it.category, &it.title, &it.body)
                {
                    it.motion.begin_exit(reduced);
                }
            }
            st.pending_queue
                .retain(|q| !is_power_state_app_banner(q.category, &q.title, &q.body));
        }
        let dwell = Duration::from_millis(req.dwell_ms.clamp(900, 10_000) as u64);
        let gen = next_gen(st);

        let preceding = st
            .pinned_offer
            .as_ref()
            .filter(|o| o.motion.state != CardLifecycleState::Exiting)
            .map(|o| o.height_dip + BANNER_GAP_DIP)
            .unwrap_or(0.0);
        let start_y = initial_slot_y_dip(st.position, st.h_dip, preceding, h_dip);

        if let Some(ref mut existing) = st.status_slot {
            let content_changed = existing.title != clean_title
                || existing.subtitle != clean_sub
                || existing.kind != req.kind
                || existing.has_level_bar != has_level_bar;
            if content_changed && !has_level_bar {
                existing.prev_title = Some(existing.title.clone());
                existing.prev_subtitle = Some(existing.subtitle.clone());
            } else if has_level_bar {
                existing.prev_title = None;
                existing.prev_subtitle = None;
            }
            existing.generation = gen;
            existing.kind = req.kind;
            existing.tone = tone;
            existing.title = clean_title.to_string();
            existing.subtitle = clean_sub.to_string();
            existing.has_level_bar = has_level_bar;
            existing.level_muted = req.level_muted;
            if reduced {
                existing.level_s.snap(target_level);
                existing.width_s.snap(desired_w);
            } else {
                existing.level_s.config = glass_gfx::snappy_spring(true);
                existing.level_s.set_target(target_level);
                existing.width_s.config = SpringConfig::CARD_REFLOW;
                existing.width_s.set_target(desired_w);
            }
            existing.height_dip = h_dip;
            existing.remaining = dwell;
            existing.last_tick = now;
            existing.dirty = true;
            // Safe replace-in-place: keep previous painted surface intact until new frame swaps atomically!
            existing.motion.trigger_replace_pulse(reduced);
        } else {
            let width_s = Spring::new(desired_w, SpringConfig::CARD_REFLOW);
            let level_s = Spring::new(target_level, glass_gfx::snappy_spring(true));
            st.status_slot = Some(StatusBannerItem {
                generation: gen,
                kind: req.kind,
                tone,
                title: clean_title.to_string(),
                subtitle: clean_sub.to_string(),
                prev_title: None,
                prev_subtitle: None,
                has_level_bar,
                level_muted: req.level_muted,
                level_s,
                height_dip: h_dip,
                width_s,
                remaining: dwell,
                last_tick: now,
                click_armed_at: now + CLICK_ARM_GRACE,
                motion: CardMotion::new_preparing(start_y, axis, reduced),
                pool_idx: None,
                painted_ready: false,
                dirty: true,
                hover_close: false,
            });
        }
        layout_and_show(st, pos_changed);
        arm_frame_clock(st);
    });
}

/// Pushes a Channel 2 App/OS notification card with full category, AUMID, optional validated
/// `launch_arg`, thumbnail, and locale metadata.
pub fn show_notification_banner_ex(payload: BannerPayload<'_>) {
    if !validate_card_payload(payload.title, payload.body, false)
        && !validate_card_payload(payload.app_name, "", false)
    {
        DROPPED_INVALID_CARDS.fetch_add(1, Ordering::Relaxed);
        return;
    }
    let tokens = DesignTokens::from_theme(payload.theme);
    let reduced = !tokens.motion.enabled;
    let axis = anchor_slide_axis(payload.position, payload.rtl);

    BANNER_HOST.with(|cell| {
        let Ok(mut g) = cell.try_borrow_mut() else {
            return;
        };
        let Some(st) =
            ensure_host_created(&mut g, payload.position, tokens, payload.rtl, payload.lang)
        else {
            return;
        };
        let pos_changed = st.position != payload.position || st.rtl != payload.rtl;
        st.position = payload.position;
        st.theme = payload.theme.clone();
        st.tokens = DesignTokens::over_backdrop(payload.theme, st.backdrop_luma);
        st.rtl = payload.rtl;
        st.lang = payload.lang;
        if st.fullscreen_hidden || st.session_locked {
            return;
        }
        let mut preceding = 0.0_f32;
        if let Some(ref o) = st.pinned_offer {
            if o.motion.state != CardLifecycleState::Exiting {
                preceding += o.height_dip + BANNER_GAP_DIP;
            }
        }
        if let Some(ref s) = st.status_slot {
            if s.motion.state != CardLifecycleState::Exiting {
                preceding += s.height_dip + BANNER_GAP_DIP;
            }
        }
        let ch = card_h_dip(&st.tokens);
        let start_y = initial_slot_y_dip(st.position, st.h_dip, preceding, ch);
        let has_top_card = st
            .pinned_offer
            .as_ref()
            .is_some_and(|o| o.motion.state != CardLifecycleState::Exiting)
            || st
                .status_slot
                .as_ref()
                .is_some_and(|s| s.motion.state != CardLifecycleState::Exiting);
        let max_vis = max_visible_app_banners(st.position, has_top_card);
        if !push_or_coalesce_app_banner_with_limit(
            &mut st.items,
            &mut st.pending_queue,
            &mut st.next_generation,
            payload.id,
            payload.app_name,
            payload.aumid,
            payload.launch_arg,
            payload.category,
            payload.title,
            payload.body,
            payload.thumbnail_rgba,
            start_y,
            axis,
            reduced,
            Instant::now(),
            max_vis,
        ) {
            return;
        }
        layout_and_show(st, pos_changed);
        arm_frame_clock(st);
    });
}

/// Pushes a Channel 2 App/OS notification card into the Liquid Glass banner stack.
pub fn show_notification_banner(
    id: u32,
    app_name: &str,
    title: &str,
    body: &str,
    position: NotificationBannerPosition,
    theme: &ThemeConfig,
    rtl: bool,
) {
    let category = glass_win_shell::classify_notification_category(app_name, "", title, body);
    show_notification_banner_ex(BannerPayload {
        id,
        app_name,
        aumid: "",
        launch_arg: None,
        category,
        title,
        body,
        thumbnail_rgba: None,
        position,
        theme,
        rtl,
        lang: UiLang::En,
    });
}

/// Clears only Channel 2 App/OS cards and pending queue (leaving any pinned offer or status pill intact).
pub fn clear_app_notification_banners() {
    BANNER_HOST.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                if st.items.is_empty() && st.pending_queue.is_empty() {
                    return;
                }
                for mut it in st.items.drain(..) {
                    release_pool_slot(&mut st.card_pool, &mut it.pool_idx);
                }
                st.pending_queue.clear();
                if has_any_card(st) {
                    layout_and_show(st, false);
                    arm_frame_clock(st);
                } else {
                    hide_to_cooldown(st);
                }
            }
        }
    });
}

/// Returns `true` ONLY while at least one banner card/slot has an active spring/fade transition.
pub fn is_notification_banners_animating() -> bool {
    BANNER_HOST.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| {
                g.as_ref().map(|st| {
                    st.frame_clock.is_armed() && !st.fullscreen_hidden && !st.session_locked
                })
            })
            .unwrap_or(false)
    })
}

/// Advances all Glass Banner stack animations by one display-synced frame (`FrameClock` monotonic
/// `dt` clamped `<= 50 ms`, with finite/3.0 s watchdog failsafe). Updates only DirectComposition
/// visual transforms/opacities during slides/reflows/exits and disarms to 0% idle CPU on settle.
pub fn step_notification_banners_frame() -> bool {
    BANNER_HOST.with(|cell| {
        let Ok(mut g) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(st) = g.as_mut() else {
            return false;
        };
        if st.fullscreen_hidden || st.session_locked || !has_any_card(st) {
            hide_to_cooldown(st);
            return false;
        }
        let now = Instant::now();
        let Some(dt) = st.frame_clock.tick(now) else {
            if st.frame_clock.take_watchdog_tripped() {
                if let Some(ref mut o) = st.pinned_offer {
                    o.motion.force_snap_to_finite_targets();
                }
                if let Some(ref mut s) = st.status_slot {
                    s.motion.force_snap_to_finite_targets();
                    s.width_s.snap(s.width_s.target);
                    s.level_s.snap(s.level_s.target);
                }
                for it in &mut st.items {
                    it.motion.force_snap_to_finite_targets();
                }
                if st
                    .pinned_offer
                    .as_ref()
                    .is_some_and(|o| o.motion.is_exited())
                {
                    if let Some(mut o) = st.pinned_offer.take() {
                        release_pool_slot(&mut st.card_pool, &mut o.pool_idx);
                    }
                }
                if st
                    .status_slot
                    .as_ref()
                    .is_some_and(|s| s.motion.is_exited())
                {
                    if let Some(mut s) = st.status_slot.take() {
                        release_pool_slot(&mut st.card_pool, &mut s.pool_idx);
                    }
                }
                let mut kept = VecDeque::with_capacity(st.items.len());
                for mut it in st.items.drain(..) {
                    if it.motion.is_exited() {
                        release_pool_slot(&mut st.card_pool, &mut it.pool_idx);
                    } else {
                        kept.push_back(it);
                    }
                }
                st.items = kept;
                if !has_any_card(st) {
                    hide_to_cooldown(st);
                } else {
                    if st.use_win11_card_layers {
                        let _ = sync_win11_card_layers(st);
                    } else {
                        let _ = render_win10_fallback(st);
                    }
                    sync_settled_hit_region(st);
                }
            }
            return false;
        };

        let reduced = !st.tokens.motion.enabled;
        let mut still = false;
        let mut removed_any = false;

        if let Some(ref mut offer) = st.pinned_offer {
            still |= offer.motion.step(dt, reduced);
            if offer.motion.is_exited() {
                if let Some(mut old) = st.pinned_offer.take() {
                    release_pool_slot(&mut st.card_pool, &mut old.pool_idx);
                }
                removed_any = true;
            }
        }
        if let Some(ref mut status) = st.status_slot {
            still |= status.motion.step(dt, reduced);
            if !reduced {
                still |= status.width_s.step(dt);
                if status.has_level_bar {
                    still |= status.level_s.step(dt);
                }
            } else {
                status.width_s.snap(status.width_s.target);
                status.level_s.snap(status.level_s.target);
            }
            if status.motion.content_fade.is_settled() {
                status.prev_title = None;
                status.prev_subtitle = None;
            }
            if status.motion.is_exited() {
                if let Some(mut old) = st.status_slot.take() {
                    release_pool_slot(&mut st.card_pool, &mut old.pool_idx);
                }
                removed_any = true;
            }
        }

        let mut kept = VecDeque::with_capacity(st.items.len());
        for mut it in st.items.drain(..) {
            still |= it.motion.step(dt, reduced);
            if it.motion.is_exited() {
                release_pool_slot(&mut st.card_pool, &mut it.pool_idx);
                removed_any = true;
            } else {
                kept.push_back(it);
            }
        }
        st.items = kept;

        if removed_any && promote_pending_if_space(st, now) {
            still = true;
        }

        if !has_any_card(st) {
            hide_to_cooldown(st);
            return false;
        }

        if removed_any {
            reflow_slot_targets(st, now);
            still |= has_any_animating_card(st);
            schedule_next_expiry_timer(st);
        }

        if st.use_win11_card_layers {
            let _ = sync_win11_card_layers(st);
        } else {
            let _ = render_win10_fallback(st);
        }

        if removed_any || (!still && !has_any_animating_card(st)) {
            sync_settled_hit_region(st);
        }

        if !still && !has_any_animating_card(st) {
            st.frame_clock.disarm();
            return false;
        }
        true
    })
}

/// Drops the banner HWND, pooled card layers, and GPU surfaces cleanly on shutdown or disable.
pub fn destroy_notification_banners() {
    let mut had_gpu = false;
    BANNER_HOST.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(mut st) = g.take() {
                // SAFETY: `st.hwnd` is an owned UI-thread HWND; drop visuals before DestroyWindow.
                unsafe {
                    let _ = KillTimer(st.hwnd, TIMER_BANNER_TICK);
                    let _ = KillTimer(st.hwnd, TIMER_BANNER_COOLDOWN);
                    if st.capture.is_some() {
                        let _ = ReleaseCapture();
                    }
                }
                st.pinned_offer = None;
                st.status_slot = None;
                st.items.clear();
                st.pending_queue.clear();
                had_gpu = !st.card_pool.is_empty() || st.fallback_surface.is_some();
                st.card_pool.clear();
                st.backdrop = None;
                st.fallback_surface = None;
                unsafe {
                    if !st.hwnd.0.is_null() && IsWindow(st.hwnd).as_bool() {
                        let _ = DestroyWindow(st.hwnd);
                    }
                }
            }
        }
    });
    if had_gpu {
        glass_gfx::trim_gpu_memory();
    }
    crate::layout_indicator::report_banner_obstacle(BannerObstacleSource::NotificationBanner, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn composite_over(fg: D2D1_COLOR_F, bg: D2D1_COLOR_F) -> D2D1_COLOR_F {
        let a = fg.a.clamp(0.0, 1.0);
        D2D1_COLOR_F {
            r: fg.r * a + bg.r * (1.0 - a),
            g: fg.g * a + bg.g * (1.0 - a),
            b: fg.b * a + bg.b * (1.0 - a),
            a: 1.0,
        }
    }

    #[test]
    fn blank_card_invariant_rejects_empty_and_control_only_payloads() {
        assert!(!validate_card_payload("", "", false));
        assert!(!validate_card_payload("   \t\n ", "\u{0000}", false));
        assert!(validate_card_payload("AirPods Pro", "Disconnected", false));
        assert!(validate_card_payload("", "Disconnected", false));
        // Structured volume/brightness level bar is valid even without extra text.
        assert!(validate_card_payload("", "", true));
    }

    #[test]
    fn generation_guard_drops_stale_updates_during_rapid_bt_bounce() {
        // Rapid Bluetooth bounce: Connected (gen 1) -> Disconnected (gen 2) -> Connected (gen 3).
        let current_gen = 3u64;
        assert!(!apply_generation_guard(current_gen, 1));
        assert!(!apply_generation_guard(current_gen, 2));
        assert!(apply_generation_guard(current_gen, 3));
        assert!(apply_generation_guard(current_gen, 4));
    }

    #[test]
    fn compact_status_pill_width_hugs_content_and_right_aligns_to_anchor() {
        let tokens = DesignTokens::from_theme(&ThemeConfig::default());
        let w_uk = compute_status_pill_width_dip("UK", "", false, None, &tokens);
        let w_energy =
            compute_status_pill_width_dip("Energy Saver disabled", "", false, None, &tokens);
        let w_vol = compute_status_pill_width_dip("69%", "", true, None, &tokens);

        assert!(
            (COMPACT_STATUS_MIN_W_DIP..=104.0).contains(&w_uk),
            "UK pill should be sleek and compact, got {w_uk}"
        );
        assert!(
            w_uk + 70.0 < w_energy && w_energy + 100.0 < BANNER_W_DIP,
            "expected UK ({w_uk}) << Energy Saver disabled ({w_energy}) << full banner ({BANNER_W_DIP})"
        );
        assert!(
            (192.0..=245.0).contains(&w_vol),
            "volume level bar pill should stay compact, got {w_vol}"
        );

        // Right edge of compact pill MUST align identically with right edge of full app banner!
        let (_, right_uk) =
            align_card_x(w_uk, NotificationBannerPosition::TopRight, false, 0.0, 96.0);
        let (_, right_energy) = align_card_x(
            w_energy,
            NotificationBannerPosition::TopRight,
            false,
            0.0,
            96.0,
        );
        let (_, right_full) = align_card_x(
            BANNER_W_DIP,
            NotificationBannerPosition::TopRight,
            false,
            0.0,
            96.0,
        );
        assert!((right_uk - right_full).abs() < 0.01);
        assert!((right_energy - right_full).abs() < 0.01);

        // In RTL TopRight mirrors to left edge cleanly.
        let (left_uk_rtl, _) =
            align_card_x(w_uk, NotificationBannerPosition::TopRight, true, 0.0, 96.0);
        let (left_full_rtl, _) = align_card_x(
            BANNER_W_DIP,
            NotificationBannerPosition::TopRight,
            true,
            0.0,
            96.0,
        );
        assert!((left_uk_rtl - left_full_rtl).abs() < 0.01);
    }

    #[test]
    fn energy_saver_semantic_icon_reserves_green_for_enabled_and_amber_for_disabled() {
        assert_eq!(
            resolve_status_semantic_tone(
                StatusEventKind::Power,
                None,
                "Energy Saver enabled",
                "",
                false
            ),
            SemanticBadgeTone::Success
        );
        let disabled_tone = resolve_status_semantic_tone(
            StatusEventKind::Power,
            None,
            "Energy Saver disabled",
            "",
            false,
        );
        assert_ne!(disabled_tone, SemanticBadgeTone::Success);
        assert_eq!(disabled_tone, SemanticBadgeTone::Amber);

        assert_eq!(
            resolve_status_semantic_tone(
                StatusEventKind::Bluetooth,
                None,
                "AirPods Pro",
                "Disconnected",
                false
            ),
            SemanticBadgeTone::Neutral
        );
        assert_eq!(
            resolve_status_semantic_tone(
                StatusEventKind::Bluetooth,
                None,
                "AirPods Pro",
                "Connected · 85%",
                false
            ),
            SemanticBadgeTone::Accent
        );
    }

    #[test]
    fn bounded_queue_enforces_flood_cap_and_drops_oldest() {
        let mut items = VecDeque::new();
        let mut pending = VecDeque::new();
        let mut gen = 0u64;
        let t0 = Instant::now();

        for i in 1..=45u32 {
            let app = format!("App{i}");
            assert!(push_or_coalesce_app_banner(
                &mut items,
                &mut pending,
                &mut gen,
                i,
                &app,
                "",
                None,
                NotificationCategory::General,
                "Alert",
                "Body",
                None,
                SHADOW_PAD_TOP,
                AnchorSlideAxis::FromRight,
                false,
                t0,
            ));
        }
        assert_eq!(items.len(), MAX_VISIBLE_BANNERS);
        assert_eq!(pending.len(), MAX_PENDING_QUEUE);
        // Items 1..=3 are visible; items 4..=45 pushed into queue of 32 -> oldest (4..=13) dropped!
        assert_eq!(pending.front().map(|p| p.id), Some(14));
        assert_eq!(pending.back().map(|p| p.id), Some(45));
    }

    #[test]
    fn utility_state_updates_replace_without_unread_badge_and_center_cap_stays_compact() {
        let mut items = VecDeque::new();
        let mut pending = VecDeque::new();
        let mut gen = 0u64;
        let t0 = Instant::now();

        assert!(push_or_coalesce_app_banner_with_limit(
            &mut items,
            &mut pending,
            &mut gen,
            1,
            "PredatorSense",
            "",
            None,
            NotificationCategory::SystemUtility,
            "Using Battery Power",
            "System mode (On Battery Power): Balanced",
            None,
            SHADOW_PAD_TOP,
            AnchorSlideAxis::FromTop,
            false,
            t0,
            2,
        ));
        assert!(push_or_coalesce_app_banner_with_limit(
            &mut items,
            &mut pending,
            &mut gen,
            2,
            "PredatorSense",
            "",
            None,
            NotificationCategory::SystemUtility,
            "System Mode Resumed",
            "System mode (AC Plugged In): Turbo",
            None,
            SHADOW_PAD_TOP,
            AnchorSlideAxis::FromTop,
            false,
            t0,
            2,
        ));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "System Mode Resumed");
        assert_eq!(
            items[0].stack_count, 1,
            "state-replacement utility alerts should not show +1 unread badge"
        );
        assert!(is_power_state_app_banner(
            NotificationCategory::SystemUtility,
            "Using Battery Power",
            "System mode (On Battery Power): Balanced"
        ));
        assert!(!is_power_state_app_banner(
            NotificationCategory::Messenger,
            "Alex",
            "My battery is low"
        ));
        assert_eq!(
            max_visible_app_banners(NotificationBannerPosition::TopCenter, false),
            2
        );
        assert_eq!(
            max_visible_app_banners(NotificationBannerPosition::TopCenter, true),
            1
        );
        assert_eq!(
            max_visible_app_banners(NotificationBannerPosition::TopRight, true),
            MAX_VISIBLE_BANNERS
        );
    }

    #[test]
    fn click_vs_swipe_and_reflow_click_arm_grace_prevent_misclicks() {
        let t0 = Instant::now();
        let armed_at = t0 + CLICK_ARM_GRACE;

        // Within 150 ms reflow grace -> misclick blocked!
        assert!(!is_valid_card_click(
            100.0,
            50.0,
            101.0,
            50.5,
            false,
            true,
            true,
            t0 + Duration::from_millis(80),
            armed_at
        ));
        // After 150 ms grace with small pointer travel on same card + generation -> valid click!
        assert!(is_valid_card_click(
            100.0,
            50.0,
            103.0,
            52.0,
            false,
            true,
            true,
            t0 + Duration::from_millis(160),
            armed_at
        ));
        // Travel >= 7 DIP or active drag -> NOT a click!
        assert!(!is_valid_card_click(
            100.0,
            50.0,
            110.0,
            50.0,
            false,
            true,
            true,
            t0 + Duration::from_millis(200),
            armed_at
        ));
        assert!(!is_valid_card_click(
            100.0,
            50.0,
            101.0,
            50.0,
            true,
            true,
            true,
            t0 + Duration::from_millis(200),
            armed_at
        ));
        // Stale generation (card replaced mid-click) -> blocked!
        assert!(!is_valid_card_click(
            100.0,
            50.0,
            100.5,
            50.5,
            false,
            true,
            false,
            t0 + Duration::from_millis(200),
            armed_at
        ));
    }

    #[test]
    fn cooldown_pool_stays_warm_during_burst_and_releases_after_12s() {
        let mut pool = CooldownPoolState::new();
        let t0 = Instant::now();
        pool.on_card_active(3);
        assert_eq!(pool.lifecycle, CardLifecycleState::Visible);
        assert_eq!(pool.pool_len, 3);

        pool.on_all_exited(t0);
        assert_eq!(pool.lifecycle, CardLifecycleState::Cooldown);
        assert!(!pool.should_release(t0 + Duration::from_secs(5)));
        assert_eq!(pool.pool_len, 3);

        assert!(pool.should_release(t0 + Duration::from_secs(12)));
        pool.on_released();
        assert_eq!(pool.lifecycle, CardLifecycleState::Released);
        assert_eq!(pool.pool_len, 0);
    }

    #[test]
    fn glass_banner_subtitle_meets_wcag_aa_over_bright_pink_background() {
        let bright_pink = D2D1_COLOR_F {
            r: 0.973,
            g: 0.471,
            b: 0.659,
            a: 1.0,
        };
        for dark in [true, false] {
            let theme = ThemeConfig {
                dark_mode: dark,
                ..ThemeConfig::default()
            };
            let tokens = DesignTokens::from_theme(&theme);
            let (fill, title_ink, sub_ink, _) = banner_surface_and_ink(&tokens);
            let effective_bg = composite_over(fill, bright_pink);
            let effective_title = composite_over(title_ink, effective_bg);
            let effective_sub = composite_over(sub_ink, effective_bg);
            let title_cr = glass_gfx::contrast_ratio(effective_title, effective_bg);
            let sub_cr = glass_gfx::contrast_ratio(effective_sub, effective_bg);
            assert!(
                title_cr >= 7.0,
                "dark={dark} title contrast too low over bright pink: {title_cr:.2}"
            );
            assert!(
                sub_cr >= 5.0,
                "dark={dark} secondary subtitle contrast too low over bright pink: {sub_cr:.2}"
            );
        }
    }

    #[test]
    fn hover_pause_preserves_remaining_time_across_gaps() {
        let mut items = VecDeque::new();
        let mut pending = VecDeque::new();
        let mut gen = 0u64;
        let t0 = Instant::now();
        push_or_coalesce_app_banner(
            &mut items,
            &mut pending,
            &mut gen,
            1,
            "Clock",
            "",
            None,
            NotificationCategory::ReminderCalendar,
            "Standup",
            "In 5 minutes",
            None,
            6.0,
            AnchorSlideAxis::FromRight,
            false,
            t0,
        );
        assert_eq!(items[0].remaining, Duration::from_millis(7_000));
        advance_item_timers(&mut items, t0 + Duration::from_millis(1_500), false);
        assert_eq!(items[0].remaining, Duration::from_millis(5_500));
        advance_item_timers(&mut items, t0 + Duration::from_millis(5_000), true);
        assert_eq!(items[0].remaining, Duration::from_millis(5_500));
        items[0].remaining = Duration::from_millis(200);
        apply_leave_grace(&mut items, t0 + Duration::from_millis(5_100));
        assert_eq!(items[0].remaining, HOVER_LEAVE_GRACE);
    }

    #[test]
    fn messenger_alerts_coalesce_with_plus_n_counter_and_micro_pulse() {
        let mut items = VecDeque::new();
        let mut pending = VecDeque::new();
        let mut gen = 0u64;
        let t0 = Instant::now();
        push_or_coalesce_app_banner(
            &mut items,
            &mut pending,
            &mut gen,
            10,
            "Telegram",
            "",
            None,
            NotificationCategory::Messenger,
            "Alice",
            "Hey",
            None,
            6.0,
            AnchorSlideAxis::FromRight,
            false,
            t0,
        );
        push_or_coalesce_app_banner(
            &mut items,
            &mut pending,
            &mut gen,
            11,
            "telegram",
            "",
            Some("tg://resolve?domain=bob"),
            NotificationCategory::Messenger,
            "Bob",
            "Builds green!",
            None,
            6.0,
            AnchorSlideAxis::FromRight,
            false,
            t0 + Duration::from_millis(200),
        );
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, 11);
        assert_eq!(items[0].stack_count, 2);
        assert_eq!(items[0].title, "Bob");
        assert_eq!(
            items[0].launch_arg.as_deref(),
            Some("tg://resolve?domain=bob")
        );
        assert!(items[0].motion.pulse_scale.velocity > 0.5);
    }

    #[test]
    fn banner_anchor_mirrors_rtl_across_all_five_positions() {
        let work = RECT {
            left: -1920,
            top: 32,
            right: 0,
            bottom: 1080,
        };
        let m = 12;
        let extra = 24;
        let dock = 72;

        let (x_ltr, y_ltr, ax_ltr, ay_ltr) = compute_banner_anchor(
            NotificationBannerPosition::TopRight,
            false,
            work,
            m,
            extra,
            dock,
        );
        let (x_rtl, y_rtl, ax_rtl, ay_rtl) = compute_banner_anchor(
            NotificationBannerPosition::TopRight,
            true,
            work,
            m,
            extra,
            dock,
        );
        assert_eq!(x_ltr, -12);
        assert_eq!(ax_ltr, PopupAlignX::AlignRightToAnchor);
        assert_eq!(y_ltr, 68);
        assert_eq!(ay_ltr, PopupAlignY::BelowAnchor);
        assert_eq!(x_rtl, -1908);
        assert_eq!(ax_rtl, PopupAlignX::AlignLeftToAnchor);
        assert_eq!(y_rtl, 68);
        assert_eq!(ay_rtl, PopupAlignY::BelowAnchor);

        let (tc_ltr, _, tc_ax_ltr, _) = compute_banner_anchor(
            NotificationBannerPosition::TopCenter,
            false,
            work,
            m,
            extra,
            dock,
        );
        let (tc_rtl, _, tc_ax_rtl, _) = compute_banner_anchor(
            NotificationBannerPosition::TopCenter,
            true,
            work,
            m,
            extra,
            dock,
        );
        assert_eq!(tc_ltr, -960);
        assert_eq!(tc_rtl, -960);
        assert_eq!(tc_ax_ltr, PopupAlignX::CenterOnAnchor);
        assert_eq!(tc_ax_rtl, PopupAlignX::CenterOnAnchor);

        let (br_ltr, br_y_ltr, br_ax_ltr, br_ay_ltr) = compute_banner_anchor(
            NotificationBannerPosition::BottomRight,
            false,
            work,
            m,
            extra,
            dock,
        );
        let (br_rtl, br_y_rtl, br_ax_rtl, br_ay_rtl) = compute_banner_anchor(
            NotificationBannerPosition::BottomRight,
            true,
            work,
            m,
            extra,
            dock,
        );
        assert_eq!(br_ltr, -12);
        assert_eq!(br_ax_ltr, PopupAlignX::AlignRightToAnchor);
        assert_eq!(br_y_ltr, 1080 - m - dock);
        assert_eq!(br_ay_ltr, PopupAlignY::AboveAnchor);
        assert_eq!(br_rtl, -1908);
        assert_eq!(br_ax_rtl, PopupAlignX::AlignLeftToAnchor);
        assert_eq!(br_y_rtl, 1080 - m - dock);
        assert_eq!(br_ay_rtl, PopupAlignY::AboveAnchor);
    }

    #[test]
    fn obstacle_avoidance_shifts_away_from_overlapping_banner() {
        let work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let obs = [RECT {
            left: 1500,
            top: 40,
            right: 1900,
            bottom: 120,
        }];
        let shifted = avoid_banner_obstacles(50, 1532, 376, 88, work, 12, false, &obs);
        assert!(shifted >= 132);
    }

    #[test]
    fn all_five_banner_positions_place_cards_tightly_near_screen_edges() {
        let mon_rect = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        // TopBar reserves 36 px at top; 125% DPI (`scale = 1.25`).
        let work = RECT {
            left: 0,
            top: 36,
            right: 1920,
            bottom: 1080,
        };
        let scale = 1.25_f32;
        let canvas_h_dip = MAX_STACK_CANVAS_H_DIP;
        let h_px = (canvas_h_dip * scale).round() as i32;
        let card_h_dip = STATUS_TWO_LINE_H_DIP;
        let occ_px = (card_h_dip * scale).round() as i32;
        let dock_dip = 74.0;

        // TopCenter: visible card top must sit ~8 DIP (10 px) below work.top, NOT 65+ px down.
        let (_, tc_y, _, tc_h) = compute_host_window_origin_px(
            NotificationBannerPosition::TopCenter,
            false,
            work,
            mon_rect,
            scale,
            h_px,
            occ_px,
            0.0,
            dock_dip,
            &[],
        );
        let tc_slots = compute_slot_tops_dip(
            NotificationBannerPosition::TopCenter,
            tc_h as f32 / scale,
            &[card_h_dip],
        );
        let tc_vis_top = tc_y + (tc_slots[0] * scale).round() as i32;
        assert!(
            (tc_vis_top - work.top) >= 8 && (tc_vis_top - work.top) <= 14,
            "TopCenter card too low or clipped: work.top={}, vis_top={tc_vis_top}",
            work.top
        );

        // TopRight: visible card top must sit ~10 DIP (12-13 px) below work.top.
        let (_, tr_y, _, tr_h) = compute_host_window_origin_px(
            NotificationBannerPosition::TopRight,
            false,
            work,
            mon_rect,
            scale,
            h_px,
            occ_px,
            0.0,
            dock_dip,
            &[],
        );
        let tr_slots = compute_slot_tops_dip(
            NotificationBannerPosition::TopRight,
            tr_h as f32 / scale,
            &[card_h_dip],
        );
        let tr_vis_top = tr_y + (tr_slots[0] * scale).round() as i32;
        assert!(
            (tr_vis_top - work.top) >= 10 && (tr_vis_top - work.top) <= 16,
            "TopRight card too low or clipped: work.top={}, vis_top={tr_vis_top}",
            work.top
        );

        // BottomRight & BottomLeft: visible card bottom hugs work.bottom - 12 DIP (~15 px),
        // NOT floating 496 DIP higher near screen center!
        for pos in [
            NotificationBannerPosition::BottomRight,
            NotificationBannerPosition::BottomLeft,
        ] {
            let (_, by, _, bh) = compute_host_window_origin_px(
                pos,
                false,
                work,
                mon_rect,
                scale,
                h_px,
                occ_px,
                0.0,
                dock_dip,
                &[],
            );
            let slots = compute_slot_tops_dip(pos, bh as f32 / scale, &[card_h_dip, 88.0]);
            let vis_bot_first = by + ((slots[0] + card_h_dip) * scale).round() as i32;
            let gap_from_bottom = work.bottom - vis_bot_first;
            assert!(
                (12..=18).contains(&gap_from_bottom),
                "{pos:?} card should sit ~15 px above bottom edge, got gap={gap_from_bottom}"
            );
            assert!(
                slots[1] + 88.0 <= slots[0] - BANNER_GAP_DIP + 0.5,
                "{pos:?} second card must stack ABOVE the first card"
            );
        }

        // BottomCenter: visible card bottom sits ~12 DIP above the centered Dock clearance.
        let (_, bc_y, _, bc_h) = compute_host_window_origin_px(
            NotificationBannerPosition::BottomCenter,
            false,
            work,
            mon_rect,
            scale,
            h_px,
            occ_px,
            0.0,
            dock_dip,
            &[],
        );
        let bc_slots = compute_slot_tops_dip(
            NotificationBannerPosition::BottomCenter,
            bc_h as f32 / scale,
            &[card_h_dip],
        );
        let bc_vis_bot = bc_y + ((bc_slots[0] + card_h_dip) * scale).round() as i32;
        let expected_dock_px = (dock_dip * scale).round() as i32;
        let gap_above_dock = (work.bottom - expected_dock_px) - bc_vis_bot;
        assert!(
            (12..=18).contains(&gap_above_dock),
            "BottomCenter card should sit ~15 px above Dock, got gap={gap_above_dock}"
        );
    }
}
