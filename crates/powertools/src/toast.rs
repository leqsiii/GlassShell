//! Unified 4-channel notification & status routing plus animated bottom-center HUD fallback.
//!
//! Routing channels:
//! 1. `SystemStatus` (Bluetooth connect/disconnect, power/AC, volume/brightness/mute, Caps Lock,
//!    layout switch, Wi-Fi, timers, PowerTools feedback): Glass Island when active, otherwise the
//!    replaceable single status slot at the top of the top-right Glass Banner stack.
//! 2. `AppNotification` (bridged `wpndatabase.db` + WAL alerts): always top-right Glass Banner
//!    stack (bounded visible count with overflow in Notification Center).
//! 3. `ActionOffer` (interactive update offer pill): pinned at the top of the top-right Glass
//!    Banner anchor (above transient cards, longer dwell, hover-pause, never colliding).
//! 4. `InlineFeedback` (Settings / Color Editor / About controls): inline near the control;
//!    bottom-center HUD pill fallback is used ONLY when BOTH Glass Island AND Glass Banners are
//!    explicitly disabled.

use crate::glass_island::{
    current_glass_island_config, glass_island_flash_layout, glass_island_notify_bluetooth,
    glass_island_notify_level, glass_island_notify_power, glass_island_show_toast,
    is_glass_island_enabled, IslandBluetoothCard, IslandLevelCard, IslandPowerCard,
};
use crate::notif_banner::{
    dismiss_action_offer_banner, show_action_offer_banner, show_status_banner,
    validate_card_payload, ActionOfferRequest, StatusBannerRequest,
};
use glass_core::{NotificationBannerPosition, SemanticBadgeTone, ThemeConfig, UiLang};
use glass_gfx::{
    draw_specular_rim, floating_card_palette, monitor_from_cursor, os_backdrop_tier,
    AnchorSlideAxis, CardLifecycleState, CardMotion, DesignTokens, FontWeight, FrameClock,
    GfxSurface, GlassBackdropWindow, OsBackdropTier, RoundedBlurBackdrop, TextAlign,
};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ROUNDED_RECT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IsWindow, KillTimer, LoadCursorW, PostMessageW,
    RegisterClassExW, SetTimer, SetWindowPos, ShowWindow, HMENU, HWND_TOPMOST, IDC_ARROW,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WM_NULL, WM_TIMER, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

const TIMER_TOAST_HIDE: usize = 515;
const TIMER_TOAST_COOLDOWN: usize = 516;
const FALLBACK_COOLDOWN_MS: u32 = 12_000;
const FALLBACK_SLIDE_PAD_DIP: f32 = 18.0;

/// Logical 4-channel notification taxonomy eliminating stray bottom-center pills.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationChannel {
    /// Hardware & system status events (Bluetooth, power/AC, volume/mute/brightness, Caps Lock,
    /// keyboard layout, Wi-Fi, timer alerts, PowerTools hotkey confirmations).
    SystemStatus,
    /// App & OS notifications bridged from `wpndatabase.db` + WAL.
    AppNotification,
    /// Interactive action offers (e.g. update offer with primary/secondary actions).
    ActionOffer,
    /// In-window micro-feedback near a control (Settings, Color Editor, About, Calculator).
    InlineFeedback,
}

/// Semantic category for Channel 1 (`SystemStatus`) cards & vector badges.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusEventKind {
    Bluetooth,
    Power,
    Volume,
    Brightness,
    CapsLock,
    Layout,
    Network,
    Timer,
    Clipboard,
    WindowAction,
    System,
}

/// Resolved presentation target produced by [`resolve_notification_route`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationRouteTarget {
    /// Morph smoothly in place inside Glass Island (TopBar Notch or Standalone).
    GlassIsland,
    /// Replaceable single status slot at the top of the top-right Glass Banner stack.
    BannerStatusSlot,
    /// Bounded transient App & OS notification card in the top-right Glass Banner stack.
    BannerAppStack,
    /// Pinned interactive action offer at the top of the top-right Glass Banner anchor.
    BannerActionOffer,
    /// Rendered inline inside the originating window/control.
    InlineControl,
    /// Bottom-center HUD pill fallback (ONLY when BOTH Glass Island AND Glass Banners are disabled).
    BottomCenterFallback,
    /// Suppressed (notifications disabled, Focus/DND, or Game Silence).
    Suppressed,
}

/// Pure inputs to the 4-channel routing decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoutingContext {
    pub notifications_enabled: bool,
    pub island_active: bool,
    pub island_show_devices: bool,
    pub island_show_layout_flash: bool,
    pub banners_enabled: bool,
    pub suppressed: bool,
    pub has_inline_host: bool,
}

/// Pure, deterministic 4-channel router mapping every notification/status event to its exact slot.
pub fn resolve_notification_route(
    channel: NotificationChannel,
    kind: StatusEventKind,
    ctx: RoutingContext,
) -> NotificationRouteTarget {
    match channel {
        NotificationChannel::InlineFeedback => {
            if ctx.has_inline_host {
                return NotificationRouteTarget::InlineControl;
            }
            if !ctx.notifications_enabled || ctx.suppressed {
                return NotificationRouteTarget::Suppressed;
            }
            if ctx.island_active {
                NotificationRouteTarget::GlassIsland
            } else if ctx.banners_enabled {
                NotificationRouteTarget::BannerStatusSlot
            } else {
                NotificationRouteTarget::BottomCenterFallback
            }
        }
        NotificationChannel::ActionOffer => {
            if !ctx.notifications_enabled || ctx.suppressed {
                NotificationRouteTarget::Suppressed
            } else {
                NotificationRouteTarget::BannerActionOffer
            }
        }
        NotificationChannel::AppNotification => {
            if !ctx.notifications_enabled || ctx.suppressed || !ctx.banners_enabled {
                NotificationRouteTarget::Suppressed
            } else {
                NotificationRouteTarget::BannerAppStack
            }
        }
        NotificationChannel::SystemStatus => {
            if !ctx.notifications_enabled || ctx.suppressed {
                return NotificationRouteTarget::Suppressed;
            }
            let island_accepts = ctx.island_active
                && match kind {
                    StatusEventKind::Bluetooth | StatusEventKind::Power => ctx.island_show_devices,
                    StatusEventKind::Layout => ctx.island_show_layout_flash,
                    _ => true,
                };
            if island_accepts {
                NotificationRouteTarget::GlassIsland
            } else if ctx.banners_enabled {
                NotificationRouteTarget::BannerStatusSlot
            } else {
                NotificationRouteTarget::BottomCenterFallback
            }
        }
    }
}

#[derive(Debug, Clone)]
struct RoutingSnapshot {
    notifications_enabled: bool,
    banners_enabled: bool,
    banner_position: NotificationBannerPosition,
    rtl: bool,
    lang: UiLang,
    theme: ThemeConfig,
}

impl Default for RoutingSnapshot {
    fn default() -> Self {
        Self {
            notifications_enabled: true,
            banners_enabled: true,
            banner_position: NotificationBannerPosition::TopRight,
            rtl: false,
            lang: UiLang::En,
            theme: ThemeConfig::default(),
        }
    }
}

static ROUTING_SNAPSHOT: OnceLock<Mutex<RoutingSnapshot>> = OnceLock::new();
static OVERLAY_WAKE_HWND: AtomicIsize = AtomicIsize::new(0);

fn routing_snapshot_cell() -> &'static Mutex<RoutingSnapshot> {
    ROUTING_SNAPSHOT.get_or_init(|| Mutex::new(RoutingSnapshot::default()))
}

/// Registers the shell main-loop wake HWND so newly armed overlay animations start the
/// display-synced VBlank frame clock immediately without polling timers.
pub fn set_overlay_wake_hwnd(hwnd: isize) {
    OVERLAY_WAKE_HWND.store(hwnd, Ordering::Release);
}

/// Wakes the main message loop out of `GetMessageW` when an overlay arms its `FrameClock`.
pub fn wake_overlay_frame_clock() {
    let raw = OVERLAY_WAKE_HWND.load(Ordering::Acquire);
    if raw != 0 {
        // SAFETY: `IsWindow` guards against stale/destroyed HWNDs before posting a no-op wakeup.
        unsafe {
            let h = HWND(raw as *mut _);
            if IsWindow(h).as_bool() {
                let _ = PostMessageW(h, WM_NULL, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Synchronizes global 4-channel routing preferences from `AppConfig`.
pub fn set_notification_routing_config(
    notifications_enabled: bool,
    banners_enabled: bool,
    banner_position: NotificationBannerPosition,
    theme: &ThemeConfig,
    rtl: bool,
    lang: UiLang,
) {
    if let Ok(mut g) = routing_snapshot_cell().lock() {
        g.notifications_enabled = notifications_enabled;
        g.banners_enabled = banners_enabled;
        g.banner_position = banner_position;
        g.theme = theme.clone();
        g.rtl = rtl;
        g.lang = lang;
    }
}

pub(crate) fn current_routing_snapshot() -> (
    bool,
    bool,
    NotificationBannerPosition,
    bool,
    UiLang,
    ThemeConfig,
) {
    routing_snapshot_cell()
        .lock()
        .map(|g| {
            (
                g.notifications_enabled,
                g.banners_enabled,
                g.banner_position,
                g.rtl,
                g.lang,
                g.theme.clone(),
            )
        })
        .unwrap_or_else(|_| {
            let d = RoutingSnapshot::default();
            (
                d.notifications_enabled,
                d.banners_enabled,
                d.banner_position,
                d.rtl,
                d.lang,
                d.theme,
            )
        })
}

/// Builds the live [`RoutingContext`] from current Island state and routing preferences.
pub fn current_routing_context(suppressed: bool, has_inline_host: bool) -> RoutingContext {
    let (notifications_enabled, banners_enabled, _, _, _, _) = current_routing_snapshot();
    let island_cfg = current_glass_island_config();
    RoutingContext {
        notifications_enabled,
        island_active: is_glass_island_enabled(),
        island_show_devices: island_cfg.show_devices,
        island_show_layout_flash: island_cfg.show_layout_flash,
        banners_enabled,
        suppressed,
        has_inline_host,
    }
}

/// Structured Channel 1 hardware/system status payload.
pub struct StatusNoticePayload<'a> {
    pub kind: StatusEventKind,
    pub title: &'a str,
    pub subtitle: &'a str,
    pub dwell_ms: u32,
    pub theme: &'a ThemeConfig,
    pub rtl: bool,
    pub suppressed: bool,
}

impl<'a> StatusNoticePayload<'a> {
    pub fn concise(kind: StatusEventKind, title: &'a str, theme: &'a ThemeConfig) -> Self {
        let (_, _, _, rtl, _, _) = current_routing_snapshot();
        Self {
            kind,
            title,
            subtitle: "",
            dwell_ms: default_status_dwell_ms(kind),
            theme,
            rtl,
            suppressed: false,
        }
    }
}

/// Routes a Channel 1 system status event with an explicit semantic icon tone (e.g. reserving
/// green for enabled Energy Saver and warm amber/neutral for disabled Energy Saver).
pub fn emit_system_status_with_tone(
    payload: StatusNoticePayload<'_>,
    tone: Option<SemanticBadgeTone>,
) -> NotificationRouteTarget {
    emit_system_status_inner(payload, tone, None, false)
}

/// Routes a Channel 1 live volume or brightness level update with an animated level bar + `%`
/// inside Glass Island (when active), the compact top-right status pill (when banners are on),
/// or bottom-center fallback ONLY when both Island and Banners are explicitly disabled.
pub fn emit_level_status(
    is_brightness: bool,
    level: f32,
    muted: bool,
    label: &str,
    theme: &ThemeConfig,
    rtl: bool,
    suppressed: bool,
) -> NotificationRouteTarget {
    let clamped = if level.is_finite() {
        level.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let kind = if is_brightness {
        StatusEventKind::Brightness
    } else {
        StatusEventKind::Volume
    };
    let tone = if is_brightness {
        Some(SemanticBadgeTone::Amber)
    } else if muted {
        Some(SemanticBadgeTone::Neutral)
    } else {
        Some(SemanticBadgeTone::Accent)
    };
    let pct = (clamped * 100.0).round() as u8;
    let fallback_title = if label.trim().is_empty() {
        if is_brightness {
            format!("{pct}%")
        } else if muted {
            "0%".to_string()
        } else {
            format!("{pct}%")
        }
    } else {
        label.trim().to_string()
    };
    emit_system_status_inner(
        StatusNoticePayload {
            kind,
            title: &fallback_title,
            subtitle: "",
            dwell_ms: default_status_dwell_ms(kind),
            theme,
            rtl,
            suppressed,
        },
        tone,
        Some(clamped),
        muted,
    )
}

/// Returns the default dwell duration (ms) for each Channel 1 status category.
pub const fn default_status_dwell_ms(kind: StatusEventKind) -> u32 {
    match kind {
        StatusEventKind::Layout => 1_400,
        StatusEventKind::Volume | StatusEventKind::Brightness | StatusEventKind::CapsLock => 1_750,
        StatusEventKind::Clipboard | StatusEventKind::WindowAction => 1_900,
        StatusEventKind::Network | StatusEventKind::System => 2_400,
        StatusEventKind::Timer => 3_000,
        StatusEventKind::Power | StatusEventKind::Bluetooth => 3_400,
    }
}

/// Routes a Channel 1 hardware/system status event to Glass Island (when active), the replaceable
/// single status slot at the top of the top-right Glass Banner stack (when banners are enabled),
/// or the bottom-center fallback pill ONLY when both Island and Banners are explicitly disabled.
pub fn emit_system_status(payload: StatusNoticePayload<'_>) -> NotificationRouteTarget {
    emit_system_status_inner(payload, None, None, false)
}

fn emit_system_status_inner(
    payload: StatusNoticePayload<'_>,
    semantic_tone: Option<SemanticBadgeTone>,
    level: Option<f32>,
    level_muted: bool,
) -> NotificationRouteTarget {
    let title = payload.title.trim();
    let subtitle = payload.subtitle.trim();
    if !validate_card_payload(title, subtitle, level.is_some()) {
        return NotificationRouteTarget::Suppressed;
    }
    let ctx = current_routing_context(payload.suppressed, false);
    let target = resolve_notification_route(NotificationChannel::SystemStatus, payload.kind, ctx);
    let (_, _, banner_pos, snap_rtl, lang, _) = current_routing_snapshot();
    let rtl = payload.rtl || snap_rtl;
    match target {
        NotificationRouteTarget::GlassIsland => {
            if let Some(lv) = level {
                glass_island_notify_level(IslandLevelCard {
                    is_brightness: payload.kind == StatusEventKind::Brightness,
                    level: lv,
                    muted: level_muted,
                    label: title.to_string(),
                });
            } else if payload.kind == StatusEventKind::Layout {
                glass_island_flash_layout(title, payload.theme, rtl);
            } else {
                let text = if subtitle.is_empty() {
                    title.to_string()
                } else {
                    format!("{title} · {subtitle}")
                };
                glass_island_show_toast(&text, payload.theme, rtl);
            }
        }
        NotificationRouteTarget::BannerStatusSlot => {
            show_status_banner(StatusBannerRequest {
                kind: payload.kind,
                semantic_tone,
                title,
                subtitle,
                level,
                level_muted,
                dwell_ms: payload.dwell_ms.max(800),
                position: banner_pos,
                theme: payload.theme,
                rtl,
                lang,
            });
        }
        NotificationRouteTarget::BottomCenterFallback => {
            let text = if let Some(lv) = level {
                let pct = (lv.clamp(0.0, 1.0) * 100.0).round() as u8;
                if level_muted || title.contains('%') {
                    title.to_string()
                } else {
                    format!("{title} {pct}%")
                }
            } else if subtitle.is_empty() {
                title.to_string()
            } else {
                format!("{title} · {subtitle}")
            };
            show_bottom_center_fallback_pill(&text, payload.theme, payload.dwell_ms);
        }
        NotificationRouteTarget::Suppressed
        | NotificationRouteTarget::BannerAppStack
        | NotificationRouteTarget::BannerActionOffer
        | NotificationRouteTarget::InlineControl => {}
    }
    target
}

/// Routes a Bluetooth connect/disconnect/battery event (e.g. `AirPods Pro Connected`) through
/// Channel 1: Glass Island device card when active, replaceable top-right status slot otherwise,
/// or bottom-center fallback ONLY if both Island and Banners are disabled.
pub fn emit_bluetooth_status(
    mut card: IslandBluetoothCard,
    status_label: &str,
    theme: &ThemeConfig,
    rtl: bool,
    suppressed: bool,
) -> NotificationRouteTarget {
    // Hard non-empty invariant so a disconnect/bounce can never produce an empty pill.
    if card.name.trim().is_empty() {
        card.name = "Bluetooth".to_string();
    } else {
        card.name = card.name.trim().to_string();
    }
    let clean_status = if status_label.trim().is_empty() {
        if card.connected {
            "Connected"
        } else {
            "Disconnected"
        }
    } else {
        status_label.trim()
    };
    let ctx = current_routing_context(suppressed, false);
    let target = resolve_notification_route(
        NotificationChannel::SystemStatus,
        StatusEventKind::Bluetooth,
        ctx,
    );
    let (_, _, banner_pos, snap_rtl, lang, _) = current_routing_snapshot();
    let eff_rtl = rtl || snap_rtl;
    let subtitle = match (card.connected, card.pods, card.battery_pct) {
        (true, Some(pods), _) => {
            format!("{clean_status} · {}", pods.summary(lang.t("bt.case")))
        }
        (true, None, Some(pct)) => format!("{clean_status} · {pct}%"),
        _ => clean_status.to_string(),
    };
    let tone = if card.connected {
        SemanticBadgeTone::Accent
    } else {
        SemanticBadgeTone::Neutral
    };
    match target {
        NotificationRouteTarget::GlassIsland => {
            glass_island_notify_bluetooth(card);
        }
        NotificationRouteTarget::BannerStatusSlot => {
            show_status_banner(StatusBannerRequest {
                kind: StatusEventKind::Bluetooth,
                semantic_tone: Some(tone),
                title: &card.name,
                subtitle: &subtitle,
                level: None,
                level_muted: false,
                dwell_ms: default_status_dwell_ms(StatusEventKind::Bluetooth),
                position: banner_pos,
                theme,
                rtl: eff_rtl,
                lang,
            });
        }
        NotificationRouteTarget::BottomCenterFallback => {
            let msg = format!("{} · {subtitle}", card.name);
            show_bottom_center_fallback_pill(
                &msg,
                theme,
                default_status_dwell_ms(StatusEventKind::Bluetooth),
            );
        }
        _ => {}
    }
    target
}

/// Routes a Power/AC/Battery status event through Channel 1: Glass Island power card when active,
/// replaceable top-right status slot otherwise, or bottom-center fallback ONLY if both are off.
pub fn emit_power_status(
    card: IslandPowerCard,
    title: &str,
    subtitle: &str,
    theme: &ThemeConfig,
    rtl: bool,
    suppressed: bool,
) -> NotificationRouteTarget {
    let clean_title = title.trim();
    let clean_sub = subtitle.trim();
    if !validate_card_payload(clean_title, clean_sub, false) {
        return NotificationRouteTarget::Suppressed;
    }
    let ctx = current_routing_context(suppressed, false);
    let target = resolve_notification_route(
        NotificationChannel::SystemStatus,
        StatusEventKind::Power,
        ctx,
    );
    let (_, _, banner_pos, snap_rtl, lang, _) = current_routing_snapshot();
    let eff_rtl = rtl || snap_rtl;
    let tone = if card.charging || card.ac_online {
        SemanticBadgeTone::Success
    } else if !card.ac_online && card.battery_pct <= 20 {
        SemanticBadgeTone::Destructive
    } else {
        SemanticBadgeTone::Amber
    };
    match target {
        NotificationRouteTarget::GlassIsland => {
            glass_island_notify_power(card);
        }
        NotificationRouteTarget::BannerStatusSlot => {
            show_status_banner(StatusBannerRequest {
                kind: StatusEventKind::Power,
                semantic_tone: Some(tone),
                title: clean_title,
                subtitle: clean_sub,
                level: None,
                level_muted: false,
                dwell_ms: default_status_dwell_ms(StatusEventKind::Power),
                position: banner_pos,
                theme,
                rtl: eff_rtl,
                lang,
            });
        }
        NotificationRouteTarget::BottomCenterFallback => {
            let msg = if clean_sub.is_empty() {
                clean_title.to_string()
            } else {
                format!("{clean_title} · {clean_sub}")
            };
            show_bottom_center_fallback_pill(
                &msg,
                theme,
                default_status_dwell_ms(StatusEventKind::Power),
            );
        }
        _ => {}
    }
    target
}

/// Routes a general system status message through the unified 4-channel router.
/// Uses Glass Island when active, replaceable top-right Glass Banner status slot when banners are
/// enabled, and bottom-center pill fallback ONLY when both Island and Banners are explicitly off.
pub fn show_hud_toast_themed(message: &str, theme: &ThemeConfig) {
    let _ = emit_system_status(StatusNoticePayload::concise(
        StatusEventKind::System,
        message,
        theme,
    ));
}

/// Routes a general system status message using the stored shell theme (respecting `dark_mode`).
pub fn show_hud_toast(message: &str, dark_mode: bool) {
    let (_, _, _, _, _, mut theme) = current_routing_snapshot();
    theme.dark_mode = dark_mode;
    show_hud_toast_themed(message, &theme);
}

/// Shows a clickable, hover-pausing update offer pinned at the top of the top-right Glass Banner
/// anchor (Channel 3). Never collides with transient status pills or App & OS notifications.
pub fn show_update_toast_themed(
    title: &str,
    action_label: &str,
    theme: &ThemeConfig,
    rtl: bool,
    on_action: Box<dyn FnOnce()>,
) {
    let (_, _, banner_pos, snap_rtl, lang, _) = current_routing_snapshot();
    show_action_offer_banner(ActionOfferRequest {
        title,
        subtitle: "",
        action_label,
        later_label: "",
        timeout_ms: 9_000,
        position: banner_pos,
        theme,
        rtl: rtl || snap_rtl,
        lang,
        on_action,
        on_dismiss: None,
    });
}

/// Shows a two-button Liquid Glass update offer (`[Update Now]`, `[Later]`, `[x]`) pinned at the
/// top of the top-right Glass Banner anchor (Channel 3). Releases GPU surfaces cleanly on exit.
pub fn show_update_offer_toast_themed(
    title: &str,
    subtitle: &str,
    update_label: &str,
    later_label: &str,
    theme: &ThemeConfig,
    rtl: bool,
    on_update: Box<dyn FnOnce()>,
    on_dismiss: Box<dyn FnOnce()>,
) {
    let (_, _, banner_pos, snap_rtl, lang, _) = current_routing_snapshot();
    show_action_offer_banner(ActionOfferRequest {
        title,
        subtitle,
        action_label: update_label,
        later_label,
        timeout_ms: 15_000,
        position: banner_pos,
        theme,
        rtl: rtl || snap_rtl,
        lang,
        on_action: on_update,
        on_dismiss: Some(on_dismiss),
    });
}

// ---------------------------------------------------------------------------
// Bottom-center HUD fallback pill (strictly used ONLY when BOTH Island & Banners are off).
// Driven by the shared display-synced `FrameClock` + `CardMotion` (zero 16ms `SetTimer`!).
// ---------------------------------------------------------------------------

struct FallbackPillState {
    hwnd: HWND,
    comp_blur: Option<RoundedBlurBackdrop>,
    backdrop: Option<GlassBackdropWindow>,
    surface: Option<GfxSurface>,
    dpi: f32,
    w_dip: f32,
    h_dip: f32,
    win_w_dip: f32,
    win_h_dip: f32,
    x_px: i32,
    y_px: i32,
    w_px: i32,
    h_px: i32,
    message: String,
    tokens: DesignTokens,
    motion: CardMotion,
    frame_clock: FrameClock,
    visible: bool,
    content_dirty: bool,
}

thread_local! {
    static FALLBACK_PILL: RefCell<Option<FallbackPillState>> = const { RefCell::new(None) };
    static FALLBACK_REG: Cell<bool> = const { Cell::new(false) };
}

fn hide_to_cooldown_fallback(st: &mut FallbackPillState) {
    // SAFETY: `st.hwnd` is an owned UI-thread window.
    unsafe {
        let _ = KillTimer(st.hwnd, TIMER_TOAST_HIDE);
        let _ = ShowWindow(st.hwnd, SW_HIDE);
        let _ = SetTimer(st.hwnd, TIMER_TOAST_COOLDOWN, FALLBACK_COOLDOWN_MS, None);
    }
    st.visible = false;
    st.message.clear();
    st.motion.state = CardLifecycleState::Cooldown;
    st.frame_clock.disarm();
    if let Some(ref mut cb) = st.comp_blur {
        cb.set_opacity(0.0);
        cb.set_visible(false);
    }
    if let Some(ref bd) = st.backdrop {
        bd.hide();
    }
}

fn release_cooldown_fallback(st: &mut FallbackPillState) {
    // SAFETY: `st.hwnd` is an owned UI-thread window.
    unsafe {
        let _ = KillTimer(st.hwnd, TIMER_TOAST_COOLDOWN);
    }
    st.motion.state = CardLifecycleState::Released;
    if st.surface.take().is_some() {
        glass_gfx::trim_gpu_memory();
    }
}

fn paint_fallback_content(st: &mut FallbackPillState) -> bool {
    if !validate_card_payload(&st.message, "", false) {
        return false;
    }
    let Some(ref surface) = st.surface else {
        return false;
    };
    let tokens = &st.tokens;
    let pal = floating_card_palette(tokens);
    let frame = surface.begin_frame_guard();
    let pill_rect = D2D_RECT_F {
        left: FALLBACK_SLIDE_PAD_DIP + 1.5,
        top: FALLBACK_SLIDE_PAD_DIP + 1.5,
        right: FALLBACK_SLIDE_PAD_DIP + st.w_dip - 1.5,
        bottom: FALLBACK_SLIDE_PAD_DIP + st.h_dip - 1.5,
    };
    let rad = ((st.h_dip - 3.0) * 0.5).min(pal.compact_radius.max((st.h_dip - 3.0) * 0.5));
    // SAFETY: D2D calls happen strictly inside the active `begin_frame_guard`.
    unsafe {
        surface
            .d2d_ctx
            .SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        if let Ok(fb) = surface.get_or_create_brush(pal.fill) {
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: pill_rect,
                    radiusX: rad,
                    radiusY: rad,
                },
                &fb,
            );
        }
    }
    draw_specular_rim(surface, pill_rect, rad, tokens, 1.0);
    surface.draw_tabular_line(
        &st.message,
        tokens.typography.body,
        FontWeight::SemiBold,
        TextAlign::Center,
        false,
        pill_rect,
        pal.title_ink,
    );
    let ok = frame.finish_immediate(surface).is_ok();
    st.content_dirty = !ok;
    ok
}

fn sync_fallback_gpu_transform(st: &mut FallbackPillState) {
    let scale_dpi = (st.dpi / 96.0).max(1.0);
    let op = st.motion.effective_opacity(st.w_dip);
    let sc = st.motion.effective_scale();
    let (dx_dip, dy_dip) = st.motion.offset_dip(st.dpi);
    let cx_px = (st.win_w_dip * 0.5) * scale_dpi;
    let cy_px = (st.win_h_dip * 0.5) * scale_dpi;
    let ox_px = dx_dip * scale_dpi;
    let oy_px = dy_dip * scale_dpi;

    if let Some(ref mut surface) = st.surface {
        let _ = surface.set_visual_transform_and_opacity(sc, sc, cx_px, cy_px, ox_px, oy_px, op);
    }

    let blur_on = st.tokens.effects.blur_enabled && op > 0.02;
    if let Some(ref mut cb) = st.comp_blur {
        if blur_on {
            let pw = (st.w_dip - 3.0) * sc * scale_dpi;
            let ph = (st.h_dip - 3.0) * sc * scale_dpi;
            let px = cx_px - pw * 0.5 + ox_px;
            let py = cy_px - ph * 0.5 + oy_px;
            cb.set_dark(st.tokens.dark);
            cb.update_pill_opacity(px, py, pw, ph, ph * 0.5, op);
        } else {
            cb.set_opacity(0.0);
            cb.set_visible(false);
        }
    }
    if let Some(ref mut bd) = st.backdrop {
        let want_bd = blur_on && st.comp_blur.is_none();
        bd.set_blur_enabled(want_bd, st.tokens.dark);
        if want_bd {
            let r_px = ((st.h_dip - 3.0) * 0.5 * scale_dpi).round() as i32;
            bd.sync_pair_rounded(
                st.hwnd,
                HWND_TOPMOST,
                st.x_px,
                st.y_px,
                st.w_px,
                st.h_px,
                r_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                true,
            );
        } else {
            bd.hide();
        }
    }
}

unsafe extern "system" fn fallback_toast_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if msg == WM_TIMER && wparam.0 == TIMER_TOAST_COOLDOWN {
            let _ = KillTimer(hwnd, TIMER_TOAST_COOLDOWN);
            FALLBACK_PILL.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if !st.visible {
                            release_cooldown_fallback(st);
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        if msg == glass_gfx::WM_APP_GFX_DEVICE_LOST {
            FALLBACK_PILL.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if let Some(ref mut surface) = st.surface {
                            if surface.recover_from_device_loss(hwnd, "toast") {
                                paint_fallback_content(st);
                                sync_fallback_gpu_transform(st);
                            }
                        }
                    }
                }
            });
            return LRESULT(0);
        }
        if msg == WM_TIMER && wparam.0 == TIMER_TOAST_HIDE {
            let _ = KillTimer(hwnd, TIMER_TOAST_HIDE);
            let mut wake = false;
            FALLBACK_PILL.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.visible {
                            let reduced = !st.tokens.motion.enabled;
                            st.motion.begin_exit(reduced);
                            st.frame_clock.arm(Instant::now());
                            wake = true;
                        }
                    }
                }
            });
            if wake {
                wake_overlay_frame_clock();
            }
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

fn show_bottom_center_fallback_pill(message: &str, theme: &ThemeConfig, dwell_ms: u32) {
    let tokens = DesignTokens::from_theme(theme);
    let reduced = !tokens.motion.enabled;
    // SAFETY: Standard UI-thread Win32 window registration/creation for click-through HUD pill.
    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        FALLBACK_REG.with(|r| {
            if !r.get() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(fallback_toast_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellHudToast"),
                    ..Default::default()
                };
                if RegisterClassExW(&wc) != 0 {
                    r.set(true);
                }
            }
        });

        let h_dip = (tokens.metrics.button_height + 6.0).clamp(34.0, 44.0);
        let mut wake = false;

        FALLBACK_PILL.with(|cell| {
            let Ok(mut guard) = cell.try_borrow_mut() else {
                return;
            };
            if guard.is_none() {
                let Ok(hwnd) = CreateWindowExW(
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
                    220,
                    64,
                    HWND::default(),
                    HMENU::default(),
                    hinstance,
                    None,
                ) else {
                    return;
                };
                let comp_blur = if os_backdrop_tier() == OsBackdropTier::Win11RoundedBlur {
                    RoundedBlurBackdrop::new(hwnd, tokens.effects.blur_sigma).ok()
                } else {
                    None
                };
                let backdrop = if comp_blur.is_none() {
                    GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled)
                } else {
                    None
                };
                *guard = Some(FallbackPillState {
                    hwnd,
                    comp_blur,
                    backdrop,
                    surface: None,
                    dpi: 96.0,
                    w_dip: 180.0,
                    h_dip,
                    win_w_dip: 180.0 + FALLBACK_SLIDE_PAD_DIP * 2.0,
                    win_h_dip: h_dip + FALLBACK_SLIDE_PAD_DIP * 2.0,
                    x_px: 0,
                    y_px: 0,
                    w_px: 220,
                    h_px: 64,
                    message: String::new(),
                    tokens,
                    motion: CardMotion::new_entering(0.0, AnchorSlideAxis::FromBottom, reduced),
                    frame_clock: FrameClock::new(),
                    visible: false,
                    content_dirty: true,
                });
            }

            let Some(st) = guard.as_mut() else {
                return;
            };
            let mon = monitor_from_cursor();
            let dpi = mon.dpi.max(96.0);
            st.dpi = dpi;
            let held = st.tokens.backdrop;
            st.tokens = DesignTokens::over_backdrop(theme, held);
            st.message = message.to_string();

            if st.surface.is_none() {
                let Ok(s) = GfxSurface::new(st.hwnd, 220, 64, dpi) else {
                    return;
                };
                st.surface = Some(s);
            }
            let measured_w = st
                .surface
                .as_ref()
                .and_then(|surface| {
                    surface
                        .create_font_ex(
                            st.tokens.typography.body,
                            FontWeight::Medium,
                            TextAlign::Center,
                            false,
                        )
                        .ok()
                        .map(|f| surface.measure_text_width(message, &f))
                })
                .unwrap_or_else(|| message.chars().count() as f32 * 8.0);
            let w_dip = (measured_w + 40.0).clamp(130.0, 420.0).round();
            let win_w_dip = w_dip + FALLBACK_SLIDE_PAD_DIP * 2.0;
            let win_h_dip = h_dip + FALLBACK_SLIDE_PAD_DIP * 2.0;
            let scale = dpi / 96.0;
            let w_px = (win_w_dip * scale).round().max(16.0) as i32;
            let h_px = (win_h_dip * scale).round().max(16.0) as i32;
            let dock_clr = crate::glass_island::glass_island_dock_clearance().max(0.0);
            let bottom_margin_px = ((16.0 + dock_clr) * scale).round() as i32;
            let x_px = mon.work_rect.left + (mon.work_width() - w_px) / 2;
            let y_px = (mon.work_rect.bottom
                - (h_dip * scale).round() as i32
                - bottom_margin_px
                - (FALLBACK_SLIDE_PAD_DIP * scale).round() as i32)
                .max(mon.work_rect.top + 8);

            let size_changed = w_px != st.w_px || h_px != st.h_px;
            st.w_dip = w_dip;
            st.h_dip = h_dip;
            st.win_w_dip = win_w_dip;
            st.win_h_dip = win_h_dip;
            st.x_px = x_px;
            st.y_px = y_px;
            st.w_px = w_px;
            st.h_px = h_px;
            st.content_dirty = true;

            if let Some(ref mut surface) = st.surface {
                if (size_changed
                    || surface.width_px() != w_px as u32
                    || surface.height_px() != h_px as u32)
                    && surface.resize(w_px as u32, h_px as u32, dpi).is_err()
                {
                    st.surface = None;
                    st.surface = GfxSurface::new(st.hwnd, w_px as u32, h_px as u32, dpi).ok();
                }
            }

            let _ = KillTimer(st.hwnd, TIMER_TOAST_COOLDOWN);
            if !st.visible {
                st.motion = CardMotion::new_preparing(0.0, AnchorSlideAxis::FromBottom, reduced);
            } else {
                // Mid-flight update: preserve position & velocity, pulse subtly in place.
                st.motion.begin_enter(AnchorSlideAxis::FromBottom, reduced);
                st.motion.trigger_replace_pulse(reduced);
            }

            if !st.visible {
                st.tokens = DesignTokens::sampled(theme, x_px, y_px, w_px, h_px);
            }
            // Hard invariant: paint validated content cleanly BEFORE revealing HWND or backdrop.
            if !paint_fallback_content(st) {
                hide_to_cooldown_fallback(st);
                return;
            }
            st.motion.mark_prepared_entering();
            sync_fallback_gpu_transform(st);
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
            st.visible = true;
            st.frame_clock.arm(Instant::now());
            wake = true;
            let _ = SetTimer(st.hwnd, TIMER_TOAST_HIDE, dwell_ms.clamp(900, 10_000), None);
        });

        if wake {
            wake_overlay_frame_clock();
        }
    }
}

/// Returns `true` only while the bottom-center fallback HUD pill has an active animation.
pub fn is_hud_toast_animating() -> bool {
    FALLBACK_PILL.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|st| st.visible && st.frame_clock.is_armed()))
            .unwrap_or(false)
    })
}

/// Advances the fallback HUD pill by one display-synced frame (zero text re-rasterization per frame!).
/// Releases its GPU surface immediately once exit animation settles and disarms to 0% idle CPU.
pub fn step_hud_toast_frame() -> bool {
    FALLBACK_PILL.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(st) = guard.as_mut() else {
            return false;
        };
        if !st.visible {
            st.frame_clock.disarm();
            return false;
        }
        let Some(dt) = st.frame_clock.tick(Instant::now()) else {
            if st.frame_clock.take_watchdog_tripped() {
                st.motion.force_snap_to_finite_targets();
                if st.motion.is_exited() {
                    hide_to_cooldown_fallback(st);
                } else {
                    sync_fallback_gpu_transform(st);
                }
            }
            return false;
        };
        let reduced = !st.tokens.motion.enabled;
        let still = st.motion.step(dt, reduced);
        if st.motion.is_exited() {
            hide_to_cooldown_fallback(st);
            return false;
        }
        if st.content_dirty && !paint_fallback_content(st) {
            hide_to_cooldown_fallback(st);
            return false;
        }
        sync_fallback_gpu_transform(st);
        if !still && !st.motion.is_animating() {
            st.frame_clock.disarm();
            return false;
        }
        true
    })
}

pub fn destroy_hud_toast() {
    dismiss_action_offer_banner();
    let taken = FALLBACK_PILL.with(|cell| cell.try_borrow_mut().ok().and_then(|mut g| g.take()));
    if let Some(mut st) = taken {
        let hwnd = st.hwnd;
        st.comp_blur = None;
        st.backdrop = None;
        st.surface = None;
        drop(st);
        // SAFETY: All DirectComposition/DXGI visuals were dropped before destroying `hwnd`.
        unsafe {
            let _ = KillTimer(hwnd, TIMER_TOAST_HIDE);
            let _ = KillTimer(hwnd, TIMER_TOAST_COOLDOWN);
            if !hwnd.0.is_null() && IsWindow(hwnd).as_bool() {
                let _ = DestroyWindow(hwnd);
            }
        }
        glass_gfx::trim_gpu_memory();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_channel_routing_covers_airpods_status_apps_offers_and_fallback() {
        let island_and_banners = RoutingContext {
            notifications_enabled: true,
            island_active: true,
            island_show_devices: true,
            island_show_layout_flash: true,
            banners_enabled: true,
            suppressed: false,
            has_inline_host: false,
        };
        // Channel 1: AirPods Pro Connected / Bluetooth / Power / Volume / Brightness / Caps Lock / Layout -> Glass Island when active.
        for kind in [
            StatusEventKind::Bluetooth,
            StatusEventKind::Power,
            StatusEventKind::Volume,
            StatusEventKind::Brightness,
            StatusEventKind::CapsLock,
            StatusEventKind::Layout,
            StatusEventKind::Network,
        ] {
            assert_eq!(
                resolve_notification_route(
                    NotificationChannel::SystemStatus,
                    kind,
                    island_and_banners
                ),
                NotificationRouteTarget::GlassIsland,
                "expected Glass Island for {kind:?} when Island is active"
            );
        }

        // Channel 1 when Island is off -> replaceable single status slot in top-right Glass Banner stack (NEVER bottom-center!).
        let banners_only = RoutingContext {
            island_active: false,
            ..island_and_banners
        };
        for kind in [
            StatusEventKind::Bluetooth,
            StatusEventKind::Power,
            StatusEventKind::Volume,
            StatusEventKind::Brightness,
            StatusEventKind::CapsLock,
            StatusEventKind::Layout,
        ] {
            assert_eq!(
                resolve_notification_route(NotificationChannel::SystemStatus, kind, banners_only),
                NotificationRouteTarget::BannerStatusSlot,
                "expected replaceable BannerStatusSlot for {kind:?} when Island is off"
            );
        }

        // Channel 1 when Island has show_devices = false -> gracefully falls back to BannerStatusSlot for AirPods/Power.
        let island_no_devices = RoutingContext {
            island_show_devices: false,
            ..island_and_banners
        };
        assert_eq!(
            resolve_notification_route(
                NotificationChannel::SystemStatus,
                StatusEventKind::Bluetooth,
                island_no_devices
            ),
            NotificationRouteTarget::BannerStatusSlot
        );

        // Channel 2: App & OS notifications ALWAYS route to top-right Glass Banner stack even when Island is active.
        assert_eq!(
            resolve_notification_route(
                NotificationChannel::AppNotification,
                StatusEventKind::System,
                island_and_banners
            ),
            NotificationRouteTarget::BannerAppStack
        );
        assert_eq!(
            resolve_notification_route(
                NotificationChannel::AppNotification,
                StatusEventKind::System,
                banners_only
            ),
            NotificationRouteTarget::BannerAppStack
        );

        // Channel 3: Interactive action offers ALWAYS pin to top-right Glass Banner anchor.
        assert_eq!(
            resolve_notification_route(
                NotificationChannel::ActionOffer,
                StatusEventKind::System,
                island_and_banners
            ),
            NotificationRouteTarget::BannerActionOffer
        );

        // Channel 4: In-window micro-feedback stays inline when hosted by a control/window.
        let inline_ctx = RoutingContext {
            has_inline_host: true,
            ..island_and_banners
        };
        assert_eq!(
            resolve_notification_route(
                NotificationChannel::InlineFeedback,
                StatusEventKind::Clipboard,
                inline_ctx
            ),
            NotificationRouteTarget::InlineControl
        );

        // Bottom-center fallback is used ONLY when BOTH Glass Island AND Glass Banners are explicitly disabled.
        let both_disabled = RoutingContext {
            notifications_enabled: true,
            island_active: false,
            island_show_devices: false,
            island_show_layout_flash: false,
            banners_enabled: false,
            suppressed: false,
            has_inline_host: false,
        };
        assert_eq!(
            resolve_notification_route(
                NotificationChannel::SystemStatus,
                StatusEventKind::Bluetooth,
                both_disabled
            ),
            NotificationRouteTarget::BottomCenterFallback
        );
        assert_eq!(
            resolve_notification_route(
                NotificationChannel::InlineFeedback,
                StatusEventKind::Clipboard,
                both_disabled
            ),
            NotificationRouteTarget::BottomCenterFallback
        );
        assert_eq!(
            resolve_notification_route(
                NotificationChannel::AppNotification,
                StatusEventKind::System,
                both_disabled
            ),
            NotificationRouteTarget::Suppressed
        );

        // Focus/DND or notifications globally off suppresses cleanly.
        let suppressed = RoutingContext {
            suppressed: true,
            ..island_and_banners
        };
        assert_eq!(
            resolve_notification_route(
                NotificationChannel::SystemStatus,
                StatusEventKind::Bluetooth,
                suppressed
            ),
            NotificationRouteTarget::Suppressed
        );
        assert_eq!(
            resolve_notification_route(
                NotificationChannel::AppNotification,
                StatusEventKind::System,
                suppressed
            ),
            NotificationRouteTarget::Suppressed
        );
    }
}
