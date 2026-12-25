use crate::tray_tooltip::{hide_tray_tooltip, show_flyout_tooltip_themed};
use glass_core::config::LogLevel;
use glass_core::logging::log_msg;
use glass_core::{
    battery_time_left, bt_battery_key, format_remaining_duration, set_device_name, BoundedLruCache,
    LyricsPrefs, Spring, SurfaceRole, ThemeConfig, UiLang, VisualizerPalette,
    MAX_DEVICE_NAME_CHARS, R_HERO, R_POPOVER,
};
use glass_gfx::ControlLight;
use glass_gfx::{
    brush_ink, clamp_popup_rect_in_work_area, color_with_alpha, compact_slider_value_at,
    dpi_from_wm_dpichanged, draw_beat_reactive_rim_duo_intensity, draw_compact_precision_slider,
    draw_device_glyph, draw_frost_edge, draw_inset_row_divider, draw_lyrics, draw_specular_rim,
    draw_synchronized_soundwave, draw_vec_balance, draw_vec_bluetooth_ex, draw_vec_bolt,
    draw_vec_check, draw_vec_chevron_left, draw_vec_chevron_right, draw_vec_chevron_vertical,
    draw_vec_close_x, draw_vec_coffee, draw_vec_display, draw_vec_ethernet, draw_vec_gear,
    draw_vec_leaf, draw_vec_lock, draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play,
    draw_vec_media_prev, draw_vec_mic, draw_vec_moon, draw_vec_music_note, draw_vec_output_device,
    draw_vec_projection_mode, draw_vec_pulse, draw_vec_refresh, draw_vec_repeat, draw_vec_shuffle,
    draw_vec_speaker, draw_vec_spinner_ring, draw_vec_sun, draw_vec_theme, draw_vec_wifi_strength,
    force_foreground_window, lyric_wake_ms, monitor_from_point, os_backdrop_tier,
    resolve_visualizer_duo_colors, show_glass_popover_themed_rtl, ActiveModalGuard, ControlAnims,
    DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow, IconBitmap, LyricsStyle,
    OsBackdropTier, PopoverAnchor, PopoverEntry, PopupAlignX, PopupAlignY, RoundedBlurBackdrop,
    TextAlign, HAIRLINE_DARK, HAIRLINE_LIGHT,
};
use glass_powertools::{
    emit_bluetooth_status, emit_system_status_with_tone, get_ddc_brightness_state,
    list_display_brightness_infos, register_brightness_probe_listener, set_ddc_brightness,
    set_display_brightness_for_monitor, BrightnessState, DisplayBrightnessInfo,
    IslandBluetoothCard, SemanticBadgeTone, StatusEventKind, StatusNoticePayload,
};
use glass_win_shell::{
    activate_keyboard_layout, audio_viz_frame, audio_viz_set_client, connect_wifi_network,
    connect_wifi_with_password, control_media_session_async, control_media_session_async_notify,
    copy_text_to_clipboard, crossed_slider_detent, disconnect_wifi_network, extract_icon_from_path,
    focus_media_source_window, forget_wifi_network, format_media_duration,
    generate_and_open_battery_report, get_battery_details, get_battery_health_percent_blocking,
    get_cached_bt_devices, get_cached_network_state, get_current_display_info,
    get_display_topology, get_master_mic_volume, get_master_volume, get_night_light_strength,
    get_primary_hdr_state, get_wifi_status, is_energy_saver_effective, is_focus_dnd_active,
    is_monitor_in_fullscreen_game, is_night_light_enabled, is_per_app_audio_routing_supported,
    is_wifi_cache_initialized, latest_notifications_snapshot, list_app_audio_sessions,
    list_audio_input_devices, list_audio_output_devices, list_bluetooth_devices_cancelable,
    list_hidden_tray_windows, list_installed_keyboard_layouts, list_power_plans,
    list_spatial_audio_options, localized_month_name, lyrics_for, night_light_strength_to_kelvin,
    open_battery_settings, open_emoji_picker, open_focus_assist, open_hdr_settings,
    open_keyboard_settings, open_location_privacy_settings, open_night_light,
    open_notification_target, open_osk, open_windows_notification_center,
    poke_active_media_session_monitor, query_all_media_sessions_with_artwork,
    query_bluetooth_radio_state, read_text_from_clipboard, request_bluetooth_device_connect,
    request_clear_all_bridged_notifications, request_dismiss_bridged_notification,
    reset_app_audio_output_device, resolve_media_source_audio_binding,
    restore_all_hidden_tray_windows, restore_window_from_tray, sample_viz_bars,
    scan_wifi_on_demand, seek_media_session, set_active_power_plan, set_app_audio_mute,
    set_app_audio_output_device, set_app_audio_volume, set_awake_enabled,
    set_bluetooth_radio_enabled, set_default_audio_input_device, set_default_audio_output_device,
    set_display_topology, set_master_mic_volume, set_master_volume, set_night_light_strength_live,
    set_power_mode, set_primary_hdr_enabled, set_spatial_audio_format, set_wifi_radio_enabled,
    should_emit_wifi_connect_notice, toggle_energy_saver_detailed, toggle_master_mic_mute,
    toggle_master_mute, toggle_night_light, trigger_haptic, zeroize_string, AppAudioSession,
    AudioOutputDevice, BatteryDetails, BtConnectionState, BtDeviceInfo, BtDeviceType,
    CapturedNotification, ComApartmentGuard, DisplayModeInfo, DisplayTopology,
    EnergySaverToggleOutcome, HapticCue, HiddenTrayApp, KeyboardLayoutEntry, LocalDateTime,
    LyricsState, MediaControlCmd, MediaRepeatMode, MediaSessionItem, MediaTrackInfo,
    MicrophoneUsageState, NotificationBridgeStatus, PowerMode, PowerPlanEntry, SpatialAudioOption,
    TrayAppIcon, TrayIconKey, TrayMouseEvent, WifiConnectError, WifiNetwork, WifiScanOutcome,
    WifiStatus, WinXAction, VIZ_CLIENT_FLYOUT,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, ID2D1RenderTarget, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_CONTROL,
    VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, KillTimer, LoadCursorW, PostMessageW,
    RegisterClassExW, SetCursor, SetTimer, SetWindowPos, SetWindowTextW, CS_DBLCLKS, HMENU,
    HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDC_IBEAM, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW,
    WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const TIMER_MEDIA_LIVE_ID: usize = 81;
/// One shot, at the next lyric line or word of the player.
const TIMER_MEDIA_LYRIC_ID: usize = 79;
const MEDIA_VIZ_BAR_COUNT: usize = 28;
const MEDIA_VIZ_STAGE_OFFSET_DIP: f32 = 44.0;

static PENDING_BAT_ES_OUTCOME: Mutex<Option<EnergySaverToggleOutcome>> = Mutex::new(None);

/// Emits a concise Channel 1 system status notice through the unified 4-channel router
/// (Glass Island when active, replaceable top-right Glass Banner status slot otherwise,
/// bottom-center fallback ONLY if both are disabled), honoring Windows Focus/DND.
pub(crate) fn emit_shell_notice(kind: StatusEventKind, msg: &str, theme: &ThemeConfig, rtl: bool) {
    emit_shell_notice_with_tone(kind, msg, None, theme, rtl);
}

pub(crate) fn emit_shell_notice_with_tone(
    kind: StatusEventKind,
    msg: &str,
    tone: Option<SemanticBadgeTone>,
    theme: &ThemeConfig,
    rtl: bool,
) {
    if msg.trim().is_empty() {
        return;
    }
    let _ = emit_system_status_with_tone(
        StatusNoticePayload {
            kind,
            title: msg,
            subtitle: "",
            dwell_ms: glass_powertools::default_status_dwell_ms(kind),
            theme,
            rtl,
            suppressed: is_focus_dnd_active(),
        },
        tone,
    );
}

/// Rows of lyrics in the opened player, and the room they need above the seek bar.
const MEDIA_LYRICS_H: f32 = 5.0 * glass_gfx::LYRIC_ROW_H;
const MEDIA_LYRICS_OFFSET_DIP: f32 = MEDIA_LYRICS_H + 6.0;

/// The page dots on the right edge, beside the titles: the player, and the lyrics. They stand
/// at the same height on both pages, so a second click goes back.
fn media_page_dots_rect(width: f32, art_top: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: width - 16.0,
        top: art_top + 14.0,
        right: width - 1.0,
        bottom: art_top + 46.0,
    }
}

fn media_page_dots_hit(width: f32, art_top: f32, x: f32, y: f32) -> bool {
    let r = media_page_dots_rect(width, art_top);
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

/// Height between the header and the seek bar beyond the plain player: the lyrics, or the wave.
#[inline]
fn media_viz_offset(viz_enabled: bool, lyrics_on: bool) -> f32 {
    if lyrics_on {
        MEDIA_LYRICS_OFFSET_DIP
    } else if viz_enabled {
        MEDIA_VIZ_STAGE_OFFSET_DIP
    } else {
        0.0
    }
}

/// Shared transport button geometry for `FlyoutKind::Media`, guaranteeing exact alignment
/// between rendered circles, hover highlights, and click hitboxes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MediaTransportLayout {
    pub cy: f32,
    pub shuffle_x: f32,
    pub shuffle_r: f32,
    pub prev_x: f32,
    pub prev_r: f32,
    pub play_pause_x: f32,
    pub play_pause_r: f32,
    pub next_x: f32,
    pub next_r: f32,
    pub repeat_x: f32,
    pub repeat_r: f32,
}

impl MediaTransportLayout {
    /// Returns the transport button ID (`7` Shuffle, `1` Prev, `2` Play/Pause, `3` Next, `8` Repeat).
    pub fn hit_test(&self, x: f32, y: f32, shuffle_sup: bool, repeat_sup: bool) -> Option<usize> {
        let dy = (y - self.cy).abs();
        if shuffle_sup && dy <= self.shuffle_r && (x - self.shuffle_x).abs() <= self.shuffle_r {
            Some(7)
        } else if dy <= self.prev_r && (x - self.prev_x).abs() <= self.prev_r {
            Some(1)
        } else if dy <= self.play_pause_r && (x - self.play_pause_x).abs() <= self.play_pause_r {
            Some(2)
        } else if dy <= self.next_r && (x - self.next_x).abs() <= self.next_r {
            Some(3)
        } else if repeat_sup && dy <= self.repeat_r && (x - self.repeat_x).abs() <= self.repeat_r {
            Some(8)
        } else {
            None
        }
    }
}

pub fn media_transport_layout(width: f32, art_top: f32, viz_off: f32) -> MediaTransportLayout {
    let cx = width * 0.5;
    MediaTransportLayout {
        cy: art_top + 100.0 + viz_off,
        shuffle_x: cx - 102.0,
        shuffle_r: 15.0,
        prev_x: cx - 50.0,
        prev_r: 17.0,
        play_pause_x: cx,
        play_pause_r: 18.0,
        next_x: cx + 50.0,
        next_r: 17.0,
        repeat_x: cx + 102.0,
        repeat_r: 15.0,
    }
}

#[inline]
fn media_flyout_height_dip(multi_session: bool, viz_enabled: bool, lyrics_on: bool) -> f32 {
    198.0 + if multi_session { 34.0 } else { 0.0 } + media_viz_offset(viz_enabled, lyrics_on)
}
const WM_APP_MEDIA_POLL_DONE: u32 = WM_APP + 81;
const WM_APP_FLYOUT_ASYNC_READY: u32 = WM_APP + 85;
const WM_APP_DISPLAY_PROBE_DONE: u32 = WM_APP + 93;
static FLYOUT_NL_WORKER: std::sync::OnceLock<glass_core::LatestValueWorker<(f32, bool)>> =
    std::sync::OnceLock::new();

fn submit_flyout_nl_strength(strength: f32, ensure_enabled: bool) {
    let w = FLYOUT_NL_WORKER.get_or_init(|| {
        glass_core::LatestValueWorker::spawn("glass-flyout-nl", |(s, en)| {
            let _ = set_night_light_strength_live(s, en);
        })
    });
    w.submit((strength.clamp(0.0, 1.0), ensure_enabled));
}
static PENDING_MEDIA_POLL: Mutex<Option<Vec<MediaSessionItem>>> = Mutex::new(None);
static MEDIA_POLL_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static FLYOUT_SESSION_GEN: AtomicU64 = AtomicU64::new(1);
static SOUND_APPS_COLLAPSED: AtomicBool = AtomicBool::new(false);
static SOUND_SPATIAL_COLLAPSED: AtomicBool = AtomicBool::new(true);

#[derive(Clone)]
struct SoundSnapshot {
    volume: f32,
    muted: bool,
    devices: Vec<AudioOutputDevice>,
    input_devices: Vec<AudioOutputDevice>,
    spatial_options: Vec<SpatialAudioOption>,
    app_sessions: Vec<AppAudioSession>,
    routing_supported: bool,
}

#[derive(Clone)]
struct DisplaySnapshot {
    brightness: f32,
    ddc_available: bool,
    displays: Vec<DisplayBrightnessInfo>,
    night_light: bool,
    night_light_strength: f32,
    night_light_kelvin: u32,
    hdr_supported: bool,
    hdr_enabled: bool,
    mode_info: DisplayModeInfo,
    topology: DisplayTopology,
}

enum FlyoutAsyncUpdate {
    Sound {
        open_settings: bool,
        snap: Option<SoundSnapshot>,
    },
    Wifi {
        open_settings: bool,
        status: WifiStatus,
    },
    WifiQuick {
        status: WifiStatus,
    },
    WifiConnectResult {
        err: Option<WifiConnectError>,
        status: WifiStatus,
    },
    Bluetooth {
        available: bool,
        radio_on: bool,
        devices: Vec<BtDeviceInfo>,
        scan_done: bool,
    },
    BtConnectResult {
        ok: bool,
        devices: Vec<BtDeviceInfo>,
    },
    Battery {
        details: BatteryDetails,
        plans: Vec<PowerPlanEntry>,
        health_pct: Option<u8>,
        energy_saver: bool,
    },
    Microphone {
        open_settings: bool,
        volume: f32,
        muted: bool,
        devices: Vec<AudioOutputDevice>,
    },
    Display(DisplaySnapshot),
}

static SOUND_CACHED_SNAP: Mutex<Option<SoundSnapshot>> = Mutex::new(None);
static MEDIA_CACHED_SNAP: Mutex<Option<Vec<MediaSessionItem>>> = Mutex::new(None);
static WIFI_CACHED_SNAP: Mutex<Option<WifiStatus>> = Mutex::new(None);
static BT_CACHED_SNAP: Mutex<Option<(bool, bool)>> = Mutex::new(None);
static BATTERY_CACHED_SNAP: Mutex<Option<(BatteryDetails, Vec<PowerPlanEntry>, Option<u8>, bool)>> =
    Mutex::new(None);
static MIC_CACHED_SNAP: Mutex<Option<(f32, bool, Vec<AudioOutputDevice>)>> = Mutex::new(None);
static DISPLAY_CACHED_SNAP: Mutex<Option<DisplaySnapshot>> = Mutex::new(None);
static PENDING_ASYNC_UPDATES: Mutex<Vec<(u64, FlyoutAsyncUpdate)>> = Mutex::new(Vec::new());

type FlyoutOp = Box<dyn FnOnce() + Send>;

/// Runs one short click action after another on `glass-flyout-ops`. Slow, cancellable work
/// (Wi-Fi and Bluetooth connects and scans) keeps its own thread.
// shortcut: clicks queue up unmerged; key them like `CcOpKey` if holding a row floods the queue.
fn submit_flyout_op(op: impl FnOnce() + Send + 'static) {
    static WORKER: std::sync::OnceLock<std::sync::mpsc::Sender<FlyoutOp>> =
        std::sync::OnceLock::new();
    let sender = WORKER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<FlyoutOp>();
        let spawned = std::thread::Builder::new()
            .name("glass-flyout-ops".into())
            .spawn(move || {
                for op in rx {
                    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(op)).is_err() {
                        log_msg(LogLevel::Warn, "flyout", "A flyout action panicked");
                    }
                }
            });
        if let Err(e) = spawned {
            log_msg(LogLevel::Warn, "flyout", &format!("No worker: {e}"));
        }
        tx
    });
    if sender.send(Box::new(op)).is_err() {
        log_msg(LogLevel::Warn, "flyout", "The action was not run");
    }
}

fn push_async_update_gen(hwnd_raw: isize, gen: u64, update: FlyoutAsyncUpdate) {
    if !FLYOUT_OPEN.load(Ordering::SeqCst) || gen != FLYOUT_SESSION_GEN.load(Ordering::Acquire) {
        return;
    }
    if let Ok(mut q) = PENDING_ASYNC_UPDATES.lock() {
        while q.len() >= 16 {
            q.remove(0);
        }
        q.push((gen, update));
    }
    unsafe {
        let h = HWND(hwnd_raw as *mut _);
        if windows::Win32::UI::WindowsAndMessaging::IsWindow(h).as_bool() {
            let _ = PostMessageW(h, WM_APP_FLYOUT_ASYNC_READY, WPARAM(0), LPARAM(0));
        }
    }
}

/// Invalidates cached Wi-Fi/Bluetooth flyout snapshots when Control Center toggles a radio.
pub fn invalidate_connectivity_flyout_caches() {
    if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
        *g = None;
    }
    if let Ok(mut g) = BT_CACHED_SNAP.lock() {
        *g = None;
    }
}

fn load_sound_snapshot(spatial_off_label: &str) -> SoundSnapshot {
    let (volume, muted) = get_master_volume().unwrap_or((0.5, false));
    let devices = list_audio_output_devices();
    let input_devices = list_audio_input_devices();
    let spatial_options = list_spatial_audio_options(spatial_off_label);
    let mut app_sessions = list_app_audio_sessions();
    sort_system_sounds_first(&mut app_sessions);
    let routing_supported = is_per_app_audio_routing_supported();
    SoundSnapshot {
        volume,
        muted,
        devices,
        input_devices,
        spatial_options,
        app_sessions,
        routing_supported,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FlyoutOutcome {
    None,
    BackToControlCenter,
    ToggleAwake,
    OpenBatterySettings,
    OpenNotificationSettings,
    TrayRightClick {
        key: TrayIconKey,
        screen_x: i32,
        screen_y: i32,
        icon_rect: [i32; 4],
    },
    PinTrayIcon {
        key: TrayIconKey,
    },
    HiddenShelfChanged,
    /// The "Lyrics" switch of the player was moved; the bar remembers it.
    LyricsInPlayer(bool),
}

#[derive(Debug, Clone)]
pub enum FlyoutKind {
    Sound {
        volume: f32,
        muted: bool,
        devices: Vec<AudioOutputDevice>,
        input_devices: Vec<AudioOutputDevice>,
        spatial_options: Vec<SpatialAudioOption>,
        app_sessions: Vec<AppAudioSession>,
        app_scroll: usize,
        routing_supported: bool,
        loading: bool,
    },
    Media {
        sessions: Vec<MediaSessionItem>,
        selected: usize,
        source_scroll: usize,
        hovered_btn: Option<u8>,
        scrub_frac: Option<f32>,
        live_pos_secs: f32,
        last_tick: Instant,
        poll_elapsed_secs: f32,
        vol_level: f32,
        vol_muted: bool,
        vol_app_key: Option<String>,
        vol_app_label: String,
        viz_enabled: bool,
        beat_border_enabled: bool,
        beat_rim_intensity: f32,
        viz_palette: VisualizerPalette,
        viz_duo: Option<[[u8; 3]; 2]>,
        viz_bars: [f32; MEDIA_VIZ_BAR_COUNT],
        viz_phase: f32,
        viz_pulse: f32,
        viz_timer_fast: bool,
        /// The second page is shown: synced lyrics in place of the wave.
        lyrics_on: bool,
        lyrics: LyricsPrefs,
    },
    SystemTray {
        icons: Vec<TrayAppIcon>,
        hidden_apps: Vec<HiddenTrayApp>,
        cols: usize,
        hovered_hidden: Option<usize>,
        hovered: Option<usize>,
        drag_icon: Option<(usize, f32, f32)>,
    },
    KeyboardLayout {
        fg_hwnd: isize,
        layouts: Vec<KeyboardLayoutEntry>,
    },
    Wifi {
        status: WifiStatus,
        net_scroll: usize,
        status_note: String,
        scanning: bool,
        loading: bool,
        switch_anim: f32,
        spin_angle: f32,
        password_target: Option<(String, String)>,
        password_buf: String,
        password_masked: bool,
        connecting_ssid: Option<String>,
        error_msg: Option<String>,
    },
    Bluetooth {
        available: bool,
        radio_on: bool,
        toggling: bool,
        loading: bool,
        scanning: bool,
        switch_anim: f32,
        spin_angle: f32,
        dev_scroll: usize,
        devices: Vec<BtDeviceInfo>,
        busy_addr: Option<u64>,
        status_note: String,
    },
    Microphone {
        volume: f32,
        muted: bool,
        devices: Vec<AudioOutputDevice>,
        mic_usage: MicrophoneUsageState,
        loading: bool,
    },
    Projection {
        current: DisplayTopology,
    },
    Display {
        brightness: f32,
        ddc_available: bool,
        ddc_loading: bool,
        displays: Vec<DisplayBrightnessInfo>,
        link_all: bool,
        night_light: bool,
        night_light_strength: f32,
        night_light_kelvin: u32,
        last_nl_write: Instant,
        hdr_supported: bool,
        hdr_enabled: bool,
        mode_info: DisplayModeInfo,
        topology: DisplayTopology,
    },
    Battery {
        details: BatteryDetails,
        plans: Vec<PowerPlanEntry>,
        health_pct: Option<u8>,
        energy_saver: bool,
        awake: bool,
        loading: bool,
    },
    Calendar {
        today_year: i32,
        today_month: u32,
        today_day: u32,
        today_weekday: u16,
        view_year: i32,
        view_month: u32,
        selected_date: Option<(i32, u32, u32)>,
        bridge_disabled: bool,
        notifications: Vec<CapturedNotification>,
        expanded_app: Option<String>,
        notif_scroll: usize,
        now_unix_secs: i64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragTarget {
    None,
    MasterSlider,
    AppSlider(usize),
    MediaSeek,
    MediaVolume,
    DisplaySlider(usize),
    DisplayNightLightWarmth,
}

struct CachedFlyoutFonts {
    gfx_gen: u64,
    ts_q: u16,
    rtl: bool,
    hdr: IDWriteTextFormat,
    reg: IDWriteTextFormat,
    sm: IDWriteTextFormat,
    ctr: IDWriteTextFormat,
    ctr_bold: IDWriteTextFormat,
    badge: IDWriteTextFormat,
    media_title: IDWriteTextFormat,
}

struct AppRoutePopoverRequest {
    session_idx: usize,
    app_key: String,
    anchor_x_px: i32,
    anchor_y_px: i32,
    theme: ThemeConfig,
    rtl: bool,
    entries: Vec<PopoverEntry>,
    entry_device_ids: Vec<String>,
}

const APP_ICON_CACHE_MAX: usize = 64;

struct FlyoutState {
    hwnd: HWND,
    comp_blur: Option<RoundedBlurBackdrop>,
    backdrop: Option<GlassBackdropWindow>,
    surface: GfxSurface,
    switch_anims: RefCell<ControlAnims>,
    cached_fonts: RefCell<Option<CachedFlyoutFonts>>,
    kind: FlyoutKind,
    lang: UiLang,
    theme: ThemeConfig,
    tokens: DesignTokens,
    dpi: f32,
    monitor_work_rect: RECT,
    anchor_x_px: i32,
    anchor_top_px: i32,
    width: f32,
    height: f32,
    w_px: i32,
    h_px: i32,
    target_y_px: i32,
    tracking_mouse: bool,
    drag_target: DragTarget,
    hover_row: Option<usize>,
    hover_fade: RefCell<glass_gfx::HoverFade<usize>>,
    hover_route_slot: Option<usize>,
    pressed_route_slot: Option<usize>,
    pressed_media_btn: Option<u8>,
    kb_focus_idx: Option<usize>,
    kb_mode: bool,
    app_icons: RefCell<BoundedLruCache<String, Option<IconBitmap>>>,
    tray_bitmaps: HashMap<(TrayIconKey, u64), Option<IconBitmap>>,
    tray_dispatcher: Option<Box<dyn FnMut(TrayIconKey, TrayMouseEvent, i32, i32, [i32; 4])>>,
    media_thumbs: Vec<Option<IconBitmap>>,
    win_x_px: i32,
    win_y_px: i32,
    last_applied_y_px: i32,
    open_spring: Spring,
    height_spring: Spring,
    session_gen: u64,
    scan_cancel: Arc<AtomicBool>,
    closing: bool,
    animating: bool,
    last_frame: Instant,
    activated: bool,
    opened_at: Instant,
    sub_popover_open: bool,
    pending_route_popover: Option<AppRoutePopoverRequest>,
    show_back: bool,
    outcome: FlyoutOutcome,
    /// Wall time until the lyrics on screen change.
    lyric_wake: Cell<Option<u32>>,
    /// Theme picked inside the flyout; handed to the TopBar once the `FLYOUT` borrow ends.
    pending_theme: Option<bool>,
    /// Bluetooth device being renamed and the text typed so far.
    bt_rename: Option<(u64, String)>,
    closed: bool,
}

thread_local! {
    static FLYOUT: RefCell<Option<FlyoutState>> = const { RefCell::new(None) };
    static FLYOUT_REG: Cell<bool> = const { Cell::new(false) };
}
static FLYOUT_OPEN: AtomicBool = AtomicBool::new(false);

const TRAY_CELL_SIZE: f32 = 40.0;
const TRAY_GRID_PAD: f32 = 8.0;
const TRAY_MAX_ICONS: usize = 35;

/// Adds a typed or pasted character to the name of the device being renamed.
fn push_rename_char(name: &mut String, ch: char) {
    if !ch.is_control() && name.chars().count() < MAX_DEVICE_NAME_CHARS {
        name.push(ch);
    }
}

/// Keys while a Bluetooth device is being renamed: all of them belong to the field.
/// `false` when nothing is being renamed.
fn rename_key(st: &mut FlyoutState, vk: u16, ctrl_held: bool) -> bool {
    let Some((address, name)) = st.bt_rename.as_mut() else {
        return false;
    };
    let address = *address;
    if vk == VK_ESCAPE.0 {
        st.bt_rename = None;
    } else if vk == VK_RETURN.0 {
        let saved = set_device_name(address, name);
        st.bt_rename = None;
        if let Err(e) = saved {
            log_msg(
                LogLevel::Warn,
                "bluetooth",
                &format!("Device name not saved: {e}"),
            );
            if let FlyoutKind::Bluetooth {
                ref mut status_note,
                ..
            } = st.kind
            {
                *status_note = st.lang.t("bt.rename_failed").to_string();
            }
        }
    } else if vk == VK_BACK.0 {
        name.pop();
    } else if ctrl_held && vk == VK_V.0 {
        if let Some(clip) = read_text_from_clipboard(MAX_DEVICE_NAME_CHARS) {
            clip.chars().for_each(|ch| push_rename_char(name, ch));
        }
    }
    st.render();
    true
}

/// Adds a typed character to the Wi-Fi password. `false` when no password is being entered.
fn type_password_char(ch: char) -> bool {
    if ch.is_control() {
        return false;
    }
    FLYOUT.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return false;
        };
        let Some(st) = guard.as_mut() else {
            return false;
        };
        if let Some((_, name)) = st.bt_rename.as_mut() {
            push_rename_char(name, ch);
            st.render();
            return true;
        }
        let FlyoutKind::Wifi {
            password_target: Some(_),
            ref mut password_buf,
            ref mut error_msg,
            ..
        } = st.kind
        else {
            return false;
        };
        if password_buf.chars().count() < 63 {
            password_buf.push(ch);
            *error_msg = None;
            st.render();
        }
        true
    })
}

/// Applies a theme picked inside the flyout to the whole shell. Call it with `FLYOUT` free.
fn apply_pending_theme() {
    let next = FLYOUT.with(|c| {
        c.try_borrow_mut()
            .ok()
            .and_then(|mut g| g.as_mut().and_then(|st| st.pending_theme.take()))
    });
    if let Some(dark) = next {
        crate::bar::apply_dark_mode_live(dark);
    }
}

fn tray_cell_rect(cols: usize, idx: usize) -> D2D_RECT_F {
    let col = idx % cols.max(1);
    let row = idx / cols.max(1);
    let lx = TRAY_GRID_PAD + col as f32 * TRAY_CELL_SIZE;
    let ty = TRAY_GRID_PAD + row as f32 * TRAY_CELL_SIZE;
    D2D_RECT_F {
        left: lx,
        top: ty,
        right: lx + TRAY_CELL_SIZE,
        bottom: ty + TRAY_CELL_SIZE,
    }
}

fn hit_test_tray_grid(x: f32, y: f32, cols: usize, count: usize) -> Option<usize> {
    if count == 0 || cols == 0 || x < TRAY_GRID_PAD || y < TRAY_GRID_PAD {
        return None;
    }
    let col = ((x - TRAY_GRID_PAD) / TRAY_CELL_SIZE) as usize;
    let row = ((y - TRAY_GRID_PAD) / TRAY_CELL_SIZE) as usize;
    if col >= cols {
        return None;
    }
    let idx = row * cols + col;
    if idx < count.min(TRAY_MAX_ICONS) {
        Some(idx)
    } else {
        None
    }
}

fn tray_grid_bottom_y(cols: usize, count: usize) -> f32 {
    if count == 0 {
        TRAY_GRID_PAD + 34.0
    } else {
        let rows = count.min(TRAY_MAX_ICONS).div_ceil(cols.max(1));
        TRAY_GRID_PAD + rows as f32 * TRAY_CELL_SIZE
    }
}

/// Computes mathematically concentric corner radii for Media Flyout inner surfaces
/// (`switcher_track_rad`, `switcher_seg_rad`, `art_rad`, `app_badge_rad`) from `shell_rad`.
pub(crate) fn compute_media_flyout_radii(shell_rad: f32) -> (f32, f32, f32, f32) {
    let switcher_track_rad = glass_core::concentric_radius(shell_rad, 12.0).clamp(5.0, 12.0);
    let switcher_seg_rad = (switcher_track_rad - 2.5).clamp(3.5, 9.5);
    let art_rad = glass_core::concentric_radius(shell_rad, 12.0).clamp(5.0, 14.0);
    let badge_rad = (8.5_f32).min((shell_rad * 0.5).max(4.0));
    (switcher_track_rad, switcher_seg_rad, art_rad, badge_rad)
}

impl FlyoutState {
    /// Lights `brush` as far as the highlight of this row is by now; `None` when it is dark.
    fn hover_glow(
        &self,
        row: usize,
        brush: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    ) -> Option<glass_gfx::BrushOpacityGuard> {
        let level = self.hover_fade.borrow().level(row);
        (level > 0.0).then(|| GfxSurface::with_brush_opacity(brush, level))
    }

    fn tray_cell_screen_rect(&self, cols: usize, idx: usize) -> [i32; 4] {
        let r = tray_cell_rect(cols, idx);
        let scale = self.dpi / 96.0;
        [
            self.win_x_px + (r.left * scale).round() as i32,
            self.win_y_px + (r.top * scale).round() as i32,
            self.win_x_px + (r.right * scale).round() as i32,
            self.win_y_px + (r.bottom * scale).round() as i32,
        ]
    }
}

fn rect_hit(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

/// Pure Gregorian calendar helper: returns `(first_weekday_mon0, days_in_month)`.
/// `first_weekday_mon0`: 0 = Mon, 1 = Tue, ..., 6 = Sun.
/// Hidden windows listed in the tray flyout.
const HIDDEN_ROWS_MAX: usize = 10;
const CAL_WIDTH_DIP: f32 = 336.0;
const CAL_CELL_H_DIP: f32 = 28.0;
const CAL_GRID_TOP_DIP: f32 = 70.0;
const CAL_MAX_VISIBLE_GROUPS: usize = 3;
const CAL_NOTIF_CARD_H_DIP: f32 = 60.0;
const CAL_NOTIF_PEEK_DIP: f32 = 6.0;
const CAL_NOTIF_GAP_DIP: f32 = 8.0;
/// Side margin of notification cards inside the calendar panel.
const CAL_NOTIF_SIDE_INSET_DIP: f32 = 14.0;
/// Inset of the card behind from the card in front, each side.
const CAL_NOTIF_PEEK_INSET_DIP: f32 = 10.0;

/// The card behind a stacked notification: narrower, and lower by the peek.
fn calendar_notif_peek_rect(card: D2D_RECT_F, radius: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: card.left + CAL_NOTIF_PEEK_INSET_DIP,
        top: card.bottom - 2.0 * radius,
        right: card.right - CAL_NOTIF_PEEK_INSET_DIP,
        bottom: card.bottom + CAL_NOTIF_PEEK_DIP,
    }
}

/// The part of that card that may be painted: strictly below the front one.
fn calendar_notif_peek_clip(card: D2D_RECT_F) -> D2D_RECT_F {
    D2D_RECT_F {
        left: card.left,
        top: card.bottom + 0.5,
        right: card.right,
        bottom: card.bottom + CAL_NOTIF_PEEK_DIP + 0.5,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct NotificationGroup {
    app_name: String,
    items: Vec<CapturedNotification>,
}

fn group_notifications_by_app(items: &[CapturedNotification]) -> Vec<NotificationGroup> {
    let mut groups: Vec<NotificationGroup> = Vec::new();
    for item in items {
        if let Some(g) = groups
            .iter_mut()
            .find(|g| g.app_name.eq_ignore_ascii_case(&item.app_name))
        {
            g.items.push(item.clone());
        } else {
            groups.push(NotificationGroup {
                app_name: item.app_name.clone(),
                items: vec![item.clone()],
            });
        }
    }
    for g in &mut groups {
        g.items.sort_by(|a, b| {
            b.timestamp_unix_secs
                .cmp(&a.timestamp_unix_secs)
                .then_with(|| b.id.cmp(&a.id))
        });
    }
    groups.sort_by(|a, b| {
        let ta = a.items.first().map(|n| n.timestamp_unix_secs).unwrap_or(0);
        let tb = b.items.first().map(|n| n.timestamp_unix_secs).unwrap_or(0);
        tb.cmp(&ta)
    });
    groups
}

pub(crate) fn format_relative_notif_age(ts_unix: i64, now_unix: i64, lang: UiLang) -> String {
    let now_lbl = lang.t("notif.age_now");
    if ts_unix <= 0 || now_unix <= ts_unix {
        return now_lbl.to_string();
    }
    let delta = now_unix.saturating_sub(ts_unix);
    if delta < 60 {
        return now_lbl.to_string();
    }
    let (m_u, h_u, d_u) = match lang {
        UiLang::Ru | UiLang::Uk => ("м", "ч", "д"),
        UiLang::ZhCn | UiLang::ZhTw => ("分", "时", "天"),
        UiLang::Ja => ("分", "時間", "日"),
        UiLang::Ko => ("분", "시간", "일"),
        UiLang::Ar => ("د", "س", "ي"),
        _ => ("m", "h", "d"),
    };
    if delta < 3_600 {
        format!("{}{}", delta / 60, m_u)
    } else if delta < 86_400 {
        format!("{}{}", delta / 3_600, h_u)
    } else {
        format!("{}{}", delta / 86_400, d_u)
    }
}

fn cal_grid_rows(year: i32, month: u32) -> u32 {
    let (first_col, days) = region_month_layout(year, month);
    (first_col + days).div_ceil(7).clamp(4, 6)
}

fn cal_sep_y(year: i32, month: u32) -> f32 {
    CAL_GRID_TOP_DIP + cal_grid_rows(year, month) as f32 * CAL_CELL_H_DIP + 10.0
}

fn cal_prev_month_days(year: i32, month: u32) -> u32 {
    let (py, pm) = if month <= 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    };
    calendar_month_layout(py, pm).1
}

pub(crate) fn cal_notif_app_color(app_name: &str) -> D2D1_COLOR_F {
    let l = app_name.to_ascii_lowercase();
    if l.contains("telegram") {
        D2D1_COLOR_F {
            r: 0.16,
            g: 0.65,
            b: 0.89,
            a: 1.0,
        }
    } else if l.contains("steam") {
        D2D1_COLOR_F {
            r: 0.11,
            g: 0.28,
            b: 0.44,
            a: 1.0,
        }
    } else if l.contains("discord") {
        D2D1_COLOR_F {
            r: 0.35,
            g: 0.40,
            b: 0.95,
            a: 1.0,
        }
    } else if l.contains("spotify") {
        D2D1_COLOR_F {
            r: 0.11,
            g: 0.73,
            b: 0.33,
            a: 1.0,
        }
    } else if l.contains("edge") || l.contains("chrome") {
        D2D1_COLOR_F {
            r: 0.04,
            g: 0.52,
            b: 1.0,
            a: 1.0,
        }
    } else {
        let mut h = 0u32;
        for b in app_name.bytes() {
            h = h.wrapping_mul(31).wrapping_add(b as u32);
        }
        match h % 4 {
            0 => D2D1_COLOR_F {
                r: 0.04,
                g: 0.52,
                b: 1.0,
                a: 1.0,
            },
            1 => D2D1_COLOR_F {
                r: 0.36,
                g: 0.36,
                b: 0.90,
                a: 1.0,
            },
            2 => D2D1_COLOR_F {
                r: 0.19,
                g: 0.69,
                b: 0.78,
                a: 1.0,
            },
            _ => D2D1_COLOR_F {
                r: 1.0,
                g: 0.22,
                b: 0.37,
                a: 1.0,
            },
        }
    }
}

fn cal_total_height(
    year: i32,
    month: u32,
    notifications: &[CapturedNotification],
    expanded_app: Option<&str>,
    scroll: usize,
) -> f32 {
    let sep = cal_sep_y(year, month);
    let header_area = sep + 42.0; // sep + pad + "Notifications" header row
    if notifications.is_empty() {
        return header_area + 88.0;
    }
    let groups = group_notifications_by_app(notifications);
    let mut y = header_area;
    for (drawn, g) in groups.iter().skip(scroll).enumerate() {
        if drawn >= CAL_MAX_VISIBLE_GROUPS {
            break;
        }
        let is_exp = expanded_app
            .map(|a| a.eq_ignore_ascii_case(&g.app_name))
            .unwrap_or(false);
        if is_exp && g.items.len() > 1 {
            let show_n = g.items.len().min(3);
            y += show_n as f32 * (CAL_NOTIF_CARD_H_DIP + 6.0) + 4.0;
        } else {
            let peek = if g.items.len() > 1 {
                CAL_NOTIF_PEEK_DIP
            } else {
                0.0
            };
            y += CAL_NOTIF_CARD_H_DIP + peek + CAL_NOTIF_GAP_DIP;
        }
    }
    (y + 10.0).min(580.0)
}

/// Like [`calendar_month_layout`], with columns starting at the Windows first day of the week.
fn region_month_layout(year: i32, month: u32) -> (u32, u32) {
    let (mon0, days) = calendar_month_layout(year, month);
    let first = glass_win_shell::region_first_weekday();
    ((mon0 + 7 - first) % 7, days)
}

pub fn calendar_month_layout(year: i32, month: u32) -> (u32, u32) {
    let m = month.clamp(1, 12);
    let is_leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap {
                29
            } else {
                28
            }
        }
        _ => 30,
    };
    // Sakamoto's algorithm for day-of-week of the 1st of the month (0=Sun..6=Sat)
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { year - 1 } else { year };
    let dow_sun0 = (y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + 1).rem_euclid(7) as u32;
    let dow_mon0 = (dow_sun0 + 6) % 7;
    (dow_mon0, days)
}

const MAX_VISIBLE_AUDIO_APPS: usize = 5;
const AUDIO_APP_ROW_H: f32 = 44.0;

#[derive(Debug, Clone, Copy)]
struct SoundLayout {
    mute_btn: D2D_RECT_F,
    master_slider: D2D_RECT_F,
    apps_header_y: f32,
    apps_chevron: D2D_RECT_F,
    apps_start_y: f32,
    has_sys_first: bool,
    visible_apps: usize,
    apps_end_y: f32,
    devices_header_y: f32,
    devices_start_y: f32,
    devices_end_y: f32,
    input_header_y: f32,
    input_start_y: f32,
    input_end_y: f32,
    has_spatial: bool,
    spatial_header_y: f32,
    spatial_chevron: D2D_RECT_F,
    spatial_start_y: f32,
    visible_spatial: usize,
    spatial_end_y: f32,
    total_h: f32,
}

#[cfg(test)]
fn compute_sound_layout(
    width: f32,
    app_count: usize,
    dev_count: usize,
    input_count: usize,
) -> SoundLayout {
    compute_sound_layout_ex(
        width,
        app_count,
        false,
        0,
        dev_count,
        input_count,
        false,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
fn compute_sound_layout_ex(
    width: f32,
    app_count: usize,
    has_sys_first: bool,
    spatial_count: usize,
    dev_count: usize,
    input_count: usize,
    apps_collapsed: bool,
    spatial_collapsed: bool,
) -> SoundLayout {
    let mute_btn = D2D_RECT_F {
        left: width - 82.0,
        top: 10.0,
        right: width - 54.0,
        bottom: 38.0,
    };
    let master_slider = D2D_RECT_F {
        left: 16.0,
        top: 46.0,
        right: width - 16.0,
        bottom: 82.0,
    };
    let apps_header_y = 92.0;
    let apps_chevron = D2D_RECT_F {
        left: width - 35.0,
        top: apps_header_y + 1.0,
        right: width - 16.0,
        bottom: apps_header_y + 20.0,
    };
    let apps_start_y = 120.0;
    let visible_apps = if apps_collapsed {
        0
    } else {
        app_count.min(MAX_VISIBLE_AUDIO_APPS)
    };
    let apps_end_y = if apps_collapsed {
        apps_header_y + 24.0
    } else if visible_apps > 0 {
        if has_sys_first {
            apps_start_y + 30.0 + (visible_apps - 1) as f32 * AUDIO_APP_ROW_H
        } else {
            apps_start_y + visible_apps as f32 * AUDIO_APP_ROW_H
        }
    } else {
        apps_start_y + 24.0
    };

    let devices_header_y = apps_end_y + 14.0;
    let devices_start_y = devices_header_y + 22.0;
    let visible_devices = dev_count.clamp(1, 4);
    let devices_end_y = devices_start_y + visible_devices as f32 * 32.0;

    let input_header_y = devices_end_y + 13.0;
    let input_start_y = input_header_y + 22.0;
    let visible_inputs = input_count.clamp(1, 4);
    let input_end_y = input_start_y + visible_inputs as f32 * 32.0;

    let has_spatial = spatial_count > 0;
    let spatial_header_y = input_end_y + 13.0;
    let spatial_chevron = D2D_RECT_F {
        left: width - 35.0,
        top: spatial_header_y + 1.0,
        right: width - 16.0,
        bottom: spatial_header_y + 20.0,
    };
    let spatial_start_y = spatial_header_y + 26.0;
    let visible_spatial = if !has_spatial || spatial_collapsed {
        0
    } else {
        spatial_count.min(6)
    };
    let spatial_end_y = if !has_spatial {
        input_end_y
    } else if spatial_collapsed {
        spatial_header_y + 24.0
    } else {
        spatial_start_y + visible_spatial as f32 * 30.0
    };

    // Bottom "Sound Settings" text row moved to unified header circular `⚙` button.
    let total_h = spatial_end_y + 14.0;

    SoundLayout {
        mute_btn,
        master_slider,
        apps_header_y,
        apps_chevron,
        apps_start_y,
        has_sys_first,
        visible_apps,
        apps_end_y,
        devices_header_y,
        devices_start_y,
        devices_end_y,
        input_header_y,
        input_start_y,
        input_end_y,
        has_spatial,
        spatial_header_y,
        spatial_chevron,
        spatial_start_y,
        visible_spatial,
        spatial_end_y,
        total_h,
    }
}

#[derive(Debug, Clone, Copy)]
struct WifiLayout {
    #[allow(dead_code)]
    has_ethernet: bool,
    eth_y: Option<f32>,
    #[allow(dead_code)]
    has_preferred: bool,
    wifi_conn_y: Option<f32>,
    wifi_conn_h: f32,
    err_y: Option<f32>,
    pwd_box_y: Option<f32>,
    show_other_section: bool,
    other_hdr_y: f32,
    other_list_y: f32,
    visible_other: usize,
    /// Row that opens Windows location access, below whatever networks are already known.
    location_y: f32,
    #[allow(dead_code)]
    footer_y: f32,
    total_h: f32,
}

/// Height of a connection row: icon, name, one quiet line under it.
const WIFI_LINK_ROW_H: f32 = 44.0;

fn wifi_other_networks(status: &WifiStatus) -> Vec<&WifiNetwork> {
    status
        .networks
        .iter()
        .filter(|n| !n.connected && (status.ssid.is_empty() || n.ssid != status.ssid))
        .collect()
}

fn compute_wifi_layout_ex(
    status: &WifiStatus,
    has_pwd_prompt: bool,
    has_error: bool,
) -> WifiLayout {
    let has_ethernet = status.ethernet_connected;
    let has_preferred =
        status.has_wifi_adapter && status.radio_on && status.connected && !status.ssid.is_empty();

    let mut cur_y = 50.0_f32;
    let eth_y = if has_ethernet {
        let y = cur_y;
        cur_y += WIFI_LINK_ROW_H + 8.0;
        Some(y)
    } else {
        None
    };

    let (wifi_conn_y, wifi_conn_h) = if has_preferred {
        let h = WIFI_LINK_ROW_H + 8.0;
        let y = cur_y;
        cur_y += h;
        (Some(y), h)
    } else {
        (None, 0.0)
    };

    let err_y = if has_error {
        let y = cur_y;
        cur_y += 28.0;
        Some(y)
    } else {
        None
    };

    let pwd_box_y = if has_pwd_prompt && status.has_wifi_adapter && status.radio_on {
        let y = cur_y;
        cur_y += 96.0;
        Some(y)
    } else {
        None
    };

    let show_other_section = status.has_wifi_adapter;
    let other_hdr_y = cur_y + 2.0;
    let (other_list_y, visible_other) = if show_other_section {
        let list_y = other_hdr_y + 26.0;
        if !status.radio_on {
            cur_y = list_y + 34.0 + 6.0;
            (list_y, 1)
        } else if status.location_restricted {
            let saved_n = wifi_other_networks(status).len().min(3);
            cur_y = list_y + (saved_n + 1) as f32 * 34.0 + 6.0;
            (list_y, saved_n)
        } else {
            let other_count = wifi_other_networks(status).len();
            let vis = other_count.clamp(1, 5);
            cur_y = list_y + vis as f32 * 34.0 + 6.0;
            (list_y, vis)
        }
    } else {
        cur_y += 32.0;
        (other_hdr_y + 2.0, 0)
    };

    // Bottom "Network Settings..." text row moved to unified header circular `⚙` button.
    let footer_y = cur_y + 6.0;
    let total_h = footer_y + 4.0;
    WifiLayout {
        has_ethernet,
        eth_y,
        has_preferred,
        wifi_conn_y,
        wifi_conn_h,
        err_y,
        pwd_box_y,
        show_other_section,
        other_hdr_y,
        other_list_y,
        visible_other,
        location_y: other_list_y + visible_other as f32 * 34.0,
        footer_y,
        total_h,
    }
}

fn compute_wifi_layout(status: &WifiStatus) -> WifiLayout {
    compute_wifi_layout_ex(status, false, false)
}

#[derive(Debug, Clone, Copy)]
struct BatteryLayout {
    bar_y: Option<f32>,
    sep1_y: f32,
    plans_hdr_y: f32,
    plans_start_y: f32,
    /// `true` when 1..=3 plans fit in a single compact segmented pill (Sheet 03 Card 2C).
    segmented_plans: bool,
    visible_plans: usize,
    plan_row_h: f32,
    plans_end_y: f32,
    sep2_y: f32,
    saver_y: Option<f32>,
    awake_y: f32,
    total_h: f32,
}

/// Ultra-minimalist Card 2C layout: zero 4-link bottom footer!
/// On battery-less Desktop PCs (`!has_battery`), hides charging bar, `%`, Health Report, and Energy Saver.
fn compute_battery_layout(has_battery: bool, plan_count: usize) -> BatteryLayout {
    let (bar_y, sep1_y) = if has_battery {
        (Some(58.0), 74.0)
    } else {
        (None, 52.0)
    };
    let plans_hdr_y = sep1_y + 10.0;
    let plans_start_y = if has_battery {
        plans_hdr_y + 21.0
    } else {
        sep1_y
    };
    let effective_count = if plan_count == 0 { 3 } else { plan_count };
    let segmented_plans = effective_count <= 3;
    let visible_plans = if segmented_plans {
        effective_count.clamp(1, 3)
    } else {
        effective_count.clamp(1, 4)
    };
    let plan_row_h = if segmented_plans { 36.0 } else { 32.0 };
    let plans_end_y = if segmented_plans {
        plans_start_y + plan_row_h
    } else {
        plans_start_y + visible_plans as f32 * plan_row_h
    };
    let sep2_y = plans_end_y + 12.0;
    let (saver_y, awake_y) = if has_battery {
        (Some(sep2_y + 8.0), sep2_y + 44.0)
    } else {
        (None, sep2_y + 8.0)
    };
    let total_h = awake_y + 44.0;
    BatteryLayout {
        bar_y,
        sep1_y,
        plans_hdr_y,
        plans_start_y,
        segmented_plans,
        visible_plans,
        plan_row_h,
        plans_end_y,
        sep2_y,
        saver_y,
        awake_y,
        total_h,
    }
}

fn compute_bt_height_sections(
    available: bool,
    radio_on: bool,
    loading: bool,
    devices: &[BtDeviceInfo],
) -> f32 {
    if !available || !radio_on || (loading && devices.is_empty()) {
        return 118.0;
    }
    let paired_n = devices.iter().filter(|d| d.paired).count();
    let nearby_n = devices.iter().filter(|d| !d.paired).count();
    if paired_n == 0 && nearby_n == 0 {
        return 118.0;
    }
    let vis_rows = (paired_n + nearby_n).min(6);
    let extra_hdr = if nearby_n > 0 { 24.0 } else { 0.0 };
    76.0 + (vis_rows as f32 * 40.0) + extra_hdr + 16.0
}

fn bt_visible_device_row_rects(
    width: f32,
    devices: &[BtDeviceInfo],
    dev_scroll: usize,
) -> Vec<(usize, D2D_RECT_F)> {
    if devices.is_empty() {
        return Vec::new();
    }
    let start = dev_scroll.min(devices.len().saturating_sub(1));
    let end = (start + 6).min(devices.len());
    let mut out = Vec::with_capacity(end - start);
    let mut ry = 76.0_f32;
    let mut shown_nearby_hdr = false;
    let mut prev_was_paired = true;
    for (slot, dev) in devices[start..end].iter().enumerate() {
        if !dev.paired && prev_was_paired && !shown_nearby_hdr {
            shown_nearby_hdr = true;
            ry += 24.0;
        }
        prev_was_paired = dev.paired;
        out.push((
            start + slot,
            D2D_RECT_F {
                left: 8.0,
                top: ry,
                right: width - 8.0,
                bottom: ry + 36.0,
            },
        ));
        ry += 40.0;
    }
    out
}

fn wifi_disconnect_pill_rect(width: f32, wy: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: width - 94.0,
        top: wy + 10.0,
        right: width - 14.0,
        bottom: wy + 34.0,
    }
}

fn wifi_forget_pill_rect(width: f32, wy: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: width - 158.0,
        top: wy + 10.0,
        right: width - 98.0,
        bottom: wy + 34.0,
    }
}

fn wifi_location_cta_rect(width: f32, row_y: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: 8.0,
        top: row_y,
        right: width - 8.0,
        bottom: row_y + 32.0,
    }
}

/// Password card controls: input, show/hide, connect, cancel.
fn wifi_password_rects(width: f32, py: f32) -> [D2D_RECT_F; 4] {
    let mid = width * 0.5;
    let row = |left: f32, right: f32, top: f32, bottom: f32| D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    };
    [
        row(16.0, width - 76.0, py + 26.0, py + 52.0),
        row(width - 72.0, width - 16.0, py + 26.0, py + 52.0),
        row(16.0, mid - 3.0, py + 58.0, py + 84.0),
        row(mid + 3.0, width - 16.0, py + 58.0, py + 84.0),
    ]
}

#[derive(Debug, Clone, Copy)]
struct DisplayLayout {
    link_all_y: Option<f32>,
    sliders_start_y: f32,
    slider_step_y: f32,
    sep_after_sliders_y: f32,
    rows_start_y: f32,
    warmth_y: Option<f32>,
    hdr_y: Option<f32>,
    sep_after_toggles_y: f32,
    scale_y: f32,
    sep_after_scale_y: f32,
    proj_y: f32,
    total_h: f32,
}

fn battery_segmented_pill_rect(width: f32, plans_start_y: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: 14.0,
        top: plans_start_y + 2.0,
        right: (width - 14.0).max(60.0),
        bottom: plans_start_y + 34.0,
    }
}

fn battery_segmented_plan_hit(
    width: f32,
    plans_start_y: f32,
    count: usize,
    x: f32,
    y: f32,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let pill = battery_segmented_pill_rect(width, plans_start_y);
    if !rect_hit(pill, x, y) {
        return None;
    }
    let seg_w = (pill.right - pill.left) / count as f32;
    let idx = ((x - pill.left) / seg_w.max(1.0)).floor() as isize;
    if idx < 0 {
        Some(0)
    } else {
        Some((idx as usize).min(count - 1))
    }
}

/// Icon at the start of a thick slider.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HeroGlyph {
    Speaker,
    Mic,
    Brightness,
}

/// Sheet 02/03 Hero Spatial Slider: flush-capsule white fill inside frosted track, icon inside left,
/// NO black numbers inside fill.
unsafe fn draw_flyout_hero_slider(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    value: f32,
    enabled: bool,
    tokens: &DesignTokens,
    alpha: f32,
    glyph: HeroGlyph,
    muted: bool,
) {
    let is_volume = glyph != HeroGlyph::Brightness;
    let ctx = &surface.d2d_ctx;
    let h = (rect.bottom - rect.top).max(20.0);
    let rad = h * 0.5;
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: rad,
        radiusY: rad,
    };
    let track_bg = if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: (if enabled { 0.085 } else { 0.055 }) * alpha,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: (if enabled { 0.085 } else { 0.055 }) * alpha,
        }
    };
    let track_border = if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.12 * alpha,
        }
    } else {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.65 * alpha,
        }
    };
    if let Ok(tb) = surface.get_or_create_brush(track_bg) {
        ctx.FillRoundedRectangle(&rr, &tb);
    }
    if let Ok(bb) = surface.get_or_create_brush(track_border) {
        ctx.DrawRoundedRectangle(&rr, &bb, 0.85, None);
    }
    let v = if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let track_w = (rect.right - rect.left).max(1.0);
    let fill_w = if enabled && v > 0.004 && !(is_volume && muted) {
        (track_w * v).max(h.min(track_w))
    } else {
        0.0
    };
    if fill_w > 0.5 {
        let fill_r = D2D_RECT_F {
            left: rect.left,
            top: rect.top,
            right: (rect.left + fill_w).min(rect.right),
            bottom: rect.bottom,
        };
        if let Ok(fb) = surface.get_or_create_brush(D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.94 * alpha,
        }) {
            if let Ok(clip_geom) = surface.get_or_create_rounded_rect_geometry(rr) {
                let mut lp = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: rect,
                    geometricMask: std::mem::ManuallyDrop::new(Some(clip_geom.into())),
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    maskTransform: Matrix3x2::identity(),
                    opacity: 1.0,
                    opacityBrush: std::mem::ManuallyDrop::new(None),
                    layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                };
                ctx.PushLayer(&lp, None);
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: fill_r,
                        radiusX: rad,
                        radiusY: rad,
                    },
                    &fb,
                );
                ctx.PopLayer();
                std::mem::ManuallyDrop::drop(&mut lp.geometricMask);
            }
        }
    }
    let icx = rect.left + 17.5;
    let icy = (rect.top + rect.bottom) * 0.5;
    let icon_c = if fill_w >= 26.0 {
        D2D1_COLOR_F {
            r: 20.0 / 255.0,
            g: 20.0 / 255.0,
            b: 22.0 / 255.0,
            a: 0.96 * alpha,
        }
    } else if !enabled {
        color_with_alpha(tokens.text, 0.56 * alpha)
    } else if is_volume && muted {
        color_with_alpha(tokens.danger, 0.94 * alpha)
    } else {
        color_with_alpha(tokens.text, 0.72 * alpha)
    };
    let _ = match glyph {
        HeroGlyph::Speaker => draw_vec_speaker(surface, icx, icy, 14.5, icon_c, muted),
        HeroGlyph::Mic => draw_vec_mic(surface, icx, icy, 14.5, icon_c, muted),
        HeroGlyph::Brightness => draw_vec_sun(surface, icx, icy, 14.5, icon_c),
    };
}

#[cfg(test)]
fn compute_display_layout(hdr_supported: bool) -> DisplayLayout {
    compute_display_layout_ex(hdr_supported, 1, false)
}

fn compute_display_layout_ex(
    hdr_supported: bool,
    disp_count: usize,
    show_warmth: bool,
) -> DisplayLayout {
    let multi = disp_count >= 2;
    let vis_disp = disp_count.clamp(1, 4);
    let (link_all_y, sliders_start_y, slider_step_y, sep_after_sliders_y) = if multi {
        let hdr_y = 42.0_f32;
        let start = hdr_y + 22.0;
        let step = 44.0_f32;
        (
            Some(hdr_y),
            start,
            step,
            start + vis_disp as f32 * step + 2.0,
        )
    } else {
        (None, 46.0, 34.0, 85.0)
    };
    let rows_start_y = sep_after_sliders_y + 7.0;
    let warmth_y = if show_warmth {
        Some(rows_start_y + 68.0)
    } else {
        None
    };
    let after_nl_y = rows_start_y + 68.0 + if show_warmth { 32.0 } else { 0.0 };
    let hdr_y = if hdr_supported {
        Some(after_nl_y)
    } else {
        None
    };
    let toggles_end_y = after_nl_y + if hdr_supported { 34.0 } else { 0.0 };
    let sep_after_toggles_y = toggles_end_y + 4.0;
    let scale_y = sep_after_toggles_y + 8.0;
    let sep_after_scale_y = scale_y + 30.0;

    let proj_y = sep_after_scale_y + 8.0;
    let total_h = proj_y + 46.0;
    DisplayLayout {
        link_all_y,
        sliders_start_y,
        slider_step_y,
        sep_after_sliders_y,
        rows_start_y,
        warmth_y,
        hdr_y,
        sep_after_toggles_y,
        scale_y,
        sep_after_scale_y,
        proj_y,
        total_h,
    }
}

/// The Store package cannot set the strength of Night light, so it shows no slider for it.
fn warmth_slider_shown() -> bool {
    !glass_win_shell::package::is_packaged()
}

fn display_link_all_rect(width: f32, link_y: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: width - 92.0,
        top: link_y,
        right: width - 16.0,
        bottom: link_y + 20.0,
    }
}

fn display_warmth_slider_rect(width: f32, warmth_y: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: 72.0,
        top: warmth_y + 4.0,
        right: width - 66.0,
        bottom: warmth_y + 24.0,
    }
}

fn should_show_app_route_pill(
    sess: &AppAudioSession,
    device_count: usize,
    routing_supported: bool,
) -> bool {
    routing_supported && device_count > 1 && !sess.is_system_sounds && !sess.pids.is_empty()
}

fn app_route_pill_rect(
    width: f32,
    layout: &SoundLayout,
    visible_slot: usize,
    rtl: bool,
) -> D2D_RECT_F {
    let ry = if layout.has_sys_first {
        layout.apps_start_y + 30.0 + (visible_slot.saturating_sub(1)) as f32 * AUDIO_APP_ROW_H
    } else {
        layout.apps_start_y + visible_slot as f32 * AUDIO_APP_ROW_H
    };
    let pill_w = 88.0_f32.min((width - 210.0).max(56.0));
    if rtl {
        D2D_RECT_F {
            left: 52.0,
            top: ry + 2.0,
            right: 52.0 + pill_w,
            bottom: ry + 18.0,
        }
    } else {
        let right = width - 56.0;
        D2D_RECT_F {
            left: right - pill_w,
            top: ry + 2.0,
            right,
            bottom: ry + 18.0,
        }
    }
}

fn truncate_pill_label(
    surface: &GfxSurface,
    text: &str,
    font: &IDWriteTextFormat,
    max_w: f32,
) -> String {
    if max_w <= 6.0 {
        return String::new();
    }
    if surface.measure_text_width(text, font) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut hi = chars.len();
    let mut lo = 0usize;
    let mut best = String::from("…");
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let mut cand: String = chars[..mid].iter().collect();
        cand.push('…');
        if surface.measure_text_width(&cand, font) <= max_w {
            best = cand;
            lo = mid + 1;
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }
    best
}

/// Runs a deferred per-app audio output route popover outside any `FLYOUT` `RefCell` borrow,
/// then applies optimistic state and dispatches `set_app_audio_output_device` / reset on a worker.
fn run_pending_app_route_popover() {
    let req = FLYOUT.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                if let Some(r) = st.pending_route_popover.take() {
                    st.sub_popover_open = true;
                    return Some(r);
                }
            }
        }
        None
    });
    let Some(req) = req else {
        return;
    };

    let chosen = show_glass_popover_themed_rtl(
        req.anchor_x_px,
        req.anchor_y_px,
        PopoverAnchor::BelowTopBar,
        &req.theme,
        req.rtl,
        req.entries,
    );

    let mut post_fg_hwnd: Option<HWND> = None;
    let mut spawn_route_job: Option<(isize, String, String, String)> = None;
    FLYOUT.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.sub_popover_open = false;
                if !st.closed {
                    post_fg_hwnd = Some(st.hwnd);
                }
                if let Some(choice_idx) = chosen {
                    if let Some(dev_id) = req.entry_device_ids.get(choice_idx) {
                        let dev_id = dev_id.clone();
                        let app_key = req.app_key.clone();
                        let off_lbl = st.lang.t("sound.spatial_off").to_string();
                        let hwnd_raw = st.hwnd.0 as isize;
                        if let FlyoutKind::Sound {
                            ref mut app_sessions,
                            ..
                        } = st.kind
                        {
                            // Match by stable session key first in case an async refresh reordered rows.
                            let target_idx = app_sessions
                                .iter()
                                .position(|s| !s.is_system_sounds && s.key == app_key)
                                .or_else(|| {
                                    (req.session_idx < app_sessions.len())
                                        .then_some(req.session_idx)
                                });
                            if let Some(idx) = target_idx {
                                app_sessions[idx].routed_device_id = if dev_id.is_empty() {
                                    None
                                } else {
                                    Some(dev_id.clone())
                                };
                            }
                        }
                        st.render();
                        spawn_route_job = Some((hwnd_raw, app_key, dev_id, off_lbl));
                    }
                }
            }
        }
    });
    // Invoke foreground switch and worker spawn strictly outside FLYOUT RefCell borrow.
    if let Some(hwnd) = post_fg_hwnd {
        // A quiet flyout never had the foreground, so the menu did not take it away.
        if !glass_gfx::is_quiet_popup(hwnd) {
            force_foreground_window(hwnd);
        }
    }
    if let Some((hwnd_raw, app_key, dev_id, off_lbl)) = spawn_route_job {
        let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
        submit_flyout_op(move || {
            let _com = ComApartmentGuard::init_mta();
            let _ = if dev_id.is_empty() {
                reset_app_audio_output_device(&app_key)
            } else {
                set_app_audio_output_device(&app_key, &dev_id)
            };
            let snap = load_sound_snapshot(&off_lbl);
            if let Ok(mut g) = SOUND_CACHED_SNAP.lock() {
                *g = Some(snap.clone());
            }
            push_async_update_gen(
                hwnd_raw,
                session_gen,
                FlyoutAsyncUpdate::Sound {
                    open_settings: false,
                    snap: Some(snap),
                },
            );
        });
    }
}

impl FlyoutState {
    fn ensure_app_icons_loaded(&mut self) {
        if let FlyoutKind::Media { ref sessions, .. } = self.kind {
            if self.media_thumbs.len() != sessions.len() {
                self.media_thumbs = sessions
                    .iter()
                    .map(|s| {
                        s.thumbnail.as_ref().and_then(|(w, h, data)| {
                            self.surface.create_icon_bitmap(*w, *h, data).ok()
                        })
                    })
                    .collect();
            }
            return;
        }
        if let FlyoutKind::SystemTray {
            ref icons,
            ref hidden_apps,
            ..
        } = self.kind
        {
            for item in icons {
                let cache_k = (item.key, item.icon_revision);
                if !self.tray_bitmaps.contains_key(&cache_k) {
                    let bmp = item
                        .icon_rgba
                        .as_ref()
                        .and_then(|px| self.surface.create_icon_bitmap(px.0, px.1, &px.2).ok())
                        .or_else(|| {
                            extract_icon_from_path(&item.exe_path, 32).and_then(|(w, h, data)| {
                                self.surface.create_icon_bitmap(w, h, &data).ok()
                            })
                        });
                    self.tray_bitmaps.insert(cache_k, bmp);
                }
            }
            for h in hidden_apps {
                if !h.exe_path.is_empty() && !self.app_icons.get_mut().contains_key(&h.exe_path) {
                    let bmp = extract_icon_from_path(&h.exe_path, 48)
                        .and_then(|(w, h, data)| self.surface.create_icon_bitmap(w, h, &data).ok());
                    self.app_icons.get_mut().insert(h.exe_path.clone(), bmp, 0);
                }
            }
            return;
        }
        let paths: Vec<String> = match &self.kind {
            FlyoutKind::Sound { app_sessions, .. } => app_sessions
                .iter()
                .filter(|s| !s.exe_path.is_empty())
                .map(|s| s.exe_path.clone())
                .collect(),
            _ => return,
        };
        for p in paths {
            if self.app_icons.get_mut().contains_key(&p) {
                continue;
            }
            let bmp = extract_icon_from_path(&p, 48)
                .and_then(|(w, h, data)| self.surface.create_icon_bitmap(w, h, &data).ok());
            self.app_icons.get_mut().insert(p, bmp, 0);
        }
    }

    fn sound_layout(&self) -> Option<SoundLayout> {
        if let FlyoutKind::Sound {
            ref devices,
            ref input_devices,
            ref spatial_options,
            ref app_sessions,
            ..
        } = self.kind
        {
            let has_sys_first = app_sessions
                .first()
                .map(|s| s.is_system_sounds)
                .unwrap_or(false);
            Some(compute_sound_layout_ex(
                self.width,
                app_sessions.len(),
                has_sys_first,
                spatial_options.len(),
                devices.len(),
                input_devices.len(),
                SOUND_APPS_COLLAPSED.load(Ordering::Relaxed),
                SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed),
            ))
        } else {
            None
        }
    }

    fn shell_radius_dip(&self) -> f32 {
        if matches!(self.kind, FlyoutKind::Calendar { .. }) {
            (R_HERO * self.tokens.radii.scale).clamp(12.0, R_HERO + 6.0)
        } else {
            self.tokens.radii.popover.clamp(6.0, R_POPOVER + 6.0)
        }
    }

    fn header_gear_rect(&self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: self.width - 14.0 - 28.0,
            top: 10.0,
            right: self.width - 14.0,
            bottom: 38.0,
        }
    }

    fn bat_health_btn_rect(&self) -> D2D_RECT_F {
        let gear = self.header_gear_rect();
        D2D_RECT_F {
            left: gear.left - 8.0 - 28.0,
            top: 10.0,
            right: gear.left - 8.0,
            bottom: 38.0,
        }
    }

    fn sync_window_and_backdrop(
        &mut self,
        y_px: i32,
        flags: windows::Win32::UI::WindowsAndMessaging::SET_WINDOW_POS_FLAGS,
        show_backdrop: bool,
    ) {
        let rad_px = (self.shell_radius_dip() * self.dpi / 96.0).round();
        if let Some(ref mut cb) = self.comp_blur {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    self.win_x_px,
                    y_px,
                    self.w_px,
                    self.h_px,
                    flags,
                );
            }
            if show_backdrop {
                let op = self.open_spring.value.clamp(0.0, 1.0);
                cb.set_dark(self.tokens.dark);
                cb.update_pill_opacity(
                    0.0,
                    0.0,
                    self.w_px.max(1) as f32,
                    self.h_px.max(1) as f32,
                    rad_px,
                    op,
                );
            } else {
                cb.set_visible(false);
            }
        } else if let Some(ref bd) = self.backdrop {
            if show_backdrop {
                bd.sync_pair_rounded(
                    self.hwnd,
                    HWND_TOPMOST,
                    self.win_x_px,
                    y_px,
                    self.w_px,
                    self.h_px,
                    rad_px as i32,
                    flags,
                    true,
                );
            } else {
                bd.hide();
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        self.win_x_px,
                        y_px,
                        self.w_px,
                        self.h_px,
                        flags,
                    );
                }
            }
        } else {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    self.win_x_px,
                    y_px,
                    self.w_px,
                    self.h_px,
                    flags,
                );
            }
        }
    }

    fn mark_animating(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
        }
        self.animating = true;
    }

    fn apply_height_px_immediate(&mut self, next_h_dip: f32) {
        self.height = next_h_dip.max(64.0);
        let desired_h_px = (self.height * self.dpi / 96.0).round() as i32;
        let margin_px = (crate::bar::TOPBAR_POPOVER_GAP_DIP * self.dpi / 96.0).round() as i32;
        let (nx, ny, nw, nh) = clamp_popup_rect_in_work_area(
            self.anchor_x_px,
            self.anchor_top_px,
            self.w_px,
            desired_h_px.max(10),
            self.monitor_work_rect,
            margin_px,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::BelowAnchor,
        );
        self.win_x_px = nx;
        self.target_y_px = ny;
        self.w_px = nw;
        self.h_px = nh;
        let t = self.open_spring.value.clamp(0.0, 1.0);
        let slide_y =
            ((1.0 - self.tokens.motion.travel(t)) * -glass_gfx::POPOVER_ENTER_SLIDE_DIP * self.dpi
                / 96.0)
                .round() as i32;
        self.win_y_px = self.target_y_px + slide_y;
        self.last_applied_y_px = self.win_y_px;
        let _ = self
            .surface
            .resize(self.w_px.max(1) as u32, self.h_px.max(1) as u32, self.dpi);
        self.sync_window_and_backdrop(self.win_y_px, SWP_NOACTIVATE, true);
    }

    /// The player and the lyrics are two pages; the choice is remembered.
    fn turn_lyrics_page(&mut self) {
        let FlyoutKind::Media {
            ref sessions,
            viz_enabled,
            ref mut lyrics_on,
            ..
        } = self.kind
        else {
            return;
        };
        *lyrics_on = !*lyrics_on;
        let on = *lyrics_on;
        let height = media_flyout_height_dip(sessions.len() > 1, viz_enabled, on);
        self.outcome = FlyoutOutcome::LyricsInPlayer(on);
        self.resize_height_dip(height);
        self.sync_media_viz_runtime();
        self.render();
    }

    /// Whether a wheel notch here turns the player's page: over the titles and the words, above
    /// the seek bar, so that the wheel over the rest keeps changing the volume.
    fn wheel_is_over_pages(&self, lparam: LPARAM) -> bool {
        let FlyoutKind::Media {
            ref sessions,
            viz_enabled,
            lyrics_on,
            lyrics,
            ..
        } = self.kind
        else {
            return false;
        };
        let mut pt = POINT {
            x: i32::from(lparam.0 as u16 as i16),
            y: i32::from((lparam.0 >> 16) as u16 as i16),
        };
        // SAFETY: the flyout window belongs to this thread; `pt` is a local.
        if !lyrics.enabled
            || !unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut pt) }
                .as_bool()
        {
            return false;
        }
        let y = pt.y as f32 * 96.0 / self.dpi;
        let art_top = 16.0 + if sessions.len() > 1 { 34.0 } else { 0.0 };
        y >= art_top && y < art_top + 60.0 + media_viz_offset(viz_enabled, lyrics_on)
    }

    fn resize_height_dip(&mut self, next_h_dip: f32) {
        let clamped = next_h_dip.max(64.0);
        let bottom = self.win_y_px + self.h_px;
        let next_bottom = (self.target_y_px + (clamped * self.dpi / 96.0).round() as i32)
            .min(self.monitor_work_rect.bottom);
        if next_bottom > bottom {
            self.tokens
                .grow_over(self.win_x_px, bottom, self.w_px, next_bottom - bottom);
        }
        if !self.tokens.motion.enabled || (clamped - self.height).abs() < 2.0 {
            self.height_spring.snap(clamped);
            self.apply_height_px_immediate(clamped);
            return;
        }
        let expanding = clamped > self.height_spring.value;
        self.height_spring.config = self.tokens.motion.morph_preset(expanding);
        self.height_spring.set_target(clamped);
        self.mark_animating();
    }

    fn app_row_rects_for_width(
        width: f32,
        layout: &SoundLayout,
        visible_slot: usize,
    ) -> (D2D_RECT_F, D2D_RECT_F) {
        if layout.has_sys_first && visible_slot == 0 {
            let icon_r = D2D_RECT_F {
                left: 16.0,
                top: layout.apps_header_y - 1.0,
                right: 40.0,
                bottom: layout.apps_header_y + 23.0,
            };
            let slider_r = D2D_RECT_F {
                left: 16.0,
                top: layout.apps_start_y,
                right: width - 16.0,
                bottom: layout.apps_start_y + 24.0,
            };
            return (icon_r, slider_r);
        }
        let ry = if layout.has_sys_first {
            layout.apps_start_y + 30.0 + (visible_slot - 1) as f32 * AUDIO_APP_ROW_H
        } else {
            layout.apps_start_y + visible_slot as f32 * AUDIO_APP_ROW_H
        };
        let icon_r = D2D_RECT_F {
            left: 16.0,
            top: ry + 7.0,
            right: 44.0,
            bottom: ry + 35.0,
        };
        let slider_r = D2D_RECT_F {
            left: 52.0,
            top: ry + 23.0,
            right: width - 16.0,
            bottom: ry + 38.0,
        };
        (icon_r, slider_r)
    }

    fn app_row_rects(&self, layout: &SoundLayout, visible_slot: usize) -> (D2D_RECT_F, D2D_RECT_F) {
        Self::app_row_rects_for_width(self.width, layout, visible_slot)
    }

    fn back_btn_rect(&self) -> D2D_RECT_F {
        D2D_RECT_F {
            left: 14.0,
            top: 10.0,
            right: 42.0,
            bottom: 38.0,
        }
    }

    fn header_left_x(&self) -> f32 {
        if self.show_back {
            50.0
        } else {
            16.0
        }
    }

    fn focusable_rects(&self) -> Vec<D2D_RECT_F> {
        let mut rects = Vec::new();
        if self.show_back
            && matches!(
                self.kind,
                FlyoutKind::Sound { .. }
                    | FlyoutKind::Wifi { .. }
                    | FlyoutKind::Bluetooth { .. }
                    | FlyoutKind::Battery { .. }
                    | FlyoutKind::Projection { .. }
                    | FlyoutKind::Display { .. }
            )
        {
            rects.push(self.back_btn_rect());
        }
        match &self.kind {
            FlyoutKind::Sound { .. } => {
                if let Some(sl) = self.sound_layout() {
                    rects.push(sl.mute_btn);
                    rects.push(self.header_gear_rect());
                    rects.push(sl.master_slider);
                    rects.push(sl.apps_chevron);
                    if let FlyoutKind::Sound {
                        spatial_options,
                        devices,
                        input_devices,
                        app_sessions,
                        app_scroll,
                        routing_supported,
                        ..
                    } = &self.kind
                    {
                        if !SOUND_APPS_COLLAPSED.load(Ordering::Relaxed)
                            && *routing_supported
                            && devices.len() > 1
                        {
                            let end = (*app_scroll + sl.visible_apps).min(app_sessions.len());
                            for (slot, sess) in app_sessions[*app_scroll..end].iter().enumerate() {
                                if sl.has_sys_first && slot == 0 && *app_scroll == 0 {
                                    continue;
                                }
                                if should_show_app_route_pill(
                                    sess,
                                    devices.len(),
                                    *routing_supported,
                                ) {
                                    rects.push(app_route_pill_rect(
                                        self.width,
                                        &sl,
                                        slot,
                                        self.lang.is_rtl(),
                                    ));
                                }
                            }
                        }
                        if sl.has_spatial {
                            rects.push(sl.spatial_chevron);
                            if !SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed) {
                                for i in 0..spatial_options.len().min(sl.visible_spatial) {
                                    let y = sl.spatial_start_y + i as f32 * 30.0;
                                    rects.push(D2D_RECT_F {
                                        left: 8.0,
                                        top: y,
                                        right: self.width - 8.0,
                                        bottom: y + 28.0,
                                    });
                                }
                            }
                        }
                        for i in 0..devices.len().min(4) {
                            let y = sl.devices_start_y + i as f32 * 32.0;
                            rects.push(D2D_RECT_F {
                                left: 8.0,
                                top: y,
                                right: self.width - 8.0,
                                bottom: y + 30.0,
                            });
                        }
                        for i in 0..input_devices.len().min(4) {
                            let y = sl.input_start_y + i as f32 * 32.0;
                            rects.push(D2D_RECT_F {
                                left: 8.0,
                                top: y,
                                right: self.width - 8.0,
                                bottom: y + 30.0,
                            });
                        }
                    }
                }
            }
            FlyoutKind::Microphone { devices, .. } => {
                rects.push(D2D_RECT_F {
                    left: self.width - 46.0,
                    top: 10.0,
                    right: self.width - 16.0,
                    bottom: 36.0,
                });
                rects.push(self.slider_rect());
                for i in 0..devices.len().min(4) {
                    let y = 126.0 + i as f32 * 34.0;
                    rects.push(D2D_RECT_F {
                        left: 8.0,
                        top: y,
                        right: self.width - 8.0,
                        bottom: y + 32.0,
                    });
                }
                rects.push(D2D_RECT_F {
                    left: 8.0,
                    top: self.height - 37.0,
                    right: self.width - 8.0,
                    bottom: self.height - 7.0,
                });
            }
            FlyoutKind::Media {
                sessions,
                selected,
                source_scroll,
                viz_enabled,
                lyrics_on,
                lyrics,
                ..
            } => {
                rects.extend(media_focus_rects(
                    self.width,
                    sessions,
                    *selected,
                    *source_scroll,
                    *viz_enabled,
                    *lyrics_on,
                    lyrics.enabled,
                ));
            }
            FlyoutKind::Wifi {
                status,
                password_target,
                error_msg,
                ..
            } => {
                let wl =
                    compute_wifi_layout_ex(status, password_target.is_some(), error_msg.is_some());
                if status.has_wifi_adapter {
                    let gear = self.header_gear_rect();
                    rects.push(D2D_RECT_F {
                        left: gear.left - 50.0,
                        top: 13.0,
                        right: gear.left - 8.0,
                        bottom: 35.0,
                    });
                }
                rects.push(self.header_gear_rect());
                if let Some(wy) = wl.wifi_conn_y {
                    if status.connected && !status.ssid.is_empty() {
                        rects.push(wifi_disconnect_pill_rect(self.width, wy));
                    }
                }
                if let Some(py) = wl.pwd_box_y {
                    let [_, _, connect, cancel] = wifi_password_rects(self.width, py);
                    rects.push(connect);
                    rects.push(cancel);
                }
                if wl.show_other_section && status.radio_on {
                    let mut y = wl.other_list_y;
                    for _ in 0..wifi_other_networks(status).len().min(wl.visible_other) {
                        rects.push(D2D_RECT_F {
                            left: 8.0,
                            top: y,
                            right: self.width - 8.0,
                            bottom: y + 32.0,
                        });
                        y += 34.0;
                    }
                    if status.location_restricted {
                        rects.push(wifi_location_cta_rect(self.width, wl.location_y));
                    }
                }
            }
            FlyoutKind::Bluetooth {
                available,
                radio_on,
                dev_scroll,
                devices,
                ..
            } => {
                let gear = self.header_gear_rect();
                if *available && *radio_on {
                    rects.push(D2D_RECT_F {
                        left: gear.left - 83.0,
                        top: 11.0,
                        right: gear.left - 55.0,
                        bottom: 37.0,
                    });
                }
                rects.push(D2D_RECT_F {
                    left: gear.left - 50.0,
                    top: 13.0,
                    right: gear.left - 8.0,
                    bottom: 35.0,
                });
                rects.push(gear);
                if *available && *radio_on && !devices.is_empty() {
                    for (_, r) in bt_visible_device_row_rects(self.width, devices, *dev_scroll) {
                        rects.push(r);
                    }
                } else {
                    rects.push(D2D_RECT_F {
                        left: 8.0,
                        top: 52.0,
                        right: self.width - 8.0,
                        bottom: 92.0,
                    });
                }
            }
            FlyoutKind::Battery { details, plans, .. } => {
                let bl = compute_battery_layout(details.present, plans.len());
                if details.present {
                    rects.push(self.bat_health_btn_rect());
                }
                rects.push(self.header_gear_rect());
                if bl.segmented_plans {
                    let pill = battery_segmented_pill_rect(self.width, bl.plans_start_y);
                    let seg_w = (pill.right - pill.left) / bl.visible_plans.max(1) as f32;
                    for i in 0..bl.visible_plans {
                        rects.push(D2D_RECT_F {
                            left: pill.left + i as f32 * seg_w,
                            top: pill.top,
                            right: pill.left + (i + 1) as f32 * seg_w,
                            bottom: pill.bottom,
                        });
                    }
                } else {
                    for i in 0..bl.visible_plans {
                        let y = bl.plans_start_y + i as f32 * bl.plan_row_h;
                        rects.push(D2D_RECT_F {
                            left: 8.0,
                            top: y,
                            right: self.width - 8.0,
                            bottom: y + 32.0,
                        });
                    }
                }
                if let Some(sy) = bl.saver_y {
                    rects.push(D2D_RECT_F {
                        left: 8.0,
                        top: sy,
                        right: self.width - 8.0,
                        bottom: sy + 34.0,
                    });
                }
                rects.push(D2D_RECT_F {
                    left: 8.0,
                    top: bl.awake_y,
                    right: self.width - 8.0,
                    bottom: bl.awake_y + 34.0,
                });
            }
            FlyoutKind::KeyboardLayout { layouts, .. } => {
                rects.extend(keyboard_layout_focus_rects(
                    self.width,
                    self.height,
                    layouts.len(),
                ));
            }
            FlyoutKind::Calendar {
                view_year,
                view_month,
                notifications,
                ..
            } => {
                let rtl = self.lang.is_rtl();
                let sep = cal_sep_y(*view_year, *view_month);
                if rtl {
                    rects.push(D2D_RECT_F {
                        left: 70.0,
                        top: 14.0,
                        right: 122.0,
                        bottom: 38.0,
                    });
                    rects.push(D2D_RECT_F {
                        left: 42.0,
                        top: 14.0,
                        right: 66.0,
                        bottom: 38.0,
                    });
                    rects.push(D2D_RECT_F {
                        left: 14.0,
                        top: 14.0,
                        right: 38.0,
                        bottom: 38.0,
                    });
                } else {
                    rects.push(D2D_RECT_F {
                        left: self.width - 122.0,
                        top: 14.0,
                        right: self.width - 70.0,
                        bottom: 38.0,
                    });
                    rects.push(D2D_RECT_F {
                        left: self.width - 66.0,
                        top: 14.0,
                        right: self.width - 42.0,
                        bottom: 38.0,
                    });
                    rects.push(D2D_RECT_F {
                        left: self.width - 38.0,
                        top: 14.0,
                        right: self.width - 14.0,
                        bottom: 38.0,
                    });
                }
                let hdr_y = sep + 11.0;
                if !notifications.is_empty() {
                    rects.push(if rtl {
                        D2D_RECT_F {
                            left: 112.0,
                            top: hdr_y,
                            right: 136.0,
                            bottom: hdr_y + 24.0,
                        }
                    } else {
                        D2D_RECT_F {
                            left: self.width - 136.0,
                            top: hdr_y,
                            right: self.width - 112.0,
                            bottom: hdr_y + 24.0,
                        }
                    });

                    rects.push(if rtl {
                        D2D_RECT_F {
                            left: 14.0,
                            top: hdr_y,
                            right: 106.0,
                            bottom: hdr_y + 24.0,
                        }
                    } else {
                        D2D_RECT_F {
                            left: self.width - 106.0,
                            top: hdr_y,
                            right: self.width - 14.0,
                            bottom: hdr_y + 24.0,
                        }
                    });
                } else {
                    rects.push(if rtl {
                        D2D_RECT_F {
                            left: 14.0,
                            top: hdr_y,
                            right: 38.0,
                            bottom: hdr_y + 24.0,
                        }
                    } else {
                        D2D_RECT_F {
                            left: self.width - 38.0,
                            top: hdr_y,
                            right: self.width - 14.0,
                            bottom: hdr_y + 24.0,
                        }
                    });

                    rects.push(D2D_RECT_F {
                        left: 14.0,
                        top: self.height - 40.0,
                        right: self.width - 14.0,
                        bottom: self.height - 12.0,
                    });
                }
            }
            FlyoutKind::Display {
                ref displays,
                hdr_supported,
                ..
            } => {
                let dl = compute_display_layout_ex(
                    *hdr_supported,
                    displays.len(),
                    warmth_slider_shown(),
                );
                if let Some(ly) = dl.link_all_y {
                    rects.push(display_link_all_rect(self.width, ly));
                }
                rects.push(D2D_RECT_F {
                    left: 8.0,
                    top: dl.rows_start_y,
                    right: self.width - 8.0,
                    bottom: dl.rows_start_y + 32.0,
                });
                rects.push(D2D_RECT_F {
                    left: 8.0,
                    top: dl.rows_start_y + 34.0,
                    right: self.width - 8.0,
                    bottom: dl.rows_start_y + 66.0,
                });
                if let Some(wy) = dl.warmth_y {
                    rects.push(display_warmth_slider_rect(self.width, wy));
                }
                if let Some(hy) = dl.hdr_y {
                    rects.push(D2D_RECT_F {
                        left: 8.0,
                        top: hy,
                        right: self.width - 8.0,
                        bottom: hy + 32.0,
                    });
                }
                let proj_btn_w = (self.width - 32.0 - 18.0) / 4.0;
                for i in 0..4 {
                    let px = 16.0 + i as f32 * (proj_btn_w + 6.0);
                    rects.push(D2D_RECT_F {
                        left: px,
                        top: dl.proj_y + 20.0,
                        right: px + proj_btn_w,
                        bottom: dl.proj_y + 46.0,
                    });
                }
                rects.push(self.header_gear_rect());
            }
            FlyoutKind::Projection { .. } => {
                rects.push(self.header_gear_rect());
                for i in 0..4 {
                    let y = 48.0 + i as f32 * 38.0;
                    rects.push(D2D_RECT_F {
                        left: 8.0,
                        top: y,
                        right: self.width - 8.0,
                        bottom: y + 34.0,
                    });
                }
            }
            FlyoutKind::SystemTray {
                icons,
                hidden_apps,
                cols,
                ..
            } => {
                for i in 0..icons.len().min(TRAY_MAX_ICONS) {
                    rects.push(tray_cell_rect(*cols, i));
                }
                if !hidden_apps.is_empty() {
                    let hs = tray_grid_bottom_y(*cols, icons.len()) + 32.0;
                    for i in 0..hidden_apps.len().min(HIDDEN_ROWS_MAX) {
                        let y = hs + i as f32 * 34.0;
                        rects.push(D2D_RECT_F {
                            left: 8.0,
                            top: y,
                            right: self.width - 8.0,
                            bottom: y + 32.0,
                        });
                    }
                }
            }
        }
        rects
    }

    fn slider_rect(&self) -> D2D_RECT_F {
        match &self.kind {
            FlyoutKind::Sound { .. } => D2D_RECT_F {
                left: 16.0,
                top: 46.0,
                right: self.width - 16.0,
                bottom: 82.0,
            },
            FlyoutKind::Display { .. } => D2D_RECT_F {
                left: 16.0,
                top: 44.0,
                right: self.width - 16.0,
                bottom: 80.0,
            },
            _ => D2D_RECT_F {
                left: 16.0,
                top: 44.0,
                right: self.width - 16.0,
                bottom: 68.0,
            },
        }
    }

    fn sync_media_viz_runtime(&mut self) {
        let motion_ok = self.tokens.motion.enabled;
        let closed = self.closed;
        let hwnd = self.hwnd;
        if let FlyoutKind::Media {
            ref sessions,
            selected,
            viz_enabled,
            lyrics_on,
            beat_border_enabled,
            ref mut viz_timer_fast,
            ..
        } = self.kind
        {
            let sel = selected.min(sessions.len().saturating_sub(1));
            let playing = sessions
                .get(sel)
                .map(|s| s.info.is_playing && s.info.has_track())
                .unwrap_or(false);
            let wave = viz_enabled && !lyrics_on;
            let want_fast = !closed && (wave || beat_border_enabled) && playing && motion_ok;
            audio_viz_set_client(VIZ_CLIENT_FLYOUT, want_fast);
            if want_fast != *viz_timer_fast && !hwnd.0.is_null() {
                *viz_timer_fast = want_fast;
                unsafe {
                    // Calm 1000 ms poll strictly for SMTC track-position/session sync; visual
                    // soundwave & beat rim run at native 60–360 Hz VSync inside `step_frame()`.
                    let _ = SetTimer(hwnd, TIMER_MEDIA_LIVE_ID, 1_000, None);
                }
            }
        }
    }

    fn media_seek_bar_rect(&self) -> Option<D2D_RECT_F> {
        if let FlyoutKind::Media {
            ref sessions,
            selected,
            viz_enabled,
            lyrics_on,
            ..
        } = self.kind
        {
            let sel = selected.min(sessions.len().saturating_sub(1));
            let s = sessions.get(sel)?;
            if s.info.is_live || !s.info.seek_enabled || s.info.duration_secs == 0 {
                return None;
            }
            let top_off = if sessions.len() > 1 { 34.0 } else { 0.0 };
            let bar_y = 16.0 + top_off + 68.0 + media_viz_offset(viz_enabled, lyrics_on);
            Some(D2D_RECT_F {
                left: 56.0,
                top: bar_y - 10.0,
                right: self.width - 56.0,
                bottom: bar_y + 10.0,
            })
        } else {
            None
        }
    }

    fn media_volume_bar_rect(&self) -> Option<D2D_RECT_F> {
        if let FlyoutKind::Media {
            ref sessions,
            viz_enabled,
            lyrics_on,
            ..
        } = self.kind
        {
            let top_off = if sessions.len() > 1 { 34.0 } else { 0.0 };
            let vol_cy = 16.0 + top_off + 158.0 + media_viz_offset(viz_enabled, lyrics_on);
            Some(D2D_RECT_F {
                left: 46.0,
                top: vol_cy - 13.0,
                right: self.width - 50.0,
                bottom: vol_cy + 13.0,
            })
        } else {
            None
        }
    }

    fn update_slider(&mut self, x: f32) {
        match self.drag_target {
            DragTarget::MediaVolume => {
                let Some(r) = self.media_volume_bar_rect() else {
                    return;
                };
                // The hit area is 2 DIP wider on each side than the drawn track.
                let track = D2D_RECT_F {
                    left: r.left + 2.0,
                    right: r.right - 2.0,
                    ..r
                };
                let t = compact_slider_value_at(track, x, false);
                if let FlyoutKind::Media {
                    ref sessions,
                    selected,
                    ref mut vol_level,
                    ref mut vol_muted,
                    ref mut vol_app_key,
                    ref mut vol_app_label,
                    ..
                } = self.kind
                {
                    // Re-probe per-app / per-stream Core Audio session on demand if previously inactive.
                    // Never fall back to Master System Volume so media volume stays isolated to the app/tab.
                    if vol_app_key.is_none() {
                        let sel = selected.min(sessions.len().saturating_sub(1));
                        if let Some(s) = sessions.get(sel) {
                            let (vl, vm, vk, label) = resolve_media_volume_state(
                                &s.info.source_app,
                                &s.info.title,
                                s.info.is_playing,
                            );
                            if vk.is_some() {
                                *vol_level = vl;
                                *vol_muted = vm;
                                *vol_app_key = vk;
                                *vol_app_label = label;
                            }
                        }
                    }
                    if let Some(ref key) = vol_app_key {
                        if crossed_slider_detent(*vol_level, t) {
                            trigger_haptic(HapticCue::SliderDetent);
                        }
                        *vol_level = t;
                        if t > 0.001 {
                            *vol_muted = false;
                        }
                        set_app_audio_volume(key, t);
                        if t > 0.001 {
                            set_app_audio_mute(key, false);
                        }
                    }
                }
                self.render();
            }
            DragTarget::MediaSeek => {
                let Some(r) = self.media_seek_bar_rect() else {
                    return;
                };
                let t = ((x - r.left) / (r.right - r.left).max(1.0)).clamp(0.0, 1.0);
                if let FlyoutKind::Media {
                    ref sessions,
                    selected,
                    ref mut scrub_frac,
                    ref mut live_pos_secs,
                    ..
                } = self.kind
                {
                    let sel = selected.min(sessions.len().saturating_sub(1));
                    if let Some(s) = sessions.get(sel) {
                        if s.info.duration_secs > 0 {
                            *scrub_frac = Some(t);
                            *live_pos_secs = t * s.info.duration_secs as f32;
                        }
                    }
                }
                self.render();
            }
            DragTarget::MasterSlider => {
                let r = self.slider_rect();
                let t = ((x - r.left) / (r.right - r.left).max(1.0)).clamp(0.0, 1.0);
                match &mut self.kind {
                    FlyoutKind::Sound { volume, muted, .. } => {
                        if crossed_slider_detent(*volume, t) {
                            trigger_haptic(HapticCue::SliderDetent);
                        }
                        *volume = t;
                        *muted = false;
                        set_master_volume(t);
                    }
                    FlyoutKind::Microphone { volume, muted, .. } => {
                        if crossed_slider_detent(*volume, t) {
                            trigger_haptic(HapticCue::SliderDetent);
                        }
                        *volume = t;
                        *muted = false;
                        set_master_mic_volume(t);
                    }
                    FlyoutKind::Display {
                        brightness,
                        ref mut displays,
                        link_all,
                        ..
                    } => {
                        if crossed_slider_detent(*brightness, t) {
                            trigger_haptic(HapticCue::SliderDetent);
                        }
                        *brightness = t;
                        if let Some(first) = displays.first_mut() {
                            first.brightness = t;
                        }
                        if *link_all {
                            for d in displays.iter_mut() {
                                d.brightness = t;
                            }
                        }
                        set_ddc_brightness(t);
                    }
                    _ => {}
                }
                self.render();
            }
            DragTarget::DisplaySlider(disp_idx) => {
                let sr = D2D_RECT_F {
                    left: 16.0,
                    top: 0.0,
                    right: self.width - 16.0,
                    bottom: 26.0,
                };
                let t = ((x - sr.left) / (sr.right - sr.left).max(1.0)).clamp(0.0, 1.0);
                if let FlyoutKind::Display {
                    ref mut brightness,
                    ref mut displays,
                    link_all,
                    ..
                } = self.kind
                {
                    if let Some(target) = displays.get(disp_idx).cloned() {
                        if crossed_slider_detent(target.brightness, t) {
                            trigger_haptic(HapticCue::SliderDetent);
                        }
                        if link_all {
                            for d in displays.iter_mut() {
                                d.brightness = t;
                            }
                            *brightness = t;
                        } else {
                            if let Some(d) = displays.get_mut(disp_idx) {
                                d.brightness = t;
                            }
                            if disp_idx == 0 {
                                *brightness = t;
                            }
                        }
                        set_display_brightness_for_monitor(target.hmon, t, link_all);
                    }
                }
                self.render();
            }
            DragTarget::DisplayNightLightWarmth => {
                let wr = display_warmth_slider_rect(self.width, 0.0);
                let t = compact_slider_value_at(wr, x, false);
                if let FlyoutKind::Display {
                    ref mut night_light,
                    ref mut night_light_strength,
                    ref mut night_light_kelvin,
                    ref mut last_nl_write,
                    ..
                } = self.kind
                {
                    let auto_en = t > 0.01;
                    if auto_en {
                        *night_light = true;
                    }
                    *night_light_strength = t;
                    *night_light_kelvin = night_light_strength_to_kelvin(t);
                    *last_nl_write = Instant::now();
                    submit_flyout_nl_strength(t, auto_en);
                }
                self.render();
            }
            DragTarget::AppSlider(app_idx) => {
                let Some(layout) = self.sound_layout() else {
                    return;
                };
                let rect_slot = if layout.has_sys_first && app_idx == 0 {
                    0
                } else if layout.has_sys_first {
                    1
                } else {
                    0
                };
                let (_, sr) = self.app_row_rects(&layout, rect_slot);
                let t = compact_slider_value_at(sr, x, false);
                if let FlyoutKind::Sound {
                    ref mut app_sessions,
                    ..
                } = self.kind
                {
                    if let Some(sess) = app_sessions.get_mut(app_idx) {
                        if crossed_slider_detent(sess.volume, t) {
                            trigger_haptic(HapticCue::SliderDetent);
                        }
                        sess.volume = t;
                        if t > 0.001 {
                            sess.muted = false;
                        }
                        set_app_audio_volume(&sess.key, t);
                    }
                }
                self.render();
            }
            DragTarget::None => {}
        }
    }

    fn request_close(&mut self) {
        if !self.closing {
            self.closing = true;
            self.scan_cancel.store(true, Ordering::Release);
            self.drag_target = DragTarget::None;
            self.open_spring.config = self.tokens.motion.popover_preset(false);
            self.open_spring.set_target(0.0);
            self.mark_animating();
        }
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = glass_gfx::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
        self.last_frame = now;

        let motion = self.tokens.motion;
        let mut still = motion.step_presence(&mut self.open_spring, dt);
        let t = self.open_spring.value.clamp(0.0, 1.0);
        if self.closing && t <= 0.05 {
            self.closed = true;
            self.animating = false;
            return;
        }
        let mut viz_only = false;
        let mut viz_changed = false;
        self.switch_anims.borrow_mut().step(&motion);
        let h_moving = motion.step_spring(&mut self.height_spring, dt);
        if h_moving || (self.height_spring.value - self.height).abs() >= 0.4 {
            let next_h = self.height_spring.value.max(64.0);
            self.apply_height_px_immediate(next_h);
            if h_moving {
                still = true;
            }
        }
        let slide_y =
            ((1.0 - self.tokens.motion.travel(t)) * -glass_gfx::POPOVER_ENTER_SLIDE_DIP * self.dpi
                / 96.0)
                .round() as i32;
        self.win_y_px = self.target_y_px + slide_y;

        match &mut self.kind {
            FlyoutKind::Wifi {
                scanning,
                connecting_ssid,
                spin_angle,
                status,
                switch_anim,
                ..
            } => {
                if (*scanning || connecting_ssid.is_some()) && motion.enabled {
                    *spin_angle = (*spin_angle + dt * 7.5) % std::f32::consts::TAU;
                    still = true;
                }
                let sw_tgt = if status.radio_on { 1.0 } else { 0.0 };
                let (next_sw, sw_moving) =
                    motion.approach(*switch_anim, sw_tgt, dt, motion.fast_ms);
                *switch_anim = next_sw;
                if sw_moving {
                    still = true;
                }
            }
            FlyoutKind::Bluetooth {
                toggling,
                loading,
                scanning,
                radio_on,
                switch_anim,
                busy_addr,
                spin_angle,
                ..
            } => {
                if (*toggling || *loading || *scanning || busy_addr.is_some()) && motion.enabled {
                    *spin_angle = (*spin_angle + dt * 7.5) % std::f32::consts::TAU;
                    still = true;
                }
                let sw_tgt = if *radio_on { 1.0 } else { 0.0 };
                let (next_sw, sw_moving) =
                    motion.approach(*switch_anim, sw_tgt, dt, motion.fast_ms);
                *switch_anim = next_sw;
                if sw_moving {
                    still = true;
                }
            }
            FlyoutKind::Media {
                ref sessions,
                selected,
                viz_enabled,
                beat_border_enabled,
                ref mut viz_bars,
                ref mut viz_phase,
                ref mut viz_pulse,
                ..
            } => {
                let sel = (*selected).min(sessions.len().saturating_sub(1));
                let sel_playing = sessions
                    .get(sel)
                    .map(|s| s.info.is_playing && s.info.has_track())
                    .unwrap_or(false);
                if (*viz_enabled || *beat_border_enabled) && sel_playing && motion.enabled {
                    let vf = audio_viz_frame();
                    viz_only = !still;
                    viz_changed = *viz_phase != vf.phase;
                    *viz_phase = vf.phase;
                    *viz_pulse = vf.beat_pulse;
                    let targets = sample_viz_bars::<MEDIA_VIZ_BAR_COUNT>(&vf);
                    for (bar, &target) in viz_bars.iter_mut().zip(targets.iter()) {
                        *bar = target;
                    }
                    still = true;
                } else if *viz_enabled {
                    let k = 1.0 - (-dt * 18.0).exp();
                    for bar in viz_bars.iter_mut() {
                        let target = 0.14;
                        if (*bar - target).abs() >= 0.015 {
                            *bar += (target - *bar) * k;
                            still = true;
                        } else {
                            *bar = target;
                        }
                    }
                    *viz_pulse = 0.0;
                }
            }
            _ => {}
        }

        let moved = self.win_y_px != self.last_applied_y_px;
        let show_bd = !(self.closing && t <= 0.25) && t > 0.02;
        // The visualizer has 60 new frames per second, the display may ask for 360.
        let hover_moving = self.hover_fade.borrow().is_moving();
        if viz_only && !viz_changed && !moved && !self.closing && !hover_moving {
            self.animating = true;
            return;
        }
        self.render();
        if moved {
            self.last_applied_y_px = self.win_y_px;
            self.sync_window_and_backdrop(self.win_y_px, SWP_NOACTIVATE, show_bd);
        } else if !show_bd {
            if let Some(ref mut cb) = self.comp_blur {
                cb.set_visible(false);
            }
            if let Some(ref bd) = self.backdrop {
                bd.hide();
            }
        } else if self.comp_blur.is_some() {
            let rad_px = (self.shell_radius_dip() * self.dpi / 96.0).round();
            if let Some(ref mut cb) = self.comp_blur {
                cb.set_dark(self.tokens.dark);
                cb.update_pill_opacity(
                    0.0,
                    0.0,
                    self.w_px.max(1) as f32,
                    self.h_px.max(1) as f32,
                    rad_px,
                    t.clamp(0.0, 1.0),
                );
            }
        }
        self.animating = still || self.closing;
    }

    fn render(&self) {
        struct ScopeTransformReset<'a>(
            &'a windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
            bool,
        );
        impl Drop for ScopeTransformReset<'_> {
            fn drop(&mut self) {
                if self.1 {
                    // SAFETY: `self.0` is the active D2D device context inside `begin_frame_guard`.
                    unsafe {
                        self.0
                            .SetTransform(&windows::Foundation::Numerics::Matrix3x2::identity());
                    }
                }
            }
        }
        let ctx = &self.surface.d2d_ctx;
        let tokens = &self.tokens;
        let dark = tokens.dark;
        let a = self.open_spring.value.clamp(0.0, 1.0);
        self.hover_fade
            .borrow_mut()
            .follow(self.hover_row, &tokens.motion);
        let frame = self.surface.begin_frame_guard();
        unsafe {
            let scale_anim = tokens.motion.enter_scale(glass_gfx::WINDOW_ENTER_SCALE, a);
            let reset_xf = if (scale_anim - 1.0).abs() > 0.0005 {
                let ax = self.width * 0.5;
                let s_xf = windows::Foundation::Numerics::Matrix3x2 {
                    M11: scale_anim,
                    M12: 0.0,
                    M21: 0.0,
                    M22: scale_anim,
                    M31: 0.0,
                    M32: 0.0,
                };
                let xf = windows::Foundation::Numerics::Matrix3x2::translation(-ax, 0.0)
                    * s_xf
                    * windows::Foundation::Numerics::Matrix3x2::translation(ax, 0.0);
                ctx.SetTransform(&xf);
                true
            } else {
                false
            };
            let _xf_reset = ScopeTransformReset(ctx, reset_xf);
            let (top_c, bot_c) = (
                color_with_alpha(tokens.surface_elevated, a),
                color_with_alpha(tokens.surface_glass, a),
            );
            let border_c = color_with_alpha(tokens.border, a);
            let rim_c = color_with_alpha(tokens.rim, a);
            let sep_c = color_with_alpha(tokens.separator, a);
            let text_c = color_with_alpha(tokens.text, a);
            let sub_c = color_with_alpha(tokens.muted, a);
            let pill_idle_c = color_with_alpha(tokens.surface_idle, a);
            let hover_c = color_with_alpha(tokens.surface_hover, a);
            let accent_c = color_with_alpha(tokens.accent, a);
            let danger_c = color_with_alpha(tokens.danger, a);
            let success_c = color_with_alpha(tokens.success, a);

            let Ok(bg_b) =
                self.surface
                    .get_or_create_vertical_gradient(top_c, bot_c, 0.0, self.height)
            else {
                return;
            };
            let Ok(border_b) = self.surface.get_or_create_brush(border_c) else {
                return;
            };
            let Ok(rim_b) = self.surface.get_or_create_brush(rim_c) else {
                return;
            };
            let Ok(sep_b) = self.surface.get_or_create_brush(sep_c) else {
                return;
            };
            let Ok(text_b) = self.surface.get_or_create_brush(text_c) else {
                return;
            };
            let Ok(sub_b) = self.surface.get_or_create_brush(sub_c) else {
                return;
            };
            let Ok(idle_b) = self.surface.get_or_create_brush(pill_idle_c) else {
                return;
            };
            let Ok(well_b) =
                self.surface
                    .get_or_create_brush(tokens.frosted(pill_idle_c, false, a))
            else {
                return;
            };
            let Ok(hover_b) = self.surface.get_or_create_brush(hover_c) else {
                return;
            };
            let Ok(accent_b) = self.surface.get_or_create_brush(accent_c) else {
                return;
            };
            let Ok(danger_b) = self.surface.get_or_create_brush(danger_c) else {
                return;
            };
            let Ok(success_b) = self.surface.get_or_create_brush(success_c) else {
                return;
            };
            let Ok(white_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.98 * a,
            }) else {
                return;
            };
            let Ok(inv_b) = self
                .surface
                .get_or_create_brush(color_with_alpha(tokens.text_inverse, a))
            else {
                return;
            };

            let rtl = self.lang.is_rtl();
            let ts = tokens.text_scale.clamp(0.8, 1.4);
            let ts_q = (ts * 100.0).round() as u16;
            let gfx_gen = self.surface.generation();
            let (
                font_hdr,
                font_reg,
                font_sm,
                font_ctr,
                font_ctr_bold,
                font_badge,
                font_media_title,
            ) = {
                let Ok(mut slot) = self.cached_fonts.try_borrow_mut() else {
                    return;
                };
                let need = slot
                    .as_ref()
                    .map(|f| f.gfx_gen != gfx_gen || f.ts_q != ts_q || f.rtl != rtl)
                    .unwrap_or(true);
                if need {
                    let (
                        Ok(hdr),
                        Ok(reg),
                        Ok(sm),
                        Ok(ctr),
                        Ok(ctr_bold),
                        Ok(badge),
                        Ok(media_title),
                    ) = (
                        self.surface.create_font_ex(
                            glass_core::T_TITLE * ts,
                            FontWeight::Bold,
                            TextAlign::Leading,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            glass_core::T_BODY * ts,
                            FontWeight::Medium,
                            TextAlign::Leading,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            glass_core::T_SECONDARY * ts,
                            FontWeight::Regular,
                            TextAlign::Leading,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            glass_core::T_BODY * ts,
                            FontWeight::Medium,
                            TextAlign::Center,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            glass_core::T_BODY * ts,
                            FontWeight::Bold,
                            TextAlign::Center,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            glass_core::T_CAPTION * ts,
                            FontWeight::Bold,
                            TextAlign::Center,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            glass_core::T_BODY * ts,
                            FontWeight::Bold,
                            TextAlign::Leading,
                            rtl,
                        ),
                    )
                    else {
                        return;
                    };
                    *slot = Some(CachedFlyoutFonts {
                        gfx_gen,
                        ts_q,
                        rtl,
                        hdr,
                        reg,
                        sm,
                        ctr,
                        ctr_bold,
                        badge,
                        media_title,
                    });
                }
                let Some(ref cf) = *slot else {
                    return;
                };
                (
                    cf.hdr.clone(),
                    cf.reg.clone(),
                    cf.sm.clone(),
                    cf.ctr.clone(),
                    cf.ctr_bold.clone(),
                    cf.badge.clone(),
                    cf.media_title.clone(),
                )
            };

            let is_media_kind = matches!(self.kind, FlyoutKind::Media { .. });
            let shell_rad = self.shell_radius_dip();
            let outer = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: self.width - 0.5,
                    bottom: self.height - 0.5,
                },
                radiusX: shell_rad,
                radiusY: shell_rad,
            };
            let fill_c = if tokens.effects.high_contrast {
                tokens.bg_primary
            } else if !tokens.effects.blur_enabled {
                color_with_alpha(tokens.popover_bg, 0.97)
            } else {
                tokens.panel_glass()
            };
            if let Ok(mb) = self
                .surface
                .get_or_create_brush(color_with_alpha(fill_c, a))
            {
                ctx.FillRoundedRectangle(&outer, &mb);
            } else {
                ctx.FillRoundedRectangle(&outer, &bg_b);
            }
            let _ = (&border_b, &rim_b, &inv_b, &sep_b, is_media_kind);
            draw_specular_rim(
                &self.surface,
                D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: self.width,
                    bottom: self.height,
                },
                shell_rad,
                tokens,
                0.88 * a,
            );

            let draw_text =
                |s: &str,
                 f: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
                 r: D2D_RECT_F,
                 b: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush| {
                    let w: Vec<u16> = s.encode_utf16().collect();
                    ctx.DrawText(
                        &w,
                        f,
                        &r,
                        b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                };
            let hairline_rgba = if dark { HAIRLINE_DARK } else { HAIRLINE_LIGHT };
            let hairline_c = color_with_alpha(hairline_rgba, a);
            let draw_sep = |y: f32| {
                if let Ok(hb) = self.surface.get_or_create_brush(hairline_c) {
                    ctx.DrawLine(
                        D2D_POINT_2F { x: 14.0, y },
                        D2D_POINT_2F {
                            x: self.width - 14.0,
                            y,
                        },
                        &hb,
                        1.0,
                        None,
                    );
                }
            };
            let draw_circle_btn = |r: D2D_RECT_F, hovered: bool| {
                let cx = (r.left + r.right) * 0.5;
                let cy = (r.top + r.bottom) * 0.5;
                let rad = ((r.right - r.left).min(r.bottom - r.top)) * 0.5;
                let wash = if hovered {
                    D2D1_COLOR_F {
                        r: if dark { 1.0 } else { 0.05 },
                        g: if dark { 1.0 } else { 0.05 },
                        b: if dark { 1.0 } else { 0.08 },
                        a: (if dark { 0.16 } else { 0.09 }) * a,
                    }
                } else {
                    D2D1_COLOR_F {
                        r: if dark { 1.0 } else { 0.05 },
                        g: if dark { 1.0 } else { 0.05 },
                        b: if dark { 1.0 } else { 0.08 },
                        a: (if dark { 0.08 } else { 0.045 }) * a,
                    }
                };
                let bg_c = tokens.frosted(wash, hovered, a);
                if let Ok(cb) = self.surface.get_or_create_brush(bg_c) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: rad,
                            radiusY: rad,
                        },
                        &cb,
                    );
                }
                if let Ok(rb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: (if dark { 0.14 } else { 0.60 }) * a,
                }) {
                    ctx.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: rad - 0.4,
                            radiusY: rad - 0.4,
                        },
                        &rb,
                        0.8,
                        None,
                    );
                }
                if hovered {
                    let light = ControlLight {
                        hover: 1.0,
                        pressed: false,
                    };
                    light.draw_glint(&self.surface, r, rad, tokens, a);
                }
            };
            let draw_header_gear = |hovered: bool| {
                let gr = self.header_gear_rect();
                draw_circle_btn(gr, hovered);
                let gcx = (gr.left + gr.right) * 0.5;
                let gcy = (gr.top + gr.bottom) * 0.5;
                let _ = draw_vec_gear(
                    &self.surface,
                    gcx,
                    gcy,
                    13.5,
                    if hovered { text_c } else { sub_c },
                );
            };
            let vec_white = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.98 * a,
            };
            let vec_idle = if dark { vec_white } else { text_c };
            let hdr_left = self.header_left_x();
            if self.show_back
                && matches!(
                    self.kind,
                    FlyoutKind::Sound { .. }
                        | FlyoutKind::Wifi { .. }
                        | FlyoutKind::Bluetooth { .. }
                        | FlyoutKind::Battery { .. }
                        | FlyoutKind::Projection { .. }
                        | FlyoutKind::Display { .. }
                )
            {
                let br = self.back_btn_rect();
                draw_circle_btn(br, self.hover_row == Some(998));
                let _ = draw_vec_chevron_left(
                    &self.surface,
                    (br.left + br.right) * 0.5,
                    (br.top + br.bottom) * 0.5,
                    11.5,
                    text_c,
                );
            }

            match &self.kind {
                FlyoutKind::Sound {
                    volume,
                    muted,
                    devices,
                    input_devices,
                    spatial_options,
                    app_sessions,
                    app_scroll,
                    routing_supported,
                    loading,
                } => {
                    let apps_collapsed = SOUND_APPS_COLLAPSED.load(Ordering::Relaxed);
                    let spatial_collapsed = SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed);
                    let has_sys_first = app_sessions
                        .first()
                        .map(|s| s.is_system_sounds)
                        .unwrap_or(false);
                    let sl = compute_sound_layout_ex(
                        self.width,
                        app_sessions.len(),
                        has_sys_first,
                        spatial_options.len(),
                        devices.len(),
                        input_devices.len(),
                        apps_collapsed,
                        spatial_collapsed,
                    );
                    draw_text(
                        self.lang.t("sound.title"),
                        &font_hdr,
                        D2D_RECT_F {
                            left: hdr_left,
                            top: 10.0,
                            right: sl.mute_btn.left - 54.0,
                            bottom: 36.0,
                        },
                        &text_b,
                    );
                    let master_pct = if *muted {
                        self.lang.t("sound.muted").to_string()
                    } else {
                        format!("{}%", (*volume * 100.0).round() as i32)
                    };
                    // The buttons stay on the right in RTL too, so the value stays next to them.
                    self.surface.draw_tabular_line(
                        &master_pct,
                        glass_core::T_SECONDARY * ts,
                        FontWeight::Medium,
                        TextAlign::Trailing,
                        false,
                        D2D_RECT_F {
                            left: (sl.mute_btn.left - 60.0).max(hdr_left + 64.0),
                            top: 12.0,
                            right: sl.mute_btn.left - 8.0,
                            bottom: 34.0,
                        },
                        if *muted { danger_c } else { sub_c },
                    );
                    // Master mute toggle button left of header gear
                    draw_circle_btn(sl.mute_btn, false);
                    let mcx = (sl.mute_btn.left + sl.mute_btn.right) * 0.5;
                    let mcy = (sl.mute_btn.top + sl.mute_btn.bottom) * 0.5;
                    if *muted {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: mcx, y: mcy },
                                radiusX: tokens.radii.card,
                                radiusY: tokens.radii.card,
                            },
                            &danger_b,
                        );
                    }
                    let mute_col = if *muted { vec_white } else { sub_c };
                    let _ = draw_vec_speaker(&self.surface, mcx, mcy, 13.0, mute_col, *muted);
                    draw_header_gear(self.hover_row == Some(997));

                    draw_flyout_hero_slider(
                        &self.surface,
                        sl.master_slider,
                        *volume,
                        true,
                        tokens,
                        a,
                        HeroGlyph::Speaker,
                        *muted,
                    );

                    // --- System Sounds & Per-App WASAPI Mixer ---
                    if has_sys_first {
                        let sys_sess = &app_sessions[0];
                        let sys_cx = 28.0_f32;
                        let sys_cy = sl.apps_header_y + 11.0;
                        let _ = draw_vec_display(
                            &self.surface,
                            sys_cx,
                            sys_cy,
                            18.0,
                            if sys_sess.muted { sub_c } else { text_c },
                        );
                        if sys_sess.muted {
                            ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: sys_cx - 8.0,
                                    y: sys_cy + 8.0,
                                },
                                D2D_POINT_2F {
                                    x: sys_cx + 8.0,
                                    y: sys_cy - 8.0,
                                },
                                &danger_b,
                                1.8,
                                None,
                            );
                        }
                        let sys_lbl = self.lang.t("sound.system_sounds");
                        draw_text(
                            sys_lbl,
                            &font_reg,
                            D2D_RECT_F {
                                left: 46.0,
                                top: sl.apps_header_y - 1.0,
                                right: self.width - 90.0,
                                bottom: sl.apps_header_y + 22.0,
                            },
                            if sys_sess.muted { &sub_b } else { &text_b },
                        );
                        let sys_pct = if sys_sess.muted {
                            self.lang.t("sound.muted").to_string()
                        } else {
                            format!("{}%", (sys_sess.volume * 100.0).round() as i32)
                        };
                        let sys_pct_w = self.surface.measure_text_width(&sys_pct, &font_sm);
                        draw_text(
                            &sys_pct,
                            &font_sm,
                            D2D_RECT_F {
                                left: (sl.apps_chevron.left - sys_pct_w - 8.0).max(120.0),
                                top: sl.apps_header_y + 2.0,
                                right: sl.apps_chevron.left - 4.0,
                                bottom: sl.apps_header_y + 20.0,
                            },
                            if sys_sess.muted { &danger_b } else { &sub_b },
                        );
                    } else {
                        draw_text(
                            self.lang.t("sound.app_mixer"),
                            &font_sm,
                            D2D_RECT_F {
                                left: 16.0,
                                top: sl.apps_header_y + 2.0,
                                right: self.width - 44.0,
                                bottom: sl.apps_header_y + 20.0,
                            },
                            &sub_b,
                        );
                    }
                    let _ = draw_vec_chevron_vertical(
                        &self.surface,
                        (sl.apps_chevron.left + sl.apps_chevron.right) * 0.5,
                        (sl.apps_chevron.top + sl.apps_chevron.bottom) * 0.5,
                        14.0,
                        brush_ink(&sub_b),
                        !apps_collapsed,
                    );

                    if !apps_collapsed {
                        if app_sessions.is_empty() {
                            draw_text(
                                if *loading {
                                    self.lang.t("common.loading")
                                } else {
                                    self.lang.t("sound.no_active_apps")
                                },
                                &font_sm,
                                D2D_RECT_F {
                                    left: 16.0,
                                    top: sl.apps_start_y,
                                    right: self.width - 16.0,
                                    bottom: sl.apps_start_y + 22.0,
                                },
                                &sub_b,
                            );
                        } else {
                            let end = (*app_scroll + sl.visible_apps).min(app_sessions.len());
                            for (slot, sess) in app_sessions[*app_scroll..end].iter().enumerate() {
                                let (icon_r, slider_r) = self.app_row_rects(&sl, slot);
                                if has_sys_first && slot == 0 && *app_scroll == 0 {
                                    let sys_vis_r = D2D_RECT_F {
                                        left: slider_r.left,
                                        top: slider_r.top + 4.0,
                                        right: slider_r.right,
                                        bottom: slider_r.bottom - 4.0,
                                    };
                                    draw_compact_precision_slider(
                                        &self.surface,
                                        sys_vis_r,
                                        sess.volume,
                                        sess.muted,
                                        tokens,
                                        a,
                                        false,
                                    );
                                    continue;
                                }
                                let ry = slider_r.top - 23.0;
                                let cached_icon =
                                    self.app_icons.try_borrow_mut().ok().and_then(|mut c| {
                                        c.get(&sess.exe_path).and_then(|opt| {
                                            opt.as_ref()
                                                .map(|b| (b.bitmap.clone(), b.width, b.height))
                                        })
                                    });
                                if let Some((bmp_ref, bmp_w, bmp_h)) = cached_icon {
                                    let src = D2D_RECT_F {
                                        left: 0.0,
                                        top: 0.0,
                                        right: bmp_w as f32,
                                        bottom: bmp_h as f32,
                                    };
                                    ctx.DrawBitmap(
                                        &bmp_ref,
                                        Some(&icon_r),
                                        if sess.muted { 0.42 * a } else { a },
                                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                        Some(&src),
                                        None,
                                    );
                                } else {
                                    let icx = (icon_r.left + icon_r.right) * 0.5;
                                    let icy = (icon_r.top + icon_r.bottom) * 0.5;
                                    ctx.FillEllipse(
                                        &D2D1_ELLIPSE {
                                            point: D2D_POINT_2F { x: icx, y: icy },
                                            radiusX: 12.0,
                                            radiusY: 12.0,
                                        },
                                        if sess.muted { &idle_b } else { &accent_b },
                                    );
                                    let ic_col = if !sess.muted || dark {
                                        vec_white
                                    } else {
                                        text_c
                                    };
                                    if sess.is_system_sounds {
                                        let _ = draw_vec_speaker(
                                            &self.surface,
                                            icx,
                                            icy,
                                            12.5,
                                            ic_col,
                                            sess.muted,
                                        );
                                    } else {
                                        let _ = draw_vec_music_note(
                                            &self.surface,
                                            icx,
                                            icy,
                                            12.5,
                                            ic_col,
                                        );
                                    }
                                }
                                if sess.muted {
                                    ctx.DrawLine(
                                        D2D_POINT_2F {
                                            x: icon_r.left + 3.0,
                                            y: icon_r.bottom - 3.0,
                                        },
                                        D2D_POINT_2F {
                                            x: icon_r.right - 3.0,
                                            y: icon_r.top + 3.0,
                                        },
                                        &danger_b,
                                        2.0,
                                        None,
                                    );
                                }
                                let show_route_pill = should_show_app_route_pill(
                                    sess,
                                    devices.len(),
                                    *routing_supported,
                                );
                                let app_label = if sess.is_system_sounds {
                                    self.lang.t("sound.system_sounds").to_string()
                                } else {
                                    sess.name.clone()
                                };
                                if show_route_pill {
                                    let pill_r = app_route_pill_rect(self.width, &sl, slot, rtl);
                                    let is_custom_route = sess
                                        .routed_device_id
                                        .as_deref()
                                        .map(|id| !id.is_empty())
                                        .unwrap_or(false);
                                    let is_hovered = self.hover_route_slot == Some(slot);
                                    let is_pressed = self.pressed_route_slot == Some(slot);
                                    let inset = if is_pressed { 0.8 } else { 0.0 };
                                    let draw_pr = D2D_RECT_F {
                                        left: pill_r.left + inset,
                                        top: pill_r.top + inset * 0.5,
                                        right: pill_r.right - inset,
                                        bottom: pill_r.bottom - inset * 0.5,
                                    };
                                    let pill_rad = ((draw_pr.bottom - draw_pr.top) * 0.5).max(4.0);
                                    let pill_rr = D2D1_ROUNDED_RECT {
                                        rect: draw_pr,
                                        radiusX: pill_rad,
                                        radiusY: pill_rad,
                                    };
                                    let pill_fill = if is_pressed {
                                        tokens.control_pressed
                                    } else if is_hovered {
                                        tokens.surface_hover
                                    } else if is_custom_route {
                                        tokens.accent_soft
                                    } else {
                                        tokens.pill_glass_bg
                                    };
                                    if let Ok(pf_b) = self.surface.get_or_create_brush(pill_fill) {
                                        ctx.FillRoundedRectangle(&pill_rr, &pf_b);
                                    }
                                    let pill_border = if is_custom_route {
                                        color_with_alpha(tokens.accent, 0.75)
                                    } else {
                                        tokens.pill_glass_border
                                    };
                                    if let Ok(pb_b) = self.surface.get_or_create_brush(pill_border)
                                    {
                                        ctx.DrawRoundedRectangle(&pill_rr, &pb_b, 0.9, None);
                                    }
                                    let route_raw = sess
                                        .routed_device_id
                                        .as_deref()
                                        .and_then(|id| {
                                            if id.is_empty() {
                                                None
                                            } else {
                                                devices
                                                    .iter()
                                                    .find(|d| d.id.eq_ignore_ascii_case(id))
                                                    .map(|d| d.name.as_str())
                                            }
                                        })
                                        .unwrap_or_else(|| self.lang.t("sound.default_short"));
                                    let pill_inner_w = (draw_pr.right - draw_pr.left) - 18.0;
                                    let pill_lbl = truncate_pill_label(
                                        &self.surface,
                                        route_raw,
                                        &font_badge,
                                        pill_inner_w,
                                    );
                                    let chev_cx = if rtl {
                                        draw_pr.left + 7.5
                                    } else {
                                        draw_pr.right - 7.5
                                    };
                                    let chev_cy = (draw_pr.top + draw_pr.bottom) * 0.5;
                                    let text_r = if rtl {
                                        D2D_RECT_F {
                                            left: draw_pr.left + 12.0,
                                            top: draw_pr.top,
                                            right: draw_pr.right - 4.0,
                                            bottom: draw_pr.bottom,
                                        }
                                    } else {
                                        D2D_RECT_F {
                                            left: draw_pr.left + 4.0,
                                            top: draw_pr.top,
                                            right: draw_pr.right - 12.0,
                                            bottom: draw_pr.bottom,
                                        }
                                    };
                                    let route_brush =
                                        if is_custom_route { &accent_b } else { &sub_b };
                                    draw_text(&pill_lbl, &font_badge, text_r, route_brush);
                                    ctx.DrawLine(
                                        D2D_POINT_2F {
                                            x: chev_cx - 2.6,
                                            y: chev_cy - 1.2,
                                        },
                                        D2D_POINT_2F {
                                            x: chev_cx,
                                            y: chev_cy + 1.5,
                                        },
                                        route_brush,
                                        1.15,
                                        None,
                                    );
                                    ctx.DrawLine(
                                        D2D_POINT_2F {
                                            x: chev_cx,
                                            y: chev_cy + 1.5,
                                        },
                                        D2D_POINT_2F {
                                            x: chev_cx + 2.6,
                                            y: chev_cy - 1.2,
                                        },
                                        route_brush,
                                        1.15,
                                        None,
                                    );
                                    if rtl {
                                        let mut name_right = self.width - 56.0;
                                        if sess.is_active && !sess.muted {
                                            ctx.FillEllipse(
                                                &D2D1_ELLIPSE {
                                                    point: D2D_POINT_2F {
                                                        x: self.width - 58.0,
                                                        y: ry + 11.0,
                                                    },
                                                    radiusX: 3.0,
                                                    radiusY: 3.0,
                                                },
                                                &success_b,
                                            );
                                            name_right = self.width - 66.0;
                                        }
                                        if name_right > pill_r.right + 12.0 {
                                            draw_text(
                                                &app_label,
                                                &font_sm,
                                                D2D_RECT_F {
                                                    left: pill_r.right + 6.0,
                                                    top: ry + 2.0,
                                                    right: name_right,
                                                    bottom: ry + 20.0,
                                                },
                                                if sess.muted { &sub_b } else { &text_b },
                                            );
                                        }
                                    } else {
                                        let mut name_left = 52.0_f32;
                                        if sess.is_active && !sess.muted {
                                            ctx.FillEllipse(
                                                &D2D1_ELLIPSE {
                                                    point: D2D_POINT_2F {
                                                        x: 56.0,
                                                        y: ry + 11.0,
                                                    },
                                                    radiusX: 3.0,
                                                    radiusY: 3.0,
                                                },
                                                &success_b,
                                            );
                                            name_left = 64.0;
                                        }
                                        draw_text(
                                            &app_label,
                                            &font_sm,
                                            D2D_RECT_F {
                                                left: name_left,
                                                top: ry + 2.0,
                                                right: (pill_r.left - 4.0).max(name_left + 12.0),
                                                bottom: ry + 20.0,
                                            },
                                            if sess.muted { &sub_b } else { &text_b },
                                        );
                                    }
                                } else {
                                    let mut name_left = 52.0_f32;
                                    if sess.is_active && !sess.muted {
                                        ctx.FillEllipse(
                                            &D2D1_ELLIPSE {
                                                point: D2D_POINT_2F {
                                                    x: 56.0,
                                                    y: ry + 11.0,
                                                },
                                                radiusX: 3.0,
                                                radiusY: 3.0,
                                            },
                                            &success_b,
                                        );
                                        name_left = 64.0;
                                    }
                                    draw_text(
                                        &app_label,
                                        &font_sm,
                                        D2D_RECT_F {
                                            left: name_left,
                                            top: ry + 2.0,
                                            right: self.width - 56.0,
                                            bottom: ry + 20.0,
                                        },
                                        if sess.muted { &sub_b } else { &text_b },
                                    );
                                }
                                let pct_str = if sess.muted {
                                    self.lang.t("sound.muted").to_string()
                                } else {
                                    format!("{}%", (sess.volume * 100.0).round() as i32)
                                };
                                self.surface.draw_tabular_line(
                                    &pct_str,
                                    glass_core::T_SECONDARY * ts,
                                    FontWeight::Regular,
                                    TextAlign::Trailing,
                                    rtl,
                                    D2D_RECT_F {
                                        left: self.width - 54.0,
                                        top: ry + 2.0,
                                        right: self.width - 14.0,
                                        bottom: ry + 20.0,
                                    },
                                    if sess.muted { danger_c } else { sub_c },
                                );
                                draw_compact_precision_slider(
                                    &self.surface,
                                    slider_r,
                                    sess.volume,
                                    sess.muted,
                                    tokens,
                                    a,
                                    false,
                                );
                            }
                        }
                    }

                    draw_sep(sl.apps_end_y + 7.0);

                    // --- Audio Output Devices ---
                    draw_text(
                        self.lang.t("sound.output"),
                        &font_sm,
                        D2D_RECT_F {
                            left: 16.0,
                            top: sl.devices_header_y,
                            right: self.width - 16.0,
                            bottom: sl.devices_header_y + 18.0,
                        },
                        &sub_b,
                    );

                    let mut y = sl.devices_start_y;
                    if devices.is_empty() {
                        draw_text(
                            if *loading {
                                self.lang.t("common.loading")
                            } else {
                                self.lang.t("sound.default_output")
                            },
                            &font_reg,
                            D2D_RECT_F {
                                left: 16.0,
                                top: y,
                                right: self.width - 14.0,
                                bottom: y + 28.0,
                            },
                            &sub_b,
                        );
                    }
                    for (dev_i, dev) in devices.iter().take(4).enumerate() {
                        if let Some(_glow) = self.hover_glow(100 + dev_i, &hover_b) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: 8.0,
                                        top: y - 1.0,
                                        right: self.width - 8.0,
                                        bottom: y + 29.0,
                                    },
                                    radiusX: tokens.radius_pill,
                                    radiusY: tokens.radius_pill,
                                },
                                &hover_b,
                            );
                        }
                        let cx = 29.0;
                        let cy = y + 14.0;
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: 11.5,
                                radiusY: 11.5,
                            },
                            if dev.is_default { &accent_b } else { &well_b },
                        );
                        draw_frost_edge(
                            &self.surface,
                            D2D_RECT_F {
                                left: cx - 11.5,
                                top: cy - 11.5,
                                right: cx + 11.5,
                                bottom: cy + 11.5,
                            },
                            11.5,
                            tokens,
                            a,
                        );
                        let ic_col = if dev.is_default { vec_white } else { vec_idle };
                        let _ = draw_vec_output_device(&self.surface, cx, cy, 13.0, ic_col);
                        draw_text(
                            &dev.name,
                            &font_reg,
                            D2D_RECT_F {
                                left: 48.0,
                                top: y,
                                right: self.width - 14.0,
                                bottom: y + 28.0,
                            },
                            &text_b,
                        );
                        y += 32.0;
                    }

                    draw_sep(sl.devices_end_y + 6.0);

                    // --- Audio Input Devices ---
                    draw_text(
                        self.lang.t("sound.input"),
                        &font_sm,
                        D2D_RECT_F {
                            left: 16.0,
                            top: sl.input_header_y,
                            right: self.width - 16.0,
                            bottom: sl.input_header_y + 18.0,
                        },
                        &sub_b,
                    );

                    let mut iy = sl.input_start_y;
                    if input_devices.is_empty() {
                        draw_text(
                            if *loading {
                                self.lang.t("common.loading")
                            } else {
                                self.lang.t("sound.default_input")
                            },
                            &font_reg,
                            D2D_RECT_F {
                                left: 16.0,
                                top: iy,
                                right: self.width - 14.0,
                                bottom: iy + 28.0,
                            },
                            &sub_b,
                        );
                    }
                    for (dev_i, dev) in input_devices.iter().take(4).enumerate() {
                        if let Some(_glow) = self.hover_glow(200 + dev_i, &hover_b) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: 8.0,
                                        top: iy - 1.0,
                                        right: self.width - 8.0,
                                        bottom: iy + 29.0,
                                    },
                                    radiusX: tokens.radius_pill,
                                    radiusY: tokens.radius_pill,
                                },
                                &hover_b,
                            );
                        }
                        let cx = 29.0;
                        let cy = iy + 14.0;
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: 11.5,
                                radiusY: 11.5,
                            },
                            if dev.is_default { &accent_b } else { &well_b },
                        );
                        draw_frost_edge(
                            &self.surface,
                            D2D_RECT_F {
                                left: cx - 11.5,
                                top: cy - 11.5,
                                right: cx + 11.5,
                                bottom: cy + 11.5,
                            },
                            11.5,
                            tokens,
                            a,
                        );
                        let ic_col = if dev.is_default { vec_white } else { vec_idle };
                        let _ = draw_vec_mic(&self.surface, cx, cy, 13.0, ic_col, false);
                        draw_text(
                            &dev.name,
                            &font_reg,
                            D2D_RECT_F {
                                left: 48.0,
                                top: iy,
                                right: self.width - 14.0,
                                bottom: iy + 28.0,
                            },
                            &text_b,
                        );
                        iy += 32.0;
                    }

                    // --- Spatial Audio Section (collapsed by default, hidden if empty) ---
                    if sl.has_spatial {
                        draw_sep(sl.input_end_y + 6.0);
                        draw_text(
                            self.lang.t("sound.spatial_audio"),
                            &font_reg,
                            D2D_RECT_F {
                                left: 16.0,
                                top: sl.spatial_header_y - 1.0,
                                right: self.width - 44.0,
                                bottom: sl.spatial_header_y + 21.0,
                            },
                            &sub_b,
                        );
                        let _ = draw_vec_chevron_vertical(
                            &self.surface,
                            (sl.spatial_chevron.left + sl.spatial_chevron.right) * 0.5,
                            (sl.spatial_chevron.top + sl.spatial_chevron.bottom) * 0.5,
                            14.0,
                            brush_ink(&sub_b),
                            !spatial_collapsed,
                        );

                        if !spatial_collapsed {
                            for (idx, opt) in
                                spatial_options.iter().take(sl.visible_spatial).enumerate()
                            {
                                let ry = sl.spatial_start_y + idx as f32 * 30.0;
                                if let Some(_glow) = self.hover_glow(idx, &hover_b) {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: 8.0,
                                                top: ry - 1.0,
                                                right: self.width - 8.0,
                                                bottom: ry + 29.0,
                                            },
                                            radiusX: tokens.radius_pill,
                                            radiusY: tokens.radius_pill,
                                        },
                                        &hover_b,
                                    );
                                }
                                let cx = 29.0;
                                let cy = ry + 14.0;
                                ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: cx, y: cy },
                                        radiusX: 11.5,
                                        radiusY: 11.5,
                                    },
                                    if opt.is_active { &accent_b } else { &well_b },
                                );
                                draw_frost_edge(
                                    &self.surface,
                                    D2D_RECT_F {
                                        left: cx - 11.5,
                                        top: cy - 11.5,
                                        right: cx + 11.5,
                                        bottom: cy + 11.5,
                                    },
                                    11.5,
                                    tokens,
                                    a,
                                );
                                let ic_col = if opt.is_active { vec_white } else { vec_idle };
                                let _ =
                                    draw_vec_speaker(&self.surface, cx, cy, 13.0, ic_col, false);
                                draw_text(
                                    &opt.name,
                                    &font_reg,
                                    D2D_RECT_F {
                                        left: 48.0,
                                        top: ry,
                                        right: self.width - 14.0,
                                        bottom: ry + 28.0,
                                    },
                                    &text_b,
                                );
                            }
                        }
                    }
                }

                FlyoutKind::KeyboardLayout { layouts, .. } => {
                    let mut y = 12.0_f32;
                    for (idx, entry) in layouts.iter().take(6).enumerate() {
                        if let Some(_glow) = self.hover_glow(idx, &hover_b) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: 8.0,
                                        top: y - 1.0,
                                        right: self.width - 8.0,
                                        bottom: y + 29.0,
                                    },
                                    radiusX: tokens.radius_row,
                                    radiusY: tokens.radius_row,
                                },
                                &hover_b,
                            );
                        }
                        if entry.is_active {
                            let _ = draw_vec_check(
                                &self.surface,
                                18.0,
                                y + 14.0,
                                12.0,
                                brush_ink(&accent_b),
                            );
                        }
                        let badge = D2D_RECT_F {
                            left: 29.0,
                            top: y + 5.0,
                            right: 55.0,
                            bottom: y + 23.0,
                        };
                        let badge_rr = D2D1_ROUNDED_RECT {
                            rect: badge,
                            radiusX: 4.5,
                            radiusY: 4.5,
                        };
                        let kbd_fill_c = if entry.is_active {
                            color_with_alpha(tokens.accent_soft, a)
                        } else {
                            color_with_alpha(tokens.pill_glass_bg, a)
                        };
                        let kbd_rim_c = if entry.is_active {
                            color_with_alpha(tokens.accent, 0.55 * a)
                        } else {
                            color_with_alpha(tokens.pill_glass_border, a)
                        };
                        if let Ok(kb_fb) = self.surface.get_or_create_brush(kbd_fill_c) {
                            ctx.FillRoundedRectangle(&badge_rr, &kb_fb);
                        }
                        if let Ok(kb_rb) = self.surface.get_or_create_brush(kbd_rim_c) {
                            ctx.DrawRoundedRectangle(&badge_rr, &kb_rb, 0.85, None);
                        }
                        draw_text(&entry.code, &font_badge, badge, &text_b);
                        draw_text(
                            &entry.name,
                            &font_reg,
                            D2D_RECT_F {
                                left: 64.0,
                                top: y,
                                right: self.width - 14.0,
                                bottom: y + 28.0,
                            },
                            &text_b,
                        );
                        y += 32.0;
                    }
                    draw_sep(y + 4.0);
                    y += 12.0;
                    if let Some(_glow) = self.hover_glow(100, &hover_b) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: 8.0,
                                    top: y - 1.0,
                                    right: self.width - 8.0,
                                    bottom: y + 28.0,
                                },
                                radiusX: tokens.radius_row,
                                radiusY: tokens.radius_row,
                            },
                            &hover_b,
                        );
                    }
                    draw_text(
                        self.lang.t("kb.emoji"),
                        &font_reg,
                        D2D_RECT_F {
                            left: 18.0,
                            top: y,
                            right: self.width - 14.0,
                            bottom: y + 28.0,
                        },
                        &text_b,
                    );
                    y += 30.0;
                    if let Some(_glow) = self.hover_glow(101, &hover_b) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: 8.0,
                                    top: y - 1.0,
                                    right: self.width - 8.0,
                                    bottom: y + 28.0,
                                },
                                radiusX: tokens.radius_row,
                                radiusY: tokens.radius_row,
                            },
                            &hover_b,
                        );
                    }
                    draw_text(
                        self.lang.t("kb.osk"),
                        &font_reg,
                        D2D_RECT_F {
                            left: 18.0,
                            top: y,
                            right: self.width - 14.0,
                            bottom: y + 28.0,
                        },
                        &text_b,
                    );
                    y += 34.0;
                    draw_sep(y);
                    if let Some(_glow) = self.hover_glow(102, &hover_b) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: 8.0,
                                    top: y + 4.0,
                                    right: self.width - 8.0,
                                    bottom: self.height - 7.0,
                                },
                                radiusX: tokens.radius_row,
                                radiusY: tokens.radius_row,
                            },
                            &hover_b,
                        );
                    }
                    draw_text(
                        self.lang.t("kb.settings"),
                        &font_reg,
                        D2D_RECT_F {
                            left: 18.0,
                            top: y + 6.0,
                            right: self.width - 14.0,
                            bottom: y + 34.0,
                        },
                        &text_b,
                    );
                }

                FlyoutKind::Media {
                    sessions,
                    selected,
                    source_scroll,
                    hovered_btn,
                    scrub_frac,
                    live_pos_secs,
                    vol_level,
                    vol_muted,
                    vol_app_key,
                    vol_app_label,
                    viz_enabled,
                    lyrics_on,
                    lyrics,
                    beat_border_enabled,
                    beat_rim_intensity,
                    viz_palette,
                    viz_duo,
                    viz_bars,
                    viz_pulse,
                    ..
                } => {
                    // Light glass: metadata takes secondary ink, not the paler muted grey.
                    let meta_c = if dark {
                        sub_c
                    } else {
                        color_with_alpha(tokens.muted, a)
                    };
                    let Ok(sub_b) = self.surface.get_or_create_brush(meta_c) else {
                        return;
                    };
                    let has_multi = sessions.len() > 1;
                    let top_off = if has_multi { 34.0_f32 } else { 0.0_f32 };
                    let sel_idx = (*selected).min(sessions.len().saturating_sub(1));
                    let active_sess = sessions.get(sel_idx);
                    let active_thumb = self.media_thumbs.get(sel_idx).and_then(|o| o.as_ref());

                    let (
                        t_title,
                        t_artist,
                        t_album,
                        t_app,
                        is_playing,
                        pos,
                        dur,
                        is_live_stream,
                        prev_en,
                        play_en,
                        next_en,
                        seek_en,
                        shuffle_sup,
                        is_shuffle,
                        repeat_sup,
                        repeat_mode,
                    ) = if let Some(s) = active_sess {
                        let display_pos = if let Some(sf) = *scrub_frac {
                            (sf * s.info.duration_secs as f32).round() as u32
                        } else if s.info.is_live {
                            s.info.position_secs
                        } else if s.info.duration_secs > 0 {
                            (*live_pos_secs)
                                .round()
                                .clamp(0.0, s.info.duration_secs as f32)
                                as u32
                        } else {
                            s.info.position_secs
                        };
                        (
                            s.info.title.as_str(),
                            s.info.artist.as_str(),
                            s.info.album.as_str(),
                            s.info.pretty_source_app(),
                            s.info.is_playing,
                            display_pos,
                            s.info.duration_secs,
                            s.info.is_live,
                            s.info.prev_enabled,
                            s.info.play_pause_enabled,
                            s.info.next_enabled,
                            s.info.seek_enabled,
                            s.info.shuffle_supported,
                            s.info.is_shuffle,
                            s.info.repeat_supported,
                            s.info.repeat_mode,
                        )
                    } else {
                        (
                            self.lang.t("media.not_playing"),
                            self.lang.t("media.no_sessions"),
                            "",
                            self.lang.t("media.title").to_string(),
                            false,
                            0,
                            0,
                            false,
                            false,
                            false,
                            false,
                            false,
                            false,
                            false,
                            false,
                            MediaRepeatMode::None,
                        )
                    };

                    // Single-layer neutral Card 6F shell (zero `glow_top` tint wash!).
                    let (viz_start, viz_end) = resolve_visualizer_duo_colors(
                        *viz_palette,
                        None,
                        None,
                        tokens.accent,
                        *viz_duo,
                    );
                    let mut hash: u32 = 2166136261;
                    for b in t_title.as_bytes().iter().chain(t_artist.as_bytes()) {
                        hash = hash.wrapping_mul(16777619) ^ (*b as u32);
                    }
                    const PALETTES: [([f32; 3], [f32; 3]); 6] = [
                        ([0.43, 0.16, 0.85], [0.02, 0.71, 0.83]),
                        ([0.08, 0.58, 1.00], [0.16, 0.84, 0.72]),
                        ([1.00, 0.54, 0.16], [0.92, 0.20, 0.36]),
                        ([0.38, 0.32, 0.96], [0.84, 0.26, 0.78]),
                        ([0.14, 0.76, 0.54], [0.06, 0.44, 0.78]),
                        ([0.88, 0.32, 0.24], [0.42, 0.18, 0.56]),
                    ];
                    let (c1, c2) = PALETTES[(hash as usize) % PALETTES.len()];

                    // Concentric multi-source segmented glass switcher (`R_inner = R_outer - 12 DIP`)
                    let (switcher_track_rad, switcher_seg_rad, art_rad, badge_rad) =
                        compute_media_flyout_radii(shell_rad);
                    if has_multi {
                        let need_nav = sessions.len() > 3;
                        let vis_count = sessions.len().min(3);
                        let scroll_off =
                            (*source_scroll).min(sessions.len().saturating_sub(vis_count));
                        let left_x = if need_nav { 38.0_f32 } else { 12.0_f32 };
                        let right_x = if need_nav {
                            self.width - 74.0
                        } else {
                            self.width - 12.0
                        };
                        let avail_w = (right_x - left_x).max(60.0);
                        let track_pad = 2.5_f32;
                        let seg_gap = 3.0_f32;
                        let inner_w = (avail_w - track_pad * 2.0).max(48.0);
                        let chip_w =
                            (inner_w - (vis_count - 1) as f32 * seg_gap) / vis_count as f32;

                        if need_nav {
                            let prev_r = D2D_RECT_F {
                                left: 12.0,
                                top: 10.0,
                                right: 34.0,
                                bottom: 34.0,
                            };
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: prev_r,
                                    radiusX: switcher_track_rad,
                                    radiusY: switcher_track_rad,
                                },
                                &well_b,
                            );
                            let _ = draw_vec_chevron_left(
                                &self.surface,
                                (prev_r.left + prev_r.right) * 0.5,
                                (prev_r.top + prev_r.bottom) * 0.5,
                                12.0,
                                brush_ink(if scroll_off > 0 { &text_b } else { &sub_b }),
                            );

                            let next_r = D2D_RECT_F {
                                left: right_x + 4.0,
                                top: 10.0,
                                right: right_x + 26.0,
                                bottom: 34.0,
                            };
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: next_r,
                                    radiusX: switcher_track_rad,
                                    radiusY: switcher_track_rad,
                                },
                                &well_b,
                            );
                            let can_next = scroll_off + vis_count < sessions.len();
                            let _ = draw_vec_chevron_right(
                                &self.surface,
                                (next_r.left + next_r.right) * 0.5,
                                (next_r.top + next_r.bottom) * 0.5,
                                12.0,
                                brush_ink(if can_next { &text_b } else { &sub_b }),
                            );

                            let cnt = format!("{}/{}", sel_idx + 1, sessions.len());
                            draw_text(
                                &cnt,
                                &font_badge,
                                D2D_RECT_F {
                                    left: right_x + 28.0,
                                    top: 10.0,
                                    right: self.width - 10.0,
                                    bottom: 34.0,
                                },
                                &sub_b,
                            );
                        }

                        let track_rect = D2D_RECT_F {
                            left: left_x,
                            top: 10.0,
                            right: right_x,
                            bottom: 34.0,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: track_rect,
                                radiusX: switcher_track_rad,
                                radiusY: switcher_track_rad,
                            },
                            &idle_b,
                        );
                        draw_specular_rim(
                            &self.surface,
                            track_rect,
                            switcher_track_rad,
                            tokens,
                            0.18 * a,
                        );

                        let seg_hover_c = if dark {
                            D2D1_COLOR_F {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: 0.08 * a,
                            }
                        } else {
                            D2D1_COLOR_F {
                                r: 12.0 / 255.0,
                                g: 14.0 / 255.0,
                                b: 18.0 / 255.0,
                                a: 0.06 * a,
                            }
                        };
                        let seg_hover_b = self.surface.get_or_create_brush(seg_hover_c).ok();

                        for slot in 0..vis_count {
                            let i = scroll_off + slot;
                            let Some(sess) = sessions.get(i) else { break };
                            let cx0 = left_x + track_pad + slot as f32 * (chip_w + seg_gap);
                            let cr = D2D_RECT_F {
                                left: cx0,
                                top: 10.0 + track_pad,
                                right: cx0 + chip_w,
                                bottom: 34.0 - track_pad,
                            };
                            let is_sel = i == sel_idx;
                            let is_hov = *hovered_btn == Some(20 + slot as u8);
                            if is_sel {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: cr,
                                        radiusX: switcher_seg_rad,
                                        radiusY: switcher_seg_rad,
                                    },
                                    &accent_b,
                                );
                                draw_specular_rim(
                                    &self.surface,
                                    cr,
                                    switcher_seg_rad,
                                    tokens,
                                    0.26 * a,
                                );
                            } else if is_hov {
                                if let Some(ref shb) = seg_hover_b {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: cr,
                                            radiusX: switcher_seg_rad,
                                            radiusY: switcher_seg_rad,
                                        },
                                        shb,
                                    );
                                }
                            }
                            let short_app: String = sess
                                .info
                                .pretty_source_app()
                                .chars()
                                .take(if need_nav { 9 } else { 15 })
                                .collect();
                            let lbl = if sess.info.is_playing {
                                format!("● {short_app}")
                            } else {
                                short_app
                            };
                            let lw: Vec<u16> = lbl.encode_utf16().collect();
                            ctx.DrawText(
                                &lw,
                                &font_badge,
                                &cr,
                                if is_sel {
                                    &white_b
                                } else if is_hov {
                                    &text_b
                                } else {
                                    &sub_b
                                },
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                    }

                    // Card 6F tight header: 56x56 DIP concentric artwork (`R_inner = R_outer - 12 DIP`)
                    let art_top = 16.0 + top_off;
                    let art_sz = 56.0_f32;
                    let art_r = D2D_RECT_F {
                        left: 16.0,
                        top: art_top,
                        right: 16.0 + art_sz,
                        bottom: art_top + art_sz,
                    };
                    let art_rr = D2D1_ROUNDED_RECT {
                        rect: art_r,
                        radiusX: art_rad,
                        radiusY: art_rad,
                    };
                    if let Some(bmp) = active_thumb {
                        if let Ok(clip_geom) =
                            self.surface.get_or_create_rounded_rect_geometry(art_rr)
                        {
                            let mut layer_params = D2D1_LAYER_PARAMETERS1 {
                                contentBounds: art_r,
                                geometricMask: std::mem::ManuallyDrop::new(Some(clip_geom.into())),
                                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
                                opacity: a,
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
                                Some(&art_r),
                                1.0,
                                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                Some(&src),
                                None,
                            );
                            ctx.PopLayer();
                            std::mem::ManuallyDrop::drop(&mut layer_params.geometricMask);
                        }
                    } else {
                        let art_stops = [
                            D2D1_GRADIENT_STOP {
                                position: 0.0,
                                color: D2D1_COLOR_F {
                                    r: c1[0],
                                    g: c1[1],
                                    b: c1[2],
                                    a,
                                },
                            },
                            D2D1_GRADIENT_STOP {
                                position: 1.0,
                                color: D2D1_COLOR_F {
                                    r: c2[0],
                                    g: c2[1],
                                    b: c2[2],
                                    a,
                                },
                            },
                        ];
                        if let Ok(sc) = ID2D1RenderTarget::CreateGradientStopCollection(
                            ctx,
                            &art_stops,
                            D2D1_GAMMA_2_2,
                            D2D1_EXTEND_MODE_CLAMP,
                        ) {
                            let gp = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                                startPoint: D2D_POINT_2F {
                                    x: art_r.left,
                                    y: art_r.top,
                                },
                                endPoint: D2D_POINT_2F {
                                    x: art_r.right,
                                    y: art_r.bottom,
                                },
                            };
                            if let Ok(gb) = ctx.CreateLinearGradientBrush(&gp, None, &sc) {
                                ctx.FillRoundedRectangle(&art_rr, &gb);
                            } else {
                                ctx.FillRoundedRectangle(&art_rr, &accent_b);
                            }
                        }
                        let _ = draw_vec_music_note(
                            &self.surface,
                            (art_r.left + art_r.right) * 0.5,
                            (art_r.top + art_r.bottom) * 0.5,
                            32.0,
                            vec_white,
                        );
                    }
                    draw_specular_rim(&self.surface, art_r, art_rad, tokens, 0.44 * a);

                    // Clickable Source Window Pill (delicate frosted Apple glass)
                    let jump_label = format!("{t_app} ↗");
                    let badge_w = (self.surface.measure_text_width(&jump_label, &font_badge)
                        + 16.0)
                        .clamp(56.0, self.width - 102.0);
                    let badge_r = D2D_RECT_F {
                        left: 86.0,
                        top: art_top + 1.0,
                        right: 86.0 + badge_w,
                        bottom: art_top + 18.0,
                    };
                    let badge_hover = *hovered_btn == Some(4);
                    let badge_bg_c = tokens.frosted(
                        if badge_hover {
                            color_with_alpha(tokens.surface_hover, (1.20 * a).min(1.0))
                        } else {
                            color_with_alpha(tokens.pill_glass_bg, a)
                        },
                        badge_hover,
                        a,
                    );
                    if let Ok(badge_bg_b) = self.surface.get_or_create_brush(badge_bg_c) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: badge_r,
                                radiusX: badge_rad,
                                radiusY: badge_rad,
                            },
                            &badge_bg_b,
                        );
                    }
                    draw_frost_edge(&self.surface, badge_r, badge_rad, tokens, a);
                    if badge_hover {
                        draw_specular_rim(&self.surface, badge_r, badge_rad, tokens, 0.22 * a);
                    }
                    draw_text(
                        &jump_label,
                        &font_badge,
                        badge_r,
                        if badge_hover || !dark {
                            &text_b
                        } else {
                            &sub_b
                        },
                    );

                    if lyrics.enabled {
                        let dots = media_page_dots_rect(self.width, art_top);
                        glass_gfx::draw_page_dots(
                            &self.surface,
                            (dots.left + dots.right) * 0.5,
                            (dots.top + dots.bottom) * 0.5,
                            usize::from(*lyrics_on),
                            2,
                            *hovered_btn == Some(11),
                            tokens,
                            a,
                        );
                    }

                    // Clean balanced title + artist/album beside 56×56 art (zero dead gap!)
                    let text_b_base: ID2D1Brush = text_b.clone().into();
                    self.surface.draw_text_wrapped_ellipsis(
                        t_title,
                        &font_media_title,
                        D2D_RECT_F {
                            left: 86.0,
                            top: art_top + 20.0,
                            right: self.width - 16.0,
                            bottom: art_top + 39.0,
                        },
                        &text_b_base,
                    );
                    let subtitle = if !t_album.is_empty() && !t_artist.is_empty() {
                        format!("{t_artist} · {t_album}")
                    } else if !t_artist.is_empty() {
                        t_artist.to_string()
                    } else if !t_album.is_empty() {
                        t_album.to_string()
                    } else {
                        t_app.clone()
                    };
                    draw_text(
                        &subtitle,
                        &font_sm,
                        D2D_RECT_F {
                            left: 86.0,
                            top: art_top + 39.0,
                            right: self.width - 16.0,
                            bottom: art_top + 56.0,
                        },
                        &sub_b,
                    );

                    let viz_off = media_viz_offset(*viz_enabled, *lyrics_on);
                    if *lyrics_on {
                        let panel = D2D_RECT_F {
                            left: 16.0,
                            top: art_top + 60.0,
                            right: self.width - 16.0,
                            bottom: art_top + 60.0 + MEDIA_LYRICS_H,
                        };
                        let state = active_sess.map_or(LyricsState::NotAsked, |s| {
                            lyrics_for(
                                &s.info.source_app,
                                &s.info.artist,
                                &s.info.title,
                                s.info.duration_secs,
                            )
                        });
                        self.lyric_wake.set(state.look_again_ms());
                        if let LyricsState::Found(found) = &state {
                            if let Some(info) = active_sess.map(|s| &s.info) {
                                let at = scrub_frac.map_or_else(
                                    || info.position_ms_now(),
                                    |sf| (sf * info.duration_secs as f32 * 1000.0) as u32,
                                );
                                let change_in = draw_lyrics(
                                    &self.surface,
                                    panel,
                                    found,
                                    at,
                                    LyricsStyle {
                                        current: color_with_alpha(tokens.text, a),
                                        dim: meta_c,
                                        text_scale: tokens.text_scale,
                                        motion: tokens.motion.enabled,
                                        prefs: *lyrics,
                                    },
                                );
                                if info.is_playing {
                                    self.lyric_wake.set(
                                        change_in.map(|ms| {
                                            lyric_wake_ms(ms, info.playback_rate_x100, 10)
                                        }),
                                    );
                                }
                            }
                        }
                        if let Some(key) = state.message_key() {
                            self.surface.draw_tabular_line(
                                self.lang.t(key),
                                glass_core::T_SECONDARY,
                                FontWeight::Regular,
                                TextAlign::Center,
                                self.lang.is_rtl(),
                                panel,
                                meta_c,
                            );
                        }
                    } else if *viz_enabled {
                        let grow = tokens.motion.enter_scale(0.36, a);
                        let stage_r = D2D_RECT_F {
                            left: 16.0,
                            top: art_top + 64.0,
                            right: self.width - 16.0,
                            bottom: art_top + 102.0,
                        };
                        draw_synchronized_soundwave(
                            &self.surface,
                            stage_r,
                            viz_bars,
                            grow,
                            is_playing,
                            viz_start,
                            viz_end,
                            tokens.text,
                            a,
                        );
                    }
                    draw_beat_reactive_rim_duo_intensity(
                        &self.surface,
                        D2D_RECT_F {
                            left: 0.75,
                            top: 0.75,
                            right: self.width - 0.75,
                            bottom: self.height - 0.75,
                        },
                        shell_rad,
                        viz_start,
                        viz_end,
                        *viz_pulse,
                        *beat_border_enabled && is_playing && dark,
                        tokens,
                        *beat_rim_intensity,
                    );

                    // Card 6F slim gradient seek bar with inline tabular `0:05` / `2:14` (or `LIVE`)
                    draw_frost_edge(
                        &self.surface,
                        D2D_RECT_F {
                            left: 0.5,
                            top: 0.5,
                            right: self.width - 0.5,
                            bottom: self.height - 0.5,
                        },
                        shell_rad,
                        tokens,
                        a,
                    );

                    let bar_y = art_top + 68.0 + viz_off;
                    let is_live = is_live_stream;
                    let can_seek = !is_live && seek_en && dur > 0;
                    let bar_l = if is_live { 78.0 } else { 56.0_f32 };
                    let bar_r = if is_live {
                        self.width - 16.0
                    } else {
                        self.width - 56.0
                    };
                    let frac = if let Some(sf) = *scrub_frac {
                        sf.clamp(0.0, 1.0)
                    } else if !is_live && dur > 0 {
                        ((*live_pos_secs) / dur as f32).clamp(0.0, 1.0)
                    } else if is_live && is_playing {
                        1.0
                    } else {
                        0.0
                    };
                    let bar_active = can_seek && (*hovered_btn == Some(5) || scrub_frac.is_some());
                    let bar_h = if bar_active { 5.0 } else { 4.0 };
                    let bar_top = bar_y - bar_h * 0.5;
                    let track_c = if dark {
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.12 * a,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: 12.0 / 255.0,
                            g: 14.0 / 255.0,
                            b: 18.0 / 255.0,
                            a: 0.14 * a,
                        }
                    };
                    if let Ok(track_b) = self.surface.get_or_create_brush(track_c) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: bar_l,
                                    top: bar_top,
                                    right: bar_r,
                                    bottom: bar_top + bar_h,
                                },
                                radiusX: bar_h * 0.5,
                                radiusY: bar_h * 0.5,
                            },
                            &track_b,
                        );
                    }
                    let fill_x = bar_l + (bar_r - bar_l) * frac;
                    if frac > 0.003 {
                        if is_live {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: bar_l,
                                        top: bar_top,
                                        right: fill_x.max(bar_l + bar_h),
                                        bottom: bar_top + bar_h,
                                    },
                                    radiusX: bar_h * 0.5,
                                    radiusY: bar_h * 0.5,
                                },
                                &danger_b,
                            );
                        } else if let Ok(gb) = self.surface.get_or_create_horizontal_gradient(
                            color_with_alpha(viz_start, a),
                            color_with_alpha(viz_end, a),
                            bar_l,
                            bar_r.max(bar_l + 1.0),
                        ) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: bar_l,
                                        top: bar_top,
                                        right: fill_x.max(bar_l + bar_h),
                                        bottom: bar_top + bar_h,
                                    },
                                    radiusX: bar_h * 0.5,
                                    radiusY: bar_h * 0.5,
                                },
                                &gb,
                            );
                        }
                    }
                    if dur > 0 && bar_active {
                        let knob_r = if scrub_frac.is_some() { 5.5 } else { 4.5 };
                        let knob_b = if dark { &white_b } else { &text_b };
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: fill_x.clamp(bar_l + 4.0, bar_r - 4.0),
                                    y: bar_y,
                                },
                                radiusX: knob_r,
                                radiusY: knob_r,
                            },
                            knob_b,
                        );
                    }
                    let sub_fg = if dark {
                        color_with_alpha(tokens.muted, 0.85 * a)
                    } else {
                        meta_c
                    };
                    if is_live {
                        let dot_c = if is_playing { &danger_b } else { &sub_b };
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: 20.0, y: bar_y },
                                radiusX: 3.2,
                                radiusY: 3.2,
                            },
                            dot_c,
                        );
                        draw_text(
                            self.lang.t("media.live"),
                            &font_sm,
                            D2D_RECT_F {
                                left: 26.0,
                                top: bar_y - 8.0,
                                right: 74.0,
                                bottom: bar_y + 8.0,
                            },
                            if is_playing { &text_b } else { &sub_b },
                        );
                    } else {
                        self.surface.draw_tabular_line(
                            &format_media_duration(pos),
                            (glass_core::T_CAPTION * tokens.text_scale).clamp(9.0, 12.5),
                            FontWeight::Medium,
                            TextAlign::Leading,
                            false,
                            D2D_RECT_F {
                                left: 16.0,
                                top: bar_y - 8.0,
                                right: 54.0,
                                bottom: bar_y + 8.0,
                            },
                            sub_fg,
                        );
                        let right_t = if dur > 0 {
                            format_media_duration(dur)
                        } else {
                            "0:00".into()
                        };
                        self.surface.draw_tabular_line(
                            &right_t,
                            (glass_core::T_CAPTION * tokens.text_scale).clamp(9.0, 12.5),
                            FontWeight::Medium,
                            TextAlign::Trailing,
                            false,
                            D2D_RECT_F {
                                left: self.width - 54.0,
                                top: bar_y - 8.0,
                                right: self.width - 16.0,
                                bottom: bar_y + 8.0,
                            },
                            sub_fg,
                        );
                    }

                    // Card 6F Transport row: Shuffle / Prev / Play-Pause (frosted primary circle) / Next / Repeat
                    let mt = media_transport_layout(self.width, art_top, viz_off);
                    let cy = mt.cy;
                    let cx = mt.play_pause_x;
                    let btn_hover_fill = if dark {
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.10 * a,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: 12.0 / 255.0,
                            g: 14.0 / 255.0,
                            b: 18.0 / 255.0,
                            a: 0.065 * a,
                        }
                    };
                    let btn_hover_b = self
                        .surface
                        .get_or_create_brush(btn_hover_fill)
                        .unwrap_or_else(|_| idle_b.clone());
                    let btn_idle = color_with_alpha(btn_hover_fill, 0.0);
                    let transport_btn = |x: f32, r: f32, hovered: bool, pressed: bool| {
                        let light = ControlLight {
                            hover: if hovered { 1.0 } else { 0.0 },
                            pressed,
                        };
                        let place = D2D_RECT_F {
                            left: x - r,
                            top: cy - r,
                            right: x + r,
                            bottom: cy + r,
                        };
                        let drawn = light.draw_fill(
                            &self.surface,
                            place,
                            r,
                            btn_idle,
                            btn_hover_fill,
                            tokens,
                            1.0,
                        );
                        light.draw_glint(&self.surface, drawn, r, tokens, a);
                    };
                    let fg_pri = color_with_alpha(tokens.text, 0.92 * a);
                    let fg_sec = color_with_alpha(tokens.text, 0.80 * a);
                    let fg_mut = color_with_alpha(tokens.muted, 0.72 * a);
                    let fg_acc = color_with_alpha(tokens.accent, a);
                    let p_btn = self.pressed_media_btn;

                    if shuffle_sup {
                        let sx = mt.shuffle_x;
                        let is_prs = p_btn == Some(7);
                        let is_hov = *hovered_btn == Some(7);
                        transport_btn(sx, 13.5, is_hov, is_prs);
                        let _ = draw_vec_shuffle(
                            &self.surface,
                            sx,
                            cy,
                            12.5,
                            if is_shuffle {
                                fg_acc
                            } else if is_hov || is_prs {
                                fg_pri
                            } else {
                                fg_mut
                            },
                        );
                    }
                    let px = mt.prev_x;
                    let prev_prs = prev_en && p_btn == Some(1);
                    let prev_hov = prev_en && *hovered_btn == Some(1);
                    transport_btn(px, 14.5, prev_hov, prev_prs);
                    let _ = draw_vec_media_prev(
                        &self.surface,
                        px,
                        cy,
                        13.0,
                        if !prev_en {
                            color_with_alpha(fg_pri, 0.34)
                        } else if prev_hov || prev_prs {
                            fg_pri
                        } else {
                            fg_sec
                        },
                    );

                    let play_prs = play_en && p_btn == Some(2);
                    let play_hov = play_en && *hovered_btn == Some(2);
                    let play_light = ControlLight {
                        hover: if play_hov { 1.0 } else { 0.0 },
                        pressed: play_prs,
                    };
                    let play_ink = if dark {
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.13 * a,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: 12.0 / 255.0,
                            g: 14.0 / 255.0,
                            b: 18.0 / 255.0,
                            a: 0.08 * a,
                        }
                    };
                    let play_rect = play_light.draw_fill(
                        &self.surface,
                        D2D_RECT_F {
                            left: cx - 16.2,
                            top: cy - 16.2,
                            right: cx + 16.2,
                            bottom: cy + 16.2,
                        },
                        16.2,
                        tokens.frosted(play_ink, false, a),
                        tokens.frosted(color_with_alpha(play_ink, 1.5), true, a),
                        tokens,
                        1.0,
                    );
                    let play_r = (play_rect.bottom - play_rect.top) * 0.5;
                    draw_specular_rim(
                        &self.surface,
                        play_rect,
                        play_r,
                        tokens,
                        (if play_hov || play_prs { 0.34 } else { 0.25 }) * a,
                    );
                    draw_frost_edge(&self.surface, play_rect, play_r, tokens, a);
                    play_light.draw_glint(&self.surface, play_rect, play_r, tokens, a);
                    let play_fg = if play_en {
                        fg_pri
                    } else {
                        color_with_alpha(fg_pri, 0.34)
                    };
                    if is_playing {
                        let _ = draw_vec_media_pause(&self.surface, cx, cy, 12.5, play_fg);
                    } else {
                        let _ = draw_vec_media_play(&self.surface, cx + 0.8, cy, 12.5, play_fg);
                    }

                    let nx = mt.next_x;
                    let next_prs = next_en && p_btn == Some(3);
                    let next_hov = next_en && *hovered_btn == Some(3);
                    transport_btn(nx, 14.5, next_hov, next_prs);
                    let _ = draw_vec_media_next(
                        &self.surface,
                        nx,
                        cy,
                        13.0,
                        if !next_en {
                            color_with_alpha(fg_pri, 0.34)
                        } else if next_hov || next_prs {
                            fg_pri
                        } else {
                            fg_sec
                        },
                    );

                    if repeat_sup {
                        let rx = mt.repeat_x;
                        let repeat_active = repeat_mode != MediaRepeatMode::None;
                        let is_prs = p_btn == Some(8);
                        let is_hov = *hovered_btn == Some(8);
                        transport_btn(rx, 13.5, is_hov, is_prs);
                        let _ = draw_vec_repeat(
                            &self.surface,
                            rx,
                            cy,
                            12.5,
                            if repeat_active {
                                fg_acc
                            } else if is_hov || is_prs {
                                fg_pri
                            } else {
                                fg_mut
                            },
                        );
                        if repeat_mode == MediaRepeatMode::Track {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: rx + 8.5,
                                        y: cy - 8.5,
                                    },
                                    radiusX: tokens.radii.sm,
                                    radiusY: tokens.radii.sm,
                                },
                                &accent_b,
                            );
                            draw_text(
                                "1",
                                &font_badge,
                                D2D_RECT_F {
                                    left: rx + 3.5,
                                    top: cy - 14.5,
                                    right: rx + 13.5,
                                    bottom: cy - 2.5,
                                },
                                &white_b,
                            );
                        }
                    }

                    // 1 DIP hairline divider + unified Compact Precision per-app volume slider (Sheet 02 Variant B)
                    let vol_div_y = art_top + 124.0 + viz_off;
                    draw_inset_row_divider(
                        &self.surface,
                        16.0,
                        self.width - 16.0,
                        vol_div_y,
                        tokens,
                        a,
                    );
                    let vol_bound = vol_app_key.is_some();
                    let target_caption = if vol_bound && !vol_app_label.is_empty() {
                        vol_app_label.as_str()
                    } else {
                        self.lang.t("media.app_audio_inactive")
                    };
                    let cap_w: Vec<u16> = target_caption.encode_utf16().collect();
                    ctx.DrawText(
                        &cap_w,
                        &font_sm,
                        &D2D_RECT_F {
                            left: 16.0,
                            top: vol_div_y + 4.0,
                            right: self.width - 16.0,
                            bottom: vol_div_y + 19.0,
                        },
                        &sub_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );

                    let vol_cy = art_top + 158.0 + viz_off;
                    let vol_alpha = if vol_bound { a } else { a * 0.42 };
                    let mute_cx = 28.0_f32;
                    if vol_bound && *hovered_btn == Some(9) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: mute_cx,
                                    y: vol_cy,
                                },
                                radiusX: 13.5,
                                radiusY: 13.5,
                            },
                            &btn_hover_b,
                        );
                    }
                    let mute_col = if !vol_bound {
                        color_with_alpha(tokens.text_secondary, vol_alpha)
                    } else if *vol_muted {
                        danger_c
                    } else if *hovered_btn == Some(9) {
                        color_with_alpha(tokens.text, a)
                    } else {
                        color_with_alpha(tokens.text_secondary, a)
                    };
                    let _ = draw_vec_speaker(
                        &self.surface,
                        mute_cx,
                        vol_cy,
                        13.5,
                        mute_col,
                        *vol_muted,
                    );

                    let vol_vis_r = D2D_RECT_F {
                        left: 48.0,
                        top: vol_cy - 7.0,
                        right: self.width - 52.0,
                        bottom: vol_cy + 7.0,
                    };
                    draw_compact_precision_slider(
                        &self.surface,
                        vol_vis_r,
                        if vol_bound { *vol_level } else { 0.0 },
                        !vol_bound || *vol_muted,
                        tokens,
                        vol_alpha,
                        false,
                    );

                    let vol_pct = if vol_bound {
                        format!("{}%", (*vol_level * 100.0).round() as u32)
                    } else {
                        "—".to_string()
                    };
                    self.surface.draw_tabular_line(
                        &vol_pct,
                        (glass_core::T_CAPTION * tokens.text_scale).clamp(10.0, 12.5),
                        FontWeight::Medium,
                        TextAlign::Trailing,
                        false,
                        D2D_RECT_F {
                            left: self.width - 50.0,
                            top: vol_cy - 9.0,
                            right: self.width - 16.0,
                            bottom: vol_cy + 9.0,
                        },
                        if !vol_bound || *vol_muted {
                            color_with_alpha(tokens.muted, 0.72 * a)
                        } else {
                            color_with_alpha(tokens.text, 0.90 * a)
                        },
                    );
                }

                FlyoutKind::SystemTray {
                    icons,
                    hidden_apps,
                    cols,
                    hovered_hidden,
                    hovered,
                    ..
                } => {
                    if icons.is_empty() {
                        draw_text(
                            self.lang.t("tray.none_hidden"),
                            &font_sm,
                            D2D_RECT_F {
                                left: 12.0,
                                top: TRAY_GRID_PAD + 4.0,
                                right: self.width - 12.0,
                                bottom: TRAY_GRID_PAD + 30.0,
                            },
                            &sub_b,
                        );
                    } else {
                        for (i, item) in icons.iter().take(TRAY_MAX_ICONS).enumerate() {
                            let cell = tray_cell_rect(*cols, i);
                            let hover_r = D2D_RECT_F {
                                left: cell.left + 2.0,
                                top: cell.top + 2.0,
                                right: cell.right - 2.0,
                                bottom: cell.bottom - 2.0,
                            };
                            if *hovered == Some(i) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: hover_r,
                                        radiusX: tokens.radii.control,
                                        radiusY: tokens.radii.control,
                                    },
                                    &idle_b,
                                );
                            }
                            let icon_sz = 20.0_f32;
                            let ix = cell.left + (TRAY_CELL_SIZE - icon_sz) * 0.5;
                            let iy = cell.top + (TRAY_CELL_SIZE - icon_sz) * 0.5;
                            let dest = D2D_RECT_F {
                                left: ix,
                                top: iy,
                                right: ix + icon_sz,
                                bottom: iy + icon_sz,
                            };
                            if let Some(Some(bmp)) =
                                self.tray_bitmaps.get(&(item.key, item.icon_revision))
                            {
                                let src = D2D_RECT_F {
                                    left: 0.0,
                                    top: 0.0,
                                    right: bmp.width as f32,
                                    bottom: bmp.height as f32,
                                };
                                ctx.DrawBitmap(
                                    &bmp.bitmap,
                                    Some(&dest),
                                    1.0,
                                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                    Some(&src),
                                    None,
                                );
                            } else {
                                ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F {
                                            x: ix + icon_sz * 0.5,
                                            y: iy + icon_sz * 0.5,
                                        },
                                        radiusX: tokens.radii.control,
                                        radiusY: tokens.radii.control,
                                    },
                                    &accent_b,
                                );
                                ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F {
                                            x: ix + icon_sz * 0.5,
                                            y: iy + icon_sz * 0.5,
                                        },
                                        radiusX: 2.5,
                                        radiusY: 2.5,
                                    },
                                    &white_b,
                                );
                            }
                        }
                    }

                    // Only shown if the user explicitly tucked a window via Dock's "Hide Window" menu
                    if !hidden_apps.is_empty() {
                        let mut y = tray_grid_bottom_y(*cols, icons.len()) + 4.0;
                        draw_sep(y);
                        y += 6.0;
                        let hdr = format!(
                            "{} ({})",
                            self.lang.t("tray.hidden_windows"),
                            hidden_apps.len()
                        );
                        draw_text(
                            &hdr,
                            &font_sm,
                            D2D_RECT_F {
                                left: 12.0,
                                top: y,
                                right: self.width - 78.0,
                                bottom: y + 18.0,
                            },
                            &sub_b,
                        );
                        let all_btn_r = D2D_RECT_F {
                            left: self.width - 74.0,
                            top: y - 1.0,
                            right: self.width - 10.0,
                            bottom: y + 19.0,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: all_btn_r,
                                radiusX: tokens.radii.sm,
                                radiusY: tokens.radii.sm,
                            },
                            &idle_b,
                        );
                        draw_text(self.lang.t("common.all"), &font_badge, all_btn_r, &text_b);
                        y += 22.0;
                        for (i, app) in hidden_apps.iter().take(HIDDEN_ROWS_MAX).enumerate() {
                            let row_r = D2D_RECT_F {
                                left: 8.0,
                                top: y,
                                right: self.width - 8.0,
                                bottom: y + 32.0,
                            };
                            if *hovered_hidden == Some(i) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: row_r,
                                        radiusX: tokens.radii.control,
                                        radiusY: tokens.radii.control,
                                    },
                                    &idle_b,
                                );
                            }
                            let icon_dest = D2D_RECT_F {
                                left: 14.0,
                                top: y + 6.0,
                                right: 34.0,
                                bottom: y + 26.0,
                            };
                            let cached_icon =
                                self.app_icons.try_borrow_mut().ok().and_then(|mut c| {
                                    c.get(&app.exe_path).and_then(|opt| {
                                        opt.as_ref().map(|b| (b.bitmap.clone(), b.width, b.height))
                                    })
                                });
                            if let Some((bmp_ref, bmp_w, bmp_h)) = cached_icon {
                                let src = D2D_RECT_F {
                                    left: 0.0,
                                    top: 0.0,
                                    right: bmp_w as f32,
                                    bottom: bmp_h as f32,
                                };
                                ctx.DrawBitmap(
                                    &bmp_ref,
                                    Some(&icon_dest),
                                    1.0,
                                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                    Some(&src),
                                    None,
                                );
                            }
                            let short_t: String = if app.title.chars().count() > 20 {
                                let mut s: String = app.title.chars().take(19).collect();
                                s.push('…');
                                s
                            } else {
                                app.title.clone()
                            };
                            draw_text(
                                &short_t,
                                &font_sm,
                                D2D_RECT_F {
                                    left: 40.0,
                                    top: y + 4.0,
                                    right: self.width - 12.0,
                                    bottom: y + 28.0,
                                },
                                &text_b,
                            );
                            y += 34.0;
                        }
                    }
                }

                FlyoutKind::Wifi {
                    status,
                    net_scroll,
                    status_note,
                    scanning,
                    loading,
                    switch_anim,
                    spin_angle,
                    password_target,
                    password_buf,
                    password_masked,
                    connecting_ssid,
                    error_msg,
                } => {
                    let wl = compute_wifi_layout_ex(
                        status,
                        password_target.is_some(),
                        error_msg.is_some(),
                    );
                    let title_lbl = if !status.has_wifi_adapter && status.ethernet_connected {
                        self.lang.t("wifi.ethernet")
                    } else {
                        self.lang.t("mod.wifi")
                    };
                    let gear_r = self.header_gear_rect();
                    draw_text(
                        title_lbl,
                        &font_hdr,
                        D2D_RECT_F {
                            left: hdr_left,
                            top: 10.0,
                            right: gear_r.left - 58.0,
                            bottom: 36.0,
                        },
                        &text_b,
                    );

                    if status.has_wifi_adapter {
                        let sw = D2D_RECT_F {
                            left: gear_r.left - 50.0,
                            top: 13.0,
                            right: gear_r.left - 8.0,
                            bottom: 35.0,
                        };
                        let anim_t = switch_anim.clamp(0.0, 1.0);
                        let track_c = D2D1_COLOR_F {
                            r: pill_idle_c.r + (accent_c.r - pill_idle_c.r) * anim_t,
                            g: pill_idle_c.g + (accent_c.g - pill_idle_c.g) * anim_t,
                            b: pill_idle_c.b + (accent_c.b - pill_idle_c.b) * anim_t,
                            a: pill_idle_c.a + (accent_c.a - pill_idle_c.a) * anim_t,
                        };
                        if let Ok(sw_b) = self.surface.get_or_create_brush(track_c) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: sw,
                                    radiusX: 11.0,
                                    radiusY: 11.0,
                                },
                                &sw_b,
                            );
                        }
                        let knob_x =
                            (sw.left + 11.0) + ((sw.right - 11.0) - (sw.left + 11.0)) * anim_t;
                        if let Ok(sh_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.24 * a,
                        }) {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: knob_x, y: 25.0 },
                                    radiusX: tokens.radii.control,
                                    radiusY: tokens.radii.control,
                                },
                                &sh_b,
                            );
                        }
                        if let Ok(kb) = self
                            .surface
                            .get_or_create_brush(glass_gfx::toggle_knob_color(a))
                        {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: knob_x, y: 24.0 },
                                    radiusX: tokens.radii.control,
                                    radiusY: tokens.radii.control,
                                },
                                &kb,
                            );
                        }
                    }
                    draw_header_gear(self.hover_row == Some(997));

                    draw_sep(44.0);

                    let draw_link_text = |name: &str, detail: &str, row_y: f32, right: f32| {
                        let line = |top: f32, bottom: f32| D2D_RECT_F {
                            left: 49.0,
                            top: row_y + top,
                            right: right.max(96.0),
                            bottom: row_y + bottom,
                        };
                        draw_text(name, &font_reg, line(4.0, 24.0), &text_b);
                        draw_text(detail, &font_sm, line(22.0, 40.0), &sub_b);
                    };

                    // 1. Dedicated Ethernet card (only when Ethernet is active, completely separate from Wi-Fi!)
                    if let Some(ey) = wl.eth_y {
                        let ecy = ey + WIFI_LINK_ROW_H * 0.5;
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: 29.0, y: ecy },
                                radiusX: 12.0,
                                radiusY: 12.0,
                            },
                            &accent_b,
                        );
                        let _ = draw_vec_ethernet(&self.surface, 29.0, ecy, 13.0, vec_white);
                        let speed = match status.ethernet_speed_mbps {
                            0 => String::new(),
                            m if m >= 1000 && m % 1000 == 0 => format!(" · {} Gbps", m / 1000),
                            m if m >= 1000 => format!(" · {:.1} Gbps", m as f32 / 1000.0),
                            m => format!(" · {m} Mbps"),
                        };
                        draw_link_text(
                            if status.ethernet_name.is_empty() {
                                self.lang.t("wifi.ethernet")
                            } else {
                                status.ethernet_name.as_str()
                            },
                            &format!("{}{speed}", self.lang.t("wifi.connected")),
                            ey,
                            self.width - 16.0,
                        );
                        if wl.show_other_section {
                            draw_sep(ey + WIFI_LINK_ROW_H + 3.0);
                        }
                    }

                    // 2. Active Wi-Fi connection card (only when actually connected to a Wi-Fi SSID)
                    if let Some(wy) = wl.wifi_conn_y {
                        let row_r = D2D_RECT_F {
                            left: 8.0,
                            top: wy,
                            right: self.width - 8.0,
                            bottom: wy + WIFI_LINK_ROW_H,
                        };
                        if matches!(self.hover_row, Some(901 | 904 | 905)) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: row_r,
                                    radiusX: tokens.radius_row,
                                    radiusY: tokens.radius_row,
                                },
                                &hover_b,
                            );
                        }
                        let cx = 29.0_f32;
                        let cy = wy + WIFI_LINK_ROW_H * 0.5;
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: 12.0,
                                radiusY: 12.0,
                            },
                            &accent_b,
                        );
                        let _ = draw_vec_wifi_strength(
                            &self.surface,
                            cx,
                            cy,
                            13.0,
                            vec_white,
                            status.signal_pct,
                        );
                        let disc_r = wifi_disconnect_pill_rect(self.width, wy);
                        let forg_r = wifi_forget_pill_rect(self.width, wy);
                        let row_hovered = matches!(self.hover_row, Some(901 | 904 | 905));
                        let show_forget = row_hovered;
                        let ip = if status.wifi_ipv4.is_empty() {
                            status.ipv4.as_str()
                        } else {
                            status.wifi_ipv4.as_str()
                        };
                        // One quiet line: what is happening now, else the address while hovered.
                        let detail = if let Some(ref c_ssid) = connecting_ssid {
                            c_ssid.as_str()
                        } else if !status_note.is_empty() {
                            status_note.as_str()
                        } else if row_hovered && !ip.is_empty() {
                            ip
                        } else {
                            self.lang.t("wifi.connected")
                        };
                        draw_link_text(
                            &status.ssid,
                            detail,
                            wy,
                            if show_forget {
                                forg_r.left - 6.0
                            } else {
                                disc_r.left - 6.0
                            },
                        );

                        if show_forget {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: forg_r,
                                    radiusX: (forg_r.bottom - forg_r.top) * 0.5,
                                    radiusY: (forg_r.bottom - forg_r.top) * 0.5,
                                },
                                if self.hover_row == Some(904) {
                                    &hover_b
                                } else {
                                    &idle_b
                                },
                            );
                            draw_text(self.lang.t("wifi.forget"), &font_badge, forg_r, &text_b);
                        }
                        let disc_hovered = self.hover_row == Some(905);
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: disc_r,
                                radiusX: (disc_r.bottom - disc_r.top) * 0.5,
                                radiusY: (disc_r.bottom - disc_r.top) * 0.5,
                            },
                            if disc_hovered { &hover_b } else { &idle_b },
                        );
                        draw_specular_rim(
                            &self.surface,
                            disc_r,
                            (disc_r.bottom - disc_r.top) * 0.5,
                            tokens,
                            0.55,
                        );
                        draw_text(self.lang.t("wifi.disconnect"), &font_badge, disc_r, &text_b);

                        draw_sep(wy + wl.wifi_conn_h - 5.0);
                    }

                    if let (Some(ey), Some(ref err)) = (wl.err_y, error_msg) {
                        let er = D2D_RECT_F {
                            left: 12.0,
                            top: ey,
                            right: self.width - 12.0,
                            bottom: ey + 24.0,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: er,
                                radiusX: tokens.radius_button,
                                radiusY: tokens.radius_button,
                            },
                            &danger_b,
                        );
                        draw_text(err, &font_badge, er, &white_b);
                    }

                    if let (Some(py), Some((ref t_ssid, _))) = (wl.pwd_box_y, password_target) {
                        let card = D2D_RECT_F {
                            left: 10.0,
                            top: py,
                            right: self.width - 10.0,
                            bottom: py + 90.0,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: card,
                                radiusX: tokens.radius_card,
                                radiusY: tokens.radius_card,
                            },
                            &hover_b,
                        );
                        draw_text(
                            t_ssid,
                            &font_reg,
                            D2D_RECT_F {
                                left: 16.0,
                                top: py + 4.0,
                                right: self.width - 16.0,
                                bottom: py + 22.0,
                            },
                            &text_b,
                        );

                        let [inp, eye_r, conn_r, canc_r] = wifi_password_rects(self.width, py);
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: inp,
                                radiusX: tokens.radius_button,
                                radiusY: tokens.radius_button,
                            },
                            &idle_b,
                        );
                        let disp: String = if password_buf.is_empty() {
                            self.lang.t("wifi.password_prompt").to_string()
                        } else if *password_masked {
                            "•".repeat(password_buf.chars().count())
                        } else {
                            password_buf.clone()
                        };
                        draw_text(
                            &disp,
                            &font_reg,
                            D2D_RECT_F {
                                left: inp.left + 8.0,
                                top: inp.top,
                                right: inp.right - 8.0,
                                bottom: inp.bottom,
                            },
                            if password_buf.is_empty() {
                                &sub_b
                            } else {
                                &text_b
                            },
                        );

                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: eye_r,
                                radiusX: tokens.radius_button,
                                radiusY: tokens.radius_button,
                            },
                            &idle_b,
                        );
                        draw_text(
                            if *password_masked {
                                self.lang.t("wifi.show_password")
                            } else {
                                self.lang.t("wifi.hide_password")
                            },
                            &font_badge,
                            eye_r,
                            &text_b,
                        );

                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: conn_r,
                                radiusX: tokens.radius_button,
                                radiusY: tokens.radius_button,
                            },
                            &accent_b,
                        );
                        draw_text(
                            if connecting_ssid.is_some() {
                                self.lang.t("wifi.connecting")
                            } else {
                                self.lang.t("wifi.connect")
                            },
                            &font_badge,
                            conn_r,
                            &white_b,
                        );
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: canc_r,
                                radiusX: tokens.radius_button,
                                radiusY: tokens.radius_button,
                            },
                            &idle_b,
                        );
                        draw_text(self.lang.t("wifi.cancel"), &font_badge, canc_r, &text_b);
                    }

                    if !wl.show_other_section {
                        let no_wifi_lbl = if *loading {
                            self.lang.t("common.loading")
                        } else {
                            self.lang.t("wifi.no_adapter")
                        };
                        draw_text(
                            no_wifi_lbl,
                            &font_sm,
                            D2D_RECT_F {
                                left: 16.0,
                                top: wl.other_hdr_y + 2.0,
                                right: self.width - 16.0,
                                bottom: wl.other_hdr_y + 26.0,
                            },
                            &sub_b,
                        );
                    } else {
                        draw_text(
                            self.lang.t("wifi.other_networks"),
                            &font_sm,
                            D2D_RECT_F {
                                left: 16.0,
                                top: wl.other_hdr_y,
                                right: self.width - 50.0,
                                bottom: wl.other_hdr_y + 20.0,
                            },
                            &sub_b,
                        );
                        if status.radio_on && !status.location_restricted {
                            let ref_r = D2D_RECT_F {
                                left: self.width - 38.0,
                                top: wl.other_hdr_y - 2.0,
                                right: self.width - 12.0,
                                bottom: wl.other_hdr_y + 22.0,
                            };
                            if let Some(_glow) = self.hover_glow(902, &hover_b) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: ref_r,
                                        radiusX: tokens.radii.sm,
                                        radiusY: tokens.radii.sm,
                                    },
                                    &hover_b,
                                );
                            }
                            let rcx = (ref_r.left + ref_r.right) * 0.5;
                            let rcy = (ref_r.top + ref_r.bottom) * 0.5;
                            if *scanning {
                                let _ = draw_vec_spinner_ring(
                                    &self.surface,
                                    rcx,
                                    rcy,
                                    16.0,
                                    text_c,
                                    *spin_angle,
                                );
                            } else {
                                let _ = draw_vec_refresh(&self.surface, rcx, rcy, 13.5, sub_c, 0.0);
                            }
                        }

                        let other_nets = wifi_other_networks(status);
                        let mut y = wl.other_list_y;
                        if !status.radio_on {
                            draw_text(
                                self.lang.t("wifi.off"),
                                &font_sm,
                                D2D_RECT_F {
                                    left: 16.0,
                                    top: y + 2.0,
                                    right: self.width - 16.0,
                                    bottom: y + 26.0,
                                },
                                &sub_b,
                            );
                        } else if other_nets.is_empty() && !status.location_restricted {
                            if !*scanning && !*loading {
                                let loc_r = D2D_RECT_F {
                                    left: 8.0,
                                    top: y,
                                    right: self.width - 8.0,
                                    bottom: y + 32.0,
                                };
                                if let Some(_glow) = self.hover_glow(903, &hover_b) {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: loc_r,
                                            radiusX: tokens.radius_row,
                                            radiusY: tokens.radius_row,
                                        },
                                        &hover_b,
                                    );
                                }
                                draw_text(
                                    self.lang.t("wifi.browse_windows"),
                                    &font_sm,
                                    D2D_RECT_F {
                                        left: 16.0,
                                        top: y + 2.0,
                                        right: self.width - 16.0,
                                        bottom: y + 30.0,
                                    },
                                    &accent_b,
                                );
                            } else {
                                draw_text(
                                    self.lang.t("wifi.scanning"),
                                    &font_sm,
                                    D2D_RECT_F {
                                        left: 16.0,
                                        top: y + 2.0,
                                        right: self.width - 16.0,
                                        bottom: y + 26.0,
                                    },
                                    &sub_b,
                                );
                            }
                        } else {
                            let max_vis = wl.visible_other;
                            let start = (*net_scroll).min(other_nets.len().saturating_sub(1));
                            let end = (start + max_vis).min(other_nets.len());
                            for (slot, net) in other_nets[start..end].iter().enumerate() {
                                let row_y = y;
                                if let Some(_glow) = self.hover_glow(slot, &hover_b) {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: 8.0,
                                                top: row_y,
                                                right: self.width - 8.0,
                                                bottom: row_y + 32.0,
                                            },
                                            radiusX: tokens.radius_row,
                                            radiusY: tokens.radius_row,
                                        },
                                        &hover_b,
                                    );
                                }
                                let cx = 29.0_f32;
                                let cy = row_y + 16.0_f32;
                                ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: cx, y: cy },
                                        radiusX: 12.0,
                                        radiusY: 12.0,
                                    },
                                    &well_b,
                                );
                                draw_frost_edge(
                                    &self.surface,
                                    D2D_RECT_F {
                                        left: cx - 12.0,
                                        top: cy - 12.0,
                                        right: cx + 12.0,
                                        bottom: cy + 12.0,
                                    },
                                    12.0,
                                    tokens,
                                    a,
                                );
                                let sig_col = if dark { vec_white } else { text_c };
                                let _ = draw_vec_wifi_strength(
                                    &self.surface,
                                    cx,
                                    cy,
                                    13.0,
                                    sig_col,
                                    net.signal_pct,
                                );
                                draw_text(
                                    &net.ssid,
                                    &font_reg,
                                    D2D_RECT_F {
                                        left: 49.0,
                                        top: row_y + 2.0,
                                        right: self.width - 38.0,
                                        bottom: row_y + 30.0,
                                    },
                                    &text_b,
                                );
                                let is_conn_this =
                                    connecting_ssid.as_deref().is_some_and(|c| c == net.ssid);
                                if is_conn_this {
                                    let _ = draw_vec_spinner_ring(
                                        &self.surface,
                                        self.width - 28.0,
                                        cy,
                                        12.0,
                                        color_with_alpha(tokens.accent, a),
                                        *spin_angle,
                                    );
                                } else if net.secured {
                                    let _ = draw_vec_lock(
                                        &self.surface,
                                        self.width - 22.0,
                                        cy,
                                        11.5,
                                        sub_c,
                                    );
                                }
                                y += 34.0;
                            }
                        }
                        if status.radio_on && status.location_restricted {
                            let row = wifi_location_cta_rect(self.width, wl.location_y);
                            if let Some(_glow) = self.hover_glow(906, &hover_b) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: row,
                                        radiusX: tokens.radius_row,
                                        radiusY: tokens.radius_row,
                                    },
                                    &hover_b,
                                );
                            }
                            draw_text(
                                self.lang.t("wifi.location_hint"),
                                &font_sm,
                                D2D_RECT_F {
                                    left: 16.0,
                                    top: row.top,
                                    right: row.right - 24.0,
                                    bottom: row.bottom,
                                },
                                &text_b,
                            );
                            let _ = glass_gfx::draw_vec_chevron_right(
                                &self.surface,
                                row.right - 14.0,
                                (row.top + row.bottom) * 0.5,
                                10.0,
                                sub_c,
                            );
                        }
                    }
                }

                FlyoutKind::Bluetooth {
                    available,
                    radio_on,
                    toggling,
                    loading,
                    scanning,
                    switch_anim,
                    spin_angle,
                    dev_scroll,
                    devices,
                    busy_addr,
                    status_note,
                } => {
                    let gear_r = self.header_gear_rect();
                    draw_text(
                        self.lang.t("mod.bluetooth"),
                        &font_hdr,
                        D2D_RECT_F {
                            left: hdr_left,
                            top: 10.0,
                            right: gear_r.left - 86.0,
                            bottom: 36.0,
                        },
                        &text_b,
                    );
                    if *available && *radio_on {
                        let ref_r = D2D_RECT_F {
                            left: gear_r.left - 83.0,
                            top: 11.0,
                            right: gear_r.left - 55.0,
                            bottom: 37.0,
                        };
                        if self.hover_row == Some(995) {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: (ref_r.left + ref_r.right) * 0.5,
                                        y: 24.0,
                                    },
                                    radiusX: 13.0,
                                    radiusY: 13.0,
                                },
                                &hover_b,
                            );
                        }
                        let _ = draw_vec_refresh(
                            &self.surface,
                            (ref_r.left + ref_r.right) * 0.5,
                            24.0,
                            14.0,
                            if *scanning || *loading {
                                tokens.accent
                            } else {
                                sub_c
                            },
                            if *toggling || *loading || *scanning {
                                *spin_angle
                            } else {
                                0.0
                            },
                        );
                    }
                    let sw = D2D_RECT_F {
                        left: gear_r.left - 50.0,
                        top: 13.0,
                        right: gear_r.left - 8.0,
                        bottom: 35.0,
                    };
                    let sw_t = switch_anim.clamp(0.0, 1.0);
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: sw,
                            radiusX: 11.0,
                            radiusY: 11.0,
                        },
                        if sw_t > 0.5 { &accent_b } else { &idle_b },
                    );
                    let knob_x = sw.left + 11.0 + (sw.right - sw.left - 22.0) * sw_t;
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: knob_x, y: 24.0 },
                            radiusX: tokens.radii.control,
                            radiusY: tokens.radii.control,
                        },
                        &white_b,
                    );
                    draw_header_gear(self.hover_row == Some(997));
                    draw_sep(46.0);

                    if !*available || !*radio_on || (*loading && devices.is_empty()) {
                        if let Some(_glow) = self.hover_glow(0, &hover_b) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: 8.0,
                                        top: 54.0,
                                        right: self.width - 8.0,
                                        bottom: 98.0,
                                    },
                                    radiusX: tokens.radius_row,
                                    radiusY: tokens.radius_row,
                                },
                                &hover_b,
                            );
                        }
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: 32.0, y: 76.0 },
                                radiusX: 14.0,
                                radiusY: 14.0,
                            },
                            if *radio_on { &accent_b } else { &well_b },
                        );
                        draw_frost_edge(
                            &self.surface,
                            D2D_RECT_F {
                                left: 32.0 - 14.0,
                                top: 76.0 - 14.0,
                                right: 32.0 + 14.0,
                                bottom: 76.0 + 14.0,
                            },
                            14.0,
                            tokens,
                            a,
                        );
                        let bt_ic = if *radio_on || dark { vec_white } else { text_c };
                        let _ = draw_vec_bluetooth_ex(
                            &self.surface,
                            32.0,
                            76.0,
                            15.0,
                            bt_ic,
                            *radio_on,
                        );
                        let status_lbl = if *loading {
                            self.lang.t("common.loading")
                        } else if *toggling {
                            self.lang.t("bt.switching")
                        } else if !*available {
                            self.lang.t("bt.unavailable")
                        } else {
                            self.lang.t("bt.off")
                        };
                        draw_text(
                            status_lbl,
                            &font_reg,
                            D2D_RECT_F {
                                left: 54.0,
                                top: 62.0,
                                right: self.width - 16.0,
                                bottom: 90.0,
                            },
                            &text_b,
                        );
                    } else {
                        draw_text(
                            self.lang.t("bt.paired_devices"),
                            &font_sm,
                            D2D_RECT_F {
                                left: 16.0,
                                top: 54.0,
                                right: self.width - 120.0,
                                bottom: 72.0,
                            },
                            &sub_b,
                        );
                        let right_hdr = if *scanning {
                            self.lang.t("bt.scanning")
                        } else {
                            status_note.as_str()
                        };
                        if !right_hdr.is_empty() {
                            draw_text(
                                right_hdr,
                                &font_badge,
                                D2D_RECT_F {
                                    left: self.width - 150.0,
                                    top: 54.0,
                                    right: self.width - 16.0,
                                    bottom: 72.0,
                                },
                                &sub_b,
                            );
                        }
                        if devices.is_empty() {
                            draw_text(
                                if *scanning {
                                    self.lang.t("bt.scanning")
                                } else {
                                    self.lang.t("bt.no_devices")
                                },
                                &font_sm,
                                D2D_RECT_F {
                                    left: 16.0,
                                    top: 78.0,
                                    right: self.width - 16.0,
                                    bottom: 108.0,
                                },
                                &sub_b,
                            );
                        } else {
                            let start = (*dev_scroll).min(devices.len().saturating_sub(1));
                            let mut ry = 76.0_f32;
                            let mut shown_nearby_hdr = false;
                            let mut prev_was_paired = true;
                            let end = (start + 6).min(devices.len());
                            for (slot, dev) in devices[start..end].iter().enumerate() {
                                if !dev.paired && prev_was_paired && !shown_nearby_hdr {
                                    shown_nearby_hdr = true;
                                    draw_text(
                                        self.lang.t("bt.nearby_devices"),
                                        &font_sm,
                                        D2D_RECT_F {
                                            left: 16.0,
                                            top: ry + 2.0,
                                            right: self.width - 16.0,
                                            bottom: ry + 20.0,
                                        },
                                        &sub_b,
                                    );
                                    ry += 24.0;
                                }
                                prev_was_paired = dev.paired;
                                let row_y = ry;
                                let r = D2D_RECT_F {
                                    left: 8.0,
                                    top: row_y,
                                    right: self.width - 8.0,
                                    bottom: row_y + 36.0,
                                };
                                if let Some(_glow) = self.hover_glow(slot, &hover_b) {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: r,
                                            radiusX: tokens.radius_row,
                                            radiusY: tokens.radius_row,
                                        },
                                        &hover_b,
                                    );
                                }
                                let is_conn = dev.state == BtConnectionState::Connected;
                                // Positions are given left to right and mirrored for RTL.
                                let width = self.width;
                                let mirror = |r: D2D_RECT_F| {
                                    if rtl {
                                        D2D_RECT_F {
                                            left: width - r.right,
                                            right: width - r.left,
                                            ..r
                                        }
                                    } else {
                                        r
                                    }
                                };
                                let icon_x = if rtl { width - 28.0 } else { 28.0 };
                                ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F {
                                            x: icon_x,
                                            y: row_y + 18.0,
                                        },
                                        radiusX: 12.0,
                                        radiusY: 12.0,
                                    },
                                    if is_conn { &accent_b } else { &well_b },
                                );
                                draw_frost_edge(
                                    &self.surface,
                                    D2D_RECT_F {
                                        left: icon_x - 12.0,
                                        top: row_y + 18.0 - 12.0,
                                        right: icon_x + 12.0,
                                        bottom: row_y + 18.0 + 12.0,
                                    },
                                    12.0,
                                    tokens,
                                    a,
                                );
                                let icon_c = if is_conn {
                                    vec_white
                                } else {
                                    color_with_alpha(text_c, 0.90)
                                };
                                let _ = draw_device_glyph(
                                    &self.surface,
                                    icon_x,
                                    row_y + 18.0,
                                    14.5,
                                    icon_c,
                                    dev.glyph(),
                                );
                                let renaming = self
                                    .bt_rename
                                    .as_ref()
                                    .filter(|(address, _)| *address == dev.address);
                                let shown = renaming.map_or_else(
                                    || dev.display_name(),
                                    |(_, typed)| format!("{typed}|"),
                                );
                                if renaming.is_some() {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: mirror(D2D_RECT_F {
                                                left: 44.0,
                                                top: row_y + 1.0,
                                                right: width - 14.0,
                                                bottom: row_y + 20.0,
                                            }),
                                            radiusX: tokens.radius_button,
                                            radiusY: tokens.radius_button,
                                        },
                                        &idle_b,
                                    );
                                }
                                let text_right = if renaming.is_some() {
                                    width - 16.0
                                } else {
                                    width - 102.0
                                };
                                draw_text(
                                    &shown,
                                    &font_reg,
                                    mirror(D2D_RECT_F {
                                        left: 48.0,
                                        top: row_y + 2.0,
                                        right: text_right,
                                        bottom: row_y + if dev.paired { 20.0 } else { 34.0 },
                                    }),
                                    &text_b,
                                );
                                let pods_txt = dev.pods.map(|p| p.summary(self.lang.t("bt.case")));
                                // An estimate says more than "Connected": the accent icon does that.
                                let time_left = (dev.state == BtConnectionState::Connected)
                                    .then(|| battery_time_left(&bt_battery_key(dev.address)))
                                    .flatten();
                                let time_left = format_remaining_duration(time_left, self.lang);
                                let time_left = format!("≈ {time_left}");
                                let state_txt = if renaming.is_some() {
                                    self.lang.t("bt.rename_hint")
                                } else if let Some(txt) = pods_txt.as_deref() {
                                    txt
                                } else if time_left.len() > "≈ ".len() {
                                    time_left.as_str()
                                } else if !dev.paired {
                                    ""
                                } else {
                                    match dev.state {
                                        BtConnectionState::Connected => self.lang.t("bt.connected"),
                                        BtConnectionState::Paired => self.lang.t("bt.paired"),
                                        BtConnectionState::Disconnected => {
                                            self.lang.t("bt.disconnected")
                                        }
                                    }
                                };
                                draw_text(
                                    state_txt,
                                    &font_sm,
                                    mirror(D2D_RECT_F {
                                        left: 48.0,
                                        top: row_y + 19.0,
                                        right: if renaming.is_none()
                                            && dev.battery_pct.is_some()
                                            && pods_txt.is_none()
                                        {
                                            width - 144.0
                                        } else {
                                            text_right
                                        },
                                        bottom: row_y + 34.0,
                                    }),
                                    &sub_b,
                                );
                                if let Some(bp) = dev
                                    .battery_pct
                                    .filter(|_| pods_txt.is_none() && renaming.is_none())
                                {
                                    let bp_txt = format!("{bp}%");
                                    self.surface.draw_tabular_line(
                                        &bp_txt,
                                        glass_core::T_CAPTION * ts,
                                        FontWeight::Medium,
                                        TextAlign::Trailing,
                                        rtl,
                                        mirror(D2D_RECT_F {
                                            left: width - 144.0,
                                            top: row_y + 19.0,
                                            right: width - 102.0,
                                            bottom: row_y + 34.0,
                                        }),
                                        sub_c,
                                    );
                                }
                                if renaming.is_some() {
                                    ry += 40.0;
                                    continue;
                                }
                                let btn = mirror(D2D_RECT_F {
                                    left: width - 96.0,
                                    top: row_y + 7.0,
                                    right: width - 14.0,
                                    bottom: row_y + 29.0,
                                });
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: btn,
                                        radiusX: (btn.bottom - btn.top) * 0.5,
                                        radiusY: (btn.bottom - btn.top) * 0.5,
                                    },
                                    &idle_b,
                                );
                                if *busy_addr == Some(dev.address) {
                                    let _ = draw_vec_spinner_ring(
                                        &self.surface,
                                        (btn.left + btn.right) * 0.5,
                                        (btn.top + btn.bottom) * 0.5,
                                        12.0,
                                        text_c,
                                        *spin_angle,
                                    );
                                } else {
                                    let act_lbl = if is_conn {
                                        self.lang.t("bt.disconnect")
                                    } else {
                                        self.lang.t("bt.connect")
                                    };
                                    draw_text(act_lbl, &font_badge, btn, &text_b);
                                }
                                ry += 40.0;
                            }
                        }
                    }
                }

                FlyoutKind::Microphone {
                    volume,
                    muted,
                    devices,
                    mic_usage,
                    loading,
                } => {
                    draw_text(
                        self.lang.t("mod.microphone"),
                        &font_hdr,
                        D2D_RECT_F {
                            left: 16.0,
                            top: 11.0,
                            right: self.width - 54.0,
                            bottom: 36.0,
                        },
                        &text_b,
                    );
                    let mute_r = D2D_RECT_F {
                        left: self.width - 46.0,
                        top: 10.0,
                        right: self.width - 16.0,
                        bottom: 36.0,
                    };
                    let mcx = (mute_r.left + mute_r.right) * 0.5;
                    let mcy = (mute_r.top + mute_r.bottom) * 0.5;
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: mcx, y: mcy },
                            radiusX: 12.5,
                            radiusY: 12.5,
                        },
                        if *muted { &danger_b } else { &well_b },
                    );
                    draw_frost_edge(
                        &self.surface,
                        D2D_RECT_F {
                            left: mcx - 12.5,
                            top: mcy - 12.5,
                            right: mcx + 12.5,
                            bottom: mcy + 12.5,
                        },
                        12.5,
                        tokens,
                        a,
                    );
                    let mic_ic = if *muted || dark { vec_white } else { text_c };
                    let _ = draw_vec_mic(&self.surface, mcx, mcy, 13.5, mic_ic, *muted);

                    draw_flyout_hero_slider(
                        &self.surface,
                        self.slider_rect(),
                        *volume,
                        true,
                        tokens,
                        a,
                        HeroGlyph::Mic,
                        *muted,
                    );
                    draw_sep(74.0);

                    // Active microphone consumer status row (ConsentStore + WASAPI corroboration)
                    let dot_c = if mic_usage.active {
                        color_with_alpha(tokens.warning, 0.98 * a)
                    } else {
                        color_with_alpha(tokens.muted, 0.7 * a)
                    };
                    if let Ok(dot_b) = self.surface.get_or_create_brush(dot_c) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: 21.0, y: 89.0 },
                                radiusX: 4.0,
                                radiusY: 4.0,
                            },
                            &dot_b,
                        );
                    }
                    let status_line = if !mic_usage.apps.is_empty() {
                        format!(
                            "{} {}",
                            self.lang.t("mic.in_use_by"),
                            mic_usage.primary_app_names()
                        )
                    } else if mic_usage.unknown_active {
                        self.lang.t("mic.active_unknown").to_string()
                    } else {
                        self.lang.t("mic.idle").to_string()
                    };
                    draw_text(
                        &status_line,
                        &font_sm,
                        D2D_RECT_F {
                            left: 31.0,
                            top: 79.0,
                            right: self.width - 14.0,
                            bottom: 99.0,
                        },
                        if mic_usage.active { &text_b } else { &sub_b },
                    );
                    draw_sep(102.0);

                    draw_text(
                        self.lang.t("sound.input"),
                        &font_sm,
                        D2D_RECT_F {
                            left: 16.0,
                            top: 106.0,
                            right: self.width - 16.0,
                            bottom: 124.0,
                        },
                        &sub_b,
                    );
                    let mut y = 128.0;
                    if devices.is_empty() {
                        draw_text(
                            if *loading {
                                self.lang.t("common.loading")
                            } else {
                                self.lang.t("sound.default_input")
                            },
                            &font_sm,
                            D2D_RECT_F {
                                left: 16.0,
                                top: y,
                                right: self.width - 16.0,
                                bottom: y + 26.0,
                            },
                            &sub_b,
                        );
                    }
                    for (i, dev) in devices.iter().take(4).enumerate() {
                        if let Some(_glow) = self.hover_glow(i, &hover_b) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: 8.0,
                                        top: y - 1.0,
                                        right: self.width - 8.0,
                                        bottom: y + 31.0,
                                    },
                                    radiusX: tokens.radius_row,
                                    radiusY: tokens.radius_row,
                                },
                                &hover_b,
                            );
                        }
                        let cx = 29.0;
                        let cy = y + 15.0;
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: 11.5,
                                radiusY: 11.5,
                            },
                            if dev.is_default {
                                if *muted {
                                    &danger_b
                                } else {
                                    &accent_b
                                }
                            } else {
                                &idle_b
                            },
                        );
                        let ic = if dev.is_default || dark {
                            vec_white
                        } else {
                            text_c
                        };
                        let _ =
                            draw_vec_mic(&self.surface, cx, cy, 13.0, ic, dev.is_default && *muted);
                        draw_text(
                            &dev.name,
                            &font_reg,
                            D2D_RECT_F {
                                left: 48.0,
                                top: y + 1.0,
                                right: self.width - 14.0,
                                bottom: y + 29.0,
                            },
                            &text_b,
                        );
                        y += 34.0;
                    }
                    draw_sep(self.height - 40.0);
                    if let Some(_glow) = self.hover_glow(999, &hover_b) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: 8.0,
                                    top: self.height - 37.0,
                                    right: self.width - 8.0,
                                    bottom: self.height - 7.0,
                                },
                                radiusX: tokens.radius_row,
                                radiusY: tokens.radius_row,
                            },
                            &hover_b,
                        );
                    }
                    draw_text(
                        self.lang.t("sound.settings"),
                        &font_reg,
                        D2D_RECT_F {
                            left: 16.0,
                            top: self.height - 36.0,
                            right: self.width - 16.0,
                            bottom: self.height - 8.0,
                        },
                        &text_b,
                    );
                }

                FlyoutKind::Projection { current } => {
                    let gear_r = self.header_gear_rect();
                    draw_text(
                        self.lang.t("cc.projection"),
                        &font_hdr,
                        D2D_RECT_F {
                            left: hdr_left,
                            top: 10.0,
                            right: gear_r.left - 8.0,
                            bottom: 36.0,
                        },
                        &text_b,
                    );
                    draw_header_gear(self.hover_row == Some(997));
                    draw_sep(44.0);
                    let opts = [
                        (
                            0usize,
                            DisplayTopology::Internal,
                            self.lang.t("display.proj_pc_only"),
                        ),
                        (
                            1usize,
                            DisplayTopology::Clone,
                            self.lang.t("display.proj_duplicate"),
                        ),
                        (
                            2usize,
                            DisplayTopology::Extend,
                            self.lang.t("display.proj_extend"),
                        ),
                        (
                            3usize,
                            DisplayTopology::External,
                            self.lang.t("display.proj_second_only"),
                        ),
                    ];
                    for (idx, topo, label) in opts {
                        let ry = 50.0 + idx as f32 * 38.0;
                        let active = *current == topo;
                        let row_r = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: 8.0,
                                top: ry - 1.0,
                                right: self.width - 8.0,
                                bottom: ry + 33.0,
                            },
                            radiusX: 11.0,
                            radiusY: 11.0,
                        };
                        if active {
                            let tint = color_with_alpha(tokens.accent, 0.22 * a);
                            if let Ok(tb) = self.surface.get_or_create_brush(tint) {
                                ctx.FillRoundedRectangle(&row_r, &tb);
                            }
                        } else if let Some(_glow) = self.hover_glow(idx, &hover_b) {
                            ctx.FillRoundedRectangle(&row_r, &hover_b);
                        }
                        let cy = ry + 16.0;
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: 30.0, y: cy },
                                radiusX: 13.0,
                                radiusY: 13.0,
                            },
                            if active { &accent_b } else { &well_b },
                        );
                        draw_frost_edge(
                            &self.surface,
                            D2D_RECT_F {
                                left: 30.0 - 13.0,
                                top: cy - 13.0,
                                right: 30.0 + 13.0,
                                bottom: cy + 13.0,
                            },
                            13.0,
                            tokens,
                            a,
                        );
                        let _ = draw_vec_projection_mode(
                            &self.surface,
                            30.0,
                            cy,
                            15.5,
                            if active { vec_white } else { vec_idle },
                            idx as u8,
                        );
                        draw_text(
                            label,
                            &font_reg,
                            D2D_RECT_F {
                                left: 52.0,
                                top: ry + 2.0,
                                right: self.width - 36.0,
                                bottom: ry + 30.0,
                            },
                            &text_b,
                        );
                        if active {
                            let _ = draw_vec_check(
                                &self.surface,
                                self.width - 22.0,
                                cy,
                                12.0,
                                accent_c,
                            );
                        }
                    }
                }

                FlyoutKind::Display {
                    brightness,
                    ddc_available,
                    ddc_loading,
                    displays,
                    link_all,
                    night_light,
                    night_light_strength,
                    night_light_kelvin,
                    last_nl_write: _,
                    hdr_supported,
                    hdr_enabled,
                    mode_info,
                    topology,
                } => {
                    let multi_disp = displays.len() >= 2;
                    let dl = compute_display_layout_ex(
                        *hdr_supported,
                        displays.len(),
                        warmth_slider_shown(),
                    );
                    let gear_r = self.header_gear_rect();
                    draw_text(
                        self.lang.t("cc.display"),
                        &font_hdr,
                        D2D_RECT_F {
                            left: hdr_left,
                            top: 10.0,
                            right: gear_r.left - 88.0,
                            bottom: 36.0,
                        },
                        &text_b,
                    );
                    if mode_info.width > 0 {
                        let res_badge = format!("{} × {}", mode_info.width, mode_info.height);
                        self.surface.draw_tabular_line(
                            &res_badge,
                            glass_core::T_CAPTION * ts,
                            FontWeight::Regular,
                            TextAlign::Trailing,
                            rtl,
                            D2D_RECT_F {
                                left: (gear_r.left - 118.0).max(hdr_left + 58.0),
                                top: 12.0,
                                right: gear_r.left - 8.0,
                                bottom: 34.0,
                            },
                            sub_c,
                        );
                    }
                    draw_header_gear(self.hover_row == Some(997));
                    if multi_disp {
                        if let Some(ly) = dl.link_all_y {
                            draw_text(
                                self.lang.t("cc.display"),
                                &font_sm,
                                D2D_RECT_F {
                                    left: 16.0,
                                    top: ly + 1.0,
                                    right: self.width - 100.0,
                                    bottom: ly + 19.0,
                                },
                                &sub_b,
                            );
                            let lr = display_link_all_rect(self.width, ly);
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: lr,
                                    radiusX: tokens.radii.control,
                                    radiusY: tokens.radii.control,
                                },
                                if *link_all {
                                    &accent_b
                                } else if self.hover_row == Some(30) {
                                    &hover_b
                                } else {
                                    &idle_b
                                },
                            );
                            draw_text(
                                self.lang.t("disp.link_all"),
                                &font_badge,
                                lr,
                                if *link_all { &white_b } else { &text_b },
                            );
                        }
                        for (di, dinfo) in displays.iter().take(4).enumerate() {
                            let sy = dl.sliders_start_y + di as f32 * dl.slider_step_y;
                            let lbl = if dinfo.friendly_name.is_empty() {
                                if dinfo.is_internal {
                                    self.lang.t("disp.internal_display")
                                } else {
                                    self.lang.t("cc.display")
                                }
                            } else {
                                dinfo.friendly_name.as_str()
                            };
                            draw_text(
                                lbl,
                                &font_sm,
                                D2D_RECT_F {
                                    left: 16.0,
                                    top: sy,
                                    right: self.width - 56.0,
                                    bottom: sy + 14.0,
                                },
                                &sub_b,
                            );
                            let pct = format!("{}%", (dinfo.brightness * 100.0).round() as u32);
                            self.surface.draw_tabular_line(
                                &pct,
                                glass_core::T_CAPTION * ts,
                                FontWeight::SemiBold,
                                TextAlign::Trailing,
                                rtl,
                                D2D_RECT_F {
                                    left: self.width - 54.0,
                                    top: sy,
                                    right: self.width - 16.0,
                                    bottom: sy + 14.0,
                                },
                                sub_c,
                            );
                            let srect = D2D_RECT_F {
                                left: 16.0,
                                top: sy + 15.0,
                                right: self.width - 16.0,
                                bottom: sy + 41.0,
                            };
                            draw_flyout_hero_slider(
                                &self.surface,
                                srect,
                                dinfo.brightness,
                                true,
                                tokens,
                                a,
                                HeroGlyph::Brightness,
                                false,
                            );
                        }
                    } else {
                        let ds_rect = self.slider_rect();
                        if *ddc_available {
                            draw_flyout_hero_slider(
                                &self.surface,
                                ds_rect,
                                *brightness,
                                true,
                                tokens,
                                a,
                                HeroGlyph::Brightness,
                                false,
                            );
                        } else {
                            let unavail_rr = D2D1_ROUNDED_RECT {
                                rect: ds_rect,
                                radiusX: 18.0,
                                radiusY: 18.0,
                            };
                            ctx.FillRoundedRectangle(&unavail_rr, &idle_b);
                            let msg = if *ddc_loading {
                                self.lang.t("common.loading")
                            } else {
                                self.lang.t("cc.brightness_unavailable")
                            };
                            if let Ok(sec_b) = self
                                .surface
                                .get_or_create_brush(color_with_alpha(tokens.text_secondary, a))
                            {
                                draw_text(
                                    msg,
                                    &font_sm,
                                    D2D_RECT_F {
                                        left: ds_rect.left + 14.0,
                                        top: ds_rect.top + 8.0,
                                        right: ds_rect.right - 14.0,
                                        bottom: ds_rect.bottom - 8.0,
                                    },
                                    &sec_b,
                                );
                            }
                        }
                    }
                    draw_sep(dl.sep_after_sliders_y);

                    // Toggle rows: Dark Mode, Night Light, and HDR (only when hdr_supported)
                    let mut toggle_rows: Vec<(usize, f32, bool, u8, &str, &str)> = vec![
                        (
                            0,
                            dl.rows_start_y,
                            // The chosen theme: `tokens.dark` may follow the backdrop instead.
                            self.theme.dark_mode,
                            0,
                            self.lang.t("cc.theme_dark"),
                            "",
                        ),
                        (
                            1,
                            dl.rows_start_y + 34.0,
                            *night_light,
                            1,
                            self.lang.t("cc.night_light"),
                            "",
                        ),
                    ];
                    if let Some(hy) = dl.hdr_y {
                        let hdr_tag = if *hdr_enabled {
                            self.lang.t("common.on")
                        } else {
                            self.lang.t("common.off")
                        };
                        toggle_rows.push((2, hy, *hdr_enabled, 2, self.lang.t("cc.hdr"), hdr_tag));
                    }
                    for (row_idx, ry, active, kind_tag, label, right_tag) in toggle_rows {
                        if let Some(_glow) = self.hover_glow(row_idx, &hover_b) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: 8.0,
                                        top: ry - 1.0,
                                        right: self.width - 8.0,
                                        bottom: ry + 31.0,
                                    },
                                    radiusX: tokens.radius_pill,
                                    radiusY: tokens.radius_pill,
                                },
                                &hover_b,
                            );
                        }
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: 30.0,
                                    y: ry + 15.0,
                                },
                                radiusX: tokens.radii.card,
                                radiusY: tokens.radii.card,
                            },
                            if active { &accent_b } else { &well_b },
                        );
                        draw_frost_edge(
                            &self.surface,
                            D2D_RECT_F {
                                left: 30.0 - 12.5,
                                top: ry + 15.0 - 12.5,
                                right: 30.0 + 12.5,
                                bottom: ry + 15.0 + 12.5,
                            },
                            12.5,
                            tokens,
                            a,
                        );
                        let icon_col = if active { vec_white } else { vec_idle };
                        match kind_tag {
                            0 => {
                                let _ =
                                    draw_vec_theme(&self.surface, 30.0, ry + 15.0, 14.0, icon_col);
                            }
                            1 => {
                                let _ =
                                    draw_vec_sun(&self.surface, 30.0, ry + 15.0, 14.0, icon_col);
                            }
                            _ => {
                                let _ = draw_vec_display(
                                    &self.surface,
                                    30.0,
                                    ry + 15.0,
                                    14.0,
                                    icon_col,
                                );
                            }
                        }
                        draw_text(
                            label,
                            &font_reg,
                            D2D_RECT_F {
                                left: 52.0,
                                top: ry + 1.0,
                                right: self.width - 72.0,
                                bottom: ry + 29.0,
                            },
                            &text_b,
                        );
                        if !right_tag.is_empty() {
                            let tw = self.surface.measure_text_width(right_tag, &font_sm);
                            draw_text(
                                right_tag,
                                &font_sm,
                                D2D_RECT_F {
                                    left: (self.width - 16.0 - tw - 2.0).max(self.width - 72.0),
                                    top: ry + 3.0,
                                    right: self.width - 14.0,
                                    bottom: ry + 27.0,
                                },
                                if active { &text_b } else { &sub_b },
                            );
                        }
                    }

                    if let Some(wy) = dl.warmth_y {
                        draw_text(
                            self.lang.t("disp.warmth"),
                            &font_sm,
                            D2D_RECT_F {
                                left: 16.0,
                                top: wy + 5.0,
                                right: 68.0,
                                bottom: wy + 24.0,
                            },
                            &sub_b,
                        );
                        let wr = display_warmth_slider_rect(self.width, wy);
                        draw_compact_precision_slider(
                            &self.surface,
                            wr,
                            *night_light_strength,
                            !*night_light,
                            tokens,
                            a,
                            false,
                        );
                        let k_lbl = format!("{night_light_kelvin} K");
                        self.surface.draw_tabular_line(
                            &k_lbl,
                            glass_core::T_CAPTION * ts,
                            FontWeight::SemiBold,
                            TextAlign::Trailing,
                            rtl,
                            D2D_RECT_F {
                                left: self.width - 62.0,
                                top: wy + 5.0,
                                right: self.width - 14.0,
                                bottom: wy + 24.0,
                            },
                            if *night_light { text_c } else { sub_c },
                        );
                    }
                    draw_sep(dl.sep_after_toggles_y);

                    // Dedicated Scale row
                    draw_text(
                        self.lang.t("display.scale"),
                        &font_sm,
                        D2D_RECT_F {
                            left: 16.0,
                            top: dl.scale_y + 2.0,
                            right: self.width - 86.0,
                            bottom: dl.scale_y + 22.0,
                        },
                        &sub_b,
                    );
                    let scale_lbl = format!("{}%", mode_info.scale_pct);
                    let sw =
                        (self.surface.measure_text_width(&scale_lbl, &font_badge) + 16.0).max(44.0);
                    let scale_pill = D2D_RECT_F {
                        left: self.width - 16.0 - sw,
                        top: dl.scale_y + 1.0,
                        right: self.width - 16.0,
                        bottom: dl.scale_y + 23.0,
                    };
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: scale_pill,
                            radiusX: tokens.radius_pill,
                            radiusY: tokens.radius_pill,
                        },
                        &idle_b,
                    );
                    self.surface.draw_tabular_line(
                        &scale_lbl,
                        glass_core::T_CAPTION * ts,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                        scale_pill,
                        text_c,
                    );

                    draw_sep(dl.sep_after_scale_y);

                    // Screen Projection Mode pills (PC Only / Duplicate / Extend / Second Only)
                    draw_text(
                        self.lang.t("cc.projection"),
                        &font_sm,
                        D2D_RECT_F {
                            left: 16.0,
                            top: dl.proj_y + 6.0,
                            right: 110.0,
                            bottom: dl.proj_y + 28.0,
                        },
                        &sub_b,
                    );
                    let modes = [
                        (0u8, DisplayTopology::Internal),
                        (1u8, DisplayTopology::Clone),
                        (2u8, DisplayTopology::Extend),
                        (3u8, DisplayTopology::External),
                    ];
                    let btn_w = 34.0_f32;
                    let btn_gap = 6.0_f32;
                    let start_px = self.width - 16.0 - (4.0 * btn_w + 3.0 * btn_gap);
                    for (idx, topo) in modes {
                        let bl = start_px + idx as f32 * (btn_w + btn_gap);
                        let br = D2D_RECT_F {
                            left: bl,
                            top: dl.proj_y + 2.0,
                            right: bl + btn_w,
                            bottom: dl.proj_y + 30.0,
                        };
                        let active = *topology == topo;
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: br,
                                radiusX: tokens.radius_pill,
                                radiusY: tokens.radius_pill,
                            },
                            if active {
                                &accent_b
                            } else if self.hover_row == Some(20 + idx as usize) {
                                &hover_b
                            } else {
                                &idle_b
                            },
                        );
                        let _ = draw_vec_projection_mode(
                            &self.surface,
                            bl + btn_w * 0.5,
                            dl.proj_y + 16.0,
                            15.0,
                            if active { vec_white } else { vec_idle },
                            idx,
                        );
                    }
                }

                FlyoutKind::Battery {
                    details,
                    plans,
                    health_pct: _,
                    energy_saver,
                    awake,
                    loading,
                } => {
                    let bl = compute_battery_layout(details.present, plans.len());
                    let gear_r = self.header_gear_rect();
                    let health_r = self.bat_health_btn_rect();
                    let right_cluster_l = if details.present {
                        health_r.left - 56.0
                    } else {
                        gear_r.left - 12.0
                    };
                    // A desktop PC has no battery to report: the window is about power plans.
                    let (title, title_top) = if details.present || *loading {
                        (self.lang.t("mod.battery"), 8.0)
                    } else {
                        (self.lang.t("cc.power_plans"), 13.0)
                    };
                    draw_text(
                        title,
                        &font_hdr,
                        D2D_RECT_F {
                            left: hdr_left,
                            top: title_top,
                            right: right_cluster_l,
                            bottom: title_top + 22.0,
                        },
                        &text_b,
                    );
                    let status_line = if *loading {
                        self.lang.t("common.loading").to_string()
                    } else if !details.present {
                        String::new()
                    } else if details.is_charging && details.percent >= 100 {
                        self.lang.t("bat.fully_charged").to_string()
                    } else if details.is_charging {
                        if let Some(secs) = details.time_to_full_secs {
                            let mins = (secs / 60).max(1);
                            format!("{} · {}m", self.lang.t("bat.charging"), mins)
                        } else {
                            self.lang.t("bat.charging").to_string()
                        }
                    } else if let Some(secs) = details.remaining_secs {
                        let mins = secs / 60;
                        let h = mins / 60;
                        let m = mins % 60;
                        self.lang
                            .t("bat.remaining_fmt")
                            .replace("{h}", &h.to_string())
                            .replace("{m}", &format!("{m:02}"))
                    } else if *energy_saver || details.battery_saver {
                        self.lang.t("bat.energy_saver").to_string()
                    } else {
                        self.lang.t("bat.discharging").to_string()
                    };
                    draw_text(
                        &status_line,
                        &font_sm,
                        D2D_RECT_F {
                            left: hdr_left,
                            top: 29.0,
                            right: right_cluster_l,
                            bottom: 47.0,
                        },
                        &sub_b,
                    );

                    if details.present {
                        let pct_lbl = if *loading {
                            "—".to_string()
                        } else {
                            format!("{}%", details.percent)
                        };
                        let pct_color = if *loading {
                            text_c
                        } else if details.is_charging || *energy_saver {
                            success_c
                        } else if details.percent <= 20 {
                            danger_c
                        } else {
                            text_c
                        };
                        if details.is_charging && !*loading {
                            let _ = draw_vec_bolt(
                                &self.surface,
                                health_r.left - 50.0,
                                24.0,
                                12.0,
                                success_c,
                            );
                        }
                        self.surface.draw_tabular_line(
                            &pct_lbl,
                            glass_core::T_BODY * ts,
                            FontWeight::Bold,
                            TextAlign::Trailing,
                            rtl,
                            D2D_RECT_F {
                                left: health_r.left - 44.0,
                                top: 12.0,
                                right: health_r.left - 8.0,
                                bottom: 36.0,
                            },
                            pct_color,
                        );
                        draw_circle_btn(health_r, self.hover_row == Some(996));
                        let _ = draw_vec_pulse(
                            &self.surface,
                            (health_r.left + health_r.right) * 0.5,
                            (health_r.top + health_r.bottom) * 0.5,
                            13.0,
                            if self.hover_row == Some(996) {
                                text_c
                            } else {
                                sub_c
                            },
                        );
                    }
                    draw_header_gear(self.hover_row == Some(997));

                    // Card 2C ultra-slim 3 DIP charging bar (hidden on battery-less Desktop PCs)
                    if let Some(by) = bl.bar_y {
                        let bar_r = D2D_RECT_F {
                            left: 16.0,
                            top: by + 2.0,
                            right: self.width - 16.0,
                            bottom: by + 5.0,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: bar_r,
                                radiusX: 1.5,
                                radiusY: 1.5,
                            },
                            &idle_b,
                        );
                        let frac = if *loading {
                            0.5
                        } else {
                            (details.percent as f32 / 100.0).clamp(0.03, 1.0)
                        };
                        let fill_w = (bar_r.right - bar_r.left) * frac;
                        let fill_col = if details.is_charging || *energy_saver {
                            success_c
                        } else if details.percent <= 15 {
                            danger_c
                        } else if details.percent <= 25 {
                            color_with_alpha(tokens.warning, a)
                        } else {
                            success_c
                        };
                        if let Ok(fb) = self.surface.get_or_create_brush(fill_col) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        right: bar_r.left + fill_w,
                                        ..bar_r
                                    },
                                    radiusX: 1.5,
                                    radiusY: 1.5,
                                },
                                &fb,
                            );
                        }
                    }

                    draw_sep(bl.sep1_y);
                    if details.present || *loading {
                        draw_text(
                            self.lang.t("cc.power_plans"),
                            &font_sm,
                            D2D_RECT_F {
                                left: 16.0,
                                top: bl.plans_hdr_y,
                                right: self.width - 16.0,
                                bottom: bl.plans_hdr_y + 18.0,
                            },
                            &sub_b,
                        );
                    }

                    if bl.segmented_plans {
                        let pill = battery_segmented_pill_rect(self.width, bl.plans_start_y);
                        let track_rr = D2D1_ROUNDED_RECT {
                            rect: pill,
                            radiusX: 16.0,
                            radiusY: 16.0,
                        };
                        let seg_bg = if dark {
                            D2D1_COLOR_F {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: 0.06 * a,
                            }
                        } else {
                            D2D1_COLOR_F {
                                r: 0.05,
                                g: 0.05,
                                b: 0.08,
                                a: 0.055 * a,
                            }
                        };
                        if let Ok(tb) = self.surface.get_or_create_brush(seg_bg) {
                            ctx.FillRoundedRectangle(&track_rr, &tb);
                        }
                        if let Ok(rb) = self.surface.get_or_create_brush(hairline_c) {
                            ctx.DrawRoundedRectangle(&track_rr, &rb, 1.0, None);
                        }
                        let labels: Vec<(String, bool)> = if !plans.is_empty() {
                            plans
                                .iter()
                                .take(bl.visible_plans)
                                .map(|p| (p.name.clone(), p.is_active))
                                .collect()
                        } else {
                            vec![
                                (
                                    self.lang.t("bat.power_saver").to_string(),
                                    details.power_mode == PowerMode::PowerSaver,
                                ),
                                (
                                    self.lang.t("perf.balanced").to_string(),
                                    details.power_mode == PowerMode::Balanced,
                                ),
                                (
                                    self.lang.t("bat.best_perf").to_string(),
                                    details.power_mode == PowerMode::HighPerformance,
                                ),
                            ]
                        };
                        let n = labels.len().max(1);
                        let seg_w = (pill.right - pill.left) / n as f32;
                        for (idx, (lbl, active)) in labels.iter().enumerate() {
                            let sr = D2D_RECT_F {
                                left: pill.left + idx as f32 * seg_w + 3.0,
                                top: pill.top + 3.0,
                                right: pill.left + (idx + 1) as f32 * seg_w - 3.0,
                                bottom: pill.bottom - 3.0,
                            };
                            if *active {
                                let act_c = if dark {
                                    D2D1_COLOR_F {
                                        r: 1.0,
                                        g: 1.0,
                                        b: 1.0,
                                        a: 0.17 * a,
                                    }
                                } else {
                                    D2D1_COLOR_F {
                                        r: 1.0,
                                        g: 1.0,
                                        b: 1.0,
                                        a: 0.92 * a,
                                    }
                                };
                                if let Ok(ab) = self.surface.get_or_create_brush(act_c) {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: sr,
                                            radiusX: 13.0,
                                            radiusY: 13.0,
                                        },
                                        &ab,
                                    );
                                }
                            } else if let Some(_glow) = self.hover_glow(idx, &hover_b) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: sr,
                                        radiusX: 13.0,
                                        radiusY: 13.0,
                                    },
                                    &hover_b,
                                );
                            }
                            let short = lbl.split_whitespace().next().unwrap_or(lbl.as_str());
                            draw_text(
                                short,
                                if *active { &font_ctr_bold } else { &font_ctr },
                                sr,
                                if *active { &text_b } else { &sub_b },
                            );
                        }
                    } else {
                        for (row_idx, plan) in plans.iter().take(bl.visible_plans).enumerate() {
                            let ry = bl.plans_start_y + row_idx as f32 * bl.plan_row_h;
                            let row_r = D2D_RECT_F {
                                left: 8.0,
                                top: ry,
                                right: self.width - 8.0,
                                bottom: ry + 32.0,
                            };
                            if let Some(_glow) = self.hover_glow(row_idx, &hover_b) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: row_r,
                                        radiusX: tokens.radius_row,
                                        radiusY: tokens.radius_row,
                                    },
                                    &hover_b,
                                );
                            } else if plan.is_active {
                                if let Ok(tb) = self
                                    .surface
                                    .get_or_create_brush(color_with_alpha(tokens.accent, 0.22 * a))
                                {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: row_r,
                                            radiusX: tokens.radius_row,
                                            radiusY: tokens.radius_row,
                                        },
                                        &tb,
                                    );
                                }
                            }
                            let cy = ry + 16.0;
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: 29.0, y: cy },
                                    radiusX: 11.5,
                                    radiusY: 11.5,
                                },
                                if plan.is_active { &accent_b } else { &well_b },
                            );
                            draw_frost_edge(
                                &self.surface,
                                D2D_RECT_F {
                                    left: 29.0 - 11.5,
                                    top: cy - 11.5,
                                    right: 29.0 + 11.5,
                                    bottom: cy + 11.5,
                                },
                                11.5,
                                tokens,
                                a,
                            );
                            let ic = if plan.is_active { vec_white } else { vec_idle };
                            let nl = plan.name.to_ascii_lowercase();
                            if nl.contains("saver")
                                || nl.contains("эконом")
                                || nl.contains("економ")
                            {
                                let _ = draw_vec_leaf(&self.surface, 29.0, cy, 13.0, ic);
                            } else if nl.contains("high")
                                || nl.contains("perf")
                                || nl.contains("высок")
                                || nl.contains("прод")
                            {
                                let _ = draw_vec_bolt(&self.surface, 29.0, cy, 13.0, ic);
                            } else {
                                let _ = draw_vec_balance(&self.surface, 29.0, cy, 13.0, ic);
                            }
                            draw_text(
                                &plan.name,
                                &font_reg,
                                D2D_RECT_F {
                                    left: 48.0,
                                    top: ry + 1.0,
                                    right: self.width - 36.0,
                                    bottom: ry + 31.0,
                                },
                                &text_b,
                            );
                            if plan.is_active {
                                let _ = draw_vec_check(
                                    &self.surface,
                                    self.width - 22.0,
                                    cy,
                                    12.0,
                                    accent_c,
                                );
                            }
                        }
                    }

                    draw_sep(bl.sep2_y);

                    let draw_bat_switch_row =
                        |ry: f32, hov_id: usize, active: bool, is_leaf: bool, label: &str| {
                            let row_r = D2D_RECT_F {
                                left: 8.0,
                                top: ry,
                                right: self.width - 8.0,
                                bottom: ry + 34.0,
                            };
                            if let Some(_glow) = self.hover_glow(hov_id, &hover_b) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: row_r,
                                        radiusX: tokens.radii.control,
                                        radiusY: tokens.radii.control,
                                    },
                                    &hover_b,
                                );
                            }
                            let cy = ry + 17.0;
                            let ic = if active { accent_c } else { sub_c };
                            if is_leaf {
                                let _ = draw_vec_leaf(&self.surface, 26.0, cy, 14.0, ic);
                            } else {
                                let _ = draw_vec_coffee(&self.surface, 26.0, cy, 14.0, ic);
                            }
                            draw_text(
                                label,
                                &font_reg,
                                D2D_RECT_F {
                                    left: 44.0,
                                    top: ry + 2.0,
                                    right: self.width - 58.0,
                                    bottom: ry + 32.0,
                                },
                                &text_b,
                            );
                            let sw = D2D_RECT_F {
                                left: self.width - 50.0,
                                top: cy - 9.0,
                                right: self.width - 16.0,
                                bottom: cy + 9.0,
                            };
                            let progress = self.switch_anims.borrow_mut().value(
                                hov_id as u32,
                                if active { 1.0 } else { 0.0 },
                                tokens.motion.toggle_spring,
                            );
                            glass_gfx::draw_toggle(
                                &self.surface,
                                sw,
                                progress,
                                glass_gfx::ControlState::normal(),
                                tokens,
                                a,
                            );
                        };

                    if let Some(sy) = bl.saver_y {
                        draw_bat_switch_row(
                            sy,
                            10,
                            *energy_saver,
                            true,
                            self.lang.t("bat.energy_saver"),
                        );
                    }
                    draw_bat_switch_row(
                        bl.awake_y,
                        11,
                        *awake,
                        false,
                        self.lang.t("bat.keep_awake_label"),
                    );
                }

                FlyoutKind::Calendar {
                    today_year,
                    today_month,
                    today_day,
                    today_weekday: _,
                    view_year,
                    view_month,
                    selected_date,
                    bridge_disabled,
                    notifications,
                    expanded_app,
                    notif_scroll,
                    now_unix_secs,
                } => {
                    let rtl = self.lang.is_rtl();
                    let header = format!(
                        "{} {}",
                        localized_month_name(*view_month as u16, self.lang),
                        view_year
                    );
                    let hdr_rect = if rtl {
                        D2D_RECT_F {
                            left: 128.0,
                            top: 14.0,
                            right: self.width - 16.0,
                            bottom: 40.0,
                        }
                    } else {
                        D2D_RECT_F {
                            left: 16.0,
                            top: 14.0,
                            right: self.width - 128.0,
                            bottom: 40.0,
                        }
                    };
                    draw_text(&header, &font_hdr, hdr_rect, &text_b);

                    let (today_btn, prev_r, next_r) = if rtl {
                        (
                            D2D_RECT_F {
                                left: 72.0,
                                top: 15.0,
                                right: 124.0,
                                bottom: 37.0,
                            },
                            D2D_RECT_F {
                                left: 42.0,
                                top: 14.0,
                                right: 66.0,
                                bottom: 38.0,
                            },
                            D2D_RECT_F {
                                left: 14.0,
                                top: 14.0,
                                right: 38.0,
                                bottom: 38.0,
                            },
                        )
                    } else {
                        (
                            D2D_RECT_F {
                                left: self.width - 124.0,
                                top: 15.0,
                                right: self.width - 72.0,
                                bottom: 37.0,
                            },
                            D2D_RECT_F {
                                left: self.width - 66.0,
                                top: 14.0,
                                right: self.width - 42.0,
                                bottom: 38.0,
                            },
                            D2D_RECT_F {
                                left: self.width - 38.0,
                                top: 14.0,
                                right: self.width - 14.0,
                                bottom: 38.0,
                            },
                        )
                    };
                    let pill_border = if tokens.dark {
                        HAIRLINE_DARK
                    } else {
                        HAIRLINE_LIGHT
                    };
                    let pill_bd_b = self.surface.get_or_create_brush(pill_border).ok();
                    let Ok(idle_b) =
                        self.surface
                            .get_or_create_brush(tokens.frosted(pill_idle_c, false, a))
                    else {
                        return;
                    };
                    let Ok(hover_b) = self
                        .surface
                        .get_or_create_brush(tokens.frosted(hover_c, true, a))
                    else {
                        return;
                    };
                    // Offered once another month is open; focus and hover still reveal it.
                    let away = (*view_year, *view_month) != (*today_year, *today_month);
                    if away || self.hover_row == Some(102) {
                        let today_rr = D2D1_ROUNDED_RECT {
                            rect: today_btn,
                            radiusX: tokens.radius_pill,
                            radiusY: tokens.radius_pill,
                        };
                        ctx.FillRoundedRectangle(
                            &today_rr,
                            if self.hover_row == Some(102) {
                                &hover_b
                            } else {
                                &idle_b
                            },
                        );
                        if let Some(ref bb) = pill_bd_b {
                            ctx.DrawRoundedRectangle(&today_rr, bb, 0.9, None);
                        }
                        draw_text(self.lang.t("cal.today"), &font_badge, today_btn, &text_b);
                    }

                    for (r_btn, hid, points_left) in
                        [(prev_r, 100usize, !rtl), (next_r, 101usize, rtl)]
                    {
                        let cx = (r_btn.left + r_btn.right) * 0.5;
                        let cy = (r_btn.top + r_btn.bottom) * 0.5;
                        let ell = D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: 12.0,
                            radiusY: 12.0,
                        };
                        ctx.FillEllipse(
                            &ell,
                            if self.hover_row == Some(hid) {
                                &hover_b
                            } else {
                                &idle_b
                            },
                        );
                        if let Some(ref bb) = pill_bd_b {
                            ctx.DrawEllipse(&ell, bb, 0.9, None);
                        }
                        let ink = brush_ink(&text_b);
                        let _ = if points_left {
                            draw_vec_chevron_left(&self.surface, cx, cy, 12.0, ink)
                        } else {
                            draw_vec_chevron_right(&self.surface, cx, cy, 12.0, ink)
                        };
                    }

                    // Weekday header (Windows first day of week) + full grid with prev/next month faded dates
                    let mut cols = glass_win_shell::localized_short_weekdays(self.lang);
                    cols.rotate_left(glass_win_shell::region_first_weekday() as usize);
                    let cell_w = (self.width - 28.0) / 7.0;
                    for (i, name) in cols.iter().enumerate() {
                        let col_x = if rtl {
                            14.0 + (6 - i) as f32 * cell_w
                        } else {
                            14.0 + i as f32 * cell_w
                        };
                        draw_text(
                            name,
                            &font_badge,
                            D2D_RECT_F {
                                left: col_x,
                                top: 46.0,
                                right: col_x + cell_w,
                                bottom: 68.0,
                            },
                            &sub_b,
                        );
                    }

                    let (first_col, days) = region_month_layout(*view_year, *view_month);
                    let prev_days = cal_prev_month_days(*view_year, *view_month);
                    let rows = cal_grid_rows(*view_year, *view_month);
                    let total_cells = rows * 7;
                    let faded_c = color_with_alpha(tokens.muted, 0.56 * a);
                    let cur_c = color_with_alpha(tokens.text, 0.90 * a);
                    let active_ink = color_with_alpha(tokens.accent_text, a);

                    for idx in 0..total_cells {
                        let col = idx % 7;
                        let row = idx / 7;
                        let lx = if rtl {
                            14.0 + (6 - col) as f32 * cell_w
                        } else {
                            14.0 + col as f32 * cell_w
                        };
                        let ty = CAL_GRID_TOP_DIP + row as f32 * CAL_CELL_H_DIP;
                        let cell_r = D2D_RECT_F {
                            left: lx,
                            top: ty,
                            right: lx + cell_w,
                            bottom: ty + CAL_CELL_H_DIP,
                        };
                        let (day_num, in_month) = if idx < first_col {
                            (prev_days - (first_col - 1 - idx), false)
                        } else if idx >= first_col + days {
                            (idx - (first_col + days) + 1, false)
                        } else {
                            (idx - first_col + 1, true)
                        };
                        let is_today = in_month
                            && *view_year == *today_year
                            && *view_month == *today_month
                            && day_num == *today_day;
                        let is_selected =
                            in_month && *selected_date == Some((*view_year, *view_month, day_num));

                        if is_today {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: lx + cell_w * 0.5,
                                        y: ty + CAL_CELL_H_DIP * 0.5,
                                    },
                                    radiusX: 13.0,
                                    radiusY: 13.0,
                                },
                                &accent_b,
                            );
                        } else if is_selected {
                            let sel_c = color_with_alpha(tokens.accent, 0.22 * a);
                            if let Ok(sb) = self.surface.get_or_create_brush(sel_c) {
                                ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F {
                                            x: lx + cell_w * 0.5,
                                            y: ty + CAL_CELL_H_DIP * 0.5,
                                        },
                                        radiusX: 13.0,
                                        radiusY: 13.0,
                                    },
                                    &sb,
                                );
                            }
                            ctx.DrawEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: lx + cell_w * 0.5,
                                        y: ty + CAL_CELL_H_DIP * 0.5,
                                    },
                                    radiusX: 13.0,
                                    radiusY: 13.0,
                                },
                                &accent_b,
                                1.25,
                                None,
                            );
                        } else if in_month && self.hover_row == Some(day_num as usize) {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: lx + cell_w * 0.5,
                                        y: ty + CAL_CELL_H_DIP * 0.5,
                                    },
                                    radiusX: 13.0,
                                    radiusY: 13.0,
                                },
                                &hover_b,
                            );
                        }
                        let ds = day_num.to_string();
                        self.surface.draw_tabular_line(
                            &ds,
                            tokens.typography.body - 0.5,
                            if is_today || is_selected {
                                FontWeight::SemiBold
                            } else {
                                FontWeight::Regular
                            },
                            TextAlign::Center,
                            false,
                            cell_r,
                            if is_today {
                                active_ink
                            } else if in_month {
                                cur_c
                            } else {
                                faded_c
                            },
                        );
                    }

                    // 1 DIP hairline separating Calendar from Notification Center
                    let sep = cal_sep_y(*view_year, *view_month);
                    draw_sep(sep);

                    // Notification Center header row
                    let hdr_top = sep + 10.0;
                    let n_title_r = if rtl {
                        D2D_RECT_F {
                            left: 112.0,
                            top: hdr_top,
                            right: self.width - 16.0,
                            bottom: hdr_top + 24.0,
                        }
                    } else {
                        D2D_RECT_F {
                            left: 16.0,
                            top: hdr_top,
                            right: self.width - 112.0,
                            bottom: hdr_top + 24.0,
                        }
                    };
                    draw_text(
                        self.lang.t("cal.notifications_title"),
                        &font_hdr,
                        n_title_r,
                        &text_b,
                    );

                    let has_notifs = !notifications.is_empty();
                    let (dnd_r, clear_r) = if rtl {
                        let cr = D2D_RECT_F {
                            left: 14.0,
                            top: hdr_top + 1.0,
                            right: 106.0,
                            bottom: hdr_top + 23.0,
                        };
                        let dr = D2D_RECT_F {
                            left: 112.0,
                            top: hdr_top,
                            right: 136.0,
                            bottom: hdr_top + 24.0,
                        };
                        (dr, cr)
                    } else {
                        let cr = D2D_RECT_F {
                            left: self.width - 106.0,
                            top: hdr_top + 1.0,
                            right: self.width - 14.0,
                            bottom: hdr_top + 23.0,
                        };
                        let dr = D2D_RECT_F {
                            left: self.width - 136.0,
                            top: hdr_top,
                            right: self.width - 112.0,
                            bottom: hdr_top + 24.0,
                        };
                        (dr, cr)
                    };

                    // Do not disturb: opens the Windows page that switches it.
                    let dnd_cx = (dnd_r.left + dnd_r.right) * 0.5;
                    let dnd_cy = (dnd_r.top + dnd_r.bottom) * 0.5;
                    let dnd_ell = D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: dnd_cx,
                            y: dnd_cy,
                        },
                        radiusX: tokens.radii.card,
                        radiusY: tokens.radii.card,
                    };
                    ctx.FillEllipse(
                        &dnd_ell,
                        if self.hover_row == Some(198) {
                            &hover_b
                        } else {
                            &idle_b
                        },
                    );
                    if let Some(ref bb) = pill_bd_b {
                        ctx.DrawEllipse(&dnd_ell, bb, 0.9, None);
                    }

                    let _ = draw_vec_moon(
                        &self.surface,
                        dnd_cx,
                        dnd_cy,
                        12.0,
                        color_with_alpha(tokens.text_secondary, a),
                    );

                    {
                        let clear_rr = D2D1_ROUNDED_RECT {
                            rect: clear_r,
                            radiusX: tokens.radius_pill,
                            radiusY: tokens.radius_pill,
                        };
                        ctx.FillRoundedRectangle(
                            &clear_rr,
                            if self.hover_row == Some(199) {
                                &hover_b
                            } else {
                                &idle_b
                            },
                        );
                        if let Some(ref bb) = pill_bd_b {
                            ctx.DrawRoundedRectangle(&clear_rr, bb, 0.9, None);
                        }
                        draw_text(
                            self.lang.t("widgets.clear_all"),
                            &font_badge,
                            clear_r,
                            &text_b,
                        );
                    }

                    if has_notifs {
                        // Live grouped notifications from NotificationBridge
                        let groups = group_notifications_by_app(notifications);
                        let card_fill_c = if tokens.dark {
                            D2D1_COLOR_F {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: 0.085 * a,
                            }
                        } else {
                            D2D1_COLOR_F {
                                r: 12.0 / 255.0,
                                g: 14.0 / 255.0,
                                b: 18.0 / 255.0,
                                a: 0.05 * a,
                            }
                        };
                        let peek_fill_c = if tokens.dark {
                            D2D1_COLOR_F {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: 0.045 * a,
                            }
                        } else {
                            D2D1_COLOR_F {
                                r: 12.0 / 255.0,
                                g: 14.0 / 255.0,
                                b: 18.0 / 255.0,
                                a: 0.03 * a,
                            }
                        };
                        let card_fill_c = tokens.frosted(card_fill_c, false, a);
                        let peek_fill_c = tokens.frosted(peek_fill_c, false, a * 0.5);
                        let card_rad = glass_core::concentric_radius(
                            self.shell_radius_dip(),
                            CAL_NOTIF_SIDE_INSET_DIP,
                        );
                        let mut y = sep + 42.0;
                        for (drawn, (gi, g)) in
                            groups.iter().enumerate().skip(*notif_scroll).enumerate()
                        {
                            if drawn >= CAL_MAX_VISIBLE_GROUPS {
                                break;
                            }
                            let is_exp = expanded_app
                                .as_deref()
                                .map(|n| n.eq_ignore_ascii_case(&g.app_name))
                                .unwrap_or(false);
                            let card_count = if is_exp && g.items.len() > 1 {
                                g.items.len().min(3)
                            } else {
                                1
                            };
                            for ci in 0..card_count {
                                let Some(item) = g.items.get(ci) else {
                                    break;
                                };
                                let card_r = D2D_RECT_F {
                                    left: CAL_NOTIF_SIDE_INSET_DIP,
                                    top: y,
                                    right: self.width - CAL_NOTIF_SIDE_INSET_DIP,
                                    bottom: y + CAL_NOTIF_CARD_H_DIP,
                                };
                                let has_peek = !is_exp && ci == 0 && g.items.len() > 1;
                                if has_peek {
                                    // Only the edge of the card behind shows: the front glass is translucent, so anything
                                    // drawn under it would read through its text.
                                    let peek_rr = D2D1_ROUNDED_RECT {
                                        rect: calendar_notif_peek_rect(card_r, card_rad),
                                        radiusX: card_rad,
                                        radiusY: card_rad,
                                    };
                                    ctx.PushAxisAlignedClip(
                                        &calendar_notif_peek_clip(card_r),
                                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                    );
                                    if let Ok(pb) = self.surface.get_or_create_brush(peek_fill_c) {
                                        ctx.FillRoundedRectangle(&peek_rr, &pb);
                                    }
                                    if let Some(ref bb) = pill_bd_b {
                                        ctx.DrawRoundedRectangle(&peek_rr, bb, 0.8, None);
                                    }
                                    ctx.PopAxisAlignedClip();
                                }

                                let hover_id = 300 + gi * 10 + ci;
                                let close_id = 600 + gi * 10 + ci;
                                let card_hov = self.hover_row == Some(hover_id)
                                    || self.hover_row == Some(close_id);
                                let card_rr = D2D1_ROUNDED_RECT {
                                    rect: card_r,
                                    radiusX: card_rad,
                                    radiusY: card_rad,
                                };
                                if let Ok(cb) = self.surface.get_or_create_brush(card_fill_c) {
                                    ctx.FillRoundedRectangle(&card_rr, &cb);
                                }
                                if let Some(ref bb) = pill_bd_b {
                                    ctx.DrawRoundedRectangle(&card_rr, bb, 0.9, None);
                                }

                                // Circular 32 DIP app icon badge
                                let bsz = 32.0;
                                let bx = if rtl {
                                    card_r.right - 11.0 - bsz
                                } else {
                                    card_r.left + 11.0
                                };
                                let bcy = (card_r.top + card_r.bottom) * 0.5;
                                let bcx = bx + bsz * 0.5;
                                if let Ok(ab) = self.surface.get_or_create_brush(color_with_alpha(
                                    cal_notif_app_color(&item.app_name),
                                    a,
                                )) {
                                    ctx.FillEllipse(
                                        &D2D1_ELLIPSE {
                                            point: D2D_POINT_2F { x: bcx, y: bcy },
                                            radiusX: bsz * 0.5,
                                            radiusY: bsz * 0.5,
                                        },
                                        &ab,
                                    );
                                }
                                let initial: String = item
                                    .app_name
                                    .chars()
                                    .next()
                                    .map(|c| c.to_uppercase().to_string())
                                    .unwrap_or_else(|| "N".to_string());
                                draw_text(
                                    &initial,
                                    &font_ctr_bold,
                                    D2D_RECT_F {
                                        left: bx,
                                        top: bcy - bsz * 0.5,
                                        right: bx + bsz,
                                        bottom: bcy + bsz * 0.5,
                                    },
                                    &white_b,
                                );

                                // Strictly right-aligned timestamp (left-aligned in RTL) + optional +N stack pill
                                let age_s = format_relative_notif_age(
                                    item.timestamp_unix_secs,
                                    *now_unix_secs,
                                    self.lang,
                                );
                                let close_pad = if card_hov { 24.0 } else { 0.0 };
                                let ts_w = 30.0;
                                let ts_rect = if rtl {
                                    D2D_RECT_F {
                                        left: card_r.left + 11.0 + close_pad,
                                        top: card_r.top + 10.0,
                                        right: card_r.left + 11.0 + close_pad + ts_w,
                                        bottom: card_r.top + 26.0,
                                    }
                                } else {
                                    D2D_RECT_F {
                                        left: card_r.right - 11.0 - close_pad - ts_w,
                                        top: card_r.top + 10.0,
                                        right: card_r.right - 11.0 - close_pad,
                                        bottom: card_r.top + 26.0,
                                    }
                                };
                                self.surface.draw_tabular_line(
                                    &age_s,
                                    tokens.typography.badge,
                                    FontWeight::Regular,
                                    if rtl {
                                        TextAlign::Leading
                                    } else {
                                        TextAlign::Trailing
                                    },
                                    false,
                                    ts_rect,
                                    color_with_alpha(tokens.muted, a),
                                );

                                let mut title_margin_end = 11.0 + close_pad + ts_w + 6.0;
                                if has_peek {
                                    let extra_lbl = format!("+{}", g.items.len() - 1);
                                    let pr = if rtl {
                                        D2D_RECT_F {
                                            left: ts_rect.right + 4.0,
                                            top: card_r.top + 10.5,
                                            right: ts_rect.right + 28.0,
                                            bottom: card_r.top + 25.5,
                                        }
                                    } else {
                                        D2D_RECT_F {
                                            left: ts_rect.left - 28.0,
                                            top: card_r.top + 10.5,
                                            right: ts_rect.left - 4.0,
                                            bottom: card_r.top + 25.5,
                                        }
                                    };
                                    let prr = D2D1_ROUNDED_RECT {
                                        rect: pr,
                                        radiusX: tokens.radius_pill,
                                        radiusY: tokens.radius_pill,
                                    };
                                    ctx.FillRoundedRectangle(&prr, &idle_b);
                                    self.surface.draw_tabular_line(
                                        &extra_lbl,
                                        tokens.typography.badge - 0.5,
                                        FontWeight::SemiBold,
                                        TextAlign::Center,
                                        false,
                                        pr,
                                        color_with_alpha(tokens.text_secondary, a),
                                    );
                                    title_margin_end += 28.0;
                                }

                                let heading = if !item.title.is_empty() {
                                    item.title.as_str()
                                } else {
                                    item.app_name.as_str()
                                };
                                let t_rect = if rtl {
                                    let l = card_r.left + title_margin_end;
                                    D2D_RECT_F {
                                        left: l,
                                        top: card_r.top + 9.0,
                                        right: (bx - 10.0).max(l + 14.0),
                                        bottom: card_r.top + 27.0,
                                    }
                                } else {
                                    D2D_RECT_F {
                                        left: bx + bsz + 10.0,
                                        top: card_r.top + 9.0,
                                        right: (card_r.right - title_margin_end)
                                            .max(bx + bsz + 24.0),
                                        bottom: card_r.top + 27.0,
                                    }
                                };
                                draw_text(heading, &font_reg, t_rect, &text_b);

                                let body_line = if !item.body.is_empty() {
                                    item.body.as_str()
                                } else {
                                    item.app_name.as_str()
                                };
                                let b_rect = if rtl {
                                    D2D_RECT_F {
                                        left: card_r.left + 12.0,
                                        top: card_r.top + 29.0,
                                        right: bx - 10.0,
                                        bottom: card_r.bottom - 8.0,
                                    }
                                } else {
                                    D2D_RECT_F {
                                        left: bx + bsz + 10.0,
                                        top: card_r.top + 29.0,
                                        right: card_r.right - 12.0,
                                        bottom: card_r.bottom - 8.0,
                                    }
                                };
                                draw_text(body_line, &font_sm, b_rect, &sub_b);

                                // Circular hover × dismiss button
                                if card_hov {
                                    let cx = if rtl {
                                        card_r.left + 18.0
                                    } else {
                                        card_r.right - 18.0
                                    };
                                    let cy = card_r.top + 18.0;
                                    let ell = D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: cx, y: cy },
                                        radiusX: tokens.radii.control,
                                        radiusY: tokens.radii.control,
                                    };
                                    ctx.FillEllipse(
                                        &ell,
                                        if self.hover_row == Some(close_id) {
                                            &hover_b
                                        } else {
                                            &idle_b
                                        },
                                    );
                                    if let Some(ref bb) = pill_bd_b {
                                        ctx.DrawEllipse(&ell, bb, 0.85, None);
                                    }
                                    let _ = draw_vec_close_x(
                                        &self.surface,
                                        cx,
                                        cy,
                                        9.0,
                                        color_with_alpha(tokens.text_secondary, a),
                                    );
                                }
                                y += CAL_NOTIF_CARD_H_DIP + if is_exp { 6.0 } else { 0.0 };
                            }
                            if !is_exp {
                                y += if g.items.len() > 1 {
                                    CAL_NOTIF_PEEK_DIP
                                } else {
                                    0.0
                                } + CAL_NOTIF_GAP_DIP;
                            } else {
                                y += 4.0;
                            }
                        }
                    } else {
                        // Honest empty state when no notifications or Bridge is disabled
                        let _ = *bridge_disabled;
                        let msg = self.lang.t("cal.notifications_win_managed");
                        draw_text(
                            msg,
                            &font_sm,
                            D2D_RECT_F {
                                left: 16.0,
                                top: sep + 42.0,
                                right: self.width - 16.0,
                                bottom: sep + 68.0,
                            },
                            &sub_b,
                        );
                        let cta_r = D2D_RECT_F {
                            left: 14.0,
                            top: self.height - 42.0,
                            right: self.width - 14.0,
                            bottom: self.height - 12.0,
                        };
                        let cta_rr = D2D1_ROUNDED_RECT {
                            rect: cta_r,
                            radiusX: tokens.radius_pill,
                            radiusY: tokens.radius_pill,
                        };
                        ctx.FillRoundedRectangle(
                            &cta_rr,
                            if self.hover_row == Some(200) {
                                &hover_b
                            } else {
                                &idle_b
                            },
                        );
                        if let Some(ref bb) = pill_bd_b {
                            ctx.DrawRoundedRectangle(&cta_rr, bb, 0.9, None);
                        }
                        let cta_lbl = if *bridge_disabled {
                            self.lang.t("tab.notifications")
                        } else {
                            self.lang.t("cal.open_notifications")
                        };
                        draw_text(cta_lbl, &font_badge, cta_r, &accent_b);
                    }
                }
            }
            if self.kb_mode {
                if let Some(idx) = self.kb_focus_idx {
                    if let Some(fr) = self.focusable_rects().get(idx) {
                        let mut fc = tokens.accent;
                        fc.a = 0.94 * a;
                        if let Ok(fb) = self.surface.get_or_create_brush(fc) {
                            ctx.DrawRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: *fr,
                                    radiusX: tokens.radius_row,
                                    radiusY: tokens.radius_row,
                                },
                                &fb,
                                1.8,
                                None,
                            );
                        }
                    }
                }
            }
        }
        let _ = frame.finish_immediate(&self.surface);
        if let Some(ms) = self.lyric_wake.take() {
            unsafe {
                // Without the timer the line waits for the next repaint of the player.
                if SetTimer(self.hwnd, TIMER_MEDIA_LYRIC_ID, ms, None) == 0 {
                    glass_core::logging::log_msg(
                        glass_core::LogLevel::Warn,
                        "flyout",
                        "lyrics timer was not armed",
                    );
                }
            }
        }
    }

    /// Switches the theme in place, so the flyout shows the result instead of closing.
    fn toggle_theme_inline(&mut self) {
        let next_dark = !self.theme.dark_mode;
        // The flyout changes together with everything behind it.
        glass_gfx::theme_fade::cover_for_popup();
        self.theme.dark_mode = next_dark;
        self.theme.mode = Some(if next_dark {
            glass_core::ThemeMode::Dark
        } else {
            glass_core::ThemeMode::Light
        });
        self.tokens = DesignTokens::over_backdrop(&self.theme, self.tokens.backdrop);
        if let Some(ref bd) = self.backdrop {
            bd.set_dark_mode(self.tokens.dark);
        }
        self.pending_theme = Some(next_dark);
        self.render();
    }

    /// Right click on a paired device: its name becomes a text field.
    /// A rename whose row is gone would keep taking the keyboard without being visible.
    fn drop_hidden_bt_rename(&mut self) {
        let Some((address, _)) = self.bt_rename else {
            return;
        };
        let shown = matches!(
            &self.kind,
            FlyoutKind::Bluetooth { available: true, radio_on: true, devices, .. }
                if devices.iter().any(|d| d.address == address)
        );
        if !shown {
            self.bt_rename = None;
        }
    }

    fn begin_bt_rename(&mut self, x: f32, y: f32) -> bool {
        let FlyoutKind::Bluetooth {
            available: true,
            radio_on: true,
            ref devices,
            dev_scroll,
            ..
        } = self.kind
        else {
            return false;
        };
        let target = bt_visible_device_row_rects(self.width, devices, dev_scroll)
            .into_iter()
            .find(|(_, r)| rect_hit(*r, x, y))
            .and_then(|(idx, _)| devices.get(idx))
            .filter(|d| d.paired)
            .map(|d| (d.address, d.display_name()));
        let Some(target) = target else {
            return false;
        };
        self.bt_rename = Some(target);
        glass_gfx::request_text_focus(self.hwnd);
        self.render();
        true
    }

    fn handle_click(&mut self, x: f32, y: f32) {
        // A click while renaming only leaves the field: it must not connect or disconnect. A
        // click into the row being renamed keeps the field.
        if let Some((address, _)) = self.bt_rename {
            let inside = matches!(
                self.kind,
                FlyoutKind::Bluetooth { ref devices, dev_scroll, .. }
                    if bt_visible_device_row_rects(self.width, devices, dev_scroll)
                        .into_iter()
                        .any(|(i, r)| rect_hit(r, x, y)
                            && devices.get(i).is_some_and(|d| d.address == address))
            );
            if !inside {
                self.bt_rename = None;
                self.render();
            }
            return;
        }
        if self.show_back
            && matches!(
                self.kind,
                FlyoutKind::Sound { .. }
                    | FlyoutKind::Wifi { .. }
                    | FlyoutKind::Bluetooth { .. }
                    | FlyoutKind::Battery { .. }
                    | FlyoutKind::Projection { .. }
                    | FlyoutKind::Display { .. }
            )
            && rect_hit(self.back_btn_rect(), x, y)
        {
            self.outcome = FlyoutOutcome::BackToControlCenter;
            self.request_close();
            return;
        }
        let gear_r = self.header_gear_rect();
        let health_r = self.bat_health_btn_rect();
        let sl_opt = self.sound_layout();
        let flyout_width = self.width;
        let rtl = self.lang.is_rtl();
        let sys_default_lbl = self.lang.t("sound.system_default").to_string();
        let theme_clone = self.theme.clone();
        let dpi = self.dpi;
        let win_x_px = self.win_x_px;
        let win_y_px = self.win_y_px;
        let mut pending_route: Option<AppRoutePopoverRequest> = None;
        match &mut self.kind {
            FlyoutKind::Sound {
                volume,
                muted,
                devices,
                input_devices,
                spatial_options,
                app_sessions,
                app_scroll,
                routing_supported,
                ..
            } => {
                let Some(sl) = sl_opt else {
                    return;
                };
                // 0. Header Settings gear button
                if rect_hit(gear_r, x, y) {
                    WinXAction::SoundSettings.execute();
                    self.closed = true;
                    return;
                }
                // 1. Master Mute toggle button
                if rect_hit(sl.mute_btn, x, y) {
                    toggle_master_mute();
                    let (v, m) = get_master_volume().unwrap_or((*volume, !*muted));
                    *volume = v;
                    *muted = m;
                    self.render();
                    return;
                }
                // 2.5 Collapsible System Sounds / App Volume header toggle
                if rect_hit(sl.apps_chevron, x, y)
                    || (y >= sl.apps_header_y - 4.0 && y <= sl.apps_header_y + 22.0 && x >= 44.0)
                {
                    let next_collapsed = !SOUND_APPS_COLLAPSED.load(Ordering::Relaxed);
                    SOUND_APPS_COLLAPSED.store(next_collapsed, Ordering::Relaxed);
                    let next_layout = compute_sound_layout_ex(
                        self.width,
                        app_sessions.len(),
                        sl.has_sys_first,
                        spatial_options.len(),
                        devices.len(),
                        input_devices.len(),
                        next_collapsed,
                        SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed),
                    );
                    self.resize_height_dip(next_layout.total_h);
                    self.render();
                    return;
                }
                // 2.6 System Sounds icon click when sorted first -> mute/unmute System Sounds
                if sl.has_sys_first
                    && !app_sessions.is_empty()
                    && y >= sl.apps_header_y - 4.0
                    && y <= sl.apps_header_y + 22.0
                    && x <= 44.0
                {
                    let next_mute = !app_sessions[0].muted;
                    app_sessions[0].muted = next_mute;
                    set_app_audio_mute(&app_sessions[0].key, next_mute);
                    self.render();
                    return;
                }
                // 3. Per-app icon click (mute toggle) or per-app output route selector pill
                if !SOUND_APPS_COLLAPSED.load(Ordering::Relaxed)
                    && !app_sessions.is_empty()
                    && y >= sl.apps_start_y
                    && y < sl.apps_end_y
                {
                    for slot in 0..sl.visible_apps {
                        let idx = *app_scroll + slot;
                        if idx >= app_sessions.len() {
                            break;
                        }
                        if sl.has_sys_first && slot == 0 && *app_scroll == 0 {
                            continue;
                        }
                        if should_show_app_route_pill(
                            &app_sessions[idx],
                            devices.len(),
                            *routing_supported,
                        ) {
                            let pr = app_route_pill_rect(flyout_width, &sl, slot, rtl);
                            if rect_hit(pr, x, y) {
                                let cur = app_sessions[idx]
                                    .routed_device_id
                                    .as_deref()
                                    .filter(|id| !id.is_empty());
                                let mut entries = Vec::with_capacity(devices.len() + 2);
                                let mut entry_device_ids = Vec::with_capacity(devices.len() + 2);
                                entries.push(PopoverEntry::action(
                                    0,
                                    sys_default_lbl.to_string(),
                                    None,
                                    cur.is_none(),
                                    false,
                                ));
                                entry_device_ids.push(String::new());
                                entries.push(PopoverEntry::Separator);
                                entry_device_ids.push(String::new());
                                for dev in devices.iter() {
                                    let is_cur = cur
                                        .map(|id| id.eq_ignore_ascii_case(&dev.id))
                                        .unwrap_or(false);
                                    let entry_id = entry_device_ids.len();
                                    entries.push(PopoverEntry::action(
                                        entry_id,
                                        dev.name.as_str(),
                                        None,
                                        is_cur,
                                        false,
                                    ));
                                    entry_device_ids.push(dev.id.clone());
                                }
                                let scale = dpi / 96.0;
                                pending_route = Some(AppRoutePopoverRequest {
                                    session_idx: idx,
                                    app_key: app_sessions[idx].key.clone(),
                                    anchor_x_px: win_x_px
                                        + (((pr.left + pr.right) * 0.5) * scale).round() as i32,
                                    anchor_y_px: win_y_px + (pr.bottom * scale).round() as i32,
                                    theme: theme_clone,
                                    rtl,
                                    entries,
                                    entry_device_ids,
                                });
                                break;
                            }
                        }
                        let (icon_r, _) = Self::app_row_rects_for_width(flyout_width, &sl, slot);
                        if y >= icon_r.top - 6.0 && y <= icon_r.bottom + 8.0 && x <= 48.0 {
                            let next_mute = !app_sessions[idx].muted;
                            app_sessions[idx].muted = next_mute;
                            set_app_audio_mute(&app_sessions[idx].key, next_mute);
                            self.render();
                            return;
                        }
                    }
                    if let Some(req) = pending_route {
                        self.pending_route_popover = Some(req);
                        return;
                    }
                }
                // 4. Output device click -> switch active playback device asynchronously
                if y >= sl.devices_start_y && y < sl.devices_end_y {
                    let idx = ((y - sl.devices_start_y) / 32.0) as usize;
                    if let Some(dev) = devices.get(idx) {
                        let dev_id = dev.id.clone();
                        for (i, d) in devices.iter_mut().enumerate() {
                            d.is_default = i == idx;
                        }
                        let off_lbl = self.lang.t("sound.spatial_off").to_string();
                        let hwnd_raw = self.hwnd.0 as isize;
                        let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
                        submit_flyout_op(move || {
                            let _com = ComApartmentGuard::init_mta();
                            if set_default_audio_output_device(&dev_id) {
                                let snap = load_sound_snapshot(&off_lbl);
                                if let Ok(mut g) = SOUND_CACHED_SNAP.lock() {
                                    *g = Some(snap.clone());
                                }
                                push_async_update_gen(
                                    hwnd_raw,
                                    session_gen,
                                    FlyoutAsyncUpdate::Sound {
                                        open_settings: false,
                                        snap: Some(snap),
                                    },
                                );
                            } else {
                                push_async_update_gen(
                                    hwnd_raw,
                                    session_gen,
                                    FlyoutAsyncUpdate::Sound {
                                        open_settings: true,
                                        snap: None,
                                    },
                                );
                            }
                        });
                        self.render();
                    }
                    return;
                }
                // 5. Input device click -> switch active capture device asynchronously
                if y >= sl.input_start_y && y < sl.input_end_y {
                    let idx = ((y - sl.input_start_y) / 32.0) as usize;
                    if let Some(dev) = input_devices.get(idx) {
                        let dev_id = dev.id.clone();
                        for (i, d) in input_devices.iter_mut().enumerate() {
                            d.is_default = i == idx;
                        }
                        let off_lbl = self.lang.t("sound.spatial_off").to_string();
                        let hwnd_raw = self.hwnd.0 as isize;
                        let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
                        submit_flyout_op(move || {
                            let _com = ComApartmentGuard::init_mta();
                            if set_default_audio_input_device(&dev_id) {
                                let snap = load_sound_snapshot(&off_lbl);
                                if let Ok(mut g) = SOUND_CACHED_SNAP.lock() {
                                    *g = Some(snap.clone());
                                }
                                push_async_update_gen(
                                    hwnd_raw,
                                    session_gen,
                                    FlyoutAsyncUpdate::Sound {
                                        open_settings: false,
                                        snap: Some(snap),
                                    },
                                );
                            } else {
                                push_async_update_gen(
                                    hwnd_raw,
                                    session_gen,
                                    FlyoutAsyncUpdate::Sound {
                                        open_settings: true,
                                        snap: None,
                                    },
                                );
                            }
                        });
                        self.render();
                    }
                    return;
                }
                // 6. Spatial Audio collapse toggle & item selection
                if sl.has_spatial {
                    if rect_hit(sl.spatial_chevron, x, y)
                        || (y >= sl.spatial_header_y - 4.0 && y <= sl.spatial_header_y + 22.0)
                    {
                        let next_spatial_collapsed =
                            !SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed);
                        SOUND_SPATIAL_COLLAPSED.store(next_spatial_collapsed, Ordering::Relaxed);
                        let next_layout = compute_sound_layout_ex(
                            self.width,
                            app_sessions.len(),
                            sl.has_sys_first,
                            spatial_options.len(),
                            devices.len(),
                            input_devices.len(),
                            SOUND_APPS_COLLAPSED.load(Ordering::Relaxed),
                            next_spatial_collapsed,
                        );
                        self.resize_height_dip(next_layout.total_h);
                        self.render();
                        return;
                    }
                    if !SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed)
                        && y >= sl.spatial_start_y
                        && y < sl.spatial_end_y
                    {
                        let idx = ((y - sl.spatial_start_y) / 30.0) as usize;
                        if let Some(opt) = spatial_options.get(idx) {
                            let target_id = opt.id.clone();
                            for (i, o) in spatial_options.iter_mut().enumerate() {
                                o.is_active = i == idx;
                            }
                            let off_lbl = self.lang.t("sound.spatial_off").to_string();
                            let hwnd_raw = self.hwnd.0 as isize;
                            let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
                            submit_flyout_op(move || {
                                let _com = ComApartmentGuard::init_mta();
                                if set_spatial_audio_format(&target_id) {
                                    let snap = load_sound_snapshot(&off_lbl);
                                    if let Ok(mut g) = SOUND_CACHED_SNAP.lock() {
                                        *g = Some(snap.clone());
                                    }
                                    push_async_update_gen(
                                        hwnd_raw,
                                        session_gen,
                                        FlyoutAsyncUpdate::Sound {
                                            open_settings: false,
                                            snap: Some(snap),
                                        },
                                    );
                                } else {
                                    push_async_update_gen(
                                        hwnd_raw,
                                        session_gen,
                                        FlyoutAsyncUpdate::Sound {
                                            open_settings: true,
                                            snap: None,
                                        },
                                    );
                                }
                            });
                            self.render();
                        }
                    }
                }
            }
            FlyoutKind::KeyboardLayout { fg_hwnd, layouts } => {
                let count = layouts.len().min(6);
                let list_end = 12.0 + count as f32 * 32.0;
                if y >= 12.0 && y < list_end {
                    let idx = ((y - 12.0) / 32.0) as usize;
                    if let Some(entry) = layouts.get(idx) {
                        activate_keyboard_layout(*fg_hwnd, entry.hkl);
                    }
                    self.closed = true;
                    return;
                }
                let act_start = list_end + 12.0;
                if y >= act_start && y < act_start + 30.0 {
                    self.closed = true;
                    open_emoji_picker();
                } else if y >= act_start + 30.0 && y < act_start + 64.0 {
                    self.closed = true;
                    open_osk();
                } else if y >= act_start + 64.0 {
                    self.closed = true;
                    open_keyboard_settings();
                }
            }
            FlyoutKind::Media {
                sessions,
                selected,
                source_scroll,
                live_pos_secs,
                last_tick,
                vol_level,
                vol_muted,
                vol_app_key,
                vol_app_label,
                viz_enabled,
                lyrics_on,
                lyrics,
                ..
            } => {
                let viz_off = media_viz_offset(*viz_enabled, *lyrics_on);
                let has_multi = sessions.len() > 1;
                let top_off = if has_multi { 34.0_f32 } else { 0.0_f32 };

                if has_multi && (8.0..=36.0).contains(&y) {
                    let need_nav = sessions.len() > 3;
                    let vis_count = sessions.len().min(3);
                    let max_scroll = sessions.len().saturating_sub(vis_count);
                    let scroll_off = (*source_scroll).min(max_scroll);
                    let left_x = if need_nav { 38.0_f32 } else { 12.0_f32 };
                    let right_x = if need_nav {
                        self.width - 74.0
                    } else {
                        self.width - 12.0
                    };
                    let avail_w = (right_x - left_x).max(60.0);
                    let track_pad = 2.5_f32;
                    let seg_gap = 3.0_f32;
                    let inner_w = (avail_w - track_pad * 2.0).max(48.0);
                    let chip_w = (inner_w - (vis_count - 1) as f32 * seg_gap) / vis_count as f32;

                    if need_nav && (10.0..=36.0).contains(&x) {
                        *source_scroll = scroll_off.saturating_sub(1);
                        self.render();
                        return;
                    }
                    if need_nav && x >= right_x + 2.0 && x <= right_x + 28.0 {
                        *source_scroll = (scroll_off + 1).min(max_scroll);
                        self.render();
                        return;
                    }
                    for slot in 0..vis_count {
                        let cx0 = left_x + track_pad + slot as f32 * (chip_w + seg_gap);
                        if x >= cx0 && x <= cx0 + chip_w {
                            let idx = scroll_off + slot;
                            if let Some(s) = sessions.get(idx) {
                                *selected = idx;
                                *live_pos_secs = s.info.position_ms_now() as f32 / 1000.0;
                                *last_tick = Instant::now();
                                let (vl, vm, vk, vlbl) = resolve_media_volume_state(
                                    &s.info.source_app,
                                    &s.info.title,
                                    s.info.is_playing,
                                );
                                *vol_level = vl;
                                *vol_muted = vm;
                                *vol_app_key = vk;
                                *vol_app_label = vlbl;
                                self.sync_media_viz_runtime();
                                self.render();
                            }
                            return;
                        }
                    }
                }

                let sel_idx = (*selected).min(sessions.len().saturating_sub(1));
                let art_top = 16.0 + top_off;

                if lyrics.enabled && media_page_dots_hit(self.width, art_top, x, y) {
                    self.turn_lyrics_page();
                    return;
                }

                // Click Source App pill, Artwork, or Track Title -> switch straight to that exact window!
                if y >= art_top && y <= art_top + 60.0 && x >= 14.0 && x <= self.width - 14.0 {
                    if let Some(sess) = sessions.get(sel_idx) {
                        let src = sess.info.source_app.clone();
                        let title = sess.info.title.clone();
                        self.closed = true;
                        let _ = focus_media_source_window(&src, &title);
                    }
                    return;
                }

                // Per-app / per-stream volume mute toggle button (never mutes Master System Volume)
                let vol_cy = art_top + 158.0 + viz_off;
                if (y - vol_cy).abs() <= 14.0 && (14.0..=42.0).contains(&x) {
                    if vol_app_key.is_none() {
                        if let Some(s) = sessions.get(sel_idx) {
                            let (vl, vm, vk, vlbl) = resolve_media_volume_state(
                                &s.info.source_app,
                                &s.info.title,
                                s.info.is_playing,
                            );
                            if vk.is_some() {
                                *vol_level = vl;
                                *vol_muted = vm;
                                *vol_app_key = vk;
                                *vol_app_label = vlbl;
                            }
                        }
                    }
                    if let Some(ref key) = vol_app_key {
                        let next_mute = !*vol_muted;
                        *vol_muted = next_mute;
                        set_app_audio_mute(key, next_mute);
                    }
                    self.render();
                    return;
                }

                // Transport controls (Shuffle / Prev / Play-Pause / Next / Repeat)
                let mt = media_transport_layout(self.width, art_top, viz_off);
                let (
                    src_app,
                    shuffle_sup,
                    repeat_sup,
                    prev_en,
                    play_en,
                    next_en,
                    cur_shuffle,
                    cur_repeat,
                ) = sessions
                    .get(sel_idx)
                    .map(|s| {
                        (
                            s.info.source_app.clone(),
                            s.info.shuffle_supported,
                            s.info.repeat_supported,
                            s.info.prev_enabled,
                            s.info.play_pause_enabled,
                            s.info.next_enabled,
                            s.info.is_shuffle,
                            s.info.repeat_mode,
                        )
                    })
                    .unwrap_or_default();
                let hwnd_raw = self.hwnd.0 as isize;
                if let Some(hit_btn) = mt.hit_test(x, y, shuffle_sup, repeat_sup) {
                    match hit_btn {
                        7 => {
                            let target = !cur_shuffle;
                            let mut synced_info = None;
                            if let Some(s) = sessions.get_mut(sel_idx) {
                                s.info.is_shuffle = target;
                                synced_info = Some(s.info.clone());
                            }
                            if let Some(info) = synced_info {
                                glass_powertools::glass_island_update_media_info(Some(info), false);
                            }
                            control_media_session_async_notify(
                                &src_app,
                                MediaControlCmd::SetShuffle(target),
                                Some(Box::new(move |_ok| {
                                    poke_active_media_session_monitor();
                                    spawn_media_flyout_poll(HWND(hwnd_raw as *mut _));
                                })),
                            );
                            self.render();
                        }
                        1 if prev_en => {
                            control_media_session_async(&src_app, MediaControlCmd::Previous);
                            *live_pos_secs = 0.0;
                            *last_tick = Instant::now();
                            spawn_media_flyout_poll(self.hwnd);
                            self.render();
                        }
                        2 if play_en => {
                            control_media_session_async(&src_app, MediaControlCmd::TogglePlayPause);
                            if let Some(s) = sessions.get_mut(sel_idx) {
                                s.info.is_playing = !s.info.is_playing;
                            }
                            *last_tick = Instant::now();
                            self.sync_media_viz_runtime();
                            self.render();
                        }
                        3 if next_en => {
                            control_media_session_async(&src_app, MediaControlCmd::Next);
                            *live_pos_secs = 0.0;
                            *last_tick = Instant::now();
                            spawn_media_flyout_poll(self.hwnd);
                            self.render();
                        }
                        8 => {
                            let next_mode = match cur_repeat {
                                MediaRepeatMode::None => MediaRepeatMode::List,
                                MediaRepeatMode::List => MediaRepeatMode::Track,
                                MediaRepeatMode::Track => MediaRepeatMode::None,
                            };
                            let mut synced_info = None;
                            if let Some(s) = sessions.get_mut(sel_idx) {
                                s.info.repeat_mode = next_mode;
                                synced_info = Some(s.info.clone());
                            }
                            if let Some(info) = synced_info {
                                glass_powertools::glass_island_update_media_info(Some(info), false);
                            }
                            control_media_session_async_notify(
                                &src_app,
                                MediaControlCmd::SetRepeat(next_mode),
                                Some(Box::new(move |_ok| {
                                    poke_active_media_session_monitor();
                                    spawn_media_flyout_poll(HWND(hwnd_raw as *mut _));
                                })),
                            );
                            self.render();
                        }
                        _ => {}
                    }
                }
            }
            FlyoutKind::SystemTray {
                icons,
                hidden_apps,
                cols,
                ..
            } => {
                // Only handle hidden windows section if any exist (tray grid icons dispatch directly in wnd_proc!)
                if !hidden_apps.is_empty() {
                    let hdr_y = tray_grid_bottom_y(*cols, icons.len()) + 10.0;
                    if y >= hdr_y - 2.0 && y <= hdr_y + 20.0 && x >= self.width - 76.0 {
                        restore_all_hidden_tray_windows();
                        self.outcome = FlyoutOutcome::HiddenShelfChanged;
                        self.closed = true;
                        return;
                    }
                    let hidden_start = hdr_y + 22.0;
                    let hidden_vis = hidden_apps.len().min(HIDDEN_ROWS_MAX);
                    let hidden_end = hidden_start + hidden_vis as f32 * 34.0;
                    if y >= hidden_start && y < hidden_end {
                        let idx = ((y - hidden_start) / 34.0) as usize;
                        if let Some(app) = hidden_apps.get(idx) {
                            restore_window_from_tray(app.hwnd);
                            self.outcome = FlyoutOutcome::HiddenShelfChanged;
                            self.closed = true;
                        }
                    }
                }
            }
            FlyoutKind::Wifi {
                status,
                net_scroll,
                status_note,
                scanning,
                loading: _,
                switch_anim: _,
                spin_angle,
                password_target,
                password_buf,
                password_masked,
                connecting_ssid,
                error_msg,
            } => {
                let wl =
                    compute_wifi_layout_ex(status, password_target.is_some(), error_msg.is_some());
                if rect_hit(gear_r, x, y) {
                    WinXAction::WifiSettings.execute();
                    self.closed = true;
                    return;
                }
                if status.has_wifi_adapter
                    && (10.0..=38.0).contains(&y)
                    && x >= gear_r.left - 52.0
                    && x < gear_r.left - 4.0
                {
                    let next_on = !status.radio_on;
                    status.radio_on = next_on;
                    if !next_on {
                        self.scan_cancel.store(true, Ordering::Release);
                        status.connected = false;
                        status.ssid.clear();
                        status.bssid.clear();
                        status.wifi_ipv4.clear();
                        status.networks.clear();
                        *scanning = false;
                        *password_target = None;
                        zeroize_string(password_buf);
                        *connecting_ssid = None;
                        *error_msg = None;
                    } else {
                        self.scan_cancel.store(false, Ordering::Release);
                        *scanning = !status.location_restricted;
                        *spin_angle = 0.0;
                    }
                    self.animating = true;
                    *net_scroll = 0;
                    status_note.clear();
                    let next_wl = compute_wifi_layout_ex(
                        status,
                        password_target.is_some(),
                        error_msg.is_some(),
                    );
                    self.resize_height_dip(next_wl.total_h);
                    self.render();
                    let hwnd_raw = self.hwnd.0 as isize;
                    let gen = self.session_gen;
                    let cancel = self.scan_cancel.clone();
                    std::thread::spawn(move || {
                        let ok = set_wifi_radio_enabled(next_on);
                        let fresh = if ok && next_on {
                            let (st, outcome) = scan_wifi_on_demand(3200, &cancel);
                            let mut st = st;
                            if outcome == WifiScanOutcome::AccessDenied {
                                st.location_restricted = true;
                            }
                            st
                        } else {
                            get_wifi_status()
                        };
                        if ok {
                            if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
                                *g = Some(fresh.clone());
                            }
                        }
                        push_async_update_gen(
                            hwnd_raw,
                            gen,
                            FlyoutAsyncUpdate::Wifi {
                                open_settings: !ok,
                                status: fresh,
                            },
                        );
                    });
                    return;
                }
                if let Some(wy) = wl.wifi_conn_y {
                    if status.connected
                        && y >= wy + 22.0
                        && y <= wy + WIFI_LINK_ROW_H
                        && x >= 48.0
                        && x < wifi_forget_pill_rect(self.width, wy).left
                    {
                        let ip = if !status.wifi_ipv4.is_empty() {
                            status.wifi_ipv4.as_str()
                        } else {
                            status.ipv4.as_str()
                        };
                        if !ip.is_empty() && copy_text_to_clipboard(ip) {
                            *status_note = self.lang.t("about.copied").to_string();
                            self.render();
                        }
                        return;
                    }
                    if status.connected && !status.ssid.is_empty() {
                        let disc_r = wifi_disconnect_pill_rect(self.width, wy);
                        let forg_r = wifi_forget_pill_rect(self.width, wy);
                        let is_forget = rect_hit(forg_r, x, y);
                        let is_disc = rect_hit(disc_r, x, y);
                        if is_forget || is_disc {
                            let cur_ssid = status.ssid.clone();
                            *scanning = true;
                            *spin_angle = 0.0;
                            self.animating = true;
                            status_note.clear();
                            *error_msg = None;
                            self.render();
                            let hwnd_raw = self.hwnd.0 as isize;
                            let gen = self.session_gen;
                            std::thread::spawn(move || {
                                if is_forget {
                                    let _ = forget_wifi_network(&cur_ssid);
                                } else {
                                    let _ = disconnect_wifi_network();
                                }
                                let fresh = get_wifi_status();
                                if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
                                    *g = Some(fresh.clone());
                                }
                                push_async_update_gen(
                                    hwnd_raw,
                                    gen,
                                    FlyoutAsyncUpdate::Wifi {
                                        open_settings: false,
                                        status: fresh,
                                    },
                                );
                            });
                            return;
                        }
                    }
                }
                if let Some(py) = wl.pwd_box_y {
                    if y >= py && y <= py + 90.0 {
                        let [_, eye, connect, cancel] = wifi_password_rects(self.width, py);
                        if rect_hit(eye, x, y) {
                            *password_masked = !*password_masked;
                            self.render();
                            return;
                        }
                        let do_connect = rect_hit(connect, x, y);
                        if do_connect || rect_hit(cancel, x, y) {
                            if do_connect {
                                if let Some((target_ssid, target_sec)) = password_target.clone() {
                                    if !password_buf.is_empty() && connecting_ssid.is_none() {
                                        let mut pass = std::mem::take(password_buf);
                                        *connecting_ssid =
                                            Some(self.lang.t("wifi.connecting").to_string());
                                        *error_msg = None;
                                        *scanning = true;
                                        *spin_angle = 0.0;
                                        self.animating = true;
                                        self.render();
                                        let hwnd_raw = self.hwnd.0 as isize;
                                        let gen = self.session_gen;
                                        std::thread::spawn(move || {
                                            let res = connect_wifi_with_password(
                                                &target_ssid,
                                                &mut pass,
                                                &target_sec,
                                            );
                                            zeroize_string(&mut pass);
                                            let fresh = get_wifi_status();
                                            if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
                                                *g = Some(fresh.clone());
                                            }
                                            push_async_update_gen(
                                                hwnd_raw,
                                                gen,
                                                FlyoutAsyncUpdate::WifiConnectResult {
                                                    err: res.err(),
                                                    status: fresh,
                                                },
                                            );
                                        });
                                    }
                                }
                            } else {
                                *password_target = None;
                                zeroize_string(password_buf);
                                *error_msg = None;
                                let next_wl = compute_wifi_layout_ex(status, false, false);
                                self.resize_height_dip(next_wl.total_h);
                                self.render();
                            }
                        }
                        return;
                    }
                }
                if wl.show_other_section
                    && status.radio_on
                    && !status.location_restricted
                    && x >= self.width - 42.0
                    && y >= wl.other_hdr_y - 4.0
                    && y <= wl.other_hdr_y + 24.0
                {
                    if !*scanning {
                        self.scan_cancel.store(false, Ordering::Release);
                        *scanning = true;
                        *spin_angle = 0.0;
                        self.animating = true;
                        spawn_wifi_refresh(self.hwnd, self.session_gen, self.scan_cancel.clone());
                        self.render();
                    }
                    return;
                }
                if wl.show_other_section && status.radio_on && status.location_restricted {
                    let cta_r = wifi_location_cta_rect(self.width, wl.location_y);
                    if rect_hit(cta_r, x, y) {
                        open_location_privacy_settings();
                        self.closed = true;
                        return;
                    }
                }
                let other_nets: Vec<WifiNetwork> =
                    wifi_other_networks(status).into_iter().cloned().collect();
                if wl.show_other_section
                    && status.radio_on
                    && !status.location_restricted
                    && other_nets.is_empty()
                    && y >= wl.other_list_y
                    && y <= wl.other_list_y + 34.0
                {
                    glass_win_shell::launch_app("ms-availablenetworks:", "");
                    self.closed = true;
                    return;
                }
                if wl.show_other_section
                    && status.radio_on
                    && y >= wl.other_list_y
                    && y < self.height - 4.0
                    && !other_nets.is_empty()
                {
                    let slot = ((y - wl.other_list_y) / 34.0) as usize;
                    let idx = *net_scroll + slot;
                    if slot < wl.visible_other && idx < other_nets.len() {
                        let net = other_nets[idx].clone();
                        let ssid = net.ssid.clone();
                        let saved = net.saved;
                        if saved || !net.secured {
                            *password_target = None;
                            zeroize_string(password_buf);
                            *error_msg = None;
                            *status_note =
                                format!("{} {}…", self.lang.t("wifi.connecting_to"), net.ssid);
                            *scanning = true;
                            *spin_angle = 0.0;
                            self.animating = true;
                            let next_wl = compute_wifi_layout_ex(status, false, false);
                            self.resize_height_dip(next_wl.total_h);
                            self.render();
                            let hwnd_raw = self.hwnd.0 as isize;
                            let gen = self.session_gen;
                            std::thread::spawn(move || {
                                let res = if saved {
                                    if connect_wifi_network(&ssid, true) {
                                        std::thread::sleep(std::time::Duration::from_millis(400));
                                        Ok(())
                                    } else {
                                        Err(WifiConnectError::Failed(1))
                                    }
                                } else {
                                    let mut empty = String::new();
                                    connect_wifi_with_password(&ssid, &mut empty, "Open")
                                };
                                let fresh = get_wifi_status();
                                if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
                                    *g = Some(fresh.clone());
                                }
                                push_async_update_gen(
                                    hwnd_raw,
                                    gen,
                                    FlyoutAsyncUpdate::WifiConnectResult {
                                        err: res.err(),
                                        status: fresh,
                                    },
                                );
                            });
                        } else {
                            *password_target = Some((net.ssid.clone(), net.security_type.clone()));
                            zeroize_string(password_buf);
                            *password_masked = true;
                            *error_msg = None;
                            glass_gfx::request_text_focus(self.hwnd);
                            let next_wl = compute_wifi_layout_ex(status, true, false);
                            self.resize_height_dip(next_wl.total_h);
                            self.render();
                        }
                    }
                }
            }
            FlyoutKind::Bluetooth {
                available,
                radio_on,
                toggling,
                loading,
                scanning,
                switch_anim: _,
                spin_angle,
                dev_scroll,
                devices,
                busy_addr,
                status_note,
            } => {
                if rect_hit(gear_r, x, y) {
                    WinXAction::BluetoothSettings.execute();
                    self.closed = true;
                } else if *available
                    && *radio_on
                    && (11.0..=37.0).contains(&y)
                    && x >= gear_r.left - 83.0
                    && x < gear_r.left - 55.0
                {
                    if !*scanning && !*loading && !*toggling {
                        self.scan_cancel.store(false, Ordering::Release);
                        *scanning = true;
                        *spin_angle = 0.0;
                        status_note.clear();
                        self.animating = true;
                        spawn_bt_refresh(
                            self.hwnd,
                            self.session_gen,
                            self.scan_cancel.clone(),
                            true,
                        );
                        self.render();
                    }
                } else if (10.0..=38.0).contains(&y)
                    && x >= gear_r.left - 52.0
                    && x < gear_r.left - 4.0
                {
                    if *available && !*toggling {
                        let next_on = !*radio_on;
                        *radio_on = next_on;
                        *toggling = true;
                        *spin_angle = 0.0;
                        *dev_scroll = 0;
                        if !next_on {
                            self.scan_cancel.store(true, Ordering::Release);
                            *scanning = false;
                            devices.clear();
                        } else {
                            self.scan_cancel.store(false, Ordering::Release);
                            *scanning = true;
                        }
                        status_note.clear();
                        let next_h =
                            compute_bt_height_sections(*available, *radio_on, *loading, devices);
                        self.resize_height_dip(next_h);
                        self.animating = true;
                        spawn_bt_toggle(
                            self.hwnd,
                            self.session_gen,
                            self.scan_cancel.clone(),
                            next_on,
                        );
                        self.render();
                    } else if !*available && !*loading {
                        WinXAction::BluetoothSettings.execute();
                        self.closed = true;
                    }
                } else if *available && *radio_on && !devices.is_empty() {
                    let hit_idx = bt_visible_device_row_rects(self.width, devices, *dev_scroll)
                        .into_iter()
                        .find(|(_, r)| rect_hit(*r, x, y))
                        .map(|(idx, _)| idx);
                    if let Some(idx) = hit_idx {
                        if let Some(dev) = devices.get(idx).cloned() {
                            if !dev.paired {
                                WinXAction::BluetoothSettings.execute();
                                self.closed = true;
                            } else if busy_addr.is_none() {
                                let connect_target = dev.state != BtConnectionState::Connected;
                                *busy_addr = Some(dev.address);
                                *spin_angle = 0.0;
                                status_note.clear();
                                self.animating = true;
                                self.render();
                                let hwnd_raw = self.hwnd.0 as isize;
                                let gen = self.session_gen;
                                let cancel = self.scan_cancel.clone();
                                let addr = dev.address;
                                std::thread::spawn(move || {
                                    let ok = request_bluetooth_device_connect(addr, connect_target);
                                    let fresh = list_bluetooth_devices_cancelable(false, &cancel);
                                    push_async_update_gen(
                                        hwnd_raw,
                                        gen,
                                        FlyoutAsyncUpdate::BtConnectResult { ok, devices: fresh },
                                    );
                                });
                            }
                        }
                    }
                } else if !*available && y >= 52.0 && y < self.height - 6.0 {
                    WinXAction::BluetoothSettings.execute();
                    self.closed = true;
                }
            }
            FlyoutKind::Microphone {
                volume,
                muted,
                devices,
                ..
            } => {
                if (6.0..=40.0).contains(&y) && x >= self.width - 52.0 {
                    toggle_master_mic_mute();
                    let (v, m) = get_master_mic_volume().unwrap_or((*volume, !*muted));
                    *volume = v;
                    *muted = m;
                    self.render();
                } else if y >= self.height - 40.0 {
                    WinXAction::SoundSettings.execute();
                    self.closed = true;
                } else if y >= 126.0 && y < self.height - 42.0 && !devices.is_empty() {
                    let idx = ((y - 126.0) / 34.0) as usize;
                    if let Some(dev) = devices.get(idx) {
                        let id = dev.id.clone();
                        for (i, d) in devices.iter_mut().enumerate() {
                            d.is_default = i == idx;
                        }
                        self.render();
                        let hwnd_raw = self.hwnd.0 as isize;
                        let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
                        submit_flyout_op(move || {
                            let _com = ComApartmentGuard::init_mta();
                            if set_default_audio_input_device(&id) {
                                let (v, m) = get_master_mic_volume().unwrap_or((1.0, false));
                                let devs = list_audio_input_devices();
                                if let Ok(mut g) = MIC_CACHED_SNAP.lock() {
                                    *g = Some((v, m, devs.clone()));
                                }
                                push_async_update_gen(
                                    hwnd_raw,
                                    session_gen,
                                    FlyoutAsyncUpdate::Microphone {
                                        open_settings: false,
                                        volume: v,
                                        muted: m,
                                        devices: devs,
                                    },
                                );
                            } else {
                                push_async_update_gen(
                                    hwnd_raw,
                                    session_gen,
                                    FlyoutAsyncUpdate::Microphone {
                                        open_settings: true,
                                        volume: 1.0,
                                        muted: false,
                                        devices: Vec::new(),
                                    },
                                );
                            }
                        });
                    }
                }
            }
            FlyoutKind::Projection { current } => {
                if rect_hit(gear_r, x, y) {
                    WinXAction::DisplaySettings.execute();
                    self.closed = true;
                } else if (48.0..=204.0).contains(&y) {
                    let idx = ((y - 48.0) / 38.0) as usize;
                    let target = match idx {
                        0 => Some(DisplayTopology::Internal),
                        1 => Some(DisplayTopology::Clone),
                        2 => Some(DisplayTopology::Extend),
                        3 => Some(DisplayTopology::External),
                        _ => None,
                    };
                    if let Some(topo) = target {
                        if set_display_topology(topo) {
                            *current = topo;
                            self.render();
                        } else {
                            WinXAction::DisplaySettings.execute();
                            self.closed = true;
                        }
                    }
                }
            }
            FlyoutKind::Display {
                displays,
                link_all,
                night_light,
                last_nl_write,
                hdr_supported,
                hdr_enabled,
                topology,
                ..
            } => {
                let dl = compute_display_layout_ex(
                    *hdr_supported,
                    displays.len(),
                    warmth_slider_shown(),
                );
                if rect_hit(gear_r, x, y) {
                    WinXAction::DisplaySettings.execute();
                    self.closed = true;
                } else if dl
                    .link_all_y
                    .map(|ly| rect_hit(display_link_all_rect(self.width, ly), x, y))
                    .unwrap_or(false)
                {
                    *link_all = !*link_all;
                    self.render();
                } else if y >= dl.rows_start_y && y < dl.rows_start_y + 34.0 {
                    self.toggle_theme_inline();
                } else if y >= dl.rows_start_y + 34.0 && y < dl.rows_start_y + 68.0 {
                    let switched = if glass_win_shell::package::is_packaged() {
                        None
                    } else {
                        toggle_night_light()
                    };
                    if let Some(next_nl) = switched {
                        *night_light = next_nl;
                        *last_nl_write = Instant::now();
                        self.render();
                    } else {
                        open_night_light();
                        self.closed = true;
                    }
                } else if dl.hdr_y.map(|hy| y >= hy && y < hy + 34.0).unwrap_or(false) {
                    if set_primary_hdr_enabled(!*hdr_enabled) {
                        *hdr_enabled = !*hdr_enabled;
                        self.render();
                    } else {
                        open_hdr_settings();
                        self.closed = true;
                    }
                } else if y >= dl.proj_y && y <= dl.proj_y + 34.0 {
                    let modes = [
                        DisplayTopology::Internal,
                        DisplayTopology::Clone,
                        DisplayTopology::Extend,
                        DisplayTopology::External,
                    ];
                    let btn_w = 34.0_f32;
                    let btn_gap = 6.0_f32;
                    let start_px = self.width - 16.0 - (4.0 * btn_w + 3.0 * btn_gap);
                    for (idx, topo) in modes.into_iter().enumerate() {
                        let bl = start_px + idx as f32 * (btn_w + btn_gap);
                        if x >= bl && x <= bl + btn_w && set_display_topology(topo) {
                            *topology = topo;
                            self.render();
                            break;
                        }
                    }
                }
            }
            FlyoutKind::Battery {
                details,
                plans,
                health_pct,
                energy_saver,
                awake,
                ..
            } => {
                let bl = compute_battery_layout(details.present, plans.len());
                if rect_hit(gear_r, x, y) {
                    self.outcome = FlyoutOutcome::OpenBatterySettings;
                    self.closed = true;
                } else if details.present && rect_hit(health_r, x, y) {
                    self.closed = true;
                    std::thread::spawn(|| {
                        if generate_and_open_battery_report().is_none() {
                            open_battery_settings();
                        }
                    });
                } else if y >= bl.plans_start_y && y < bl.plans_end_y {
                    let row_idx_opt = if bl.segmented_plans {
                        battery_segmented_plan_hit(
                            self.width,
                            bl.plans_start_y,
                            bl.visible_plans,
                            x,
                            y,
                        )
                    } else {
                        Some(((y - bl.plans_start_y) / bl.plan_row_h) as usize)
                    };
                    let Some(row_idx) = row_idx_opt else {
                        return;
                    };
                    if !plans.is_empty() {
                        if let Some(guid) = plans.get(row_idx).map(|p| p.guid.clone()) {
                            for (i, p) in plans.iter_mut().enumerate() {
                                p.is_active = i == row_idx;
                            }
                            let cached_hp = *health_pct;
                            let hwnd_raw = self.hwnd.0 as isize;
                            self.render();
                            let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
                            submit_flyout_op(move || {
                                let _ = set_active_power_plan(&guid);
                                let fresh_details = get_battery_details();
                                let fresh_plans = list_power_plans();
                                let hp = cached_hp.or_else(get_battery_health_percent_blocking);
                                let es = fresh_details.battery_saver
                                    || fresh_details.power_mode == PowerMode::PowerSaver
                                    || is_energy_saver_effective();
                                if let Ok(mut g) = BATTERY_CACHED_SNAP.lock() {
                                    *g = Some((fresh_details.clone(), fresh_plans.clone(), hp, es));
                                }
                                push_async_update_gen(
                                    hwnd_raw,
                                    session_gen,
                                    FlyoutAsyncUpdate::Battery {
                                        details: fresh_details,
                                        plans: fresh_plans,
                                        health_pct: hp,
                                        energy_saver: es,
                                    },
                                );
                            });
                        }
                    } else {
                        let mode = match row_idx {
                            0 => Some(PowerMode::PowerSaver),
                            1 => Some(PowerMode::Balanced),
                            2 => Some(PowerMode::HighPerformance),
                            _ => None,
                        };
                        if let Some(m) = mode {
                            set_power_mode(m);
                            details.power_mode = m;
                            *energy_saver = m == PowerMode::PowerSaver || details.battery_saver;
                            self.render();
                        }
                    }
                } else if bl
                    .saver_y
                    .map(|sy| y >= sy && y < sy + 34.0)
                    .unwrap_or(false)
                {
                    let next_es = !*energy_saver;
                    *energy_saver = next_es;
                    details.battery_saver = next_es;
                    let cached_hp = *health_pct;
                    let hwnd_raw = self.hwnd.0 as isize;
                    self.render();
                    let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
                    submit_flyout_op(move || {
                        let outcome = toggle_energy_saver_detailed(next_es);
                        if let Ok(mut g) = PENDING_BAT_ES_OUTCOME.lock() {
                            *g = Some(outcome);
                        }
                        let fresh_details = get_battery_details();
                        let fresh_plans = list_power_plans();
                        let hp = cached_hp.or_else(get_battery_health_percent_blocking);
                        let es = match outcome {
                            EnergySaverToggleOutcome::Enabled => true,
                            EnergySaverToggleOutcome::Disabled => false,
                            _ => {
                                fresh_details.battery_saver
                                    || fresh_details.power_mode == PowerMode::PowerSaver
                                    || is_energy_saver_effective()
                            }
                        };
                        if let Ok(mut g) = BATTERY_CACHED_SNAP.lock() {
                            *g = Some((fresh_details.clone(), fresh_plans.clone(), hp, es));
                        }
                        push_async_update_gen(
                            hwnd_raw,
                            session_gen,
                            FlyoutAsyncUpdate::Battery {
                                details: fresh_details,
                                plans: fresh_plans,
                                health_pct: hp,
                                energy_saver: es,
                            },
                        );
                    });
                } else if y >= bl.awake_y && y < bl.awake_y + 34.0 {
                    *awake = !*awake;
                    set_awake_enabled(*awake);
                    self.outcome = FlyoutOutcome::ToggleAwake;
                    self.render();
                }
            }
            FlyoutKind::Calendar {
                today_year,
                today_month,
                today_day,
                view_year,
                view_month,
                selected_date,
                bridge_disabled,
                notifications,
                expanded_app,
                notif_scroll,
                ..
            } => {
                let rtl = self.lang.is_rtl();
                let sep = cal_sep_y(*view_year, *view_month);
                let hdr_top = sep + 10.0;
                let has_notifs = !notifications.is_empty();
                let mut resized_to: Option<f32> = None;

                let (dnd_r, clear_r) = if rtl {
                    let cr = D2D_RECT_F {
                        left: 14.0,
                        top: hdr_top + 1.0,
                        right: 106.0,
                        bottom: hdr_top + 23.0,
                    };
                    let dr = D2D_RECT_F {
                        left: 112.0,
                        top: hdr_top,
                        right: 136.0,
                        bottom: hdr_top + 24.0,
                    };
                    (dr, cr)
                } else {
                    let cr = D2D_RECT_F {
                        left: self.width - 106.0,
                        top: hdr_top + 1.0,
                        right: self.width - 14.0,
                        bottom: hdr_top + 23.0,
                    };
                    let dr = D2D_RECT_F {
                        left: self.width - 136.0,
                        top: hdr_top,
                        right: self.width - 112.0,
                        bottom: hdr_top + 24.0,
                    };
                    (dr, cr)
                };

                if rect_hit(dnd_r, x, y) {
                    open_focus_assist();
                    self.closed = true;
                    return;
                }
                if rect_hit(clear_r, x, y) {
                    request_clear_all_bridged_notifications();
                    notifications.clear();
                    *expanded_app = None;
                    *notif_scroll = 0;
                    resized_to = Some(cal_total_height(
                        *view_year,
                        *view_month,
                        notifications,
                        expanded_app.as_deref(),
                        *notif_scroll,
                    ));
                } else if !has_notifs && y >= self.height - 46.0 {
                    if *bridge_disabled {
                        self.outcome = FlyoutOutcome::OpenNotificationSettings;
                        self.request_close();
                    } else {
                        open_windows_notification_center();
                        self.closed = true;
                    }
                    return;
                } else if (8.0..=44.0).contains(&y) {
                    let (today_btn, prev_r, next_r) = if rtl {
                        (
                            D2D_RECT_F {
                                left: 72.0,
                                top: 12.0,
                                right: 124.0,
                                bottom: 40.0,
                            },
                            D2D_RECT_F {
                                left: 40.0,
                                top: 12.0,
                                right: 68.0,
                                bottom: 40.0,
                            },
                            D2D_RECT_F {
                                left: 12.0,
                                top: 12.0,
                                right: 38.0,
                                bottom: 40.0,
                            },
                        )
                    } else {
                        (
                            D2D_RECT_F {
                                left: self.width - 124.0,
                                top: 12.0,
                                right: self.width - 70.0,
                                bottom: 40.0,
                            },
                            D2D_RECT_F {
                                left: self.width - 68.0,
                                top: 12.0,
                                right: self.width - 40.0,
                                bottom: 40.0,
                            },
                            D2D_RECT_F {
                                left: self.width - 38.0,
                                top: 12.0,
                                right: self.width - 12.0,
                                bottom: 40.0,
                            },
                        )
                    };
                    if rect_hit(today_btn, x, y) {
                        *view_year = *today_year;
                        *view_month = *today_month;
                        *selected_date = Some((*today_year, *today_month, *today_day));
                    } else if rect_hit(prev_r, x, y) {
                        if *view_month == 1 {
                            *view_month = 12;
                            *view_year -= 1;
                        } else {
                            *view_month -= 1;
                        }
                    } else if rect_hit(next_r, x, y) {
                        if *view_month == 12 {
                            *view_month = 1;
                            *view_year += 1;
                        } else {
                            *view_month += 1;
                        }
                    }
                    resized_to = Some(cal_total_height(
                        *view_year,
                        *view_month,
                        notifications,
                        expanded_app.as_deref(),
                        *notif_scroll,
                    ));
                } else if y >= CAL_GRID_TOP_DIP && y < sep && x >= 14.0 && x <= self.width - 14.0 {
                    let cell_w = (self.width - 28.0) / 7.0;
                    let raw_col = ((x - 14.0) / cell_w) as u32;
                    let col = if rtl {
                        6u32.saturating_sub(raw_col.min(6))
                    } else {
                        raw_col.min(6)
                    };
                    let row = ((y - CAL_GRID_TOP_DIP) / CAL_CELL_H_DIP) as u32;
                    let (first_col, days) = region_month_layout(*view_year, *view_month);
                    let idx = row * 7 + col;
                    if idx >= first_col && idx < first_col + days {
                        let d = idx - first_col + 1;
                        *selected_date = Some((*view_year, *view_month, d));
                        self.render();
                    }
                    return;
                } else if has_notifs && y >= sep + 42.0 {
                    let groups = group_notifications_by_app(notifications);
                    let mut gy = sep + 42.0;
                    let mut dismiss_id: Option<u32> = None;
                    let mut toggle_app: Option<String> = None;
                    let mut open_app: Option<(String, String, String, String, Option<String>)> =
                        None;
                    for (drawn, g) in groups.iter().skip(*notif_scroll).enumerate() {
                        if drawn >= CAL_MAX_VISIBLE_GROUPS {
                            break;
                        }
                        let is_exp = expanded_app
                            .as_deref()
                            .map(|n| n.eq_ignore_ascii_case(&g.app_name))
                            .unwrap_or(false);
                        let card_count = if is_exp && g.items.len() > 1 {
                            g.items.len().min(3)
                        } else {
                            1
                        };
                        for ci in 0..card_count {
                            let Some(item) = g.items.get(ci) else {
                                break;
                            };
                            let card_r = D2D_RECT_F {
                                left: 14.0,
                                top: gy,
                                right: self.width - 14.0,
                                bottom: gy + CAL_NOTIF_CARD_H_DIP,
                            };
                            if rect_hit(card_r, x, y) {
                                let cx = if rtl {
                                    card_r.left + 18.0
                                } else {
                                    card_r.right - 18.0
                                };
                                let cy = card_r.top + 18.0;
                                if (x - cx).powi(2) + (y - cy).powi(2) <= 13.0_f32.powi(2) {
                                    dismiss_id = Some(item.id);
                                } else if g.items.len() > 1 && ci == 0 {
                                    toggle_app = Some(g.app_name.clone());
                                } else {
                                    open_app = Some((
                                        item.app_name.clone(),
                                        item.aumid.clone(),
                                        item.title.clone(),
                                        item.body.clone(),
                                        item.launch_arg.clone(),
                                    ));
                                }
                                break;
                            }
                            gy += CAL_NOTIF_CARD_H_DIP + if is_exp { 6.0 } else { 0.0 };
                        }
                        if dismiss_id.is_some() || toggle_app.is_some() || open_app.is_some() {
                            break;
                        }
                        if !is_exp {
                            gy += if g.items.len() > 1 {
                                CAL_NOTIF_PEEK_DIP
                            } else {
                                0.0
                            } + CAL_NOTIF_GAP_DIP;
                        } else {
                            gy += 4.0;
                        }
                    }
                    if let Some(id) = dismiss_id {
                        request_dismiss_bridged_notification(id);
                        notifications.retain(|n| n.id != id);
                        let gcount = group_notifications_by_app(notifications).len();
                        if *notif_scroll >= gcount && *notif_scroll > 0 {
                            *notif_scroll = gcount.saturating_sub(1);
                        }
                        resized_to = Some(cal_total_height(
                            *view_year,
                            *view_month,
                            notifications,
                            expanded_app.as_deref(),
                            *notif_scroll,
                        ));
                    } else if let Some(app) = toggle_app {
                        if expanded_app
                            .as_deref()
                            .map(|a| a.eq_ignore_ascii_case(&app))
                            .unwrap_or(false)
                        {
                            *expanded_app = None;
                        } else {
                            *expanded_app = Some(app);
                        }
                        resized_to = Some(cal_total_height(
                            *view_year,
                            *view_month,
                            notifications,
                            expanded_app.as_deref(),
                            *notif_scroll,
                        ));
                    } else if let Some((app_name, aumid, title, body, launch_arg)) = open_app {
                        let _ = open_notification_target(
                            &app_name,
                            &aumid,
                            &title,
                            &body,
                            launch_arg.as_deref(),
                        );
                        self.closed = true;
                        return;
                    }
                }
                if let Some(next_h) = resized_to {
                    if (next_h - self.height).abs() > 0.5 {
                        self.resize_height_dip(next_h);
                    }
                }
                self.render();
            }
        }
    }
}

fn spawn_media_flyout_poll(hwnd: HWND) {
    if MEDIA_POLL_IN_FLIGHT.swap(true, Ordering::SeqCst) {
        return;
    }
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        struct InFlightGuard(&'static AtomicBool);
        impl Drop for InFlightGuard {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let _guard = InFlightGuard(&MEDIA_POLL_IN_FLIGHT);
        let mut fresh = query_all_media_sessions_with_artwork();
        fresh.truncate(4);
        if let Ok(mut g) = PENDING_MEDIA_POLL.lock() {
            *g = Some(fresh);
        }
        drop(_guard);
        if FLYOUT_OPEN.load(Ordering::SeqCst) {
            unsafe {
                let h = HWND(hwnd_raw as *mut _);
                if windows::Win32::UI::WindowsAndMessaging::IsWindow(h).as_bool() {
                    let _ = PostMessageW(h, WM_APP_MEDIA_POLL_DONE, WPARAM(0), LPARAM(0));
                }
            }
        }
    });
}

fn spawn_wifi_refresh(hwnd: HWND, session_gen: u64, cancel: Arc<AtomicBool>) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        if cancel.load(Ordering::Acquire) {
            return;
        }
        let quick = get_wifi_status();
        if cancel.load(Ordering::Acquire) {
            return;
        }
        if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
            *g = Some(quick.clone());
        }
        if quick.has_wifi_adapter && quick.radio_on && !quick.location_restricted {
            push_async_update_gen(
                hwnd_raw,
                session_gen,
                FlyoutAsyncUpdate::WifiQuick { status: quick },
            );
            let (mut fresh, outcome) = scan_wifi_on_demand(3200, &cancel);
            if cancel.load(Ordering::Acquire) {
                return;
            }
            if outcome == WifiScanOutcome::AccessDenied {
                fresh.location_restricted = true;
            }
            if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
                *g = Some(fresh.clone());
            }
            push_async_update_gen(
                hwnd_raw,
                session_gen,
                FlyoutAsyncUpdate::Wifi {
                    open_settings: false,
                    status: fresh,
                },
            );
        } else {
            push_async_update_gen(
                hwnd_raw,
                session_gen,
                FlyoutAsyncUpdate::Wifi {
                    open_settings: false,
                    status: quick,
                },
            );
        }
    });
}

fn spawn_bt_toggle(hwnd: HWND, session_gen: u64, cancel: Arc<AtomicBool>, target_on: bool) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let _ = set_bluetooth_radio_enabled(target_on);
        if cancel.load(Ordering::Acquire) {
            return;
        }
        let (avail, now_on) = query_bluetooth_radio_state();
        let devices = if avail && now_on && !cancel.load(Ordering::Acquire) {
            list_bluetooth_devices_cancelable(false, &cancel)
        } else {
            Vec::new()
        };
        if let Ok(mut g) = BT_CACHED_SNAP.lock() {
            *g = Some((avail, now_on));
        }
        push_async_update_gen(
            hwnd_raw,
            session_gen,
            FlyoutAsyncUpdate::Bluetooth {
                available: avail,
                radio_on: now_on,
                devices,
                scan_done: !(avail && now_on),
            },
        );
        if avail && now_on && !cancel.load(Ordering::Acquire) {
            let discovered = list_bluetooth_devices_cancelable(true, &cancel);
            if cancel.load(Ordering::Acquire) {
                return;
            }
            push_async_update_gen(
                hwnd_raw,
                session_gen,
                FlyoutAsyncUpdate::Bluetooth {
                    available: avail,
                    radio_on: now_on,
                    devices: discovered,
                    scan_done: true,
                },
            );
        }
    });
}

/// One refresh at a time. A request made meanwhile is kept, and the worker runs once more for it,
/// so the flyout that asked gets an answer addressed to its own window and session.
struct Coalesced<T>(Mutex<(bool, Option<T>)>);

impl<T: Send + 'static> Coalesced<T> {
    const fn new() -> Self {
        Self(Mutex::new((false, None)))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, (bool, Option<T>)> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn run(&'static self, request: T, pass: impl Fn(T) + Send + 'static) {
        {
            let mut state = self.lock();
            if state.0 {
                state.1 = Some(request);
                return;
            }
            state.0 = true;
        }
        std::thread::spawn(move || {
            let mut request = request;
            loop {
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pass(request))).is_err()
                {
                    log_msg(LogLevel::Warn, "flyout", "A flyout refresh panicked");
                }
                let mut state = self.lock();
                match state.1.take() {
                    Some(next) => request = next,
                    None => {
                        state.0 = false;
                        break;
                    }
                }
            }
        });
    }
}

fn spawn_sound_refresh(hwnd: HWND, spatial_off_label: String) {
    static QUEUE: Coalesced<(isize, u64, String)> = Coalesced::new();
    let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
    let request = (hwnd.0 as isize, session_gen, spatial_off_label);
    QUEUE.run(request, |(hwnd_raw, session_gen, spatial_off_label)| {
        let _com = ComApartmentGuard::init_mta();
        let snap = load_sound_snapshot(&spatial_off_label);
        if let Ok(mut g) = SOUND_CACHED_SNAP.lock() {
            *g = Some(snap.clone());
        }
        push_async_update_gen(
            hwnd_raw,
            session_gen,
            FlyoutAsyncUpdate::Sound {
                open_settings: false,
                snap: Some(snap),
            },
        );
    });
}

fn spawn_bt_refresh(hwnd: HWND, session_gen: u64, cancel: Arc<AtomicBool>, allow_inquiry: bool) {
    static QUEUE: Coalesced<(isize, u64, Arc<AtomicBool>)> = Coalesced::new();
    let request = (hwnd.0 as isize, session_gen, cancel);
    let pass = move |(hwnd_raw, session_gen, cancel): (isize, u64, Arc<AtomicBool>)| {
        if cancel.load(Ordering::Acquire) {
            return;
        }
        let (available, radio_on) = query_bluetooth_radio_state();
        if let Ok(mut g) = BT_CACHED_SNAP.lock() {
            *g = Some((available, radio_on));
        }
        let fast_devices = if available && radio_on && !cancel.load(Ordering::Acquire) {
            list_bluetooth_devices_cancelable(false, &cancel)
        } else {
            Vec::new()
        };
        if cancel.load(Ordering::Acquire) {
            return;
        }
        let will_inquire = allow_inquiry && available && radio_on;
        push_async_update_gen(
            hwnd_raw,
            session_gen,
            FlyoutAsyncUpdate::Bluetooth {
                available,
                radio_on,
                devices: fast_devices,
                scan_done: !will_inquire,
            },
        );
        if will_inquire && !cancel.load(Ordering::Acquire) {
            let discovered = list_bluetooth_devices_cancelable(true, &cancel);
            if cancel.load(Ordering::Acquire) {
                return;
            }
            push_async_update_gen(
                hwnd_raw,
                session_gen,
                FlyoutAsyncUpdate::Bluetooth {
                    available,
                    radio_on,
                    devices: discovered,
                    scan_done: true,
                },
            );
        }
    };
    // The inquiry belongs to one flyout and is cancelled with it, so it never waits in the queue.
    if allow_inquiry {
        std::thread::spawn(move || pass(request));
    } else {
        QUEUE.run(request, pass);
    }
}

fn spawn_mic_refresh(hwnd: HWND) {
    static QUEUE: Coalesced<(isize, u64)> = Coalesced::new();
    let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
    QUEUE.run((hwnd.0 as isize, session_gen), |(hwnd_raw, session_gen)| {
        let _com = ComApartmentGuard::init_mta();
        let (volume, muted) = get_master_mic_volume().unwrap_or((1.0, false));
        let devices = list_audio_input_devices();
        if let Ok(mut g) = MIC_CACHED_SNAP.lock() {
            *g = Some((volume, muted, devices.clone()));
        }
        push_async_update_gen(
            hwnd_raw,
            session_gen,
            FlyoutAsyncUpdate::Microphone {
                open_settings: false,
                volume,
                muted,
                devices,
            },
        );
    });
}

fn spawn_battery_refresh(hwnd: HWND) {
    static QUEUE: Coalesced<(isize, u64)> = Coalesced::new();
    let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
    QUEUE.run((hwnd.0 as isize, session_gen), |(hwnd_raw, session_gen)| {
        let details = get_battery_details();
        let plans = list_power_plans();
        let health_pct = get_battery_health_percent_blocking();
        let energy_saver = details.battery_saver
            || details.power_mode == PowerMode::PowerSaver
            || is_energy_saver_effective();
        if let Ok(mut g) = BATTERY_CACHED_SNAP.lock() {
            *g = Some((details.clone(), plans.clone(), health_pct, energy_saver));
        }
        push_async_update_gen(
            hwnd_raw,
            session_gen,
            FlyoutAsyncUpdate::Battery {
                details,
                plans,
                health_pct,
                energy_saver,
            },
        );
    });
}

fn spawn_display_refresh(hwnd: HWND) {
    static QUEUE: Coalesced<(isize, u64)> = Coalesced::new();
    let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
    QUEUE.run((hwnd.0 as isize, session_gen), |(hwnd_raw, session_gen)| {
        let ddc_state = get_ddc_brightness_state();
        let ddc = match ddc_state {
            BrightnessState::Supported(v) => Some(v),
            _ => None,
        };
        let displays = list_display_brightness_infos();
        let night_light = is_night_light_enabled().unwrap_or(false);
        let (nl_strength, nl_kelvin) = get_night_light_strength();
        let (hdr_supported, hdr_enabled) = get_primary_hdr_state();
        let mode_info = get_current_display_info();
        let topology = get_display_topology();
        let snap = DisplaySnapshot {
            brightness: ddc.unwrap_or(0.65),
            ddc_available: ddc.is_some() || !displays.is_empty(),
            displays,
            night_light,
            night_light_strength: nl_strength,
            night_light_kelvin: nl_kelvin,
            hdr_supported,
            hdr_enabled,
            mode_info,
            topology,
        };
        if let Ok(mut g) = DISPLAY_CACHED_SNAP.lock() {
            *g = Some(snap.clone());
        }
        push_async_update_gen(hwnd_raw, session_gen, FlyoutAsyncUpdate::Display(snap));
    });
}

unsafe extern "system" fn flyout_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        flyout_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn flyout_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if glass_gfx::is_user_input(msg)
        && FLYOUT.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|st| st.as_ref().is_some_and(|st| st.closing || st.closed))
        })
    {
        return glass_gfx::ignore_input_while_closing(msg);
    }
    match msg {
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.surface.recover_from_device_loss(hwnd, "flyout") {
                            st.media_thumbs.clear();
                            st.tray_bitmaps.clear();
                            *st.app_icons.get_mut() =
                                BoundedLruCache::new(APP_ICON_CACHE_MAX, 0, None);
                            st.ensure_app_icons_loaded();
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let mut use_ibeam = false;
                FLYOUT.with(|c| {
                    if let Ok(guard) = c.try_borrow() {
                        if let Some(st) = guard.as_ref() {
                            if let FlyoutKind::Wifi {
                                ref status,
                                ref password_target,
                                ref error_msg,
                                ..
                            } = st.kind
                            {
                                if password_target.is_some() {
                                    let mut pt = POINT::default();
                                    if windows::Win32::UI::WindowsAndMessaging::GetCursorPos(
                                        &mut pt,
                                    )
                                    .is_ok()
                                    {
                                        let _ = windows::Win32::Graphics::Gdi::ScreenToClient(
                                            hwnd, &mut pt,
                                        );
                                        let x = pt.x as f32 * 96.0 / st.dpi;
                                        let y = pt.y as f32 * 96.0 / st.dpi;
                                        let wl = compute_wifi_layout_ex(
                                            status,
                                            true,
                                            error_msg.is_some(),
                                        );
                                        if let Some(py) = wl.pwd_box_y {
                                            if x >= 18.0
                                                && x <= st.width - 48.0
                                                && y >= py + 24.0
                                                && y <= py + 58.0
                                            {
                                                use_ibeam = true;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                });
                let cur = LoadCursorW(None, if use_ibeam { IDC_IBEAM } else { IDC_ARROW })
                    .unwrap_or_default();
                let _ = SetCursor(cur);
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut capture = false;
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let has_master_slider = match &st.kind {
                            FlyoutKind::Sound { .. } | FlyoutKind::Microphone { .. } => true,
                            FlyoutKind::Display {
                                ddc_available,
                                displays,
                                ..
                            } => *ddc_available && displays.len() < 2,
                            _ => false,
                        };
                        let mut display_drag_started = false;
                        if let FlyoutKind::Display {
                            ref displays,
                            hdr_supported,
                            ..
                        } = st.kind
                        {
                            let dl = compute_display_layout_ex(
                                hdr_supported,
                                displays.len(),
                                warmth_slider_shown(),
                            );
                            if displays.len() >= 2 {
                                for di in 0..displays.len().min(4) {
                                    let sy = dl.sliders_start_y + di as f32 * dl.slider_step_y;
                                    let sr = D2D_RECT_F {
                                        left: 16.0,
                                        top: sy + 13.0,
                                        right: st.width - 16.0,
                                        bottom: sy + 43.0,
                                    };
                                    if rect_hit(sr, x, y) {
                                        st.drag_target = DragTarget::DisplaySlider(di);
                                        capture = true;
                                        display_drag_started = true;
                                        st.update_slider(x);
                                        break;
                                    }
                                }
                            }
                            if !display_drag_started {
                                if let Some(wy) = dl.warmth_y {
                                    let wr = display_warmth_slider_rect(st.width, wy);
                                    if x >= wr.left - 6.0
                                        && x <= wr.right + 6.0
                                        && y >= wy
                                        && y <= wy + 28.0
                                    {
                                        st.drag_target = DragTarget::DisplayNightLightWarmth;
                                        capture = true;
                                        display_drag_started = true;
                                        st.update_slider(x);
                                    }
                                }
                            }
                        }
                        if display_drag_started {
                            // handled above
                        } else if has_master_slider && rect_hit(st.slider_rect(), x, y) {
                            st.drag_target = DragTarget::MasterSlider;
                            capture = true;
                            st.update_slider(x);
                        } else if st
                            .media_seek_bar_rect()
                            .map(|r| rect_hit(r, x, y))
                            .unwrap_or(false)
                        {
                            st.drag_target = DragTarget::MediaSeek;
                            capture = true;
                            st.update_slider(x);
                        } else if st
                            .media_volume_bar_rect()
                            .map(|r| rect_hit(r, x, y))
                            .unwrap_or(false)
                        {
                            st.drag_target = DragTarget::MediaVolume;
                            capture = true;
                            st.update_slider(x);
                        } else if let Some(sl) = st.sound_layout() {
                            if let FlyoutKind::Sound {
                                ref app_sessions,
                                ref devices,
                                app_scroll,
                                routing_supported,
                                ..
                            } = st.kind
                            {
                                let rtl = st.lang.is_rtl();
                                let mut hit_route_pill = false;
                                if !SOUND_APPS_COLLAPSED.load(Ordering::Relaxed)
                                    && routing_supported
                                    && devices.len() > 1
                                {
                                    for slot in 0..sl.visible_apps {
                                        let idx = app_scroll + slot;
                                        if idx >= app_sessions.len() {
                                            break;
                                        }
                                        if sl.has_sys_first && slot == 0 && app_scroll == 0 {
                                            continue;
                                        }
                                        if should_show_app_route_pill(
                                            &app_sessions[idx],
                                            devices.len(),
                                            routing_supported,
                                        ) && rect_hit(
                                            app_route_pill_rect(st.width, &sl, slot, rtl),
                                            x,
                                            y,
                                        ) {
                                            st.pressed_route_slot = Some(slot);
                                            hit_route_pill = true;
                                            st.render();
                                            break;
                                        }
                                    }
                                }
                                if !hit_route_pill {
                                    for slot in 0..sl.visible_apps {
                                        let idx = app_scroll + slot;
                                        if idx >= app_sessions.len() {
                                            break;
                                        }
                                        let (_, sr) = st.app_row_rects(&sl, slot);
                                        let hit_sr = D2D_RECT_F {
                                            left: sr.left - 4.0,
                                            top: sr.top - 5.0,
                                            right: sr.right + 4.0,
                                            bottom: sr.bottom + 5.0,
                                        };
                                        if rect_hit(hit_sr, x, y) {
                                            st.drag_target = DragTarget::AppSlider(idx);
                                            capture = true;
                                            st.update_slider(x);
                                            break;
                                        }
                                    }
                                }
                            }
                        } else {
                            let tray_down = if let FlyoutKind::SystemTray {
                                ref icons,
                                cols,
                                ref mut drag_icon,
                                ..
                            } = st.kind
                            {
                                if let Some(idx) = hit_test_tray_grid(x, y, cols, icons.len()) {
                                    *drag_icon = Some((idx, x, y));
                                    Some((icons[idx].key, cols, idx))
                                } else {
                                    None
                                }
                            } else {
                                None
                            };
                            if let Some((key, cols, idx)) = tray_down {
                                let rect = st.tray_cell_screen_rect(cols, idx);
                                hide_tray_tooltip();
                                let sx = st.win_x_px + x_px;
                                let sy = st.win_y_px + y_px;
                                if let Some(ref mut disp) = st.tray_dispatcher {
                                    disp(key, TrayMouseEvent::LeftDown, sx, sy, rect);
                                }
                                capture = true;
                            } else if let FlyoutKind::Media {
                                ref sessions,
                                selected,
                                viz_enabled,
                                lyrics_on,
                                ..
                            } = st.kind
                            {
                                let viz_off = media_viz_offset(viz_enabled, lyrics_on);
                                let top_off = if sessions.len() > 1 { 34.0 } else { 0.0 };
                                let art_top = 16.0 + top_off;
                                let mt = media_transport_layout(st.width, art_top, viz_off);
                                let sel_idx = selected.min(sessions.len().saturating_sub(1));
                                let (shuffle_sup, repeat_sup) = sessions
                                    .get(sel_idx)
                                    .map(|s| (s.info.shuffle_supported, s.info.repeat_supported))
                                    .unwrap_or((false, false));
                                if let Some(hit_btn) = mt.hit_test(x, y, shuffle_sup, repeat_sup) {
                                    st.pressed_media_btn = Some(hit_btn as u8);
                                    st.render();
                                }
                            }
                        }
                    }
                }
            });
            if capture {
                let _ = SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let hit = if let FlyoutKind::SystemTray {
                            ref icons, cols, ..
                        } = st.kind
                        {
                            hit_test_tray_grid(x, y, cols, icons.len())
                                .map(|idx| (icons[idx].key, cols, idx))
                        } else {
                            None
                        };
                        if let Some((key, cols, idx)) = hit {
                            let rect = st.tray_cell_screen_rect(cols, idx);
                            hide_tray_tooltip();
                            let sx = st.win_x_px + x_px;
                            let sy = st.win_y_px + y_px;
                            if let Some(ref mut disp) = st.tray_dispatcher {
                                disp(key, TrayMouseEvent::LeftDoubleClick, sx, sy, rect);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MBUTTONDOWN | WM_MBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let ev = if msg == WM_MBUTTONDOWN {
                TrayMouseEvent::MiddleDown
            } else {
                TrayMouseEvent::MiddleUp
            };
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let hit = if let FlyoutKind::SystemTray {
                            ref icons, cols, ..
                        } = st.kind
                        {
                            hit_test_tray_grid(x, y, cols, icons.len())
                                .map(|idx| (icons[idx].key, cols, idx))
                        } else {
                            None
                        };
                        if let Some((key, cols, idx)) = hit {
                            let rect = st.tray_cell_screen_rect(cols, idx);
                            hide_tray_tooltip();
                            let sx = st.win_x_px + x_px;
                            let sy = st.win_y_px + y_px;
                            if let Some(ref mut disp) = st.tray_dispatcher {
                                disp(key, ev, sx, sy, rect);
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking_mouse = false;
                        let mut dirty = st.surface.move_pointer(None);
                        dirty |= st.hover_row.take().is_some();
                        if st.hover_route_slot.take().is_some() {
                            hide_tray_tooltip();
                            dirty = true;
                        }
                        if st.pressed_route_slot.take().is_some()
                            || st.pressed_media_btn.take().is_some()
                        {
                            dirty = true;
                        }
                        match &mut st.kind {
                            FlyoutKind::Media { hovered_btn, .. } => {
                                if hovered_btn.take().is_some() {
                                    dirty = true;
                                }
                            }
                            FlyoutKind::SystemTray {
                                hovered,
                                hovered_hidden,
                                ..
                            } => {
                                if hovered.take().is_some() || hovered_hidden.take().is_some() {
                                    hide_tray_tooltip();
                                    dirty = true;
                                }
                            }
                            _ => {}
                        }
                        if dirty {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.dpi = new_dpi;
                            st.win_x_px = r.left;
                            st.target_y_px = r.top;
                            st.win_y_px = r.top;
                            st.last_applied_y_px = r.top;
                            st.w_px = (st.width * new_dpi / 96.0).round().max(1.0) as i32;
                            st.h_px = (st.height * new_dpi / 96.0).round().max(1.0) as i32;
                            st.sync_window_and_backdrop(
                                st.win_y_px,
                                SWP_NOZORDER | SWP_NOACTIVATE,
                                true,
                            );
                            let _ = st.surface.resize(st.w_px as u32, st.h_px as u32, new_dpi);
                            *st.cached_fonts.get_mut() = None;
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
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
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        st.surface.set_pointer(Some((x, y)));
                        if st.drag_target != DragTarget::None {
                            st.update_slider(x);
                        } else if st.show_back
                            && matches!(
                                st.kind,
                                FlyoutKind::Sound { .. }
                                    | FlyoutKind::Wifi { .. }
                                    | FlyoutKind::Bluetooth { .. }
                                    | FlyoutKind::Battery { .. }
                                    | FlyoutKind::Projection { .. }
                                    | FlyoutKind::Display { .. }
                            )
                            && rect_hit(st.back_btn_rect(), x, y)
                        {
                            if st.hover_row != Some(998) {
                                st.hover_row = Some(998);
                                st.render();
                            }
                        } else if matches!(
                            st.kind,
                            FlyoutKind::Sound { .. }
                                | FlyoutKind::Wifi { .. }
                                | FlyoutKind::Bluetooth { .. }
                                | FlyoutKind::Battery { .. }
                                | FlyoutKind::Projection { .. }
                                | FlyoutKind::Display { .. }
                        ) && rect_hit(st.header_gear_rect(), x, y)
                        {
                            if st.hover_row != Some(997) {
                                st.hover_row = Some(997);
                                st.render();
                            }
                        } else if matches!(
                            st.kind,
                            FlyoutKind::Battery { ref details, .. } if details.present
                        ) && rect_hit(st.bat_health_btn_rect(), x, y)
                        {
                            if st.hover_row != Some(996) {
                                st.hover_row = Some(996);
                                st.render();
                            }
                        } else if let Some(sl) = st.sound_layout() {
                            if let FlyoutKind::Sound {
                                ref spatial_options,
                                ref devices,
                                ref input_devices,
                                ref app_sessions,
                                app_scroll,
                                routing_supported,
                                ..
                            } = st.kind
                            {
                                let rtl = st.lang.is_rtl();
                                let mut next_route_slot = None;
                                if !SOUND_APPS_COLLAPSED.load(Ordering::Relaxed)
                                    && routing_supported
                                    && devices.len() > 1
                                {
                                    for slot in 0..sl.visible_apps {
                                        let idx = app_scroll + slot;
                                        if idx >= app_sessions.len() {
                                            break;
                                        }
                                        if sl.has_sys_first && slot == 0 && app_scroll == 0 {
                                            continue;
                                        }
                                        if should_show_app_route_pill(
                                            &app_sessions[idx],
                                            devices.len(),
                                            routing_supported,
                                        ) && rect_hit(
                                            app_route_pill_rect(st.width, &sl, slot, rtl),
                                            x,
                                            y,
                                        ) {
                                            next_route_slot = Some(slot);
                                            break;
                                        }
                                    }
                                }
                                let next_row = if sl.has_spatial
                                    && !SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed)
                                    && y >= sl.spatial_start_y
                                    && y < sl.spatial_end_y
                                {
                                    let idx = ((y - sl.spatial_start_y) / 30.0) as usize;
                                    (idx < spatial_options.len().min(sl.visible_spatial))
                                        .then_some(idx)
                                } else if y >= sl.devices_start_y && y < sl.devices_end_y {
                                    let idx = ((y - sl.devices_start_y) / 32.0) as usize;
                                    (idx < devices.len().min(4)).then_some(100 + idx)
                                } else if y >= sl.input_start_y && y < sl.input_end_y {
                                    let idx = ((y - sl.input_start_y) / 32.0) as usize;
                                    (idx < input_devices.len().min(4)).then_some(200 + idx)
                                } else {
                                    None
                                };
                                if next_row != st.hover_row
                                    || next_route_slot != st.hover_route_slot
                                {
                                    let route_changed = next_route_slot != st.hover_route_slot;
                                    let route_tip = if route_changed {
                                        next_route_slot.and_then(|slot| {
                                            let sess = app_sessions.get(app_scroll + slot)?;
                                            let full_label = match sess
                                                .routed_device_id
                                                .as_deref()
                                                .filter(|id| !id.is_empty())
                                                .and_then(|id| {
                                                    devices
                                                        .iter()
                                                        .find(|d| d.id.eq_ignore_ascii_case(id))
                                                }) {
                                                Some(dev) => dev.name.clone(),
                                                None => {
                                                    let sys_def = st.lang.t("sound.system_default");
                                                    match devices
                                                        .iter()
                                                        .find(|d| d.is_default)
                                                        .or_else(|| devices.first())
                                                    {
                                                        Some(def_dev) => {
                                                            format!("{sys_def} — {}", def_dev.name)
                                                        }
                                                        None => sys_def.to_string(),
                                                    }
                                                }
                                            };
                                            let pill_r =
                                                app_route_pill_rect(st.width, &sl, slot, rtl);
                                            let cx_px = st.win_x_px
                                                + (((pill_r.left + pill_r.right) * 0.5) * st.dpi
                                                    / 96.0)
                                                    .round()
                                                    as i32;
                                            let by_px = st.win_y_px
                                                + ((pill_r.bottom + 4.0) * st.dpi / 96.0).round()
                                                    as i32;
                                            Some((cx_px, by_px, full_label, st.theme.clone()))
                                        })
                                    } else {
                                        None
                                    };
                                    st.hover_row = next_row;
                                    st.hover_route_slot = next_route_slot;
                                    st.render();
                                    if route_changed {
                                        if let Some((cx_px, by_px, full_label, theme_cfg)) =
                                            route_tip
                                        {
                                            show_flyout_tooltip_themed(
                                                cx_px,
                                                by_px,
                                                &full_label,
                                                &theme_cfg,
                                            );
                                        } else {
                                            hide_tray_tooltip();
                                        }
                                    }
                                }
                            }
                        } else if let FlyoutKind::KeyboardLayout { ref layouts, .. } = st.kind {
                            let count = layouts.len().min(6);
                            let list_end = 12.0 + count as f32 * 32.0;
                            let act_start = list_end + 12.0;
                            let next = if y >= 12.0 && y < list_end {
                                let idx = ((y - 12.0) / 32.0) as usize;
                                (idx < count).then_some(idx)
                            } else if y >= act_start && y < act_start + 30.0 {
                                Some(100)
                            } else if y >= act_start + 30.0 && y < act_start + 64.0 {
                                Some(101)
                            } else if y >= act_start + 64.0 {
                                Some(102)
                            } else {
                                None
                            };
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        } else if let FlyoutKind::Bluetooth {
                            available,
                            radio_on,
                            dev_scroll,
                            ref devices,
                            ..
                        } = st.kind
                        {
                            let gear = st.header_gear_rect();
                            let next = if available
                                && radio_on
                                && (11.0..=37.0).contains(&y)
                                && x >= gear.left - 83.0
                                && x < gear.left - 55.0
                            {
                                Some(995)
                            } else if !available || !radio_on {
                                (y >= 52.0 && y < st.height - 6.0).then_some(0)
                            } else if !devices.is_empty() {
                                let start = dev_scroll.min(devices.len().saturating_sub(1));
                                bt_visible_device_row_rects(st.width, devices, dev_scroll)
                                    .into_iter()
                                    .find(|(_, r)| rect_hit(*r, x, y))
                                    .map(|(idx, _)| idx.saturating_sub(start))
                            } else {
                                None
                            };
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        } else if let FlyoutKind::Calendar {
                            view_year,
                            view_month,
                            ref notifications,
                            ref expanded_app,
                            notif_scroll,
                            ..
                        } = st.kind
                        {
                            let rtl = st.lang.is_rtl();
                            let sep = cal_sep_y(view_year, view_month);
                            let hdr_top = sep + 10.0;
                            let has_notifs = !notifications.is_empty();
                            let (dnd_r, clear_r) = if rtl {
                                let cr = D2D_RECT_F {
                                    left: 14.0,
                                    top: hdr_top + 1.0,
                                    right: 106.0,
                                    bottom: hdr_top + 23.0,
                                };
                                let dr = D2D_RECT_F {
                                    left: 112.0,
                                    top: hdr_top,
                                    right: 136.0,
                                    bottom: hdr_top + 24.0,
                                };
                                (dr, cr)
                            } else {
                                let cr = D2D_RECT_F {
                                    left: st.width - 106.0,
                                    top: hdr_top + 1.0,
                                    right: st.width - 14.0,
                                    bottom: hdr_top + 23.0,
                                };
                                let dr = D2D_RECT_F {
                                    left: st.width - 136.0,
                                    top: hdr_top,
                                    right: st.width - 112.0,
                                    bottom: hdr_top + 24.0,
                                };
                                (dr, cr)
                            };
                            let mut next = None;
                            if rect_hit(dnd_r, x, y) {
                                next = Some(198);
                            } else if rect_hit(clear_r, x, y) {
                                next = Some(199);
                            } else if !has_notifs && y >= st.height - 46.0 {
                                next = Some(200);
                            } else if (8.0..=44.0).contains(&y) {
                                let (today_btn, prev_r, next_r) = if rtl {
                                    (
                                        D2D_RECT_F {
                                            left: 72.0,
                                            top: 12.0,
                                            right: 124.0,
                                            bottom: 40.0,
                                        },
                                        D2D_RECT_F {
                                            left: 40.0,
                                            top: 12.0,
                                            right: 68.0,
                                            bottom: 40.0,
                                        },
                                        D2D_RECT_F {
                                            left: 12.0,
                                            top: 12.0,
                                            right: 38.0,
                                            bottom: 40.0,
                                        },
                                    )
                                } else {
                                    (
                                        D2D_RECT_F {
                                            left: st.width - 124.0,
                                            top: 12.0,
                                            right: st.width - 70.0,
                                            bottom: 40.0,
                                        },
                                        D2D_RECT_F {
                                            left: st.width - 68.0,
                                            top: 12.0,
                                            right: st.width - 40.0,
                                            bottom: 40.0,
                                        },
                                        D2D_RECT_F {
                                            left: st.width - 38.0,
                                            top: 12.0,
                                            right: st.width - 12.0,
                                            bottom: 40.0,
                                        },
                                    )
                                };
                                if rect_hit(today_btn, x, y) {
                                    next = Some(102);
                                } else if rect_hit(prev_r, x, y) {
                                    next = Some(100);
                                } else if rect_hit(next_r, x, y) {
                                    next = Some(101);
                                }
                            } else if y >= CAL_GRID_TOP_DIP
                                && y < sep
                                && x >= 14.0
                                && x <= st.width - 14.0
                            {
                                let cell_w = (st.width - 28.0) / 7.0;
                                let raw_col = ((x - 14.0) / cell_w) as u32;
                                let col = if rtl {
                                    6u32.saturating_sub(raw_col.min(6))
                                } else {
                                    raw_col.min(6)
                                };
                                let row = ((y - CAL_GRID_TOP_DIP) / CAL_CELL_H_DIP) as u32;
                                let (first_col, days) = region_month_layout(view_year, view_month);
                                let idx = row * 7 + col;
                                if idx >= first_col && idx < first_col + days {
                                    next = Some((idx - first_col + 1) as usize);
                                }
                            } else if has_notifs && y >= sep + 42.0 {
                                let groups = group_notifications_by_app(notifications);
                                let mut gy = sep + 42.0;
                                for (drawn, (gi, g)) in
                                    groups.iter().enumerate().skip(notif_scroll).enumerate()
                                {
                                    if drawn >= CAL_MAX_VISIBLE_GROUPS {
                                        break;
                                    }
                                    let is_exp = expanded_app
                                        .as_deref()
                                        .map(|n| n.eq_ignore_ascii_case(&g.app_name))
                                        .unwrap_or(false);
                                    let card_count = if is_exp && g.items.len() > 1 {
                                        g.items.len().min(3)
                                    } else {
                                        1
                                    };
                                    for ci in 0..card_count {
                                        let card_r = D2D_RECT_F {
                                            left: 14.0,
                                            top: gy,
                                            right: st.width - 14.0,
                                            bottom: gy + CAL_NOTIF_CARD_H_DIP,
                                        };
                                        if rect_hit(card_r, x, y) {
                                            let cx = if rtl {
                                                card_r.left + 18.0
                                            } else {
                                                card_r.right - 18.0
                                            };
                                            let cy = card_r.top + 18.0;
                                            next = if (x - cx).powi(2) + (y - cy).powi(2)
                                                <= 13.0_f32.powi(2)
                                            {
                                                Some(600 + gi * 10 + ci)
                                            } else {
                                                Some(300 + gi * 10 + ci)
                                            };
                                            break;
                                        }
                                        gy += CAL_NOTIF_CARD_H_DIP + if is_exp { 6.0 } else { 0.0 };
                                    }
                                    if next.is_some() {
                                        break;
                                    }
                                    if !is_exp {
                                        gy += if g.items.len() > 1 {
                                            CAL_NOTIF_PEEK_DIP
                                        } else {
                                            0.0
                                        } + CAL_NOTIF_GAP_DIP;
                                    } else {
                                        gy += 4.0;
                                    }
                                }
                            }
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        } else if let FlyoutKind::Wifi {
                            ref status,
                            net_scroll,
                            ref password_target,
                            ref error_msg,
                            ..
                        } = st.kind
                        {
                            let wl = compute_wifi_layout_ex(
                                status,
                                password_target.is_some(),
                                error_msg.is_some(),
                            );
                            let other_nets = wifi_other_networks(status);
                            let other_len = other_nets.len();
                            let next = if let Some(wy) = wl.wifi_conn_y.filter(|&wy| {
                                status.connected && y >= wy && y <= wy + WIFI_LINK_ROW_H
                            }) {
                                let disc_r = wifi_disconnect_pill_rect(st.width, wy);
                                let forg_r = wifi_forget_pill_rect(st.width, wy);
                                if rect_hit(disc_r, x, y) {
                                    Some(905)
                                } else if rect_hit(forg_r, x, y) {
                                    Some(904)
                                } else {
                                    Some(901)
                                }
                            } else if wl.show_other_section
                                && status.radio_on
                                && !status.location_restricted
                                && x >= st.width - 42.0
                                && y >= wl.other_hdr_y - 4.0
                                && y <= wl.other_hdr_y + 24.0
                            {
                                Some(902)
                            } else if wl.show_other_section
                                && status.radio_on
                                && status.location_restricted
                                && rect_hit(wifi_location_cta_rect(st.width, wl.location_y), x, y)
                            {
                                Some(906)
                            } else if wl.show_other_section
                                && status.radio_on
                                && !status.location_restricted
                                && other_nets.is_empty()
                                && y >= wl.other_list_y
                                && y <= wl.other_list_y + 34.0
                            {
                                Some(903)
                            } else if wl.show_other_section
                                && status.radio_on
                                && y >= wl.other_list_y
                                && y < st.height - 4.0
                            {
                                let slot = ((y - wl.other_list_y) / 34.0) as usize;
                                (slot < wl.visible_other && net_scroll + slot < other_len)
                                    .then_some(slot)
                            } else {
                                None
                            };
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        } else if let FlyoutKind::Display {
                            ref displays,
                            hdr_supported,
                            ..
                        } = st.kind
                        {
                            let dl = compute_display_layout_ex(
                                hdr_supported,
                                displays.len(),
                                warmth_slider_shown(),
                            );
                            let next = if dl
                                .link_all_y
                                .map(|ly| rect_hit(display_link_all_rect(st.width, ly), x, y))
                                .unwrap_or(false)
                            {
                                Some(30)
                            } else if y >= dl.rows_start_y && y < dl.rows_start_y + 34.0 {
                                Some(0)
                            } else if y >= dl.rows_start_y + 34.0 && y < dl.rows_start_y + 68.0 {
                                Some(1)
                            } else if dl.hdr_y.map(|hy| y >= hy && y < hy + 34.0).unwrap_or(false) {
                                Some(2)
                            } else if y >= dl.proj_y && y <= dl.proj_y + 34.0 {
                                let btn_w = 34.0_f32;
                                let btn_gap = 6.0_f32;
                                let start_px = st.width - 16.0 - (4.0 * btn_w + 3.0 * btn_gap);
                                let mut hit = None;
                                for idx in 0..4usize {
                                    let bl = start_px + idx as f32 * (btn_w + btn_gap);
                                    if x >= bl && x <= bl + btn_w {
                                        hit = Some(20 + idx);
                                        break;
                                    }
                                }
                                hit
                            } else {
                                None
                            };
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        } else if let FlyoutKind::Media {
                            ref sessions,
                            selected,
                            ref mut hovered_btn,
                            viz_enabled,
                            lyrics_on,
                            lyrics,
                            ..
                        } = st.kind
                        {
                            let viz_off = media_viz_offset(viz_enabled, lyrics_on);
                            let top_off = if sessions.len() > 1 { 34.0 } else { 0.0 };
                            let art_top = 16.0 + top_off;
                            let bar_y = art_top + 68.0 + viz_off;
                            let mt = media_transport_layout(st.width, art_top, viz_off);
                            let vol_cy = art_top + 158.0 + viz_off;
                            let sel_idx = selected.min(sessions.len().saturating_sub(1));
                            let (shuffle_sup, repeat_sup) = sessions
                                .get(sel_idx)
                                .map(|s| (s.info.shuffle_supported, s.info.repeat_supported))
                                .unwrap_or((false, false));
                            let can_seek = sessions
                                .get(sel_idx)
                                .map(|s| {
                                    !s.info.is_live
                                        && s.info.seek_enabled
                                        && s.info.duration_secs > 0
                                })
                                .unwrap_or(false);
                            let next = if sessions.len() > 1 && (8.0..=36.0).contains(&y) {
                                let need_nav = sessions.len() > 3;
                                let vis_count = sessions.len().min(3);
                                let left_x = if need_nav { 38.0_f32 } else { 12.0_f32 };
                                let right_x = if need_nav {
                                    st.width - 74.0
                                } else {
                                    st.width - 12.0
                                };
                                let avail_w = (right_x - left_x).max(60.0);
                                let track_pad = 2.5_f32;
                                let seg_gap = 3.0_f32;
                                let inner_w = (avail_w - track_pad * 2.0).max(48.0);
                                let chip_w =
                                    (inner_w - (vis_count - 1) as f32 * seg_gap) / vis_count as f32;
                                let mut hit_seg = None;
                                for slot in 0..vis_count {
                                    let cx0 = left_x + track_pad + slot as f32 * (chip_w + seg_gap);
                                    if x >= cx0 && x <= cx0 + chip_w {
                                        hit_seg = Some(20 + slot as u8);
                                        break;
                                    }
                                }
                                hit_seg
                            } else if let Some(hit_btn) = mt.hit_test(x, y, shuffle_sup, repeat_sup)
                            {
                                Some(hit_btn as u8)
                            } else if lyrics.enabled && media_page_dots_hit(st.width, art_top, x, y)
                            {
                                Some(11)
                            } else if y >= art_top
                                && y <= art_top + 20.0
                                && x >= 86.0
                                && x <= st.width - 16.0
                            {
                                Some(4)
                            } else if can_seek
                                && y >= bar_y - 10.0
                                && y <= bar_y + 10.0
                                && x >= 56.0
                                && x <= st.width - 56.0
                            {
                                Some(5)
                            } else if (y - vol_cy).abs() <= 14.0 && (14.0..=42.0).contains(&x) {
                                Some(9)
                            } else if (y - vol_cy).abs() <= 13.0
                                && x >= 46.0
                                && x <= st.width - 50.0
                            {
                                Some(10)
                            } else {
                                None
                            };
                            if next != *hovered_btn {
                                *hovered_btn = next;
                                st.render();
                            }
                        } else if let FlyoutKind::SystemTray {
                            ref icons,
                            ref hidden_apps,
                            cols,
                            ref mut hovered_hidden,
                            ref mut hovered,
                            drag_icon,
                        } = st.kind
                        {
                            // Windows 11-style drag upward out of Overflow onto the TopBar to pin!
                            if let Some((d_idx, _dx, dy)) = drag_icon {
                                if y < -6.0 && (dy - y) > 12.0 {
                                    if let Some(item) = icons.get(d_idx) {
                                        hide_tray_tooltip();
                                        st.outcome = FlyoutOutcome::PinTrayIcon { key: item.key };
                                        st.closed = true;
                                        return;
                                    }
                                }
                            }
                            let next = hit_test_tray_grid(x, y, cols, icons.len());
                            let next_h = if !hidden_apps.is_empty() {
                                let hs = tray_grid_bottom_y(cols, icons.len()) + 32.0;
                                let he = hs + hidden_apps.len().min(HIDDEN_ROWS_MAX) as f32 * 34.0;
                                if y >= hs && y < he && x >= 8.0 && x <= st.width - 8.0 {
                                    Some(((y - hs) / 34.0) as usize)
                                } else {
                                    None
                                }
                            } else {
                                None
                            };
                            if next != *hovered || next_h != *hovered_hidden {
                                *hovered = next;
                                *hovered_hidden = next_h;
                                let tip_info = next.and_then(|idx| {
                                    let it = icons.get(idx)?;
                                    let txt = if !it.tooltip.trim().is_empty() {
                                        it.tooltip.clone()
                                    } else {
                                        it.name.clone()
                                    };
                                    let cell = tray_cell_rect(cols, idx);
                                    let cx_px = st.win_x_px
                                        + (((cell.left + cell.right) * 0.5) * st.dpi / 96.0).round()
                                            as i32;
                                    let by_px = st.win_y_px
                                        + ((st.height + 6.0) * st.dpi / 96.0).round() as i32;
                                    Some((cx_px, by_px, txt, st.theme.clone()))
                                });
                                st.render();
                                if let Some((cx_px, by_px, txt, theme_cfg)) = tip_info {
                                    show_flyout_tooltip_themed(cx_px, by_px, &txt, &theme_cfg);
                                } else {
                                    hide_tray_tooltip();
                                }
                            }
                        } else if let FlyoutKind::Battery {
                            ref details,
                            ref plans,
                            ..
                        } = st.kind
                        {
                            let bl = compute_battery_layout(details.present, plans.len());
                            let next = if y >= bl.plans_start_y && y < bl.plans_end_y {
                                if bl.segmented_plans {
                                    battery_segmented_plan_hit(
                                        st.width,
                                        bl.plans_start_y,
                                        bl.visible_plans,
                                        x,
                                        y,
                                    )
                                } else {
                                    Some(((y - bl.plans_start_y) / bl.plan_row_h) as usize)
                                }
                            } else if bl
                                .saver_y
                                .map(|sy| y >= sy && y < sy + 34.0)
                                .unwrap_or(false)
                            {
                                Some(10)
                            } else if y >= bl.awake_y && y < bl.awake_y + 34.0 {
                                Some(11)
                            } else {
                                None
                            };
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        } else if let FlyoutKind::Microphone { ref devices, .. } = st.kind {
                            let next = if y >= st.height - 40.0 {
                                Some(999)
                            } else if y >= 126.0 && y < st.height - 42.0 && !devices.is_empty() {
                                let idx = ((y - 126.0) / 34.0) as usize;
                                (idx < devices.len().min(4)).then_some(idx)
                            } else {
                                None
                            };
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        } else if matches!(st.kind, FlyoutKind::Projection { .. }) {
                            let next = if (48.0..204.0).contains(&y) {
                                let idx = ((y - 48.0) / 38.0) as usize;
                                (idx < 4).then_some(idx)
                            } else {
                                None
                            };
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        }
                    }
                }
            });
            // The branches above paint when the hovered control changes; the glint moves between that.
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if !st.closed && st.surface.glint_is_behind() {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let raw_delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let items = glass_gfx::wheel_notches(hwnd.0 as isize, raw_delta);
            let level = glass_gfx::wheel_slider_notches(hwnd.0 as isize, raw_delta);
            if items == 0 && level == 0 {
                return LRESULT(0);
            }
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        // Scrolled away, the field would take keys nobody can see.
                        if items != 0 && st.bt_rename.take().is_some() {
                            st.render();
                        }
                        if items != 0 && st.wheel_is_over_pages(lparam) {
                            if glass_gfx::wheel_page_ready() {
                                st.turn_lyrics_page();
                            }
                            return;
                        }
                        match &mut st.kind {
                            FlyoutKind::Sound {
                                volume,
                                muted,
                                app_sessions,
                                app_scroll,
                                ..
                            } => {
                                if app_sessions.len() > MAX_VISIBLE_AUDIO_APPS {
                                    if items == 0 {
                                        return;
                                    }
                                    let max_off = app_sessions.len() - MAX_VISIBLE_AUDIO_APPS;
                                    let next = if items > 0 {
                                        app_scroll.saturating_sub(1)
                                    } else {
                                        (*app_scroll + 1).min(max_off)
                                    };
                                    if next != *app_scroll {
                                        *app_scroll = next;
                                        st.render();
                                    }
                                } else {
                                    if level == 0 {
                                        return;
                                    }
                                    let step = level as f32 * 0.04;
                                    *volume = (*volume + step).clamp(0.0, 1.0);
                                    *muted = false;
                                    set_master_volume(*volume);
                                    st.render();
                                }
                            }
                            FlyoutKind::Media {
                                sessions,
                                selected,
                                source_scroll,
                                hovered_btn,
                                live_pos_secs,
                                last_tick,
                                vol_level,
                                vol_muted,
                                vol_app_key,
                                vol_app_label,
                                ..
                            } => {
                                let over_volume = matches!(*hovered_btn, Some(9) | Some(10));
                                if over_volume || sessions.len() <= 1 {
                                    if vol_app_key.is_none() {
                                        let sel = (*selected).min(sessions.len().saturating_sub(1));
                                        if let Some(s) = sessions.get(sel) {
                                            let (vl, vm, vk, vlbl) = resolve_media_volume_state(
                                                &s.info.source_app,
                                                &s.info.title,
                                                s.info.is_playing,
                                            );
                                            if vk.is_some() {
                                                *vol_level = vl;
                                                *vol_muted = vm;
                                                *vol_app_key = vk;
                                                *vol_app_label = vlbl;
                                            }
                                        }
                                    }
                                    if let Some(ref key) = vol_app_key {
                                        if level == 0 {
                                            return;
                                        }
                                        let step = level as f32 * 0.04;
                                        let next_v = (*vol_level + step).clamp(0.0, 1.0);
                                        *vol_level = next_v;
                                        if next_v > 0.001 {
                                            *vol_muted = false;
                                        }
                                        set_app_audio_volume(key, next_v);
                                        if next_v > 0.001 {
                                            set_app_audio_mute(key, false);
                                        }
                                    }
                                    st.render();
                                } else {
                                    if items == 0 {
                                        return;
                                    }
                                    let next = if items > 0 {
                                        selected.saturating_sub(1)
                                    } else {
                                        (*selected + 1).min(sessions.len() - 1)
                                    };
                                    if next != *selected {
                                        *selected = next;
                                        if *selected < *source_scroll {
                                            *source_scroll = *selected;
                                        } else if *selected >= *source_scroll + 3 {
                                            *source_scroll = (*selected - 2)
                                                .min(sessions.len().saturating_sub(3));
                                        }
                                        if let Some(s) = sessions.get(*selected) {
                                            *live_pos_secs =
                                                s.info.position_ms_now() as f32 / 1000.0;
                                            let (vl, vm, vk, vlbl) = resolve_media_volume_state(
                                                &s.info.source_app,
                                                &s.info.title,
                                                s.info.is_playing,
                                            );
                                            *vol_level = vl;
                                            *vol_muted = vm;
                                            *vol_app_key = vk;
                                            *vol_app_label = vlbl;
                                        }
                                        *last_tick = Instant::now();
                                        st.render();
                                    }
                                }
                            }
                            FlyoutKind::Wifi {
                                status, net_scroll, ..
                            } => {
                                if items == 0 {
                                    return;
                                }
                                let other_len = wifi_other_networks(status).len();
                                let vis = if status.location_restricted { 3 } else { 5 };
                                if other_len > vis {
                                    let max_off = other_len - vis;
                                    let next = if items > 0 {
                                        net_scroll.saturating_sub(1)
                                    } else {
                                        (*net_scroll + 1).min(max_off)
                                    };
                                    if next != *net_scroll {
                                        *net_scroll = next;
                                        st.render();
                                    }
                                }
                            }
                            FlyoutKind::Bluetooth {
                                devices,
                                dev_scroll,
                                ..
                            } => {
                                if items == 0 {
                                    return;
                                }
                                if devices.len() > 6 {
                                    let max_off = devices.len() - 6;
                                    let next = if items > 0 {
                                        dev_scroll.saturating_sub(1)
                                    } else {
                                        (*dev_scroll + 1).min(max_off)
                                    };
                                    if next != *dev_scroll {
                                        *dev_scroll = next;
                                        st.render();
                                    }
                                }
                            }
                            FlyoutKind::Microphone { volume, muted, .. } => {
                                if level == 0 {
                                    return;
                                }
                                let step = level as f32 * 0.05;
                                *volume = (*volume + step).clamp(0.0, 1.0);
                                *muted = false;
                                set_master_mic_volume(*volume);
                                st.render();
                            }
                            FlyoutKind::Calendar {
                                view_year,
                                view_month,
                                ref notifications,
                                ref expanded_app,
                                notif_scroll,
                                ..
                            } => {
                                if items == 0 {
                                    return;
                                }
                                let gcount = group_notifications_by_app(notifications).len();
                                if gcount > CAL_MAX_VISIBLE_GROUPS {
                                    let max_off = gcount - CAL_MAX_VISIBLE_GROUPS;
                                    let next = if items > 0 {
                                        notif_scroll.saturating_sub(1)
                                    } else {
                                        (*notif_scroll + 1).min(max_off)
                                    };
                                    if next != *notif_scroll {
                                        *notif_scroll = next;
                                        let h = cal_total_height(
                                            *view_year,
                                            *view_month,
                                            notifications,
                                            expanded_app.as_deref(),
                                            *notif_scroll,
                                        );
                                        st.resize_height_dip(h);
                                        st.render();
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut release_cap = false;
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.drag_target != DragTarget::None {
                            let finished = st.drag_target;
                            st.drag_target = DragTarget::None;
                            release_cap = true;
                            if finished == DragTarget::MediaSeek {
                                if let FlyoutKind::Media {
                                    ref mut sessions,
                                    selected,
                                    ref mut scrub_frac,
                                    ref mut live_pos_secs,
                                    ref mut last_tick,
                                    ..
                                } = st.kind
                                {
                                    if let Some(sf) = scrub_frac.take() {
                                        let sel = selected.min(sessions.len().saturating_sub(1));
                                        if let Some(s) = sessions.get_mut(sel) {
                                            if s.info.duration_secs > 0 {
                                                let target_secs = (sf * s.info.duration_secs as f32)
                                                    .round()
                                                    as u32;
                                                s.info.position_secs = target_secs;
                                                s.info.position_sample = Some((
                                                    target_secs.saturating_mul(1000),
                                                    Instant::now(),
                                                ));
                                                *live_pos_secs = target_secs as f32;
                                                *last_tick = Instant::now();
                                                seek_media_session(&s.info.source_app, target_secs);
                                            }
                                        }
                                    }
                                }
                                st.render();
                            }
                            return;
                        }
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        let tray_up = if let FlyoutKind::SystemTray {
                            ref icons,
                            cols,
                            ref mut drag_icon,
                            ..
                        } = st.kind
                        {
                            let had_drag = drag_icon.take().is_some();
                            if had_drag {
                                release_cap = true;
                            }
                            hit_test_tray_grid(x, y, cols, icons.len())
                                .map(|idx| (icons[idx].key, cols, idx))
                        } else {
                            None
                        };
                        if let Some((key, cols, idx)) = tray_up {
                            let rect = st.tray_cell_screen_rect(cols, idx);
                            hide_tray_tooltip();
                            let sx = st.win_x_px + x_px;
                            let sy = st.win_y_px + y_px;
                            if let Some(ref mut disp) = st.tray_dispatcher {
                                disp(key, TrayMouseEvent::LeftUp, sx, sy, rect);
                            }
                            return;
                        }
                        if st.pressed_route_slot.take().is_some()
                            || st.pressed_media_btn.take().is_some()
                        {
                            st.render();
                        }
                        st.handle_click(x, y);
                    }
                }
            });
            if release_cap {
                let _ = ReleaseCapture();
            }
            run_pending_app_route_popover();
            apply_pending_theme();
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let shift_held = glass_gfx::is_key_down(VK_SHIFT.0);
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        if st.begin_bt_rename(x, y) {
                            return;
                        }
                        let hit = if let FlyoutKind::SystemTray {
                            ref icons, cols, ..
                        } = st.kind
                        {
                            hit_test_tray_grid(x, y, cols, icons.len())
                                .map(|idx| (icons[idx].key, cols, idx))
                        } else {
                            None
                        };
                        if let Some((key, cols, idx)) = hit {
                            hide_tray_tooltip();
                            if shift_held {
                                st.outcome = FlyoutOutcome::PinTrayIcon { key };
                            } else {
                                let icon_rect = st.tray_cell_screen_rect(cols, idx);
                                st.outcome = FlyoutOutcome::TrayRightClick {
                                    key,
                                    screen_x: st.win_x_px + x_px,
                                    screen_y: st.win_y_px + y_px,
                                    icon_rect,
                                };
                            }
                            st.closed = true;
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_MEDIA_LYRIC_ID {
                let _ = KillTimer(hwnd, TIMER_MEDIA_LYRIC_ID);
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.render();
                        }
                    }
                });
            } else if wparam.0 == TIMER_MEDIA_LIVE_ID {
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.sync_media_viz_runtime();
                            let motion_on = st.tokens.motion.enabled;
                            if let FlyoutKind::Media {
                                ref sessions,
                                selected,
                                scrub_frac,
                                ref mut live_pos_secs,
                                ref mut last_tick,
                                ref mut poll_elapsed_secs,
                                viz_enabled,
                                ref mut viz_bars,
                                ref mut viz_phase,
                                ref mut viz_pulse,
                                ..
                            } = st.kind
                            {
                                let now = Instant::now();
                                let dt = (now - *last_tick).as_secs_f32().clamp(0.0, 2.0);
                                *last_tick = now;
                                *poll_elapsed_secs += dt;

                                let mut need_redraw = false;
                                let sel = selected.min(sessions.len().saturating_sub(1));
                                let sel_playing = sessions
                                    .get(sel)
                                    .map(|s| s.info.is_playing && s.info.has_track())
                                    .unwrap_or(false);
                                if scrub_frac.is_none() {
                                    if let Some(s) = sessions.get(sel) {
                                        if s.info.is_playing && s.info.duration_secs > 0 {
                                            let prev_sec = live_pos_secs.round() as u32;
                                            *live_pos_secs = (*live_pos_secs + dt)
                                                .min(s.info.duration_secs as f32);
                                            if live_pos_secs.round() as u32 != prev_sec {
                                                need_redraw = true;
                                            }
                                        }
                                    }
                                }
                                if viz_enabled {
                                    let dt_v = dt.clamp(0.004, 0.12);
                                    if sel_playing && motion_on {
                                        let vf = audio_viz_frame();
                                        *viz_phase = vf.phase;
                                        if (vf.beat_pulse - *viz_pulse).abs() >= 0.012 {
                                            need_redraw = true;
                                        }
                                        *viz_pulse = vf.beat_pulse;
                                        let targets = sample_viz_bars::<MEDIA_VIZ_BAR_COUNT>(&vf);
                                        for (bar, &target) in
                                            viz_bars.iter_mut().zip(targets.iter())
                                        {
                                            if (target - *bar).abs() >= 0.012 {
                                                need_redraw = true;
                                            }
                                            *bar = target;
                                        }
                                    } else {
                                        let k = 1.0 - (-dt_v * 18.0).exp();
                                        for bar in viz_bars.iter_mut() {
                                            let target = 0.14;
                                            if (*bar - target).abs() >= 0.015 {
                                                *bar += (target - *bar) * k;
                                                need_redraw = true;
                                            } else {
                                                *bar = target;
                                            }
                                        }
                                        *viz_pulse = 0.0;
                                    }
                                }
                                if *poll_elapsed_secs >= 1.25 && scrub_frac.is_none() {
                                    *poll_elapsed_secs = 0.0;
                                    spawn_media_flyout_poll(hwnd);
                                }
                                if need_redraw {
                                    st.render();
                                }
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_MEDIA_POLL_DONE => {
            let fresh = PENDING_MEDIA_POLL.lock().ok().and_then(|mut g| g.take());
            if let Some(fresh_sessions) = fresh {
                if let Ok(mut g) = MEDIA_CACHED_SNAP.lock() {
                    *g = Some(fresh_sessions.clone());
                }
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let mut rebuild_thumbs = false;
                            let mut resize_target_h: Option<f32> = None;
                            if let FlyoutKind::Media {
                                ref mut sessions,
                                ref mut selected,
                                ref mut source_scroll,
                                scrub_frac,
                                ref mut live_pos_secs,
                                ref mut last_tick,
                                ref mut vol_level,
                                ref mut vol_muted,
                                ref mut vol_app_key,
                                ref mut vol_app_label,
                                viz_enabled,
                                lyrics_on,
                                ..
                            } = st.kind
                            {
                                if scrub_frac.is_none() {
                                    let was_multi = sessions.len() > 1;
                                    let prev_source = sessions
                                        .get(*selected)
                                        .map(|s| s.info.source_app.clone())
                                        .unwrap_or_default();
                                    let prev_sig: Vec<(String, String, bool)> = sessions
                                        .iter()
                                        .map(|s| {
                                            (
                                                s.info.source_app.clone(),
                                                s.info.title.clone(),
                                                s.thumbnail.is_some(),
                                            )
                                        })
                                        .collect();
                                    let next_sig: Vec<(String, String, bool)> = fresh_sessions
                                        .iter()
                                        .map(|s| {
                                            (
                                                s.info.source_app.clone(),
                                                s.info.title.clone(),
                                                s.thumbnail.is_some(),
                                            )
                                        })
                                        .collect();
                                    rebuild_thumbs = prev_sig != next_sig;

                                    *sessions = fresh_sessions;
                                    let now_multi = sessions.len() > 1;
                                    if now_multi != was_multi {
                                        resize_target_h = Some(media_flyout_height_dip(
                                            now_multi,
                                            viz_enabled,
                                            lyrics_on,
                                        ));
                                    }
                                    if !prev_source.is_empty() {
                                        if let Some(idx) = sessions.iter().position(|s| {
                                            s.info.source_app.eq_ignore_ascii_case(&prev_source)
                                        }) {
                                            *selected = idx;
                                        }
                                    }
                                    if *selected >= sessions.len() {
                                        *selected = 0;
                                    }
                                    let max_sc = sessions.len().saturating_sub(3);
                                    if *source_scroll > max_sc {
                                        *source_scroll = max_sc;
                                    }
                                    if let Some(cur) = sessions.get(*selected) {
                                        *live_pos_secs = cur.info.position_ms_now() as f32 / 1000.0;
                                        if vol_app_key.is_none() || rebuild_thumbs {
                                            let (vl, vm, vk, vlbl) = resolve_media_volume_state(
                                                &cur.info.source_app,
                                                &cur.info.title,
                                                cur.info.is_playing,
                                            );
                                            if vk.is_some() || rebuild_thumbs {
                                                *vol_level = vl;
                                                *vol_muted = vm;
                                                *vol_app_key = vk;
                                                *vol_app_label = vlbl;
                                            }
                                        }
                                    }
                                    *last_tick = Instant::now();
                                }
                            }
                            if let Some(th) = resize_target_h {
                                st.resize_height_dip(th);
                            }
                            if rebuild_thumbs {
                                st.media_thumbs.clear();
                                let accessible_title = match &st.kind {
                                    FlyoutKind::Sound { .. } => w!("GlassShell Sound"),
                                    FlyoutKind::Media { .. } => w!("GlassShell Media Player"),
                                    FlyoutKind::Wifi { .. } => w!("GlassShell Wi-Fi"),
                                    FlyoutKind::Bluetooth { .. } => w!("GlassShell Bluetooth"),
                                    FlyoutKind::Microphone { .. } => w!("GlassShell Microphone"),
                                    FlyoutKind::Display { .. } => w!("GlassShell Display"),
                                    FlyoutKind::Battery { .. } => w!("GlassShell Battery"),
                                    FlyoutKind::KeyboardLayout { .. } => {
                                        w!("GlassShell Keyboard Layout")
                                    }
                                    FlyoutKind::Calendar { .. } => w!("GlassShell Calendar"),
                                    FlyoutKind::Projection { .. } => w!("GlassShell Projection"),
                                    FlyoutKind::SystemTray { .. } => w!("GlassShell System Tray"),
                                };
                                let _ = SetWindowTextW(hwnd, accessible_title);
                                st.ensure_app_icons_loaded();
                            }
                            st.sync_media_viz_runtime();
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_FLYOUT_ASYNC_READY => {
            let updates: Vec<(u64, FlyoutAsyncUpdate)> = PENDING_ASYNC_UPDATES
                .lock()
                .map(|mut q| std::mem::take(&mut *q))
                .unwrap_or_default();
            if !updates.is_empty() {
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let active_gen = st.session_gen;
                            for (gen, upd) in updates {
                                if gen != active_gen {
                                    continue;
                                }
                                match upd {
                                    FlyoutAsyncUpdate::Sound {
                                        open_settings,
                                        snap,
                                    } => {
                                        if open_settings {
                                            WinXAction::SoundSettings.execute();
                                            st.closed = true;
                                            return;
                                        }
                                        if let Some(snap) = snap {
                                            let mut next_h: Option<f32> = None;
                                            if let FlyoutKind::Sound {
                                                ref mut volume,
                                                ref mut muted,
                                                ref mut devices,
                                                ref mut input_devices,
                                                ref mut spatial_options,
                                                ref mut app_sessions,
                                                ref mut app_scroll,
                                                ref mut routing_supported,
                                                ref mut loading,
                                            } = st.kind
                                            {
                                                *volume = snap.volume;
                                                *muted = snap.muted;
                                                *devices = snap.devices;
                                                *input_devices = snap.input_devices;
                                                *spatial_options = snap.spatial_options;
                                                *app_sessions = snap.app_sessions;
                                                *routing_supported = snap.routing_supported;
                                                *loading = false;
                                                let max_off = app_sessions
                                                    .len()
                                                    .saturating_sub(MAX_VISIBLE_AUDIO_APPS);
                                                if *app_scroll > max_off {
                                                    *app_scroll = max_off;
                                                }
                                                let has_sys = app_sessions
                                                    .first()
                                                    .map(|s| s.is_system_sounds)
                                                    .unwrap_or(false);
                                                let sl = compute_sound_layout_ex(
                                                    st.width,
                                                    app_sessions.len(),
                                                    has_sys,
                                                    spatial_options.len(),
                                                    devices.len(),
                                                    input_devices.len(),
                                                    SOUND_APPS_COLLAPSED.load(Ordering::Relaxed),
                                                    SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed),
                                                );
                                                if (sl.total_h - st.height).abs() > 1.0 {
                                                    next_h = Some(sl.total_h);
                                                }
                                            }
                                            let accessible_title = match &st.kind {
                                                FlyoutKind::Sound { .. } => w!("GlassShell Sound"),
                                                FlyoutKind::Media { .. } => {
                                                    w!("GlassShell Media Player")
                                                }
                                                FlyoutKind::Wifi { .. } => w!("GlassShell Wi-Fi"),
                                                FlyoutKind::Bluetooth { .. } => {
                                                    w!("GlassShell Bluetooth")
                                                }
                                                FlyoutKind::Microphone { .. } => {
                                                    w!("GlassShell Microphone")
                                                }
                                                FlyoutKind::Display { .. } => {
                                                    w!("GlassShell Display")
                                                }
                                                FlyoutKind::Battery { .. } => {
                                                    w!("GlassShell Battery")
                                                }
                                                FlyoutKind::KeyboardLayout { .. } => {
                                                    w!("GlassShell Keyboard Layout")
                                                }
                                                FlyoutKind::Calendar { .. } => {
                                                    w!("GlassShell Calendar")
                                                }
                                                FlyoutKind::Projection { .. } => {
                                                    w!("GlassShell Projection")
                                                }
                                                FlyoutKind::SystemTray { .. } => {
                                                    w!("GlassShell System Tray")
                                                }
                                            };
                                            let _ = SetWindowTextW(hwnd, accessible_title);
                                            st.ensure_app_icons_loaded();
                                            if let Some(th) = next_h {
                                                st.resize_height_dip(th);
                                            }
                                        }
                                    }
                                    FlyoutAsyncUpdate::WifiQuick { status: fresh } => {
                                        let mut next_h: Option<f32> = None;
                                        if let FlyoutKind::Wifi {
                                            ref mut status,
                                            ref mut scanning,
                                            ref mut loading,
                                            ref password_target,
                                            ref error_msg,
                                            ..
                                        } = st.kind
                                        {
                                            let loc_denied = fresh.location_restricted;
                                            *status = fresh;
                                            *loading = false;
                                            if loc_denied {
                                                *scanning = false;
                                            }
                                            let wl = compute_wifi_layout_ex(
                                                status,
                                                password_target.is_some(),
                                                error_msg.is_some(),
                                            );
                                            if (wl.total_h - st.height).abs() > 1.0 {
                                                next_h = Some(wl.total_h);
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                        if st.tokens.motion.enabled {
                                            st.animating = true;
                                        }
                                    }
                                    FlyoutAsyncUpdate::Wifi {
                                        open_settings,
                                        status: fresh,
                                    } => {
                                        if open_settings {
                                            WinXAction::WifiSettings.execute();
                                            st.closed = true;
                                            return;
                                        }
                                        let mut next_h: Option<f32> = None;
                                        if let FlyoutKind::Wifi {
                                            ref mut status,
                                            ref mut net_scroll,
                                            ref mut status_note,
                                            ref mut scanning,
                                            ref mut loading,
                                            ref password_target,
                                            ref error_msg,
                                            ..
                                        } = st.kind
                                        {
                                            *status = fresh;
                                            let max_off =
                                                wifi_other_networks(status).len().saturating_sub(5);
                                            if *net_scroll > max_off {
                                                *net_scroll = max_off;
                                            }
                                            status_note.clear();
                                            *scanning = false;
                                            *loading = false;
                                            let wl = compute_wifi_layout_ex(
                                                status,
                                                password_target.is_some(),
                                                error_msg.is_some(),
                                            );
                                            if (wl.total_h - st.height).abs() > 1.0 {
                                                next_h = Some(wl.total_h);
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                        if st.tokens.motion.enabled {
                                            st.animating = true;
                                        }
                                    }
                                    FlyoutAsyncUpdate::WifiConnectResult { err, status: fresh } => {
                                        let mut next_h: Option<f32> = None;
                                        if let FlyoutKind::Wifi {
                                            ref mut status,
                                            ref mut net_scroll,
                                            ref mut status_note,
                                            ref mut scanning,
                                            ref mut loading,
                                            ref mut password_target,
                                            ref mut password_buf,
                                            ref mut connecting_ssid,
                                            ref mut error_msg,
                                            ..
                                        } = st.kind
                                        {
                                            *status = fresh;
                                            let max_off =
                                                wifi_other_networks(status).len().saturating_sub(5);
                                            if *net_scroll > max_off {
                                                *net_scroll = max_off;
                                            }
                                            status_note.clear();
                                            *scanning = false;
                                            *loading = false;
                                            *connecting_ssid = None;
                                            match err {
                                                None => {
                                                    *password_target = None;
                                                    zeroize_string(password_buf);
                                                    *error_msg = None;
                                                    let connected_ssid = status.ssid.clone();
                                                    let suppressed = is_focus_dnd_active()
                                                        || is_monitor_in_fullscreen_game(
                                                            glass_gfx::monitor_from_cursor().rect,
                                                        );
                                                    if !suppressed
                                                        && status.connected
                                                        && !connected_ssid.trim().is_empty()
                                                        && should_emit_wifi_connect_notice(
                                                            &connected_ssid,
                                                        )
                                                    {
                                                        let msg = format!(
                                                            "{} {}",
                                                            st.lang.t("wifi.connected_to"),
                                                            connected_ssid
                                                        );
                                                        emit_shell_notice(
                                                            StatusEventKind::Network,
                                                            &msg,
                                                            &st.theme,
                                                            st.lang.is_rtl(),
                                                        );
                                                    }
                                                }
                                                Some(WifiConnectError::AuthFailed) => {
                                                    *error_msg = Some(
                                                        st.lang.t("wifi.auth_failed").to_string(),
                                                    );
                                                }
                                                Some(_) => {
                                                    *error_msg = Some(
                                                        st.lang
                                                            .t("wifi.connect_failed")
                                                            .to_string(),
                                                    );
                                                }
                                            }
                                            let wl = compute_wifi_layout_ex(
                                                status,
                                                password_target.is_some(),
                                                error_msg.is_some(),
                                            );
                                            if (wl.total_h - st.height).abs() > 1.0 {
                                                next_h = Some(wl.total_h);
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                    }
                                    FlyoutAsyncUpdate::Bluetooth {
                                        available: avail,
                                        radio_on: on,
                                        devices: devs,
                                        scan_done,
                                    } => {
                                        let mut next_h: Option<f32> = None;
                                        if let FlyoutKind::Bluetooth {
                                            ref mut available,
                                            ref mut radio_on,
                                            ref mut toggling,
                                            ref mut loading,
                                            ref mut scanning,
                                            ref mut dev_scroll,
                                            ref mut devices,
                                            ref mut busy_addr,
                                            ..
                                        } = st.kind
                                        {
                                            *available = avail;
                                            *radio_on = on;
                                            *toggling = false;
                                            *loading = false;
                                            *scanning = !scan_done && avail && on;
                                            *devices = devs;
                                            // A scan can answer while a device is still connecting: its row keeps the spinner.
                                            if !devices
                                                .iter()
                                                .any(|d| Some(d.address) == *busy_addr)
                                            {
                                                *busy_addr = None;
                                            }
                                            let max_off = devices.len().saturating_sub(6);
                                            if *dev_scroll > max_off {
                                                *dev_scroll = max_off;
                                            }
                                            let th = compute_bt_height_sections(
                                                *available, *radio_on, *loading, devices,
                                            );
                                            if (th - st.height).abs() > 1.0 {
                                                next_h = Some(th);
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                        if st.tokens.motion.enabled {
                                            st.animating = true;
                                        }
                                    }
                                    FlyoutAsyncUpdate::BtConnectResult { ok, devices: devs } => {
                                        let mut open_settings_fallback = false;
                                        let mut next_h: Option<f32> = None;
                                        let mut bt_notices: Vec<(
                                            String,
                                            Option<u8>,
                                            Option<glass_core::PodsBattery>,
                                            glass_core::DeviceGlyph,
                                            bool,
                                            bool,
                                        )> = Vec::new();
                                        if let FlyoutKind::Bluetooth {
                                            available,
                                            radio_on,
                                            loading,
                                            ref mut devices,
                                            ref mut busy_addr,
                                            ref mut status_note,
                                            ..
                                        } = st.kind
                                        {
                                            if ok {
                                                for d in &devs {
                                                    let conn_now =
                                                        d.state == BtConnectionState::Connected;
                                                    let was_conn = devices
                                                        .iter()
                                                        .find(|o| o.address == d.address)
                                                        .map(|o| {
                                                            o.state == BtConnectionState::Connected
                                                        })
                                                        .unwrap_or(false);
                                                    if conn_now != was_conn {
                                                        bt_notices.push((
                                                            d.display_name(),
                                                            d.battery_pct,
                                                            d.pods,
                                                            d.glyph(),
                                                            conn_now,
                                                            matches!(
                                                                d.device_type,
                                                                BtDeviceType::Audio
                                                                    | BtDeviceType::Headphones
                                                                    | BtDeviceType::Speaker
                                                            ),
                                                        ));
                                                    }
                                                }
                                            }
                                            *busy_addr = None;
                                            *devices = devs;
                                            let th = compute_bt_height_sections(
                                                available, radio_on, loading, devices,
                                            );
                                            if (th - st.height).abs() > 1.0 {
                                                next_h = Some(th);
                                            }
                                            if !ok {
                                                *status_note =
                                                    st.lang.t("bt.connect_failed").to_string();
                                                open_settings_fallback = true;
                                            } else {
                                                status_note.clear();
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                        let suppressed = is_focus_dnd_active()
                                            || is_monitor_in_fullscreen_game(
                                                glass_gfx::monitor_from_cursor().rect,
                                            );
                                        for (name, battery_pct, pods, glyph, connected, is_audio) in
                                            bt_notices
                                        {
                                            let status_lbl = if connected {
                                                st.lang.t("bt.connected")
                                            } else {
                                                st.lang.t("bt.disconnected")
                                            };
                                            let _ = emit_bluetooth_status(
                                                IslandBluetoothCard {
                                                    name,
                                                    battery_pct,
                                                    pods,
                                                    glyph,
                                                    connected,
                                                    is_audio,
                                                },
                                                status_lbl,
                                                &st.theme,
                                                st.lang.is_rtl(),
                                                suppressed,
                                            );
                                        }
                                        if open_settings_fallback {
                                            WinXAction::BluetoothSettings.execute();
                                        }
                                    }
                                    FlyoutAsyncUpdate::Battery {
                                        details: det,
                                        plans: pl,
                                        health_pct: hp,
                                        energy_saver: es,
                                    } => {
                                        let mut next_h: Option<f32> = None;
                                        let mut es_outcome = None;
                                        if let FlyoutKind::Battery {
                                            ref mut details,
                                            ref mut plans,
                                            ref mut health_pct,
                                            ref mut energy_saver,
                                            ref mut loading,
                                            ..
                                        } = st.kind
                                        {
                                            *details = det;
                                            *plans = pl;
                                            if hp.is_some() {
                                                *health_pct = hp;
                                            }
                                            *energy_saver = es;
                                            *loading = false;
                                            es_outcome = PENDING_BAT_ES_OUTCOME
                                                .lock()
                                                .ok()
                                                .and_then(|mut g| g.take());
                                            let bl = compute_battery_layout(
                                                details.present,
                                                plans.len(),
                                            );
                                            if (bl.total_h - st.height).abs() > 1.0 {
                                                next_h = Some(bl.total_h);
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                        if let Some(out) = es_outcome {
                                            let key_and_tone = match out {
                                                EnergySaverToggleOutcome::Enabled => {
                                                    Some(("es.enabled", SemanticBadgeTone::Success))
                                                }
                                                EnergySaverToggleOutcome::Disabled => {
                                                    Some(("es.disabled", SemanticBadgeTone::Amber))
                                                }
                                                EnergySaverToggleOutcome::AcOnlyUnsupported => {
                                                    Some((
                                                        "es.ac_unsupported",
                                                        SemanticBadgeTone::Amber,
                                                    ))
                                                }
                                                EnergySaverToggleOutcome::Failed => None,
                                            };
                                            if let Some((k, tone)) = key_and_tone {
                                                emit_shell_notice_with_tone(
                                                    StatusEventKind::Power,
                                                    st.lang.t(k),
                                                    Some(tone),
                                                    &st.theme,
                                                    st.lang.is_rtl(),
                                                );
                                            }
                                        }
                                    }
                                    FlyoutAsyncUpdate::Microphone {
                                        open_settings,
                                        volume: v,
                                        muted: m,
                                        devices: devs,
                                    } => {
                                        if open_settings {
                                            WinXAction::SoundSettings.execute();
                                            st.closed = true;
                                            return;
                                        }
                                        let mut next_h: Option<f32> = None;
                                        if let FlyoutKind::Microphone {
                                            ref mut volume,
                                            ref mut muted,
                                            ref mut devices,
                                            ref mut loading,
                                            ..
                                        } = st.kind
                                        {
                                            *volume = v;
                                            *muted = m;
                                            *devices = devs;
                                            *loading = false;
                                            let vis = devices.len().clamp(1, 4) as f32;
                                            let h = 176.0 + vis * 34.0;
                                            if (h - st.height).abs() > 1.0 {
                                                next_h = Some(h);
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                    }
                                    FlyoutAsyncUpdate::Display(snap) => {
                                        let mut next_h: Option<f32> = None;
                                        if let FlyoutKind::Display {
                                            ref mut brightness,
                                            ref mut ddc_available,
                                            ref mut ddc_loading,
                                            ref mut displays,
                                            ref mut night_light,
                                            ref mut night_light_strength,
                                            ref mut night_light_kelvin,
                                            last_nl_write,
                                            ref mut hdr_supported,
                                            ref mut hdr_enabled,
                                            ref mut mode_info,
                                            ref mut topology,
                                            ..
                                        } = st.kind
                                        {
                                            if !matches!(
                                                st.drag_target,
                                                DragTarget::MasterSlider
                                                    | DragTarget::DisplaySlider(_)
                                            ) {
                                                *brightness = snap.brightness;
                                                *displays = snap.displays;
                                            }
                                            *ddc_available = snap.ddc_available;
                                            *ddc_loading = matches!(
                                                get_ddc_brightness_state(),
                                                BrightnessState::Probing
                                            );
                                            if last_nl_write.elapsed()
                                                >= std::time::Duration::from_millis(1800)
                                                && st.drag_target
                                                    != DragTarget::DisplayNightLightWarmth
                                            {
                                                *night_light = snap.night_light;
                                                *night_light_strength = snap.night_light_strength;
                                                *night_light_kelvin = snap.night_light_kelvin;
                                            }
                                            *hdr_supported = snap.hdr_supported;
                                            *hdr_enabled = snap.hdr_enabled;
                                            *mode_info = snap.mode_info;
                                            *topology = snap.topology;
                                            let dl = compute_display_layout_ex(
                                                *hdr_supported,
                                                displays.len(),
                                                warmth_slider_shown(),
                                            );
                                            if (dl.total_h - st.height).abs() > 1.0 {
                                                next_h = Some(dl.total_h);
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                    }
                                }
                            }
                            st.drop_hidden_bt_rename();
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_DISPLAY_PROBE_DONE => {
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let mut next_h: Option<f32> = None;
                        if let FlyoutKind::Display {
                            ref mut brightness,
                            ref mut ddc_available,
                            ref mut ddc_loading,
                            ref mut displays,
                            hdr_supported,
                            ..
                        } = st.kind
                        {
                            if !matches!(
                                st.drag_target,
                                DragTarget::MasterSlider | DragTarget::DisplaySlider(_)
                            ) {
                                *displays = list_display_brightness_infos();
                                if let BrightnessState::Supported(v) = get_ddc_brightness_state() {
                                    *brightness = v;
                                    *ddc_available = true;
                                } else {
                                    *ddc_available = !displays.is_empty();
                                }
                                *ddc_loading =
                                    matches!(get_ddc_brightness_state(), BrightnessState::Probing);
                                let dl = compute_display_layout_ex(
                                    hdr_supported,
                                    displays.len(),
                                    warmth_slider_shown(),
                                );
                                if (dl.total_h - st.height).abs() > 1.0 {
                                    next_h = Some(dl.total_h);
                                }
                            }
                        }
                        if let Some(th) = next_h {
                            st.resize_height_dip(th);
                        }
                        st.render();
                    }
                }
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.drag_target = DragTarget::None;
                    }
                }
            });
            LRESULT(0)
        }
        // A click must not take the active app out of focus.
        windows::Win32::UI::WindowsAndMessaging::WM_MOUSEACTIVATE
            if glass_gfx::is_quiet_popup(hwnd) =>
        {
            LRESULT(windows::Win32::UI::WindowsAndMessaging::MA_NOACTIVATE as isize)
        }
        glass_gfx::WM_APP_POPUP_TEXT_FOCUS => {
            glass_gfx::take_text_focus(hwnd);
            LRESULT(0)
        }
        // A forwarded key was already taken as text by `WM_KEYDOWN`.
        WM_CHAR if glass_gfx::popup_keys_are_forwarded(hwnd) => LRESULT(0),
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                type_password_char(ch);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if let Some(ch) = glass_gfx::quiet_popup_char(hwnd, vk) {
                if type_password_char(ch) {
                    return LRESULT(0);
                }
            }
            let shift_held = glass_gfx::is_key_down(VK_SHIFT.0);
            let ctrl_held = glass_gfx::is_key_down(VK_CONTROL.0);
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if rename_key(st, vk, ctrl_held) {
                            return;
                        }
                        let active_gen = st.session_gen;
                        let pwd_handled = match &mut st.kind {
                            FlyoutKind::Wifi {
                                status,
                                password_target,
                                password_buf,
                                connecting_ssid,
                                error_msg,
                                scanning,
                                spin_angle,
                                ..
                            } if password_target.is_some() => {
                                if ctrl_held && vk == VK_V.0 {
                                    if let Some(clip) = read_text_from_clipboard(63) {
                                        let mut changed = false;
                                        for ch in clip.chars() {
                                            if ch.is_control() {
                                                continue;
                                            }
                                            if password_buf.chars().count() >= 63 {
                                                break;
                                            }
                                            password_buf.push(ch);
                                            changed = true;
                                        }
                                        if changed {
                                            *error_msg = None;
                                            st.render();
                                        }
                                    }
                                    true
                                } else if vk == VK_BACK.0 {
                                    password_buf.pop();
                                    *error_msg = None;
                                    st.render();
                                    true
                                } else if vk == VK_ESCAPE.0 {
                                    *password_target = None;
                                    zeroize_string(password_buf);
                                    *error_msg = None;
                                    let wl = compute_wifi_layout_ex(status, false, false);
                                    st.resize_height_dip(wl.total_h);
                                    st.render();
                                    true
                                } else if vk == VK_RETURN.0
                                    && !password_buf.is_empty()
                                    && connecting_ssid.is_none()
                                {
                                    if let Some((target_ssid, target_sec)) = password_target.clone()
                                    {
                                        let mut pass = std::mem::take(password_buf);
                                        *connecting_ssid =
                                            Some(st.lang.t("wifi.connecting").to_string());
                                        *error_msg = None;
                                        *scanning = true;
                                        *spin_angle = 0.0;
                                        st.animating = true;
                                        let hwnd_raw = st.hwnd.0 as isize;
                                        st.render();
                                        std::thread::spawn(move || {
                                            let res = connect_wifi_with_password(
                                                &target_ssid,
                                                &mut pass,
                                                &target_sec,
                                            );
                                            zeroize_string(&mut pass);
                                            let fresh = get_wifi_status();
                                            if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
                                                *g = Some(fresh.clone());
                                            }
                                            push_async_update_gen(
                                                hwnd_raw,
                                                active_gen,
                                                FlyoutAsyncUpdate::WifiConnectResult {
                                                    err: res.err(),
                                                    status: fresh,
                                                },
                                            );
                                        });
                                    }
                                    true
                                } else {
                                    false
                                }
                            }
                            _ => false,
                        };
                        if pwd_handled {
                            return;
                        }
                        if vk == VK_ESCAPE.0 {
                            st.request_close();
                        } else if vk == VK_BACK.0
                            && st.show_back
                            && matches!(
                                st.kind,
                                FlyoutKind::Sound { .. }
                                    | FlyoutKind::Wifi { .. }
                                    | FlyoutKind::Bluetooth { .. }
                                    | FlyoutKind::Battery { .. }
                                    | FlyoutKind::Projection { .. }
                                    | FlyoutKind::Display { .. }
                            )
                        {
                            st.outcome = FlyoutOutcome::BackToControlCenter;
                            st.request_close();
                        } else if vk == VK_DOWN.0 || (vk == VK_TAB.0 && !shift_held) {
                            let rects = st.focusable_rects();
                            if !rects.is_empty() {
                                let next = match st.kb_focus_idx {
                                    Some(i) => (i + 1) % rects.len(),
                                    None => 0,
                                };
                                st.kb_focus_idx = Some(next);
                                st.kb_mode = true;
                                st.render();
                            }
                        } else if vk == VK_UP.0 || (vk == VK_TAB.0 && shift_held) {
                            let rects = st.focusable_rects();
                            if !rects.is_empty() {
                                let next = match st.kb_focus_idx {
                                    Some(i) => (i + rects.len() - 1) % rects.len(),
                                    None => rects.len() - 1,
                                };
                                st.kb_focus_idx = Some(next);
                                st.kb_mode = true;
                                st.render();
                            }
                        } else if vk == VK_LEFT.0 || vk == VK_RIGHT.0 {
                            let dir = if vk == VK_RIGHT.0 { 1.0 } else { -1.0 };
                            match &mut st.kind {
                                FlyoutKind::Sound { volume, muted, .. } => {
                                    *volume = (*volume + dir * 0.05).clamp(0.0, 1.0);
                                    *muted = false;
                                    set_master_volume(*volume);
                                    st.kb_mode = true;
                                    st.render();
                                }
                                FlyoutKind::Microphone { volume, muted, .. } => {
                                    *volume = (*volume + dir * 0.05).clamp(0.0, 1.0);
                                    *muted = false;
                                    set_master_mic_volume(*volume);
                                    st.kb_mode = true;
                                    st.render();
                                }
                                FlyoutKind::Display {
                                    brightness,
                                    ddc_available,
                                    ..
                                } if *ddc_available => {
                                    *brightness = (*brightness + dir * 0.05).clamp(0.0, 1.0);
                                    set_ddc_brightness(*brightness);
                                    st.kb_mode = true;
                                    st.render();
                                }
                                FlyoutKind::Media {
                                    sessions,
                                    selected,
                                    live_pos_secs,
                                    ..
                                } => {
                                    let sel = (*selected).min(sessions.len().saturating_sub(1));
                                    if let Some(s) = sessions.get_mut(sel) {
                                        if s.info.duration_secs > 0 {
                                            let next_pos = ((*live_pos_secs + dir * 5.0).round()
                                                as i32)
                                                .clamp(0, s.info.duration_secs as i32)
                                                as u32;
                                            *live_pos_secs = next_pos as f32;
                                            s.info.position_secs = next_pos;
                                            s.info.position_sample = Some((
                                                next_pos.saturating_mul(1000),
                                                Instant::now(),
                                            ));
                                            seek_media_session(&s.info.source_app, next_pos);
                                            st.kb_mode = true;
                                            st.render();
                                        }
                                    }
                                }
                                _ => {
                                    let rects = st.focusable_rects();
                                    if !rects.is_empty() {
                                        let delta =
                                            if vk == VK_RIGHT.0 { 1 } else { rects.len() - 1 };
                                        let next = st
                                            .kb_focus_idx
                                            .map(|i| (i + delta) % rects.len())
                                            .unwrap_or(0);
                                        st.kb_focus_idx = Some(next);
                                        st.kb_mode = true;
                                        st.render();
                                    }
                                }
                            }
                        } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                            let rects = st.focusable_rects();
                            if let Some(idx) = st.kb_focus_idx {
                                if let Some(fr) = rects.get(idx).copied() {
                                    st.kb_mode = true;
                                    st.handle_click(
                                        (fr.left + fr.right) * 0.5,
                                        (fr.top + fr.bottom) * 0.5,
                                    );
                                }
                            } else if !rects.is_empty() {
                                st.kb_focus_idx = Some(0);
                                st.kb_mode = true;
                                st.render();
                            }
                        }
                    }
                }
            });
            run_pending_app_route_popover();
            apply_pending_theme();
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if state != WA_INACTIVE {
                            st.activated = true;
                        } else if !st.sub_popover_open
                            && st.activated
                            && st.opened_at.elapsed().as_millis() > 150
                        {
                            st.request_close();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE | WM_DESTROY => {
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.drag_target = DragTarget::None;
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn show_flyout_window(
    anchor_x_px: i32,
    top_px: i32,
    width_dip: f32,
    height_dip: f32,
    kind: FlyoutKind,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        width_dip,
        height_dip,
        kind,
        lang,
        theme,
        None,
        false,
    )
}

fn show_flyout_window_ex(
    anchor_x_px: i32,
    top_px: i32,
    width_dip: f32,
    height_dip: f32,
    kind: FlyoutKind,
    lang: UiLang,
    theme: &ThemeConfig,
    tray_dispatcher: Option<Box<dyn FnMut(TrayIconKey, TrayMouseEvent, i32, i32, [i32; 4])>>,
    show_back: bool,
) -> FlyoutOutcome {
    if FLYOUT_OPEN.swap(true, Ordering::SeqCst) {
        return FlyoutOutcome::None;
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            hide_tray_tooltip();
            FLYOUT_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _g = Guard;

    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return FlyoutOutcome::None;
        };
        FLYOUT_REG.with(|reg| {
            if !reg.get() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    style: CS_DBLCLKS,
                    lpfnWndProc: Some(flyout_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellTrayFlyout"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                reg.set(true);
            }
        });

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellTrayFlyout"),
            w!(""),
            WS_POPUP,
            0,
            0,
            10,
            10,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        ) else {
            return FlyoutOutcome::None;
        };

        let mon = monitor_from_point(POINT {
            x: anchor_x_px,
            y: top_px,
        });
        let dpi = mon.dpi;
        let w_px = (width_dip * dpi / 96.0).round() as i32;
        let h_px = (height_dip * dpi / 96.0).round() as i32;
        let margin_px = (crate::bar::TOPBAR_POPOVER_GAP_DIP * dpi / 96.0).round() as i32;
        let (x_px, clamped_top_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            anchor_x_px,
            top_px,
            w_px,
            h_px,
            mon.work_rect,
            margin_px,
            PopupAlignX::CenterOnAnchor,
            PopupAlignY::BelowAnchor,
        );

        // Read once, while the window is still hidden.
        let tokens = DesignTokens::sampled(theme, x_px, clamped_top_px, w_px, h_px);
        let comp_blur = if tokens.effects.blur_enabled
            && os_backdrop_tier() == OsBackdropTier::Win11RoundedBlur
        {
            RoundedBlurBackdrop::new(hwnd, SurfaceRole::FloatingPopover.blur_dip()).ok()
        } else {
            None
        };
        let backdrop = if comp_blur.is_none() {
            GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled)
        } else {
            None
        };
        let slide_y0 = if tokens.motion.enabled {
            (-12.0 * dpi / 96.0).round() as i32
        } else {
            0
        };
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x_px,
            clamped_top_px + slide_y0,
            w_px,
            h_px,
            SWP_NOACTIVATE,
        );

        let Ok(surface) = GfxSurface::new(hwnd, w_px as u32, h_px as u32, dpi) else {
            drop(comp_blur);
            if let Some(ref bd) = backdrop {
                bd.hide();
            }
            let _ = DestroyWindow(hwnd);
            return FlyoutOutcome::None;
        };

        let is_sound_flyout = matches!(kind, FlyoutKind::Sound { .. });
        let is_media_flyout = matches!(kind, FlyoutKind::Media { .. });
        let is_battery_flyout = matches!(kind, FlyoutKind::Battery { .. });
        let is_wifi_flyout = matches!(kind, FlyoutKind::Wifi { .. });
        let is_bt_flyout = matches!(kind, FlyoutKind::Bluetooth { .. });
        let is_mic_flyout = matches!(kind, FlyoutKind::Microphone { .. });
        let is_display_flyout = matches!(kind, FlyoutKind::Display { .. });
        // A toggle answered after its flyout closed must not show up in this one.
        if let Ok(mut g) = PENDING_BAT_ES_OUTCOME.lock() {
            *g = None;
        }
        let wifi_auto_scan = matches!(
            kind,
            FlyoutKind::Wifi {
                ref status,
                ..
            } if status.has_wifi_adapter && status.radio_on
        );
        let mut open_spring = Spring::new(0.0, glass_gfx::popover_spring(true));
        open_spring.set_target(1.0);
        let mut height_spring = Spring::new(height_dip, glass_gfx::morph_spring(true));
        height_spring.snap(height_dip);
        let session_gen = FLYOUT_SESSION_GEN.fetch_add(1, Ordering::AcqRel) + 1;
        let scan_cancel = Arc::new(AtomicBool::new(false));
        let mut st = FlyoutState {
            hwnd,
            comp_blur,
            backdrop,
            surface,
            switch_anims: RefCell::default(),
            cached_fonts: RefCell::new(None),
            kind,
            lang,
            theme: theme.clone(),
            tokens,
            dpi,
            monitor_work_rect: mon.work_rect,
            anchor_x_px,
            anchor_top_px: top_px,
            width: width_dip,
            height: height_dip,
            w_px,
            h_px,
            target_y_px: clamped_top_px,
            tracking_mouse: false,
            drag_target: DragTarget::None,
            hover_row: None,
            hover_fade: RefCell::default(),
            hover_route_slot: None,
            pressed_route_slot: None,
            pressed_media_btn: None,
            kb_focus_idx: None,
            kb_mode: false,
            bt_rename: None,
            app_icons: RefCell::new(BoundedLruCache::new(APP_ICON_CACHE_MAX, 0, None)),
            tray_bitmaps: HashMap::new(),
            tray_dispatcher,
            media_thumbs: Vec::new(),
            win_x_px: x_px,
            win_y_px: clamped_top_px + slide_y0,
            last_applied_y_px: clamped_top_px + slide_y0,
            open_spring,
            height_spring,
            session_gen,
            scan_cancel: scan_cancel.clone(),
            closing: false,
            animating: true,
            last_frame: Instant::now(),
            activated: false,
            opened_at: Instant::now(),
            sub_popover_open: false,
            pending_route_popover: None,
            show_back,
            outcome: FlyoutOutcome::None,
            lyric_wake: Cell::new(None),
            pending_theme: None,
            closed: false,
        };
        let accessible_title = match &st.kind {
            FlyoutKind::Sound { .. } => w!("GlassShell Sound"),
            FlyoutKind::Media { .. } => w!("GlassShell Media Player"),
            FlyoutKind::Wifi { .. } => w!("GlassShell Wi-Fi"),
            FlyoutKind::Bluetooth { .. } => w!("GlassShell Bluetooth"),
            FlyoutKind::Microphone { .. } => w!("GlassShell Microphone"),
            FlyoutKind::Display { .. } => w!("GlassShell Display"),
            FlyoutKind::Battery { .. } => w!("GlassShell Battery"),
            FlyoutKind::KeyboardLayout { .. } => w!("GlassShell Keyboard Layout"),
            FlyoutKind::Calendar { .. } => w!("GlassShell Calendar"),
            FlyoutKind::Projection { .. } => w!("GlassShell Projection"),
            FlyoutKind::SystemTray { .. } => w!("GlassShell System Tray"),
        };
        let _ = SetWindowTextW(hwnd, accessible_title);
        st.ensure_app_icons_loaded();
        st.render();
        let initial_t = st.open_spring.value.clamp(0.0, 1.0);
        FLYOUT.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(st);
            }
        });
        let _modal_guard = ActiveModalGuard::register_transient(hwnd);

        FLYOUT.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st_ref) = guard.as_mut() {
                    st_ref.sync_window_and_backdrop(
                        clamped_top_px + slide_y0,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        initial_t > 0.02,
                    );
                }
            }
        });
        let quiet = glass_gfx::present_popup(hwnd);
        if is_sound_flyout {
            spawn_sound_refresh(hwnd, lang.t("sound.spatial_off").to_string());
        }
        if is_media_flyout {
            spawn_media_flyout_poll(hwnd);
            let _ = SetTimer(hwnd, TIMER_MEDIA_LIVE_ID, 1_000, None);
            FLYOUT.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.sync_media_viz_runtime();
                    }
                }
            });
        }
        if is_wifi_flyout {
            let _ = wifi_auto_scan;
            spawn_wifi_refresh(hwnd, session_gen, scan_cancel.clone());
        }
        if is_bt_flyout {
            spawn_bt_refresh(hwnd, session_gen, scan_cancel.clone(), true);
        }
        if is_mic_flyout {
            spawn_mic_refresh(hwnd);
        }
        if is_battery_flyout {
            spawn_battery_refresh(hwnd);
        }
        if is_display_flyout {
            register_brightness_probe_listener(hwnd.0 as isize, WM_APP_DISPLAY_PROBE_DONE);
            spawn_display_refresh(hwnd);
        }

        FLYOUT.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(st) = g.as_mut() {
                    st.last_frame = Instant::now();
                }
            }
        });
        glass_gfx::run_modal_frame_loop(
            || {
                FLYOUT.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| {
                            g.as_ref().map(|s| {
                                let media_viz_anim = match &s.kind {
                                    FlyoutKind::Media {
                                        sessions,
                                        selected,
                                        viz_enabled,
                                        beat_border_enabled,
                                        ..
                                    } => {
                                        let sel = (*selected).min(sessions.len().saturating_sub(1));
                                        let playing = sessions
                                            .get(sel)
                                            .map(|it| it.info.is_playing && it.info.has_track())
                                            .unwrap_or(false);
                                        (*viz_enabled || *beat_border_enabled)
                                            && playing
                                            && s.tokens.motion.enabled
                                    }
                                    _ => false,
                                };
                                (
                                    s.closed,
                                    s.animating
                                        || media_viz_anim
                                        || s.switch_anims.borrow().is_moving()
                                        || s.hover_fade.borrow().is_moving(),
                                )
                            })
                        })
                        .unwrap_or((true, false))
                })
            },
            || {
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if !st.closed {
                                st.step_frame();
                            }
                            return (st.animating || st.switch_anims.borrow().is_moving())
                                && !st.closed;
                        }
                    }
                    false
                })
            },
        );

        if is_media_flyout {
            let _ = KillTimer(hwnd, TIMER_MEDIA_LIVE_ID);
            audio_viz_set_client(VIZ_CLIENT_FLYOUT, false);
        }
        if is_display_flyout {
            register_brightness_probe_listener(0, 0);
        }
        scan_cancel.store(true, Ordering::Release);
        FLYOUT_SESSION_GEN.fetch_add(1, Ordering::AcqRel);

        let outcome = FLYOUT.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(mut s) = g.take() {
                    if let FlyoutKind::Wifi {
                        ref mut password_buf,
                        ..
                    } = s.kind
                    {
                        zeroize_string(password_buf);
                    }
                    s.outcome
                } else {
                    FlyoutOutcome::None
                }
            } else {
                FlyoutOutcome::None
            }
        });
        drop(quiet);
        drop(_modal_guard);
        hide_tray_tooltip();
        let _ = DestroyWindow(hwnd);
        if let Ok(mut g) = PENDING_ASYNC_UPDATES.lock() {
            g.clear();
            g.shrink_to_fit();
        }
        if is_media_flyout {
            if let Ok(mut g) = PENDING_MEDIA_POLL.lock() {
                *g = None;
            }
            if let Ok(mut g) = MEDIA_CACHED_SNAP.lock() {
                if let Some(items) = g.as_mut() {
                    items.truncate(4);
                    for item in items.iter_mut() {
                        item.thumbnail = None;
                    }
                }
            }
        }
        glass_gfx::trim_gpu_memory();
        outcome
    }
}

/// Releases cached flyout snapshots and decoded artwork buffers (called on shutdown).
pub fn clear_flyout_caches() {
    if let Ok(mut g) = PENDING_MEDIA_POLL.lock() {
        *g = None;
    }
    if let Ok(mut g) = PENDING_ASYNC_UPDATES.lock() {
        g.clear();
        g.shrink_to_fit();
    }
    if let Ok(mut g) = SOUND_CACHED_SNAP.lock() {
        *g = None;
    }
    if let Ok(mut g) = MEDIA_CACHED_SNAP.lock() {
        *g = None;
    }
    if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
        *g = None;
    }
    if let Ok(mut g) = BT_CACHED_SNAP.lock() {
        *g = None;
    }
    if let Ok(mut g) = BATTERY_CACHED_SNAP.lock() {
        *g = None;
    }
    if let Ok(mut g) = MIC_CACHED_SNAP.lock() {
        *g = None;
    }
    if let Ok(mut g) = DISPLAY_CACHED_SNAP.lock() {
        *g = None;
    }
}

pub(crate) fn sort_system_sounds_first(sessions: &mut [AppAudioSession]) {
    sessions.sort_by(|a, b| {
        b.is_system_sounds
            .cmp(&a.is_system_sounds)
            .then_with(|| b.is_active.cmp(&a.is_active))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

pub fn show_sound_flyout(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    show_sound_flyout_ex(anchor_x_px, top_px, lang, theme, false)
}

pub fn show_sound_flyout_ex(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
    show_back: bool,
) -> FlyoutOutcome {
    let cached = SOUND_CACHED_SNAP.lock().ok().and_then(|g| g.clone());
    let (
        volume,
        muted,
        devices,
        input_devices,
        spatial_options,
        app_sessions,
        routing_supported,
        loading,
    ) = if let Some(snap) = cached {
        (
            snap.volume,
            snap.muted,
            snap.devices,
            snap.input_devices,
            snap.spatial_options,
            snap.app_sessions,
            snap.routing_supported,
            false,
        )
    } else {
        let (v, m) = get_master_volume().unwrap_or((0.5, false));
        (
            v,
            m,
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            false,
            true,
        )
    };
    let has_sys_first = app_sessions
        .first()
        .map(|s| s.is_system_sounds)
        .unwrap_or(false);
    let width = 336.0;
    let apps_collapsed = SOUND_APPS_COLLAPSED.load(Ordering::Relaxed);
    let spatial_collapsed = SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed);
    let layout = compute_sound_layout_ex(
        width,
        app_sessions.len(),
        has_sys_first,
        spatial_options.len(),
        devices.len(),
        input_devices.len(),
        apps_collapsed,
        spatial_collapsed,
    );
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        width,
        layout.total_h,
        FlyoutKind::Sound {
            volume,
            muted,
            devices,
            input_devices,
            spatial_options,
            app_sessions,
            app_scroll: 0,
            routing_supported,
            loading,
        },
        lang,
        theme,
        None,
        show_back,
    )
}

pub fn show_layout_flyout(
    anchor_x_px: i32,
    top_px: i32,
    fg_hwnd: isize,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    let layouts = list_installed_keyboard_layouts(fg_hwnd);
    let rows = layouts.len().clamp(1, 6) as f32;
    let h = 128.0 + rows * 32.0;
    show_flyout_window(
        anchor_x_px,
        top_px,
        256.0,
        h,
        FlyoutKind::KeyboardLayout { fg_hwnd, layouts },
        lang,
        theme,
    )
}

fn resolve_media_volume_state(
    source_app: &str,
    track_title: &str,
    is_playing: bool,
) -> (f32, bool, Option<String>, String) {
    if let Some(binding) = resolve_media_source_audio_binding(source_app, track_title, is_playing) {
        (
            binding.volume.clamp(0.0, 1.0),
            binding.muted,
            Some(binding.target_key),
            binding.display_label,
        )
    } else {
        (1.0, false, None, String::new())
    }
}

pub fn show_media_flyout(
    anchor_x_px: i32,
    top_px: i32,
    fallback_track: Option<MediaTrackInfo>,
    lang: UiLang,
    theme: &ThemeConfig,
    visualizer_enabled: bool,
    beat_border_enabled: bool,
) -> FlyoutOutcome {
    show_media_flyout_with_palette(
        anchor_x_px,
        top_px,
        fallback_track,
        lang,
        theme,
        visualizer_enabled,
        beat_border_enabled,
        1.18,
        VisualizerPalette::default(),
        None,
        LyricsPrefs::default(),
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn show_media_flyout_with_palette(
    anchor_x_px: i32,
    top_px: i32,
    fallback_track: Option<MediaTrackInfo>,
    lang: UiLang,
    theme: &ThemeConfig,
    visualizer_enabled: bool,
    beat_border_enabled: bool,
    beat_rim_intensity: f32,
    viz_palette: VisualizerPalette,
    viz_duo: Option<[[u8; 3]; 2]>,
    lyrics: LyricsPrefs,
    lyrics_page: bool,
) -> FlyoutOutcome {
    let lyrics_on = lyrics.enabled && lyrics_page;
    let mut sessions = MEDIA_CACHED_SNAP
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or_default();
    if sessions.is_empty() {
        if let Some(tr) = fallback_track {
            if tr.has_track() {
                sessions.push(MediaSessionItem {
                    info: tr,
                    thumbnail: None,
                });
            }
        }
    }
    let init_pos = sessions
        .first()
        .map(|s| s.info.position_ms_now() as f32 / 1000.0)
        .unwrap_or(0.0);
    let (init_src, init_title, init_playing) = sessions
        .first()
        .map(|s| {
            (
                s.info.source_app.as_str(),
                s.info.title.as_str(),
                s.info.is_playing,
            )
        })
        .unwrap_or(("", "", false));
    let (vol_level, vol_muted, vol_app_key, vol_app_label) =
        resolve_media_volume_state(init_src, init_title, init_playing);
    let total_h = media_flyout_height_dip(sessions.len() > 1, visualizer_enabled, lyrics_on);
    let (init_bars, init_phase, init_pulse) = if visualizer_enabled && init_playing {
        let vf = audio_viz_frame();
        (
            sample_viz_bars::<MEDIA_VIZ_BAR_COUNT>(&vf),
            vf.phase,
            vf.beat_pulse,
        )
    } else {
        ([0.14; MEDIA_VIZ_BAR_COUNT], 0.0, 0.0)
    };
    show_flyout_window(
        anchor_x_px,
        top_px,
        344.0,
        total_h,
        FlyoutKind::Media {
            sessions,
            selected: 0,
            source_scroll: 0,
            hovered_btn: None,
            scrub_frac: None,
            live_pos_secs: init_pos,
            last_tick: Instant::now(),
            poll_elapsed_secs: 0.0,
            vol_level,
            vol_muted,
            vol_app_key,
            vol_app_label,
            viz_enabled: visualizer_enabled,
            beat_border_enabled,
            beat_rim_intensity,
            viz_palette,
            viz_duo,
            viz_bars: init_bars,
            viz_phase: init_phase,
            viz_pulse: init_pulse,
            viz_timer_fast: false,
            lyrics_on,
            lyrics,
        },
        lang,
        theme,
    )
}

pub fn show_tray_flyout(
    anchor_x_px: i32,
    top_px: i32,
    icons: Vec<TrayAppIcon>,
    lang: UiLang,
    theme: &ThemeConfig,
    tray_dispatcher: Box<dyn FnMut(TrayIconKey, TrayMouseEvent, i32, i32, [i32; 4])>,
) -> FlyoutOutcome {
    let hidden_apps = list_hidden_tray_windows();
    let hidden_vis = hidden_apps.len().min(HIDDEN_ROWS_MAX);
    let count = icons.len().min(TRAY_MAX_ICONS);
    let cols = if count == 0 { 4 } else { count.clamp(1, 5) };
    let width = if count == 0 && hidden_vis == 0 {
        196.0
    } else {
        let grid_w = TRAY_GRID_PAD * 2.0 + cols as f32 * TRAY_CELL_SIZE;
        if hidden_vis > 0 {
            grid_w.max(224.0)
        } else {
            grid_w.max(56.0)
        }
    };
    let grid_bottom = tray_grid_bottom_y(cols, count);
    let hidden_h = if hidden_vis > 0 {
        36.0 + hidden_vis as f32 * 34.0
    } else {
        0.0
    };
    let h = grid_bottom + TRAY_GRID_PAD + hidden_h;
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        width,
        h,
        FlyoutKind::SystemTray {
            icons,
            hidden_apps,
            cols,
            hovered_hidden: None,
            hovered: None,
            drag_icon: None,
        },
        lang,
        theme,
        Some(tray_dispatcher),
        false,
    )
}

pub fn show_wifi_flyout(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    show_wifi_flyout_ex(anchor_x_px, top_px, lang, theme, false)
}

pub fn show_wifi_flyout_ex(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
    show_back: bool,
) -> FlyoutOutcome {
    let cached = WIFI_CACHED_SNAP.lock().ok().and_then(|g| g.clone());
    let (status, loading) = match cached {
        Some(s) => (s, false),
        None => {
            if is_wifi_cache_initialized() {
                let (has_adapter, radio_on, wifi_conn, eth_conn) = get_cached_network_state();
                (
                    WifiStatus {
                        has_wifi_adapter: has_adapter,
                        radio_on,
                        connected: wifi_conn,
                        ethernet_connected: eth_conn,
                        ..Default::default()
                    },
                    true,
                )
            } else {
                (WifiStatus::default(), true)
            }
        }
    };
    let wl = compute_wifi_layout(&status);
    let auto_scan = status.has_wifi_adapter && status.radio_on && !status.location_restricted;
    let sw_init = if status.radio_on { 1.0 } else { 0.0 };
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        312.0,
        wl.total_h,
        FlyoutKind::Wifi {
            status,
            net_scroll: 0,
            status_note: String::new(),
            scanning: auto_scan,
            loading,
            switch_anim: sw_init,
            spin_angle: 0.0,
            password_target: None,
            password_buf: String::new(),
            password_masked: true,
            connecting_ssid: None,
            error_msg: None,
        },
        lang,
        theme,
        None,
        show_back,
    )
}

pub fn show_bluetooth_flyout(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    show_bluetooth_flyout_ex(anchor_x_px, top_px, lang, theme, false)
}

pub fn show_bluetooth_flyout_ex(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
    show_back: bool,
) -> FlyoutOutcome {
    let cached = BT_CACHED_SNAP.lock().ok().and_then(|g| *g);
    let cached_devs = get_cached_bt_devices().unwrap_or_default();
    let (available, radio_on, loading) = match cached {
        Some((avail, on)) => (avail, on, false),
        None => (true, false, true),
    };
    let h = compute_bt_height_sections(available, radio_on, loading, &cached_devs);
    let sw_init = if radio_on { 1.0 } else { 0.0 };
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        312.0,
        h,
        FlyoutKind::Bluetooth {
            available,
            radio_on,
            toggling: false,
            loading,
            scanning: available && radio_on,
            switch_anim: sw_init,
            spin_angle: 0.0,
            dev_scroll: 0,
            devices: cached_devs,
            busy_addr: None,
            status_note: String::new(),
        },
        lang,
        theme,
        None,
        show_back,
    )
}

pub fn show_microphone_flyout(
    anchor_x_px: i32,
    top_px: i32,
    mic_usage: MicrophoneUsageState,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    let cached = MIC_CACHED_SNAP.lock().ok().and_then(|g| g.clone());
    let (volume, muted, devices, loading) = match cached {
        Some((v, m, devs)) => (v, m, devs, false),
        None => (1.0, false, Vec::new(), true),
    };
    let vis = devices.len().clamp(1, 4) as f32;
    let h = 176.0 + vis * 34.0;
    show_flyout_window(
        anchor_x_px,
        top_px,
        320.0,
        h,
        FlyoutKind::Microphone {
            volume,
            muted,
            devices,
            mic_usage,
            loading,
        },
        lang,
        theme,
    )
}

pub fn show_projection_flyout(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    show_projection_flyout_ex(anchor_x_px, top_px, lang, theme, false)
}

pub fn show_projection_flyout_ex(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
    show_back: bool,
) -> FlyoutOutcome {
    let current = get_display_topology();
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        276.0,
        216.0,
        FlyoutKind::Projection { current },
        lang,
        theme,
        None,
        show_back,
    )
}

pub fn show_display_flyout(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    show_display_flyout_ex(anchor_x_px, top_px, lang, theme, false)
}

pub fn show_display_flyout_ex(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
    show_back: bool,
) -> FlyoutOutcome {
    let cached = DISPLAY_CACHED_SNAP.lock().ok().and_then(|g| g.clone());
    let (
        brightness,
        ddc_available,
        ddc_loading,
        displays,
        night_light,
        night_light_strength,
        night_light_kelvin,
        hdr_supported,
        hdr_enabled,
        mode_info,
        topology,
    ) = if let Some(snap) = cached {
        let live_displays = list_display_brightness_infos();
        let displays = if live_displays.is_empty() {
            snap.displays
        } else {
            live_displays
        };
        (
            snap.brightness,
            snap.ddc_available || !displays.is_empty(),
            matches!(get_ddc_brightness_state(), BrightnessState::Probing),
            displays,
            snap.night_light,
            snap.night_light_strength,
            snap.night_light_kelvin,
            snap.hdr_supported,
            snap.hdr_enabled,
            snap.mode_info,
            snap.topology,
        )
    } else {
        let displays = list_display_brightness_infos();
        let state = get_ddc_brightness_state();
        let (b, avail, loading) = match state {
            BrightnessState::Supported(v) => (v, true, false),
            BrightnessState::Probing => (0.65, !displays.is_empty(), true),
            BrightnessState::Unsupported => (0.65, !displays.is_empty(), false),
        };
        let night_light = is_night_light_enabled().unwrap_or(false);
        let (nl_s, nl_k) = get_night_light_strength();
        let (hdr_supported, hdr_enabled) = get_primary_hdr_state();
        let mode_info = get_current_display_info();
        let topology = get_display_topology();
        (
            b,
            avail,
            loading,
            displays,
            night_light,
            nl_s,
            nl_k,
            hdr_supported,
            hdr_enabled,
            mode_info,
            topology,
        )
    };
    let dl = compute_display_layout_ex(hdr_supported, displays.len(), warmth_slider_shown());
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        296.0,
        dl.total_h,
        FlyoutKind::Display {
            brightness,
            ddc_available,
            ddc_loading,
            displays,
            link_all: false,
            night_light,
            night_light_strength,
            night_light_kelvin,
            last_nl_write: Instant::now() - std::time::Duration::from_secs(2),
            hdr_supported,
            hdr_enabled,
            mode_info,
            topology,
        },
        lang,
        theme,
        None,
        show_back,
    )
}

pub fn show_battery_flyout(
    anchor_x_px: i32,
    top_px: i32,
    awake: bool,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    show_battery_flyout_ex(anchor_x_px, top_px, awake, lang, theme, false)
}

pub fn show_battery_flyout_ex(
    anchor_x_px: i32,
    top_px: i32,
    awake: bool,
    lang: UiLang,
    theme: &ThemeConfig,
    show_back: bool,
) -> FlyoutOutcome {
    let cached = BATTERY_CACHED_SNAP.lock().ok().and_then(|g| g.clone());
    let (details, plans, health_pct, energy_saver, loading) = match cached {
        Some((d, p, hp, es)) => (d, p, hp, es, false),
        None => (
            BatteryDetails {
                present: get_battery_details().present,
                percent: 100,
                is_charging: false,
                ac_online: false,
                battery_saver: false,
                remaining_secs: None,
                time_to_full_secs: None,
                power_rate_mw: None,
                remaining_capacity_mwh: None,
                max_capacity_mwh: None,
                power_mode: PowerMode::Balanced,
                screen_timeout_dc_min: 5,
                sleep_timeout_dc_min: 15,
                battery_saver_threshold: 20,
            },
            Vec::new(),
            None,
            false,
            true,
        ),
    };
    let bl = compute_battery_layout(details.present, plans.len());
    show_flyout_window_ex(
        anchor_x_px,
        top_px,
        296.0,
        bl.total_h,
        FlyoutKind::Battery {
            details,
            plans,
            health_pct,
            energy_saver,
            awake,
            loading,
        },
        lang,
        theme,
        None,
        show_back,
    )
}

/// Reloads the notification list of an open calendar flyout after the bridge reports a change.
pub fn refresh_open_calendar_flyout() {
    FLYOUT.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return;
        };
        let Some(st) = guard.as_mut() else {
            return;
        };
        let FlyoutKind::Calendar {
            view_year,
            view_month,
            notifications,
            expanded_app,
            notif_scroll,
            now_unix_secs,
            ..
        } = &mut st.kind
        else {
            return;
        };
        *notifications = latest_notifications_snapshot();
        crate::island_notifications::mark_all_seen();
        *now_unix_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(*now_unix_secs);
        let groups = group_notifications_by_app(notifications).len();
        *notif_scroll = (*notif_scroll).min(groups.saturating_sub(CAL_MAX_VISIBLE_GROUPS));
        let height = cal_total_height(
            *view_year,
            *view_month,
            notifications,
            expanded_app.as_deref(),
            *notif_scroll,
        );
        st.resize_height_dip(height);
        st.render();
    });
}

pub fn show_calendar_flyout(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    let now = LocalDateTime::now();
    let notifications = latest_notifications_snapshot();
    crate::island_notifications::mark_all_seen();
    let bridge_disabled = matches!(
        glass_win_shell::current_notification_bridge_status(),
        NotificationBridgeStatus::Disabled
    );
    let now_unix_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let total_h = cal_total_height(now.year as i32, now.month as u32, &notifications, None, 0);
    show_flyout_window(
        anchor_x_px,
        top_px,
        CAL_WIDTH_DIP,
        total_h,
        FlyoutKind::Calendar {
            today_year: now.year as i32,
            today_month: now.month as u32,
            today_day: now.day as u32,
            today_weekday: now.weekday_idx,
            view_year: now.year as i32,
            view_month: now.month as u32,
            selected_date: None,
            bridge_disabled,
            notifications,
            expanded_app: None,
            notif_scroll: 0,
            now_unix_secs,
        },
        lang,
        theme,
    )
}

fn keyboard_layout_focus_rects(width: f32, height: f32, layout_count: usize) -> Vec<D2D_RECT_F> {
    let mut rects = Vec::new();
    let count = layout_count.min(6);
    for i in 0..count {
        let y = 12.0 + i as f32 * 32.0;
        rects.push(D2D_RECT_F {
            left: 8.0,
            top: y,
            right: width - 8.0,
            bottom: y + 30.0,
        });
    }
    let list_end = 12.0 + count as f32 * 32.0;
    let act_start = list_end + 12.0;
    rects.push(D2D_RECT_F {
        left: 8.0,
        top: act_start,
        right: width - 8.0,
        bottom: act_start + 30.0,
    });
    rects.push(D2D_RECT_F {
        left: 8.0,
        top: act_start + 30.0,
        right: width - 8.0,
        bottom: act_start + 64.0,
    });
    rects.push(D2D_RECT_F {
        left: 8.0,
        top: act_start + 64.0,
        right: width - 8.0,
        bottom: (height - 7.0).max(act_start + 94.0),
    });
    rects
}

fn media_focus_rects(
    width: f32,
    sessions: &[MediaSessionItem],
    selected: usize,
    source_scroll: usize,
    viz_enabled: bool,
    lyrics_on: bool,
    pages: bool,
) -> Vec<D2D_RECT_F> {
    let mut rects = Vec::new();
    let viz_off = media_viz_offset(viz_enabled, lyrics_on);
    let has_multi = sessions.len() > 1;
    let top_off = if has_multi { 34.0_f32 } else { 0.0_f32 };
    if has_multi {
        let need_nav = sessions.len() > 3;
        let vis_count = sessions.len().min(3);
        let max_scroll = sessions.len().saturating_sub(vis_count);
        let _scroll_off = source_scroll.min(max_scroll);
        let left_x = if need_nav { 38.0_f32 } else { 12.0_f32 };
        let right_x = if need_nav { width - 74.0 } else { width - 12.0 };
        let avail_w = (right_x - left_x).max(60.0);
        let track_pad = 2.5_f32;
        let seg_gap = 3.0_f32;
        let inner_w = (avail_w - track_pad * 2.0).max(48.0);
        let chip_w = (inner_w - (vis_count - 1) as f32 * seg_gap) / vis_count as f32;
        if need_nav {
            rects.push(D2D_RECT_F {
                left: 10.0,
                top: 8.0,
                right: 36.0,
                bottom: 36.0,
            });
        }
        for slot in 0..vis_count {
            let cx0 = left_x + track_pad + slot as f32 * (chip_w + seg_gap);
            rects.push(D2D_RECT_F {
                left: cx0,
                top: 10.0 + track_pad,
                right: cx0 + chip_w,
                bottom: 34.0 - track_pad,
            });
        }
        if need_nav {
            rects.push(D2D_RECT_F {
                left: right_x + 2.0,
                top: 8.0,
                right: right_x + 28.0,
                bottom: 36.0,
            });
        }
    }
    let art_top = 16.0 + top_off;
    rects.push(D2D_RECT_F {
        left: 14.0,
        top: art_top,
        right: width - 14.0,
        bottom: art_top + 60.0,
    });
    let sel_idx = selected.min(sessions.len().saturating_sub(1));
    let (shuffle_sup, repeat_sup) = sessions
        .get(sel_idx)
        .map(|s| (s.info.shuffle_supported, s.info.repeat_supported))
        .unwrap_or((false, false));
    if pages {
        rects.push(media_page_dots_rect(width, 16.0 + top_off));
    }
    let cy = art_top + 100.0 + viz_off;
    let cx = width * 0.5;
    if shuffle_sup {
        rects.push(D2D_RECT_F {
            left: cx - 117.0,
            top: cy - 15.0,
            right: cx - 87.0,
            bottom: cy + 15.0,
        });
    }
    rects.push(D2D_RECT_F {
        left: cx - 67.0,
        top: cy - 17.0,
        right: cx - 33.0,
        bottom: cy + 17.0,
    });
    rects.push(D2D_RECT_F {
        left: cx - 20.0,
        top: cy - 20.0,
        right: cx + 20.0,
        bottom: cy + 20.0,
    });
    rects.push(D2D_RECT_F {
        left: cx + 33.0,
        top: cy - 17.0,
        right: cx + 67.0,
        bottom: cy + 17.0,
    });
    if repeat_sup {
        rects.push(D2D_RECT_F {
            left: cx + 87.0,
            top: cy - 15.0,
            right: cx + 117.0,
            bottom: cy + 15.0,
        });
    }
    let vol_cy = art_top + 158.0 + viz_off;
    rects.push(D2D_RECT_F {
        left: 14.0,
        top: vol_cy - 14.0,
        right: 42.0,
        bottom: vol_cy + 14.0,
    });
    rects
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stacked_notification_edge_stays_below_the_front_card() {
        let card = D2D_RECT_F {
            left: 14.0,
            top: 100.0,
            right: 306.0,
            bottom: 100.0 + CAL_NOTIF_CARD_H_DIP,
        };
        let clip = calendar_notif_peek_clip(card);
        assert!(clip.top >= card.bottom);
        // It ends before the next row starts.
        assert!(clip.bottom < card.bottom + CAL_NOTIF_PEEK_DIP + CAL_NOTIF_GAP_DIP);
        let peek = calendar_notif_peek_rect(card, 14.0);
        assert!(peek.left > card.left && peek.right < card.right);
        assert!(peek.bottom > clip.top);
    }

    #[test]
    fn calendar_grid_matches_december_2026_and_leap_february() {
        // Dec 1, 2026 is a Tuesday (index 1 in Mon=0..Sun=6), and Dec has 31 days (matching Screenshot 9!)
        assert_eq!(calendar_month_layout(2026, 12), (1, 31));
        // Feb 2024 is a leap year (29 days, starts on Thursday = 3)
        assert_eq!(calendar_month_layout(2024, 2), (3, 29));
        // Feb 2026 is non-leap (28 days, starts on Sunday = 6)
        assert_eq!(calendar_month_layout(2026, 2), (6, 28));
    }

    #[test]
    fn sound_layout_grows_with_apps_and_caps_at_five_rows() {
        let empty = compute_sound_layout(336.0, 0, 2, 1);
        let three = compute_sound_layout(336.0, 3, 2, 1);
        let five = compute_sound_layout(336.0, 5, 2, 1);
        let ten = compute_sound_layout(336.0, 10, 2, 1);
        assert_eq!(empty.visible_apps, 0);
        assert_eq!(three.visible_apps, 3);
        assert_eq!(ten.visible_apps, MAX_VISIBLE_AUDIO_APPS);
        assert!(three.total_h > empty.total_h);
        assert!(ten.total_h > three.total_h);
        assert!((ten.total_h - five.total_h).abs() < 0.01);
    }

    #[test]
    fn sound_layout_includes_spatial_audio_when_present() {
        let no_spatial = compute_sound_layout_ex(336.0, 1, true, 0, 1, 1, false, false);
        let with_spatial = compute_sound_layout_ex(336.0, 1, true, 4, 1, 1, false, false);
        let collapsed_spatial = compute_sound_layout_ex(336.0, 1, true, 4, 1, 1, false, true);
        assert!(!no_spatial.has_spatial);
        assert!(with_spatial.has_spatial);
        assert_eq!(with_spatial.visible_spatial, 4);
        assert!(with_spatial.total_h > no_spatial.total_h);
        assert!(collapsed_spatial.total_h < with_spatial.total_h);
        assert!(SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed));
    }

    #[test]
    fn sound_layout_includes_input_devices_and_no_media_card() {
        let one_in = compute_sound_layout_ex(336.0, 1, true, 0, 2, 1, false, true);
        let three_in = compute_sound_layout_ex(336.0, 1, true, 0, 2, 3, false, true);
        assert!(one_in.input_header_y > one_in.devices_end_y);
        assert!(one_in.input_end_y > one_in.input_start_y);
        assert!(three_in.input_end_y > one_in.input_end_y);
        assert!(three_in.total_h > one_in.total_h);
        // Bottom "Sound Settings" text row moved to unified header circular `⚙` button.
        assert!((one_in.total_h - (one_in.input_end_y + 14.0)).abs() < 0.01);
    }

    #[test]
    fn sound_app_route_pill_visibility_and_disjoint_ltr_rtl_geometry() {
        let app_ok = AppAudioSession {
            key: "app:spotify".into(),
            name: "Spotify".into(),
            exe_path: r"C:\Spotify.exe".into(),
            volume: 0.7,
            muted: false,
            is_active: true,
            peak: 0.1,
            is_system_sounds: false,
            pids: vec![1234],
            routed_device_id: None,
        };
        let mut sys = app_ok.clone();
        sys.is_system_sounds = true;
        let mut no_pid = app_ok.clone();
        no_pid.pids.clear();

        assert!(should_show_app_route_pill(&app_ok, 2, true));
        assert!(!should_show_app_route_pill(&app_ok, 1, true));
        assert!(!should_show_app_route_pill(&app_ok, 2, false));
        assert!(!should_show_app_route_pill(&sys, 2, true));
        assert!(!should_show_app_route_pill(&no_pid, 2, true));

        let width = 336.0;
        let sl = compute_sound_layout_ex(width, 2, true, 0, 2, 1, false, true);
        let (icon_r, slider_r) = FlyoutState::app_row_rects_for_width(width, &sl, 1);
        let ltr = app_route_pill_rect(width, &sl, 1, false);
        let rtl = app_route_pill_rect(width, &sl, 1, true);
        let pct_left = width - 52.0;

        for pill in [ltr, rtl] {
            assert!(pill.left >= icon_r.right + 4.0);
            assert!(pill.right <= pct_left - 2.0);
            assert!(pill.bottom <= slider_r.top - 4.0);
            assert!(pill.right - pill.left >= 56.0);
        }
        assert!(ltr.left > rtl.left);
    }

    #[test]
    fn display_layout_hides_hdr_when_unsupported() {
        let plain = compute_display_layout(false);
        let hdr = compute_display_layout(true);
        assert!(plain.hdr_y.is_none());
        assert!(hdr.hdr_y.is_some());
        assert!(hdr.total_h > plain.total_h);
    }

    #[test]
    fn wifi_layout_filters_connected_network_out_of_other_networks() {
        let status = WifiStatus {
            connected: true,
            radio_on: true,
            has_wifi_adapter: true,
            ssid: "HomeWiFi".into(),
            ipv4: "192.168.0.103".into(),
            networks: vec![
                WifiNetwork {
                    ssid: "HomeWiFi".into(),
                    signal_pct: 95,
                    secured: true,
                    security_type: "WPA2".into(),
                    saved: true,
                    connected: true,
                },
                WifiNetwork {
                    ssid: "Neighbor5G".into(),
                    signal_pct: 60,
                    secured: true,
                    security_type: "WPA3".into(),
                    saved: false,
                    connected: false,
                },
            ],
            ..Default::default()
        };
        let others = wifi_other_networks(&status);
        assert_eq!(others.len(), 1);
        assert_eq!(others[0].ssid, "Neighbor5G");
        let wl = compute_wifi_layout(&status);
        assert!(wl.has_preferred);
        assert!(!wl.has_ethernet);
        assert!(wl.show_other_section);
        assert_eq!(wl.visible_other, 1);
    }

    #[test]
    fn wifi_layout_adapts_for_ethernet_desktop_and_hybrid_laptop() {
        // 1. Desktop PC with Ethernet only (no Wi-Fi adapter)
        let eth_only = WifiStatus {
            has_wifi_adapter: false,
            radio_on: false,
            connected: false,
            ethernet_connected: true,
            ethernet_name: "Realtek PCIe GbE".into(),
            ethernet_ipv4: "192.168.0.103".into(),
            ethernet_speed_mbps: 1000,
            ..Default::default()
        };
        let wl_desktop = compute_wifi_layout(&eth_only);
        assert!(wl_desktop.has_ethernet);
        assert!(!wl_desktop.has_preferred);
        assert!(!wl_desktop.show_other_section);
        assert_eq!(wl_desktop.visible_other, 0);

        // 2. Laptop on Ethernet with Wi-Fi adapter ON (not connected to Wi-Fi)
        let hybrid = WifiStatus {
            has_wifi_adapter: true,
            radio_on: true,
            connected: false,
            ethernet_connected: true,
            ethernet_name: "Ethernet".into(),
            ethernet_ipv4: "192.168.0.103".into(),
            networks: vec![WifiNetwork {
                ssid: "Tenda_1BC174".into(),
                signal_pct: 80,
                secured: true,
                security_type: "WPA2".into(),
                saved: false,
                connected: false,
            }],
            ..Default::default()
        };
        let wl_hybrid = compute_wifi_layout(&hybrid);
        assert!(wl_hybrid.has_ethernet);
        assert!(!wl_hybrid.has_preferred);
        assert!(wl_hybrid.show_other_section);
        assert_eq!(wl_hybrid.visible_other, 1);
    }

    #[test]
    fn battery_layout_adapts_to_plan_count_and_desktop_without_dead_space() {
        let two_plans = compute_battery_layout(true, 2);
        let three_plans = compute_battery_layout(true, 3);
        let four_plans = compute_battery_layout(true, 4);
        let desktop = compute_battery_layout(false, 2);

        assert!(two_plans.bar_y.is_some());
        assert!(two_plans.saver_y.is_some());
        assert!(two_plans.segmented_plans);
        assert!(three_plans.segmented_plans);
        assert!(!four_plans.segmented_plans);
        // 1..=3 plans share the compact single-row segmented pill height!
        assert!((three_plans.total_h - two_plans.total_h).abs() < 0.01);
        assert!(four_plans.total_h > three_plans.total_h);
        // Desktop PCs hide charging bar and Energy Saver completely.
        assert!(desktop.bar_y.is_none());
        assert!(desktop.saver_y.is_none());
        assert!(desktop.total_h < two_plans.total_h);
    }

    #[test]
    fn battery_segmented_plan_hit_maps_each_segment_accurately() {
        let width = 320.0;
        let y = 105.0;
        let pill = battery_segmented_pill_rect(width, y);
        let mid_y = (pill.top + pill.bottom) * 0.5;
        let seg_w = (pill.right - pill.left) / 3.0;
        assert_eq!(
            battery_segmented_plan_hit(width, y, 3, pill.left + seg_w * 0.5, mid_y),
            Some(0)
        );
        assert_eq!(
            battery_segmented_plan_hit(width, y, 3, pill.left + seg_w * 1.5, mid_y),
            Some(1)
        );
        assert_eq!(
            battery_segmented_plan_hit(width, y, 3, pill.left + seg_w * 2.5, mid_y),
            Some(2)
        );
        assert_eq!(
            battery_segmented_plan_hit(width, y, 3, pill.left - 10.0, mid_y),
            None
        );
        assert_eq!(
            battery_segmented_plan_hit(width, y, 3, pill.left + seg_w * 0.5, pill.bottom + 12.0),
            None
        );
    }

    #[test]
    fn app_icons_lru_cache_evicts_oldest_beyond_64_entries() {
        let mut cache: BoundedLruCache<String, Option<u8>> =
            BoundedLruCache::new(APP_ICON_CACHE_MAX, 0, None);
        for i in 0..(APP_ICON_CACHE_MAX + 5) {
            cache.insert(format!("app_{i}.exe"), Some(i as u8), 0);
        }
        assert_eq!(cache.len(), APP_ICON_CACHE_MAX);
        assert!(!cache.contains_key(&"app_0.exe".to_string()));
        assert!(!cache.contains_key(&"app_4.exe".to_string()));
        assert!(cache.contains_key(&"app_5.exe".to_string()));
        assert!(cache.contains_key(&format!("app_{}.exe", APP_ICON_CACHE_MAX + 4)));
    }

    #[test]
    fn keyboard_layout_focus_rects_match_list_and_three_action_rows() {
        let rects = keyboard_layout_focus_rects(240.0, 224.0, 3);
        // 3 layouts + 3 action buttons (Emoji, OSK, Keyboard Settings)
        assert_eq!(rects.len(), 6);
        assert!((rects[0].top - 12.0).abs() < 0.01);
        assert!((rects[2].top - 76.0).abs() < 0.01);
        // list_end = 12 + 3*32 = 108; act_start = 120
        assert!((rects[3].top - 120.0).abs() < 0.01);
        assert!((rects[4].top - 150.0).abs() < 0.01);
        assert!((rects[5].top - 184.0).abs() < 0.01);
    }

    #[test]
    fn media_focus_rects_match_artwork_and_transport_buttons() {
        let session = MediaSessionItem {
            info: MediaTrackInfo {
                title: "Track".into(),
                artist: "Artist".into(),
                source_app: "Spotify".into(),
                is_playing: true,
                shuffle_supported: true,
                repeat_supported: true,
                ..Default::default()
            },
            thumbnail: None,
        };
        let rects = media_focus_rects(
            344.0,
            std::slice::from_ref(&session),
            0,
            0,
            false,
            false,
            true,
        );
        // 1 artwork/title card + the page dots + 5 transport buttons (Shuffle, Prev, Play, Next, Repeat) + mute
        assert_eq!(rects.len(), 8);
        // The page dots stand in the margin, clear of the titles.
        assert!(rects[1].left >= 344.0 - 16.0 && rects[1].right <= 344.0);
        assert!((rects[0].top - 16.0).abs() < 0.01);
        let cy = 16.0 + 100.0;
        let cx = 172.0;
        // Play/Pause center at (cx, cy)
        assert!(((rects[4].left + rects[4].right) * 0.5 - cx).abs() < 0.01);
        assert!(((rects[4].top + rects[4].bottom) * 0.5 - cy).abs() < 0.01);
        // Prev at cx - 50, Next at cx + 50
        assert!(((rects[3].left + rects[3].right) * 0.5 - (cx - 50.0)).abs() < 0.01);
        assert!(((rects[5].left + rects[5].right) * 0.5 - (cx + 50.0)).abs() < 0.01);
        // Volume mute button centered at (28, 16 + 158)
        assert!(((rects[7].left + rects[7].right) * 0.5 - 28.0).abs() < 0.01);
        assert!(((rects[7].top + rects[7].bottom) * 0.5 - (16.0 + 158.0)).abs() < 0.01);

        let rects_viz = media_focus_rects(344.0, &[session], 0, 0, true, false, true);
        let cy_viz = 16.0 + 100.0 + MEDIA_VIZ_STAGE_OFFSET_DIP;
        assert!(((rects_viz[4].top + rects_viz[4].bottom) * 0.5 - cy_viz).abs() < 0.01);
        assert!(
            ((rects_viz[7].top + rects_viz[7].bottom) * 0.5
                - (16.0 + 158.0 + MEDIA_VIZ_STAGE_OFFSET_DIP))
                .abs()
                < 0.01
        );
    }

    #[test]
    fn calendar_notification_grouping_and_relative_age() {
        let items = vec![
            CapturedNotification {
                id: 1,
                app_name: "Steam".into(),
                aumid: String::new(),
                category: glass_win_shell::NotificationCategory::GamingLauncher,
                title: "Steam".into(),
                body: "Friend invite".into(),
                timestamp_unix_secs: 1_700_000_000,
                thumbnail_rgba: None,
                launch_arg: None,
                needs_native: false,
            },
            CapturedNotification {
                id: 2,
                app_name: "Telegram".into(),
                aumid: String::new(),
                category: glass_win_shell::NotificationCategory::Messenger,
                title: "LLM".into(),
                body: "Spec updated".into(),
                timestamp_unix_secs: 1_700_000_180,
                thumbnail_rgba: None,
                launch_arg: None,
                needs_native: false,
            },
            CapturedNotification {
                id: 3,
                app_name: "telegram".into(),
                aumid: String::new(),
                category: glass_win_shell::NotificationCategory::Messenger,
                title: "Dmitry".into(),
                body: "Builds green".into(),
                timestamp_unix_secs: 1_700_000_240,
                thumbnail_rgba: None,
                launch_arg: None,
                needs_native: false,
            },
        ];
        let groups = group_notifications_by_app(&items);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].items.len(), 2);
        assert_eq!(groups[0].items[0].id, 3);
        assert_eq!(groups[1].app_name, "Steam");

        assert_eq!(format_relative_notif_age(0, 1_000_000, UiLang::En), "now");
        assert_eq!(
            format_relative_notif_age(999_990, 1_000_000, UiLang::En),
            "now"
        );
        assert_eq!(
            format_relative_notif_age(999_880, 1_000_000, UiLang::En),
            "2m"
        );
        assert_eq!(
            format_relative_notif_age(1_000_000 - 7_200, 1_000_000, UiLang::En),
            "2h"
        );
        assert_eq!(
            format_relative_notif_age(1_000_000 - 172_800, 1_000_000, UiLang::En),
            "2d"
        );
        assert_eq!(
            format_relative_notif_age(999_880, 1_000_000, UiLang::Ru),
            "2м"
        );
    }

    #[test]
    fn media_transport_layout_hitboxes_align_and_never_overlap() {
        for viz_off in [0.0_f32, MEDIA_VIZ_STAGE_OFFSET_DIP] {
            let l = media_transport_layout(344.0, 16.0, viz_off);
            assert_eq!(l.hit_test(l.shuffle_x, l.cy, true, true), Some(7));
            assert_eq!(l.hit_test(l.shuffle_x, l.cy, false, true), None);
            assert_eq!(l.hit_test(l.prev_x, l.cy, true, true), Some(1));
            assert_eq!(l.hit_test(l.play_pause_x, l.cy, true, true), Some(2));
            assert_eq!(l.hit_test(l.next_x, l.cy, true, true), Some(3));
            assert_eq!(l.hit_test(l.repeat_x, l.cy, true, true), Some(8));
            assert_eq!(l.hit_test(l.repeat_x, l.cy, true, false), None);

            // Adjacent hitboxes have strictly positive gaps (zero overlap)
            assert!(l.shuffle_x + l.shuffle_r < l.prev_x - l.prev_r);
            assert!(l.prev_x + l.prev_r < l.play_pause_x - l.play_pause_r);
            assert!(l.play_pause_x + l.play_pause_r < l.next_x - l.next_r);
            assert!(l.next_x + l.next_r < l.repeat_x - l.repeat_r);
        }
    }

    #[test]
    fn media_flyout_concentric_radii_scale_cleanly_across_presets() {
        for scale in [0.55_f32, 0.80, 1.00, 1.15] {
            let shell_rad = (glass_core::R_POPOVER * scale).clamp(6.0, glass_core::R_POPOVER + 6.0);
            let (track_r, seg_r, art_r, badge_r) = compute_media_flyout_radii(shell_rad);
            assert!(track_r < shell_rad);
            assert!(seg_r < track_r);
            assert!(art_r < shell_rad);
            assert!((4.0..=8.5).contains(&badge_r));
            if (scale - 1.0).abs() < 0.01 {
                // At MacOS 1.0 preset (`shell_rad = 24.0`, `inset = 12.0`), `track_r` and `art_r` are 12.0 DIP.
                assert!((track_r - 12.0).abs() < 0.01);
                assert!((art_r - 12.0).abs() < 0.01);
            }
        }
    }

    #[test]
    fn wifi_location_denied_layout_and_cta_stay_in_bounds() {
        let st = WifiStatus {
            has_wifi_adapter: true,
            radio_on: true,
            connected: true,
            ssid: "TestNet".into(),
            location_restricted: true,
            ..Default::default()
        };
        let wl = compute_wifi_layout_ex(&st, false, false);
        assert!(wl.show_other_section);
        let flyout_w = 312.0_f32;
        let cta = wifi_location_cta_rect(flyout_w, wl.other_list_y);
        assert!(cta.left >= 0.0 && cta.right <= flyout_w);
        assert!(cta.top >= wl.other_list_y && cta.bottom <= wl.total_h + 0.5);
        assert!(cta.right > cta.left + 120.0 && cta.bottom > cta.top + 20.0);

        let disc = wifi_disconnect_pill_rect(flyout_w, wl.wifi_conn_y.unwrap_or(50.0));
        let forg = wifi_forget_pill_rect(flyout_w, wl.wifi_conn_y.unwrap_or(50.0));
        assert!(forg.right < disc.left);
        assert!(disc.right <= flyout_w);
    }
}

#[cfg(test)]
mod coalesced_tests {
    #[test]
    fn a_request_made_during_a_pass_runs_after_it() {
        static QUEUE: super::Coalesced<u8> = super::Coalesced::new();
        let (seen_tx, seen_rx) = std::sync::mpsc::channel();
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        QUEUE.run(1, move |n| {
            seen_tx.send(n).unwrap();
            go_rx.recv().unwrap();
        });
        assert_eq!(seen_rx.recv(), Ok(1));
        QUEUE.run(2, |_| unreachable!("a pass is already running"));
        QUEUE.run(3, |_| unreachable!("a pass is already running"));
        go_tx.send(()).unwrap();
        assert_eq!(seen_rx.recv(), Ok(3), "only the latest waiting request");
        go_tx.send(()).unwrap();
    }
}
