mod battery;
mod bluetooth;
mod calendar;
mod display;
mod keyboard;
mod layout;
mod media;
mod microphone;
mod open;
mod projection;
mod refresh;
mod sound;
mod tray;
mod wifi;
mod window_proc;

use crate::island_common::TrackSwap;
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
    draw_device_glyph, draw_frost_edge, draw_inset_row_divider, draw_specular_rim,
    draw_synchronized_soundwave, draw_vec_balance, draw_vec_bluetooth_ex, draw_vec_bolt,
    draw_vec_check, draw_vec_chevron_left, draw_vec_chevron_right, draw_vec_chevron_vertical,
    draw_vec_close_x, draw_vec_coffee, draw_vec_display, draw_vec_ethernet, draw_vec_gear,
    draw_vec_leaf, draw_vec_lock, draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play,
    draw_vec_media_prev, draw_vec_mic, draw_vec_moon, draw_vec_music_note, draw_vec_output_device,
    draw_vec_projection_mode, draw_vec_pulse, draw_vec_refresh, draw_vec_repeat, draw_vec_shuffle,
    draw_vec_speaker, draw_vec_spinner_ring, draw_vec_sun, draw_vec_theme, draw_vec_wifi_strength,
    force_foreground_window, monitor_from_point, os_backdrop_tier, resolve_visualizer_duo_colors,
    show_glass_popover_themed_rtl, ActiveModalGuard, ControlAnims, DesignTokens, FontWeight,
    GfxSurface, GlassBackdropWindow, IconBitmap, OsBackdropTier, PopoverAnchor, PopoverEntry,
    PopupAlignX, PopupAlignY, RoundedBlurBackdrop, TextAlign, HAIRLINE_DARK, HAIRLINE_LIGHT,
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
    list_spatial_audio_options, localized_month_name, night_light_strength_to_kelvin,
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
    MediaControlCmd, MediaRepeatMode, MediaSessionItem, MediaTrackInfo, MicrophoneUsageState,
    NotificationBridgeStatus, PowerMode, PowerPlanEntry, SpatialAudioOption, TrayAppIcon,
    TrayIconKey, TrayMouseEvent, WifiConnectError, WifiNetwork, WifiScanOutcome, WifiStatus,
    WinXAction, VIZ_CLIENT_FLYOUT,
};
pub use layout::calendar_month_layout;
use layout::{
    app_route_pill_rect, battery_segmented_pill_rect, battery_segmented_plan_hit,
    bt_visible_device_row_rects, cal_grid_rows, cal_prev_month_days, cal_sep_y, cal_total_height,
    calendar_notif_peek_clip, compute_battery_layout, compute_bt_height_sections,
    compute_display_layout_ex, compute_sound_layout_ex, compute_wifi_layout,
    compute_wifi_layout_ex, display_link_all_rect, display_warmth_slider_rect,
    group_notifications_by_app, keyboard_layout_focus_rects, media_focus_rects,
    region_month_layout, should_show_app_route_pill, truncate_pill_label, warmth_slider_shown,
    wifi_disconnect_pill_rect, wifi_forget_pill_rect, wifi_location_cta_rect, wifi_other_networks,
    wifi_password_rects, SoundLayout, AUDIO_APP_ROW_H, MAX_VISIBLE_AUDIO_APPS, WIFI_LINK_ROW_H,
};
pub(crate) use layout::{cal_notif_app_color, format_relative_notif_age};
#[cfg(test)]
use layout::{compute_display_layout, compute_sound_layout};
use open::resolve_media_volume_state;
pub(crate) use open::sort_system_sounds_first;
pub use open::{
    clear_flyout_caches, refresh_open_calendar_flyout, show_battery_flyout, show_battery_flyout_ex,
    show_bluetooth_flyout, show_bluetooth_flyout_ex, show_calendar_flyout, show_display_flyout,
    show_display_flyout_ex, show_layout_flyout, show_media_flyout, show_media_flyout_with_palette,
    show_microphone_flyout, show_projection_flyout, show_projection_flyout_ex, show_sound_flyout,
    show_sound_flyout_ex, show_tray_flyout, show_wifi_flyout, show_wifi_flyout_ex,
};
use refresh::{
    spawn_battery_refresh, spawn_bt_refresh, spawn_bt_toggle, spawn_display_refresh,
    spawn_media_flyout_poll, spawn_mic_refresh, spawn_sound_refresh, spawn_wifi_refresh,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use window_proc::flyout_wnd_proc;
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

/// The room the lyrics need above the seek bar of the opened player.
const MEDIA_LYRICS_OFFSET_DIP: f32 = crate::lyrics_card::STAGE_H + 8.0;

/// What the lyrics of the opened player remember between two frames.
#[derive(Default)]
struct PlayerLyrics {
    browse: crate::lyrics_card::LyricsBrowse,
    /// Every line on screen a click can play from, and its second.
    rows: Vec<(D2D_RECT_F, u32)>,
    hovered: Option<u32>,
}

impl PlayerLyrics {
    fn line_at(&self, x: f32, y: f32) -> Option<u32> {
        self.rows
            .iter()
            .find(|(r, _)| x >= r.left && x <= r.right && y >= r.top && y <= r.bottom)
            .map(|row| row.1)
    }
}

/// Left and right edge of everything in the player.
const MEDIA_INSET: f32 = 16.0;
/// Where the seek bar begins and where both bars end, leaving room for the timestamps and `%`.
const MEDIA_BAR_INSET: f32 = 56.0;
/// Middle of the speaker, whose left side stands on `MEDIA_INSET`.
const MEDIA_MUTE_CX: f32 = 23.0;
/// Where the volume bar begins, right beside the speaker.
const MEDIA_VOL_LEFT: f32 = 40.0;
/// Distance from `art_top` to the middle of the volume row (centred below the divider).
const MEDIA_VOL_CY_OFFSET: f32 = 144.0;

/// The cover with the titles: a click opens the window that plays.
fn media_header_rect(width: f32, art_top: f32, lyrics: bool) -> D2D_RECT_F {
    D2D_RECT_F {
        left: MEDIA_INSET - 4.0,
        top: art_top - 4.0,
        right: if lyrics {
            media_lyrics_button_rect(width, art_top).left - 4.0
        } else {
            width - MEDIA_INSET + 4.0
        },
        bottom: art_top + 60.0,
    }
}

/// The switch between the players: its left and right edge, and the players it shows.
fn media_switcher(width: f32, players: usize) -> (f32, f32, impl Iterator<Item = (f32, f32)>) {
    let shown = players.clamp(1, 3);
    let (left, right) = if players > 3 {
        (MEDIA_INSET + 26.0, width - 74.0)
    } else {
        (MEDIA_INSET, width - MEDIA_INSET)
    };
    let gap = 3.0;
    let first = left + 2.5;
    let each = ((right - 2.5 - first).max(48.0) - (shown - 1) as f32 * gap) / shown as f32;
    let segments = (0..shown).map(move |slot| {
        let x = first + slot as f32 * (each + gap);
        (x, x + each)
    });
    (left, right, segments)
}

/// The button at the far end of the titles that opens the lyrics, and in the same place closes them.
fn media_lyrics_button_rect(width: f32, art_top: f32) -> D2D_RECT_F {
    let side = crate::lyrics_card::LYRICS_BUTTON;
    let top = art_top + (56.0 - side) * 0.5;
    D2D_RECT_F {
        left: width - 14.0 - side,
        top,
        right: width - 14.0,
        bottom: top + side,
    }
}

fn media_lyrics_button_hit(width: f32, art_top: f32, x: f32, y: f32) -> bool {
    let r = media_lyrics_button_rect(width, art_top);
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
    180.0 + if multi_session { 34.0 } else { 0.0 } + media_viz_offset(viz_enabled, lyrics_on)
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
    /// The player's track making way for the next one, as in the bar and the Island.
    media_swap: TrackSwap,
    /// The cover on screen, and the source, title and cover id it belongs to, with whether the
    /// picture has arrived: it comes after the title.
    media_art: Option<IconBitmap>,
    media_art_key: Option<(String, String, u64, bool)>,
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
    player_lyrics: RefCell<PlayerLyrics>,
    /// Theme picked inside the flyout; handed to the TopBar once the `FLYOUT` borrow ends.
    pending_theme: Option<bool>,
    /// Bluetooth device being renamed and the text typed so far.
    bt_rename: Option<(u64, String)>,
    closed: bool,
}

fn open_flyout_is(wanted: fn(&FlyoutKind) -> bool) -> bool {
    FLYOUT.with(|c| {
        c.try_borrow()
            .is_ok_and(|g| g.as_ref().is_some_and(|st| !st.closing && wanted(&st.kind)))
    })
}

/// The calendar, which also lists the notifications, is open.
pub fn is_calendar_flyout_open() -> bool {
    open_flyout_is(|kind| matches!(kind, FlyoutKind::Calendar { .. }))
}

/// The choice of the screens (`Win+P`) is open.
pub fn is_projection_flyout_open() -> bool {
    open_flyout_is(|kind| matches!(kind, FlyoutKind::Projection { .. }))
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
/// (`switcher_track_rad`, `switcher_seg_rad`, `art_rad`) from `shell_rad`.
pub(crate) fn compute_media_flyout_radii(shell_rad: f32) -> (f32, f32, f32) {
    let switcher_track_rad = glass_core::concentric_radius(shell_rad, 12.0).clamp(5.0, 12.0);
    let switcher_seg_rad = (switcher_track_rad - 2.5).clamp(3.5, 9.5);
    let art_rad = glass_core::concentric_radius(shell_rad, 12.0).clamp(5.0, 14.0);
    (switcher_track_rad, switcher_seg_rad, art_rad)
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

/// What `render` prepares once per frame for the panel it draws.
#[derive(Clone, Copy)]
struct PanelPaint<'a> {
    ctx: &'a windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
    tokens: &'a DesignTokens,
    dark: bool,
    rtl: bool,
    a: f32,
    ts: f32,
    hdr_left: f32,
    shell_rad: f32,
    text_c: D2D1_COLOR_F,
    sub_c: D2D1_COLOR_F,
    pill_idle_c: D2D1_COLOR_F,
    hover_c: D2D1_COLOR_F,
    accent_c: D2D1_COLOR_F,
    danger_c: D2D1_COLOR_F,
    success_c: D2D1_COLOR_F,
    hairline_c: D2D1_COLOR_F,
    vec_white: D2D1_COLOR_F,
    vec_idle: D2D1_COLOR_F,
    text_b: &'a windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    sub_b: &'a windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    idle_b: &'a windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    well_b: &'a windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    hover_b: &'a windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    accent_b: &'a windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    danger_b: &'a windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    success_b: &'a windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    white_b: &'a windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    font_hdr: &'a windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    font_reg: &'a windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    font_sm: &'a windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    font_ctr: &'a windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    font_ctr_bold: &'a windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    font_badge: &'a windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    font_media_title: &'a windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    draw_text: &'a dyn Fn(
        &str,
        &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
        D2D_RECT_F,
        &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    ),
    draw_sep: &'a dyn Fn(f32),
    draw_circle_btn: &'a dyn Fn(D2D_RECT_F, bool),
    draw_header_gear: &'a dyn Fn(bool),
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

    /// Opens or closes the lyrics in the player; the choice is remembered.
    fn toggle_lyrics(&mut self) {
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
        self.player_lyrics.take();
        self.resize_height_dip(height);
        self.sync_media_viz_runtime();
        self.render();
    }

    /// The wheel over the words reads elsewhere in the song; over the rest it changes the volume.
    fn wheel_is_over_lyrics(&self, lparam: LPARAM) -> bool {
        let FlyoutKind::Media {
            ref sessions,
            lyrics_on: true,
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
        if !unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut pt) }.as_bool() {
            return false;
        }
        let y = pt.y as f32 * 96.0 / self.dpi;
        let top = 16.0 + if sessions.len() > 1 { 34.0 } else { 0.0 } + 60.0;
        (top..top + MEDIA_LYRICS_OFFSET_DIP).contains(&y)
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

    /// Takes the track the player shows now; another track or cover starts the swap.
    fn follow_media_track(&mut self) {
        let FlyoutKind::Media {
            ref sessions,
            selected,
            ..
        } = self.kind
        else {
            return;
        };
        let sel = selected.min(sessions.len().saturating_sub(1));
        let cover = self.media_thumbs.get(sel).and_then(|c| c.as_ref());
        let (lines, key) = match sessions.get(sel).map(|s| &s.info) {
            Some(info) => (
                (info.title.clone(), media::media_subtitle(info)),
                Some((
                    info.source_app.clone(),
                    info.title.clone(),
                    info.cover_id,
                    cover.is_some(),
                )),
            ),
            None => (
                (
                    self.lang.t("media.not_playing").to_string(),
                    self.lang.t("media.no_sessions").to_string(),
                ),
                None,
            ),
        };
        let first = self.media_art_key.is_none() && self.media_art.is_none();
        if key != self.media_art_key {
            let cover = cover.cloned();
            self.media_art_key = key;
            if first {
                self.media_art = cover;
            } else if cover.is_some() || self.media_art.is_some() {
                self.media_swap.set_cover(&mut self.media_art, cover);
            }
        }
        self.media_swap.follow_lines(Some(lines));
        if self.media_swap.is_moving() {
            self.mark_animating();
        }
    }

    fn sync_media_viz_runtime(&mut self) {
        self.follow_media_track();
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
                left: MEDIA_BAR_INSET,
                top: bar_y - 10.0,
                right: self.width - MEDIA_BAR_INSET,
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
            let vol_cy =
                16.0 + top_off + MEDIA_VOL_CY_OFFSET + media_viz_offset(viz_enabled, lyrics_on);
            Some(D2D_RECT_F {
                left: MEDIA_VOL_LEFT - 2.0,
                top: vol_cy - 13.0,
                right: self.width - MEDIA_BAR_INSET + 2.0,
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
                    ..
                } = self.kind
                {
                    // Re-probe per-app / per-stream Core Audio session on demand if previously inactive.
                    // Never fall back to Master System Volume so media volume stays isolated to the app/tab.
                    if vol_app_key.is_none() {
                        let sel = selected.min(sessions.len().saturating_sub(1));
                        if let Some(s) = sessions.get(sel) {
                            let (vl, vm, vk) = resolve_media_volume_state(
                                &s.info.source_app,
                                &s.info.title,
                                s.info.is_playing,
                            );
                            if vk.is_some() {
                                *vol_level = vl;
                                *vol_muted = vm;
                                *vol_app_key = vk;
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
        still |= self.media_swap.step(dt);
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
                lyrics_on,
                ..
            } => {
                if *lyrics_on {
                    let mut words = self.player_lyrics.borrow_mut();
                    still |= words.browse.step(dt, motion.enabled);
                }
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

            let paint = PanelPaint {
                ctx,
                tokens,
                dark,
                rtl,
                a,
                ts,
                hdr_left,
                shell_rad,
                text_c,
                sub_c,
                pill_idle_c,
                hover_c,
                accent_c,
                danger_c,
                success_c,
                hairline_c,
                vec_white,
                vec_idle,
                text_b: &text_b,
                sub_b: &sub_b,
                idle_b: &idle_b,
                well_b: &well_b,
                hover_b: &hover_b,
                accent_b: &accent_b,
                danger_b: &danger_b,
                success_b: &success_b,
                white_b: &white_b,
                font_hdr: &font_hdr,
                font_reg: &font_reg,
                font_sm: &font_sm,
                font_ctr: &font_ctr,
                font_ctr_bold: &font_ctr_bold,
                font_badge: &font_badge,
                font_media_title: &font_media_title,
                draw_text: &draw_text,
                draw_sep: &draw_sep,
                draw_circle_btn: &draw_circle_btn,
                draw_header_gear: &draw_header_gear,
            };
            let drawn = match self.kind {
                FlyoutKind::Sound { .. } => self.render_sound(&paint),
                FlyoutKind::KeyboardLayout { .. } => self.render_keyboard(&paint),
                FlyoutKind::Media { .. } => self.render_media(&paint),
                FlyoutKind::SystemTray { .. } => self.render_tray(&paint),
                FlyoutKind::Wifi { .. } => self.render_wifi(&paint),
                FlyoutKind::Bluetooth { .. } => self.render_bluetooth(&paint),
                FlyoutKind::Microphone { .. } => self.render_microphone(&paint),
                FlyoutKind::Projection { .. } => self.render_projection(&paint),
                FlyoutKind::Display { .. } => self.render_display(&paint),
                FlyoutKind::Battery { .. } => self.render_battery(&paint),
                FlyoutKind::Calendar { .. } => self.render_calendar(&paint),
            };
            if !drawn {
                return;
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
        match self.kind {
            FlyoutKind::Sound { .. } => self.click_sound(x, y),
            FlyoutKind::KeyboardLayout { .. } => self.click_keyboard(x, y),
            FlyoutKind::Media { .. } => self.click_media(x, y),
            FlyoutKind::SystemTray { .. } => self.click_tray(x, y),
            FlyoutKind::Wifi { .. } => self.click_wifi(x, y),
            FlyoutKind::Bluetooth { .. } => self.click_bluetooth(x, y),
            FlyoutKind::Microphone { .. } => self.click_microphone(x, y),
            FlyoutKind::Projection { .. } => self.click_projection(x, y),
            FlyoutKind::Display { .. } => self.click_display(x, y),
            FlyoutKind::Battery { .. } => self.click_battery(x, y),
            FlyoutKind::Calendar { .. } => self.click_calendar(x, y),
        }
    }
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
        // 1 artwork/title card + the lyrics button + 5 transport buttons (Shuffle, Prev, Play, Next, Repeat) + mute
        assert_eq!(rects.len(), 8);
        // The lyrics button keeps the margin and stands in the middle of the titles.
        assert_eq!(
            (rects[1].right, rects[1].top + rects[1].bottom),
            (330.0, 88.0)
        );
        // The header leaves the same 4 DIP around the cover on both sides.
        assert_eq!((rects[0].left, rects[0].top), (12.0, 12.0));
        let cy = 16.0 + 100.0;
        let cx = 172.0;
        // Play/Pause center at (cx, cy)
        assert!(((rects[4].left + rects[4].right) * 0.5 - cx).abs() < 0.01);
        assert!(((rects[4].top + rects[4].bottom) * 0.5 - cy).abs() < 0.01);
        // Prev at cx - 50, Next at cx + 50
        assert!(((rects[3].left + rects[3].right) * 0.5 - (cx - 50.0)).abs() < 0.01);
        assert!(((rects[5].left + rects[5].right) * 0.5 - (cx + 50.0)).abs() < 0.01);
        // Volume mute button centered on the single volume row and clear of the slider hit area.
        assert!(((rects[7].left + rects[7].right) * 0.5 - MEDIA_MUTE_CX).abs() < 0.01);
        assert!(
            ((rects[7].top + rects[7].bottom) * 0.5 - (16.0 + MEDIA_VOL_CY_OFFSET)).abs() < 0.01
        );
        assert!(rects[7].right < MEDIA_VOL_LEFT - 2.0);
        assert!(rects[7].bottom < media_flyout_height_dip(false, false, false));

        let rects_viz = media_focus_rects(344.0, &[session], 0, 0, true, false, true);
        let cy_viz = 16.0 + 100.0 + MEDIA_VIZ_STAGE_OFFSET_DIP;
        assert!(((rects_viz[4].top + rects_viz[4].bottom) * 0.5 - cy_viz).abs() < 0.01);
        assert!(
            ((rects_viz[7].top + rects_viz[7].bottom) * 0.5
                - (16.0 + MEDIA_VOL_CY_OFFSET + MEDIA_VIZ_STAGE_OFFSET_DIP))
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
    fn media_switcher_fills_its_width_and_stands_on_the_edges_of_the_player() {
        for players in 2..=5_usize {
            let (left, right, segments) = media_switcher(344.0, players);
            let segments: Vec<_> = segments.collect();
            assert_eq!(segments.len(), players.min(3));
            assert!((segments[0].0 - left - 2.5).abs() < 0.01);
            assert!((right - segments[segments.len() - 1].1 - 2.5).abs() < 0.01);
            assert!(segments.windows(2).all(|s| s[0].1 < s[1].0));
        }
        let (left, right, _) = media_switcher(344.0, 2);
        assert_eq!((left, right), (MEDIA_INSET, 344.0 - MEDIA_INSET));
    }

    #[test]
    fn media_flyout_concentric_radii_scale_cleanly_across_presets() {
        for scale in [0.55_f32, 0.80, 1.00, 1.15] {
            let shell_rad = (glass_core::R_POPOVER * scale).clamp(6.0, glass_core::R_POPOVER + 6.0);
            let (track_r, seg_r, art_r) = compute_media_flyout_radii(shell_rad);
            assert!(track_r < shell_rad);
            assert!(seg_r < track_r);
            assert!(art_r < shell_rad);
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
        static QUEUE: super::refresh::Coalesced<u8> = super::refresh::Coalesced::new();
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
