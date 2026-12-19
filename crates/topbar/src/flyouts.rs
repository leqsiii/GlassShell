use crate::tray_tooltip::{hide_tray_tooltip, show_tray_tooltip};
use glass_core::{Spring, ThemeConfig, UiLang};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, dpi_from_wm_dpichanged,
    draw_glass_compact_slider, draw_glass_pill_slider, draw_specular_rim, draw_vec_balance,
    draw_vec_battery_status, draw_vec_bluetooth_ex, draw_vec_bolt, draw_vec_check,
    draw_vec_chevron_left, draw_vec_chevron_right, draw_vec_coffee, draw_vec_display,
    draw_vec_ethernet, draw_vec_gear, draw_vec_leaf, draw_vec_lock, draw_vec_mic,
    draw_vec_music_note, draw_vec_output_device, draw_vec_projection_mode, draw_vec_refresh,
    draw_vec_speaker, draw_vec_spinner_ring, draw_vec_sun, draw_vec_theme, draw_vec_wifi_strength,
    force_foreground_window, monitor_from_point, show_glass_popover_themed_rtl, ActiveModalGuard,
    DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow, IconBitmap, PopoverAnchor,
    PopoverEntry, PopupAlignX, PopupAlignY, TextAlign,
};
use glass_powertools::{get_ddc_brightness, set_ddc_brightness};
use glass_win_shell::{
    activate_keyboard_layout, connect_wifi_network, connect_wifi_with_password,
    control_media_session_async, crossed_slider_detent, disconnect_wifi_network,
    extract_icon_from_path, focus_media_source_window, forget_wifi_network,
    generate_and_open_battery_report, get_battery_details, get_battery_health_percent_blocking,
    get_cached_bt_devices, get_cached_network_state, get_current_display_info,
    get_display_topology, get_master_mic_volume, get_master_volume, get_primary_hdr_state,
    get_wifi_status, is_energy_saver_effective, is_night_light_enabled,
    is_per_app_audio_routing_supported, is_user_notification_listener_available,
    is_wifi_cache_initialized, list_app_audio_sessions, list_audio_input_devices,
    list_audio_output_devices, list_bluetooth_devices, list_hidden_tray_windows,
    list_installed_keyboard_layouts, list_power_plans, list_spatial_audio_options,
    localized_month_name, open_battery_settings, open_control_panel_power_options,
    open_emoji_picker, open_hdr_settings, open_keyboard_settings, open_night_light, open_osk,
    open_windows_notification_center, query_all_media_sessions_with_artwork,
    query_bluetooth_radio_state, request_bluetooth_device_connect, reset_app_audio_output_device,
    resolve_media_source_audio_binding, restore_all_hidden_tray_windows, restore_window_from_tray,
    scan_wifi_and_wait, seek_media_session, set_active_power_plan, set_app_audio_mute,
    set_app_audio_output_device, set_app_audio_volume, set_awake_enabled,
    set_bluetooth_radio_enabled, set_default_audio_input_device, set_default_audio_output_device,
    set_display_refresh_rate, set_display_topology, set_master_mic_volume, set_master_volume,
    set_power_mode, set_primary_hdr_enabled, set_spatial_audio_format, set_wifi_radio_enabled,
    toggle_energy_saver, toggle_master_mic_mute, toggle_master_mute, toggle_night_light,
    trigger_haptic, zeroize_string, AppAudioSession, AudioOutputDevice, BatteryDetails,
    BtConnectionState, BtDeviceInfo, ComApartmentGuard, DisplayModeInfo, DisplayTopology,
    HapticCue, HiddenTrayApp, KeyboardLayoutEntry, LocalDateTime, MediaControlCmd, MediaRepeatMode,
    MediaSessionItem, MediaTrackInfo, MicrophoneUsageState, PowerMode, PowerPlanEntry,
    SpatialAudioOption, TrayAppIcon, TrayIconKey, TrayMouseEvent, WifiConnectError, WifiNetwork,
    WifiStatus, WinXAction,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_GRADIENT_STOP,
    D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, ID2D1DeviceContext, ID2D1Factory1, ID2D1RenderTarget,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE,
    D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK,
    VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, KillTimer, LoadCursorW,
    PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassExW, SetCursor, SetTimer,
    SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage, WaitMessage, CS_DBLCLKS, HMENU,
    HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDC_IBEAM, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_SHOW, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CHAR,
    WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONUP,
    WM_SETCURSOR, WM_TIMER, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

const TIMER_MEDIA_LIVE_ID: usize = 81;
const TIMER_WIFI_MONITOR_ID: usize = 82;
const WM_APP_MEDIA_POLL_DONE: u32 = WM_APP + 81;
const WM_APP_WIFI_REFRESH_DONE: u32 = WM_APP + 82;
const WM_APP_BT_TOGGLE_DONE: u32 = WM_APP + 83;
const WM_APP_FLYOUT_ASYNC_READY: u32 = WM_APP + 85;
static PENDING_MEDIA_POLL: Mutex<Option<Vec<MediaSessionItem>>> = Mutex::new(None);
static MEDIA_POLL_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static PENDING_WIFI_REFRESH: Mutex<Option<WifiStatus>> = Mutex::new(None);
static WIFI_REFRESH_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static PENDING_BT_TOGGLE: Mutex<Option<bool>> = Mutex::new(None);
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
    night_light: bool,
    hdr_supported: bool,
    hdr_enabled: bool,
    mode_info: DisplayModeInfo,
    available_rates: Vec<u32>,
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
static PENDING_ASYNC_UPDATES: Mutex<Vec<FlyoutAsyncUpdate>> = Mutex::new(Vec::new());

fn push_async_update(hwnd_raw: isize, update: FlyoutAsyncUpdate) {
    if !FLYOUT_OPEN.load(Ordering::SeqCst) {
        return;
    }
    if let Ok(mut q) = PENDING_ASYNC_UPDATES.lock() {
        while q.len() >= 16 {
            q.remove(0);
        }
        q.push(update);
    }
    unsafe {
        let h = HWND(hwnd_raw as *mut _);
        if windows::Win32::UI::WindowsAndMessaging::IsWindow(h).as_bool() {
            let _ = PostMessageW(h, WM_APP_FLYOUT_ASYNC_READY, WPARAM(0), LPARAM(0));
        }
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
    ToggleTheme,
    ToggleAwake,
    OpenBatterySettings,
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
        poll_ticks: u32,
        vol_level: f32,
        vol_muted: bool,
        vol_app_key: Option<String>,
        vol_app_label: String,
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
        spin_angle: f32,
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
        night_light: bool,
        hdr_supported: bool,
        hdr_enabled: bool,
        mode_info: DisplayModeInfo,
        available_rates: Vec<u32>,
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
        notifications_available: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragTarget {
    None,
    MasterSlider,
    AppSlider(usize),
    MediaSeek,
    MediaVolume,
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

struct FlyoutState {
    hwnd: HWND,
    backdrop: Option<GlassBackdropWindow>,
    surface: GfxSurface,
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
    hover_route_slot: Option<usize>,
    pressed_route_slot: Option<usize>,
    kb_focus_idx: Option<usize>,
    kb_mode: bool,
    app_icons: HashMap<String, Option<IconBitmap>>,
    tray_bitmaps: HashMap<(TrayIconKey, u64), Option<IconBitmap>>,
    tray_dispatcher: Option<Box<dyn FnMut(TrayIconKey, TrayMouseEvent, i32, i32, [i32; 4])>>,
    media_thumbs: Vec<Option<IconBitmap>>,
    win_x_px: i32,
    win_y_px: i32,
    last_applied_y_px: i32,
    open_spring: Spring,
    closing: bool,
    animating: bool,
    last_frame: Instant,
    activated: bool,
    opened_at: Instant,
    sub_popover_open: bool,
    pending_route_popover: Option<AppRoutePopoverRequest>,
    show_back: bool,
    outcome: FlyoutOutcome,
    closed: bool,
}

thread_local! {
    static FLYOUT: RefCell<Option<FlyoutState>> = const { RefCell::new(None) };
    static FLYOUT_REG: RefCell<bool> = const { RefCell::new(false) };
}
static FLYOUT_OPEN: AtomicBool = AtomicBool::new(false);

const TRAY_CELL_SIZE: f32 = 40.0;
const TRAY_GRID_PAD: f32 = 8.0;
const TRAY_MAX_ICONS: usize = 35;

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

impl FlyoutState {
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
        left: width - 46.0,
        top: 10.0,
        right: width - 16.0,
        bottom: 34.0,
    };
    let master_slider = D2D_RECT_F {
        left: 16.0,
        top: 40.0,
        right: width - 16.0,
        bottom: 64.0,
    };
    let apps_header_y = 74.0;
    let apps_chevron = D2D_RECT_F {
        left: width - 35.0,
        top: apps_header_y + 1.0,
        right: width - 16.0,
        bottom: apps_header_y + 20.0,
    };
    let apps_start_y = 102.0;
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

    let total_h = spatial_end_y + 46.0;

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
    #[allow(dead_code)]
    visible_other: usize,
    footer_y: f32,
    total_h: f32,
}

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
        cur_y += 64.0;
        Some(y)
    } else {
        None
    };

    let (wifi_conn_y, wifi_conn_h) = if has_preferred {
        let has_extra = !status.bssid.is_empty() || !status.radio_type.is_empty();
        let h = if has_extra { 92.0 } else { 76.0 };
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
        let other_count = if status.radio_on {
            wifi_other_networks(status).len()
        } else {
            0
        };
        let vis = if status.radio_on {
            other_count.clamp(1, 5)
        } else {
            1
        };
        cur_y = list_y + vis as f32 * 34.0 + 6.0;
        (list_y, vis)
    } else {
        cur_y += 32.0;
        (other_hdr_y + 2.0, 0)
    };

    let footer_y = cur_y + 4.0;
    let total_h = footer_y + 38.0;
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
    visible_plans: usize,
    plan_row_h: f32,
    plans_end_y: f32,
    sep2_y: f32,
    saver_y: f32,
    awake_y: f32,
    sep3_y: f32,
    report_y: Option<f32>,
    win_settings_y: f32,
    control_panel_y: f32,
    footer_y: f32,
    total_h: f32,
}

fn compute_battery_layout(has_battery: bool, plan_count: usize) -> BatteryLayout {
    let (bar_y, sep1_y) = if has_battery {
        (Some(60.0), 76.0)
    } else {
        (None, 58.0)
    };
    let plans_hdr_y = sep1_y + 7.0;
    let plans_start_y = plans_hdr_y + 20.0;
    let visible_plans = if plan_count == 0 {
        3
    } else {
        plan_count.clamp(1, 4)
    };
    let plan_row_h = 34.0_f32;
    let plans_end_y = plans_start_y + visible_plans as f32 * plan_row_h;
    let sep2_y = plans_end_y + 6.0;
    let saver_y = sep2_y + 6.0;
    let awake_y = saver_y + 36.0;
    let sep3_y = awake_y + 38.0;
    let (report_y, win_settings_y) = if has_battery {
        (Some(sep3_y + 4.0), sep3_y + 36.0)
    } else {
        (None, sep3_y + 4.0)
    };
    let control_panel_y = win_settings_y + 32.0;
    let footer_y = control_panel_y + 32.0;
    let total_h = footer_y + 38.0;
    BatteryLayout {
        bar_y,
        sep1_y,
        plans_hdr_y,
        plans_start_y,
        visible_plans,
        plan_row_h,
        plans_end_y,
        sep2_y,
        saver_y,
        awake_y,
        sep3_y,
        report_y,
        win_settings_y,
        control_panel_y,
        footer_y,
        total_h,
    }
}

fn compute_bt_height(available: bool, radio_on: bool, loading: bool, dev_count: usize) -> f32 {
    if !available || !radio_on || loading {
        146.0
    } else {
        76.0 + (dev_count.clamp(1, 5) as f32 * 40.0) + 46.0
    }
}

#[derive(Debug, Clone, Copy)]
struct DisplayLayout {
    rows_start_y: f32,
    hdr_y: Option<f32>,
    sep_after_toggles_y: f32,
    scale_y: f32,
    sep_after_scale_y: f32,
    rates_y: Option<f32>,
    rate_rows: usize,
    sep_after_rates_y: Option<f32>,
    proj_y: f32,
    total_h: f32,
}

fn compute_display_layout(hdr_supported: bool, rate_count: usize) -> DisplayLayout {
    let rows_start_y = 86.0_f32;
    let hdr_y = if hdr_supported {
        Some(rows_start_y + 68.0)
    } else {
        None
    };
    let toggles_end_y = if hdr_supported {
        rows_start_y + 102.0
    } else {
        rows_start_y + 68.0
    };
    let sep_after_toggles_y = toggles_end_y + 4.0;
    let scale_y = sep_after_toggles_y + 8.0;
    let sep_after_scale_y = scale_y + 30.0;

    let (rates_y, rate_rows, sep_after_rates_y, proj_y) = if rate_count > 1 {
        let ry = sep_after_scale_y + 8.0;
        let rr = rate_count.div_ceil(4);
        let sep = ry + 20.0 + rr as f32 * 32.0;
        (Some(ry), rr, Some(sep), sep + 8.0)
    } else {
        (None, 0, None, sep_after_scale_y + 8.0)
    };
    let total_h = proj_y + 82.0;
    DisplayLayout {
        rows_start_y,
        hdr_y,
        sep_after_toggles_y,
        scale_y,
        sep_after_scale_y,
        rates_y,
        rate_rows,
        sep_after_rates_y,
        proj_y,
        total_h,
    }
}

fn draw_square_chevron_btn(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    point_up: bool,
    _border_b: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    glyph_b: &ID2D1Brush,
) {
    unsafe {
        let ctx = &surface.d2d_ctx;
        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        let dx = 4.2_f32;
        let dy = 2.3_f32;
        let (p_left, p_mid, p_right) = if point_up {
            (
                D2D_POINT_2F {
                    x: cx - dx,
                    y: cy + dy,
                },
                D2D_POINT_2F { x: cx, y: cy - dy },
                D2D_POINT_2F {
                    x: cx + dx,
                    y: cy + dy,
                },
            )
        } else {
            (
                D2D_POINT_2F {
                    x: cx - dx,
                    y: cy - dy,
                },
                D2D_POINT_2F { x: cx, y: cy + dy },
                D2D_POINT_2F {
                    x: cx + dx,
                    y: cy - dy,
                },
            )
        };
        ctx.DrawLine(p_left, p_mid, glyph_b, 1.55, None);
        ctx.DrawLine(p_mid, p_right, glyph_b, 1.55, None);
    }
}

unsafe fn draw_filled_triangle(
    factory: &ID2D1Factory1,
    ctx: &ID2D1DeviceContext,
    p1: D2D_POINT_2F,
    p2: D2D_POINT_2F,
    p3: D2D_POINT_2F,
    brush: &ID2D1Brush,
) {
    if let Ok(geom) = factory.CreatePathGeometry() {
        if let Ok(sink) = geom.Open() {
            sink.BeginFigure(p1, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(p2);
            sink.AddLine(p3);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            ctx.FillGeometry(&geom, brush, None);
        }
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

    FLYOUT.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.sub_popover_open = false;
                if !st.closed {
                    force_foreground_window(st.hwnd);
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
                        std::thread::spawn(move || {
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
                            push_async_update(
                                hwnd_raw,
                                FlyoutAsyncUpdate::Sound {
                                    open_settings: false,
                                    snap: Some(snap),
                                },
                            );
                        });
                    }
                }
            }
        }
    });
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
                if !h.exe_path.is_empty() && !self.app_icons.contains_key(&h.exe_path) {
                    let bmp = extract_icon_from_path(&h.exe_path, 48)
                        .and_then(|(w, h, data)| self.surface.create_icon_bitmap(w, h, &data).ok());
                    self.app_icons.insert(h.exe_path.clone(), bmp);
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
            if self.app_icons.contains_key(&p) {
                continue;
            }
            let bmp = extract_icon_from_path(&p, 48)
                .and_then(|(w, h, data)| self.surface.create_icon_bitmap(w, h, &data).ok());
            self.app_icons.insert(p, bmp);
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

    fn resize_height_dip(&mut self, next_h_dip: f32) {
        self.height = next_h_dip;
        let desired_h_px = (self.height * self.dpi / 96.0).round() as i32;
        let margin_px = (8.0 * self.dpi / 96.0).round() as i32;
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
        let slide_y = ((1.0 - t) * -12.0 * self.dpi / 96.0).round() as i32;
        self.win_y_px = self.target_y_px + slide_y;
        self.last_applied_y_px = self.win_y_px;
        let _ = self
            .surface
            .resize(self.w_px.max(1) as u32, self.h_px.max(1) as u32, self.dpi);
        let rad_px = (self.tokens.radius_popover * self.dpi / 96.0).round() as i32;
        if let Some(ref bd) = self.backdrop {
            bd.sync_pair_rounded(
                self.hwnd,
                HWND_TOPMOST,
                self.win_x_px,
                self.win_y_px,
                self.w_px,
                self.h_px,
                rad_px,
                SWP_NOACTIVATE,
                true,
            );
        } else {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    self.win_x_px,
                    self.win_y_px,
                    self.w_px,
                    self.h_px,
                    SWP_NOACTIVATE,
                );
            }
        }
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
            left: 10.0,
            top: 10.0,
            right: 36.0,
            bottom: 34.0,
        }
    }

    fn header_left_x(&self) -> f32 {
        if self.show_back {
            42.0
        } else {
            16.0
        }
    }

    fn focusable_rects(&self) -> Vec<D2D_RECT_F> {
        let mut rects = Vec::new();
        if self.show_back {
            rects.push(self.back_btn_rect());
        }
        match &self.kind {
            FlyoutKind::Sound { .. } => {
                if let Some(sl) = self.sound_layout() {
                    rects.push(sl.mute_btn);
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
                    rects.push(D2D_RECT_F {
                        left: 8.0,
                        top: self.height - 37.0,
                        right: self.width - 8.0,
                        bottom: self.height - 7.0,
                    });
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
                ..
            } => {
                rects.extend(media_focus_rects(
                    self.width,
                    sessions,
                    *selected,
                    *source_scroll,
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
                    rects.push(D2D_RECT_F {
                        left: self.width - 58.0,
                        top: 10.0,
                        right: self.width - 14.0,
                        bottom: 34.0,
                    });
                }
                if let Some(py) = wl.pwd_box_y {
                    let split_x = self.width * 0.54;
                    rects.push(D2D_RECT_F {
                        left: 14.0,
                        top: py + 58.0,
                        right: split_x - 4.0,
                        bottom: py + 84.0,
                    });
                    rects.push(D2D_RECT_F {
                        left: split_x + 4.0,
                        top: py + 58.0,
                        right: self.width - 14.0,
                        bottom: py + 84.0,
                    });
                }
                if wl.show_other_section {
                    let mut y = wl.other_list_y;
                    for _ in wifi_other_networks(status).iter().take(5) {
                        rects.push(D2D_RECT_F {
                            left: 8.0,
                            top: y,
                            right: self.width - 8.0,
                            bottom: y + 32.0,
                        });
                        y += 34.0;
                    }
                }
                rects.push(D2D_RECT_F {
                    left: 8.0,
                    top: wl.footer_y,
                    right: self.width - 8.0,
                    bottom: wl.footer_y + 32.0,
                });
            }
            FlyoutKind::Bluetooth {
                available,
                radio_on,
                devices,
                ..
            } => {
                rects.push(D2D_RECT_F {
                    left: self.width - 58.0,
                    top: 11.0,
                    right: self.width - 14.0,
                    bottom: 37.0,
                });
                if *available && *radio_on {
                    rects.push(D2D_RECT_F {
                        left: self.width - 88.0,
                        top: 11.0,
                        right: self.width - 62.0,
                        bottom: 37.0,
                    });
                }
                if *available && *radio_on && !devices.is_empty() {
                    for i in 0..devices.len().min(5) {
                        let y = 74.0 + i as f32 * 40.0;
                        rects.push(D2D_RECT_F {
                            left: 8.0,
                            top: y,
                            right: self.width - 8.0,
                            bottom: y + 36.0,
                        });
                    }
                } else {
                    rects.push(D2D_RECT_F {
                        left: 8.0,
                        top: 52.0,
                        right: self.width - 8.0,
                        bottom: 92.0,
                    });
                }
                rects.push(D2D_RECT_F {
                    left: 8.0,
                    top: self.height - 37.0,
                    right: self.width - 8.0,
                    bottom: self.height - 7.0,
                });
            }
            FlyoutKind::Battery { details, plans, .. } => {
                let bl = compute_battery_layout(details.present, plans.len());
                for i in 0..bl.visible_plans {
                    let y = bl.plans_start_y + i as f32 * bl.plan_row_h;
                    rects.push(D2D_RECT_F {
                        left: 8.0,
                        top: y,
                        right: self.width - 8.0,
                        bottom: y + 32.0,
                    });
                }
                rects.push(D2D_RECT_F {
                    left: 8.0,
                    top: bl.saver_y,
                    right: self.width - 8.0,
                    bottom: bl.saver_y + 34.0,
                });
                rects.push(D2D_RECT_F {
                    left: 8.0,
                    top: bl.awake_y,
                    right: self.width - 8.0,
                    bottom: bl.awake_y + 34.0,
                });
                if let Some(ry) = bl.report_y {
                    rects.push(D2D_RECT_F {
                        left: 8.0,
                        top: ry,
                        right: self.width - 8.0,
                        bottom: ry + 30.0,
                    });
                }
                rects.push(D2D_RECT_F {
                    left: 8.0,
                    top: bl.win_settings_y,
                    right: self.width - 8.0,
                    bottom: bl.win_settings_y + 30.0,
                });
                rects.push(D2D_RECT_F {
                    left: 8.0,
                    top: bl.control_panel_y,
                    right: self.width - 8.0,
                    bottom: bl.control_panel_y + 30.0,
                });
                rects.push(D2D_RECT_F {
                    left: 8.0,
                    top: bl.footer_y,
                    right: self.width - 8.0,
                    bottom: bl.footer_y + 32.0,
                });
            }
            FlyoutKind::KeyboardLayout { layouts, .. } => {
                rects.extend(keyboard_layout_focus_rects(
                    self.width,
                    self.height,
                    layouts.len(),
                ));
            }
            FlyoutKind::Calendar { .. } => {
                rects.push(D2D_RECT_F {
                    left: self.width - 122.0,
                    top: 14.0,
                    right: self.width - 72.0,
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
                rects.push(D2D_RECT_F {
                    left: 8.0,
                    top: self.height - 39.0,
                    right: self.width - 8.0,
                    bottom: self.height - 8.0,
                });
            }
            FlyoutKind::Display {
                hdr_supported,
                available_rates,
                ..
            } => {
                let dl = compute_display_layout(*hdr_supported, available_rates.len());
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
                if let Some(hy) = dl.hdr_y {
                    rects.push(D2D_RECT_F {
                        left: 8.0,
                        top: hy,
                        right: self.width - 8.0,
                        bottom: hy + 32.0,
                    });
                }
                if let Some(ry) = dl.rates_y {
                    let rate_count = available_rates.len().min(8);
                    let cols = 4usize;
                    let pill_w = (self.width - 32.0 - 18.0) / cols as f32;
                    for i in 0..rate_count {
                        let r = i / cols;
                        let c = i % cols;
                        let px = 16.0 + c as f32 * (pill_w + 6.0);
                        let py = ry + 20.0 + r as f32 * 32.0;
                        rects.push(D2D_RECT_F {
                            left: px,
                            top: py,
                            right: px + pill_w,
                            bottom: py + 26.0,
                        });
                    }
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
                rects.push(D2D_RECT_F {
                    left: 8.0,
                    top: self.height - 37.0,
                    right: self.width - 8.0,
                    bottom: self.height - 7.0,
                });
            }
            FlyoutKind::Projection { .. } => {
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
                    for i in 0..hidden_apps.len().min(5) {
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
                top: 40.0,
                right: self.width - 16.0,
                bottom: 64.0,
            },
            _ => D2D_RECT_F {
                left: 16.0,
                top: 44.0,
                right: self.width - 16.0,
                bottom: 68.0,
            },
        }
    }

    fn media_seek_bar_rect(&self) -> Option<D2D_RECT_F> {
        if let FlyoutKind::Media { ref sessions, .. } = self.kind {
            let top_off = if sessions.len() > 1 { 34.0 } else { 0.0 };
            let bar_y = 16.0 + top_off + 88.0;
            Some(D2D_RECT_F {
                left: 16.0,
                top: bar_y - 9.0,
                right: self.width - 16.0,
                bottom: bar_y + 13.0,
            })
        } else {
            None
        }
    }

    fn media_volume_bar_rect(&self) -> Option<D2D_RECT_F> {
        if let FlyoutKind::Media { ref sessions, .. } = self.kind {
            let top_off = if sessions.len() > 1 { 34.0 } else { 0.0 };
            let vol_cy = 16.0 + top_off + 190.0;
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
                let t = ((x - r.left) / (r.right - r.left).max(1.0)).clamp(0.0, 1.0);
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
                    FlyoutKind::Display { brightness, .. } => {
                        if crossed_slider_detent(*brightness, t) {
                            trigger_haptic(HapticCue::SliderDetent);
                        }
                        *brightness = t;
                        set_ddc_brightness(t);
                    }
                    _ => {}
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
                let t = ((x - sr.left) / (sr.right - sr.left).max(1.0)).clamp(0.0, 1.0);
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
            self.drag_target = DragTarget::None;
            if !self.tokens.motion.enabled {
                self.closed = true;
                self.animating = false;
                if let Some(ref bd) = self.backdrop {
                    bd.hide();
                }
                return;
            }
            self.open_spring.config = self.tokens.motion.close_spring;
            self.open_spring.set_target(0.0);
            if !self.animating {
                self.last_frame = Instant::now();
            }
            self.animating = true;
        }
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0002, 0.018);
        self.last_frame = now;

        let motion = self.tokens.motion;
        let mut still = motion.step_spring(&mut self.open_spring, dt);
        let t = self.open_spring.value.clamp(0.0, 1.0);
        if self.closing && t <= 0.05 {
            self.closed = true;
            self.animating = false;
            return;
        }
        let slide_y = ((1.0 - t) * -12.0 * self.dpi / 96.0).round() as i32;
        self.win_y_px = self.target_y_px + slide_y;

        match &mut self.kind {
            FlyoutKind::Wifi {
                scanning,
                spin_angle,
                status,
                switch_anim,
                ..
            } => {
                if *scanning && motion.enabled {
                    *spin_angle = (*spin_angle + dt * 7.5) % (std::f32::consts::TAU);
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
                toggling: true,
                spin_angle,
                ..
            } if motion.enabled => {
                *spin_angle = (*spin_angle + dt * 7.5) % (std::f32::consts::TAU);
                still = true;
            }
            _ => {}
        }

        let moved = self.win_y_px != self.last_applied_y_px;
        if moved {
            self.last_applied_y_px = self.win_y_px;
            if let Some(ref bd) = self.backdrop {
                if self.closing && t <= 0.25 {
                    bd.hide();
                    unsafe {
                        let _ = SetWindowPos(
                            self.hwnd,
                            HWND_TOPMOST,
                            self.win_x_px,
                            self.win_y_px,
                            self.w_px,
                            self.h_px,
                            SWP_NOACTIVATE,
                        );
                    }
                } else {
                    bd.move_pair_behind(
                        self.hwnd,
                        HWND_TOPMOST,
                        self.win_x_px,
                        self.win_y_px,
                        self.w_px,
                        self.h_px,
                        SWP_NOACTIVATE,
                    );
                }
            } else {
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        self.win_x_px,
                        self.win_y_px,
                        self.w_px,
                        self.h_px,
                        SWP_NOACTIVATE,
                    );
                }
            }
        } else if let Some(ref bd) = self.backdrop {
            if self.closing && t <= 0.25 {
                bd.hide();
            }
        }
        self.render();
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
        let frame = self.surface.begin_frame_guard();
        unsafe {
            let scale_anim = if tokens.motion.enabled && (1.0 - a).abs() > 0.002 {
                0.965 + 0.035 * a
            } else {
                1.0
            };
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
                            14.0 * ts,
                            FontWeight::Bold,
                            TextAlign::Leading,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            12.8 * ts,
                            FontWeight::Medium,
                            TextAlign::Leading,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            11.6 * ts,
                            FontWeight::Regular,
                            TextAlign::Leading,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            13.0 * ts,
                            FontWeight::Medium,
                            TextAlign::Center,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            13.0 * ts,
                            FontWeight::Bold,
                            TextAlign::Center,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            10.0 * ts,
                            FontWeight::Bold,
                            TextAlign::Center,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            13.0 * ts,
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

            let outer = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: self.width - 0.5,
                    bottom: self.height - 0.5,
                },
                radiusX: tokens.radius_popover,
                radiusY: tokens.radius_popover,
            };
            ctx.FillRoundedRectangle(&outer, &bg_b);
            if tokens.effects.blur_enabled && !tokens.effects.high_contrast {
                let sheen_bot = (self.height * 0.30).clamp(16.0, 96.0);
                if let Ok(sb) = self.surface.get_or_create_vertical_gradient(
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: (if dark { 0.065 } else { 0.16 }) * a,
                    },
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.0,
                    },
                    0.5,
                    sheen_bot,
                ) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: 1.0,
                                top: 0.8,
                                right: (self.width - 1.0).max(1.0),
                                bottom: sheen_bot,
                            },
                            radiusX: (tokens.radius_popover - 1.0).max(0.0),
                            radiusY: (tokens.radius_popover - 1.0).max(0.0),
                        },
                        &sb,
                    );
                }
            }
            let _ = (&border_b, &rim_b, &inv_b);
            draw_specular_rim(
                &self.surface,
                D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: self.width,
                    bottom: self.height,
                },
                tokens.radius_popover,
                tokens,
                0.80 * a,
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
            let draw_sep = |y: f32| {
                ctx.DrawLine(
                    D2D_POINT_2F { x: 16.0, y },
                    D2D_POINT_2F {
                        x: self.width - 16.0,
                        y,
                    },
                    &sep_b,
                    0.75,
                    None,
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
                )
            {
                let br = self.back_btn_rect();
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: br,
                        radiusX: 7.0,
                        radiusY: 7.0,
                    },
                    if self.hover_row == Some(998) {
                        &hover_b
                    } else {
                        &idle_b
                    },
                );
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
                            right: self.width - 96.0,
                            bottom: 34.0,
                        },
                        &text_b,
                    );
                    let master_pct = if *muted {
                        self.lang.t("sound.muted").to_string()
                    } else {
                        format!("{}%", (*volume * 100.0).round() as i32)
                    };
                    let master_pct_w = self.surface.measure_text_width(&master_pct, &font_sm);
                    draw_text(
                        &master_pct,
                        &font_sm,
                        D2D_RECT_F {
                            left: (sl.mute_btn.left - master_pct_w - 8.0).max(hdr_left + 72.0),
                            top: 13.0,
                            right: sl.mute_btn.left - 4.0,
                            bottom: 32.0,
                        },
                        if *muted { &danger_b } else { &sub_b },
                    );
                    // Master mute toggle button in top-right header (danger color strictly for muted state)
                    let mcx = (sl.mute_btn.left + sl.mute_btn.right) * 0.5;
                    let mcy = (sl.mute_btn.top + sl.mute_btn.bottom) * 0.5;
                    if *muted {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: mcx, y: mcy },
                                radiusX: 11.5,
                                radiusY: 11.5,
                            },
                            &danger_b,
                        );
                    }
                    let mute_col = if *muted { vec_white } else { sub_c };
                    let _ = draw_vec_speaker(&self.surface, mcx, mcy, 13.0, mute_col, *muted);

                    let master_vis_r = D2D_RECT_F {
                        left: sl.master_slider.left,
                        top: sl.master_slider.top + 4.0,
                        right: sl.master_slider.right,
                        bottom: sl.master_slider.bottom - 4.0,
                    };
                    draw_glass_compact_slider(
                        &self.surface,
                        master_vis_r,
                        *volume,
                        *muted,
                        tokens,
                        a,
                    );

                    let glyph_base: ID2D1Brush = sub_b.clone().into();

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
                    draw_square_chevron_btn(
                        &self.surface,
                        sl.apps_chevron,
                        !apps_collapsed,
                        &border_b,
                        &glyph_base,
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
                                    draw_glass_compact_slider(
                                        &self.surface,
                                        sys_vis_r,
                                        sess.volume,
                                        sess.muted,
                                        tokens,
                                        a,
                                    );
                                    continue;
                                }
                                let ry = slider_r.top - 23.0;
                                if let Some(Some(bmp)) = self.app_icons.get(&sess.exe_path) {
                                    let src = D2D_RECT_F {
                                        left: 0.0,
                                        top: 0.0,
                                        right: bmp.width as f32,
                                        bottom: bmp.height as f32,
                                    };
                                    ctx.DrawBitmap(
                                        &bmp.bitmap,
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
                                        .unwrap_or_else(|| self.lang.t("sound.system_default"));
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
                                draw_text(
                                    &pct_str,
                                    &font_sm,
                                    D2D_RECT_F {
                                        left: self.width - 52.0,
                                        top: ry + 2.0,
                                        right: self.width - 14.0,
                                        bottom: ry + 20.0,
                                    },
                                    if sess.muted { &danger_b } else { &sub_b },
                                );
                                draw_glass_compact_slider(
                                    &self.surface,
                                    slider_r,
                                    sess.volume,
                                    sess.muted,
                                    tokens,
                                    a,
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
                        if self.hover_row == Some(100 + dev_i) {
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
                            if dev.is_default { &accent_b } else { &idle_b },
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
                        if self.hover_row == Some(200 + dev_i) {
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
                            if dev.is_default { &accent_b } else { &idle_b },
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
                        draw_square_chevron_btn(
                            &self.surface,
                            sl.spatial_chevron,
                            !spatial_collapsed,
                            &border_b,
                            &glyph_base,
                        );

                        if !spatial_collapsed {
                            for (idx, opt) in
                                spatial_options.iter().take(sl.visible_spatial).enumerate()
                            {
                                let ry = sl.spatial_start_y + idx as f32 * 30.0;
                                if self.hover_row == Some(idx) {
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
                                    if opt.is_active { &accent_b } else { &idle_b },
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

                    draw_sep(self.height - 40.0);
                    if self.hover_row == Some(999) {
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

                FlyoutKind::KeyboardLayout { layouts, .. } => {
                    let mut y = 12.0_f32;
                    for (idx, entry) in layouts.iter().take(6).enumerate() {
                        if self.hover_row == Some(idx) {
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
                            draw_text(
                                "✓",
                                &font_ctr_bold,
                                D2D_RECT_F {
                                    left: 8.0,
                                    top: y,
                                    right: 28.0,
                                    bottom: y + 28.0,
                                },
                                &accent_b,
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
                    if self.hover_row == Some(100) {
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
                    if self.hover_row == Some(101) {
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
                    if self.hover_row == Some(102) {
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
                    ..
                } => {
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
                        shuffle_sup,
                        is_shuffle,
                        repeat_sup,
                        repeat_mode,
                    ) = if let Some(s) = active_sess {
                        let display_pos = if let Some(sf) = *scrub_frac {
                            (sf * s.info.duration_secs as f32).round() as u32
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
                            MediaRepeatMode::None,
                        )
                    };

                    // Extract rich ambient tint palette from track metadata
                    let mut hash: u32 = 2166136261;
                    for b in t_title.as_bytes().iter().chain(t_artist.as_bytes()) {
                        hash = hash.wrapping_mul(16777619) ^ (*b as u32);
                    }
                    const PALETTES: [([f32; 3], [f32; 3]); 6] = [
                        ([0.96, 0.28, 0.48], [0.46, 0.22, 0.94]),
                        ([0.08, 0.58, 1.00], [0.16, 0.84, 0.72]),
                        ([1.00, 0.54, 0.16], [0.92, 0.20, 0.36]),
                        ([0.38, 0.32, 0.96], [0.84, 0.26, 0.78]),
                        ([0.14, 0.76, 0.54], [0.06, 0.44, 0.78]),
                        ([0.88, 0.32, 0.24], [0.42, 0.18, 0.56]),
                    ];
                    let (c1, c2) = PALETTES[(hash as usize) % PALETTES.len()];

                    let glow_top = D2D1_COLOR_F {
                        r: c1[0],
                        g: c1[1],
                        b: c1[2],
                        a: if dark { 0.15 * a } else { 0.08 * a },
                    };
                    let glow_bot = D2D1_COLOR_F {
                        r: c2[0],
                        g: c2[1],
                        b: c2[2],
                        a: 0.0,
                    };
                    if let Ok(gb) = self.surface.get_or_create_vertical_gradient(
                        glow_top,
                        glow_bot,
                        0.0,
                        126.0 + top_off,
                    ) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: 2.0,
                                    top: 2.0,
                                    right: self.width - 2.0,
                                    bottom: 124.0 + top_off,
                                },
                                radiusX: tokens.radius_popover - 1.0,
                                radiusY: tokens.radius_popover - 1.0,
                            },
                            &gb,
                        );
                    }

                    // Multi-source switcher chips
                    if has_multi {
                        let need_nav = sessions.len() > 3;
                        let vis_count = sessions.len().min(3);
                        let scroll_off =
                            (*source_scroll).min(sessions.len().saturating_sub(vis_count));
                        let left_x = if need_nav { 38.0_f32 } else { 14.0_f32 };
                        let right_x = if need_nav {
                            self.width - 74.0
                        } else {
                            self.width - 14.0
                        };
                        let avail_w = (right_x - left_x).max(60.0);
                        let chip_w = (avail_w - (vis_count - 1) as f32 * 5.0) / vis_count as f32;

                        if need_nav {
                            let prev_r = D2D_RECT_F {
                                left: 12.0,
                                top: 10.0,
                                right: 34.0,
                                bottom: 32.0,
                            };
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: prev_r,
                                    radiusX: tokens.radius_pill,
                                    radiusY: tokens.radius_pill,
                                },
                                &idle_b,
                            );
                            draw_text(
                                "‹",
                                &font_ctr_bold,
                                prev_r,
                                if scroll_off > 0 { &text_b } else { &sub_b },
                            );

                            let next_r = D2D_RECT_F {
                                left: right_x + 4.0,
                                top: 10.0,
                                right: right_x + 26.0,
                                bottom: 32.0,
                            };
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: next_r,
                                    radiusX: tokens.radius_pill,
                                    radiusY: tokens.radius_pill,
                                },
                                &idle_b,
                            );
                            let can_next = scroll_off + vis_count < sessions.len();
                            draw_text(
                                "›",
                                &font_ctr_bold,
                                next_r,
                                if can_next { &text_b } else { &sub_b },
                            );

                            let cnt = format!("{}/{}", sel_idx + 1, sessions.len());
                            draw_text(
                                &cnt,
                                &font_badge,
                                D2D_RECT_F {
                                    left: right_x + 28.0,
                                    top: 10.0,
                                    right: self.width - 10.0,
                                    bottom: 32.0,
                                },
                                &sub_b,
                            );
                        }

                        for slot in 0..vis_count {
                            let i = scroll_off + slot;
                            let Some(sess) = sessions.get(i) else { break };
                            let cx0 = left_x + slot as f32 * (chip_w + 5.0);
                            let cr = D2D_RECT_F {
                                left: cx0,
                                top: 10.0,
                                right: cx0 + chip_w,
                                bottom: 32.0,
                            };
                            let is_sel = i == sel_idx;
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: cr,
                                    radiusX: tokens.radius_row,
                                    radiusY: tokens.radius_row,
                                },
                                if is_sel { &accent_b } else { &idle_b },
                            );
                            let short_app: String = sess
                                .info
                                .pretty_source_app()
                                .chars()
                                .take(if need_nav { 9 } else { 14 })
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
                                if is_sel { &white_b } else { &text_b },
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                    }

                    // Album / Video Artwork Squircle (74x74)
                    let art_top = 16.0 + top_off;
                    let art_r = D2D_RECT_F {
                        left: 16.0,
                        top: art_top,
                        right: 90.0,
                        bottom: art_top + 74.0,
                    };
                    let art_rr = D2D1_ROUNDED_RECT {
                        rect: art_r,
                        radiusX: 12.0,
                        radiusY: 12.0,
                    };
                    if let Some(bmp) = active_thumb {
                        if let Ok(clip_geom) = self
                            .surface
                            .d2d_factory
                            .CreateRoundedRectangleGeometry(&art_rr)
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
                    draw_specular_rim(&self.surface, art_r, 12.0, tokens, 0.52 * a);

                    if is_playing {
                        let bg_eq = D2D_RECT_F {
                            left: art_r.right - 22.0,
                            top: art_r.bottom - 18.0,
                            right: art_r.right - 4.0,
                            bottom: art_r.bottom - 4.0,
                        };
                        if let Ok(dark_badge) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.52 * a,
                        }) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: bg_eq,
                                    radiusX: 4.5,
                                    radiusY: 4.5,
                                },
                                &dark_badge,
                            );
                        }
                        for (bi, bh) in [(0, 5.0f32), (1, 9.5), (2, 7.0)] {
                            let bx = bg_eq.left + 3.5 + bi as f32 * 4.2;
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: bx,
                                        top: bg_eq.bottom - 2.5 - bh,
                                        right: bx + 2.4,
                                        bottom: bg_eq.bottom - 2.5,
                                    },
                                    radiusX: 1.1,
                                    radiusY: 1.1,
                                },
                                &white_b,
                            );
                        }
                    }

                    // Clickable Source Window Pill (delicate frosted Apple glass)
                    let jump_label = format!("{t_app}  ↗");
                    let badge_w = (self.surface.measure_text_width(&jump_label, &font_badge)
                        + 18.0)
                        .clamp(70.0, self.width - 118.0);
                    let badge_r = D2D_RECT_F {
                        left: 102.0,
                        top: art_top,
                        right: 102.0 + badge_w,
                        bottom: art_top + 20.0,
                    };
                    let badge_hover = *hovered_btn == Some(4);
                    let badge_bg_c = if badge_hover {
                        color_with_alpha(tokens.surface_hover, (1.35 * a).min(1.0))
                    } else {
                        color_with_alpha(tokens.pill_glass_bg, a)
                    };
                    if let Ok(badge_bg_b) = self.surface.get_or_create_brush(badge_bg_c) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: badge_r,
                                radiusX: 10.0,
                                radiusY: 10.0,
                            },
                            &badge_bg_b,
                        );
                    }
                    draw_text(
                        &jump_label,
                        &font_badge,
                        badge_r,
                        if badge_hover { &text_b } else { &sub_b },
                    );

                    // Clean 2-line wrapped title with automatic ellipsis (cached font — zero per-frame alloc)
                    let text_b_base: ID2D1Brush = text_b.clone().into();
                    self.surface.draw_text_wrapped_ellipsis(
                        t_title,
                        &font_media_title,
                        D2D_RECT_F {
                            left: 102.0,
                            top: art_top + 23.0,
                            right: self.width - 16.0,
                            bottom: art_top + 55.0,
                        },
                        &text_b_base,
                    );
                    let subtitle = if !t_album.is_empty() && !t_artist.is_empty() {
                        format!("{t_artist} • {t_album}")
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
                            left: 102.0,
                            top: art_top + 56.0,
                            right: self.width - 16.0,
                            bottom: art_top + 74.0,
                        },
                        &sub_b,
                    );

                    // Interactive Apple Now Playing progress scrubber + tabular timestamps
                    let bar_y = art_top + 88.0;
                    let bar_l = 16.0_f32;
                    let bar_r = self.width - 16.0;
                    let is_live = dur == 0 && is_playing;
                    let frac = if let Some(sf) = *scrub_frac {
                        sf.clamp(0.0, 1.0)
                    } else if dur > 0 {
                        ((*live_pos_secs) / dur as f32).clamp(0.0, 1.0)
                    } else if is_live {
                        1.0
                    } else {
                        0.0
                    };
                    let bar_active = *hovered_btn == Some(5) || scrub_frac.is_some();
                    let bar_h = if bar_active { 5.5 } else { 3.5 };
                    let bar_top = bar_y - (bar_h - 3.5) * 0.5;
                    let track_c = if dark {
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.14 * a,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: 0.06,
                            g: 0.08,
                            b: 0.14,
                            a: 0.12 * a,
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
                    let bar_col = if is_live {
                        danger_c
                    } else if dark {
                        D2D1_COLOR_F {
                            r: 0.98,
                            g: 0.99,
                            b: 1.0,
                            a: (if bar_active { 0.96 } else { 0.84 }) * a,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: 0.12,
                            g: 0.14,
                            b: 0.18,
                            a: (if bar_active { 0.88 } else { 0.72 }) * a,
                        }
                    };
                    if let Ok(fill_bar_b) = self.surface.get_or_create_brush(bar_col) {
                        if frac > 0.003 {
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
                                &fill_bar_b,
                            );
                        }
                    }
                    if dur > 0 && bar_active {
                        let knob_r = if scrub_frac.is_some() { 6.0 } else { 5.0 };
                        let knob_b = if dark { &white_b } else { &text_b };
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: fill_x.clamp(bar_l + 4.0, bar_r - 4.0),
                                    y: bar_top + bar_h * 0.5,
                                },
                                radiusX: knob_r,
                                radiusY: knob_r,
                            },
                            knob_b,
                        );
                    }
                    let fmt_mmss = |s: u32| format!("{}:{:02}", s / 60, s % 60);
                    if is_live {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: bar_l + 4.0,
                                    y: bar_y + 15.0,
                                },
                                radiusX: 3.5,
                                radiusY: 3.5,
                            },
                            &danger_b,
                        );
                        draw_text(
                            self.lang.t("media.live"),
                            &font_sm,
                            D2D_RECT_F {
                                left: bar_l + 12.0,
                                top: bar_y + 7.0,
                                right: bar_l + 68.0,
                                bottom: bar_y + 23.0,
                            },
                            &text_b,
                        );
                    } else {
                        let left_t = fmt_mmss(pos);
                        let right_t = if dur > 0 {
                            fmt_mmss(dur)
                        } else {
                            "0:00".into()
                        };
                        draw_text(
                            &left_t,
                            &font_sm,
                            D2D_RECT_F {
                                left: bar_l,
                                top: bar_y + 7.0,
                                right: bar_l + 60.0,
                                bottom: bar_y + 23.0,
                            },
                            &sub_b,
                        );
                        let rw: Vec<u16> = right_t.encode_utf16().collect();
                        let tw = self.surface.measure_text_width(&right_t, &font_sm);
                        ctx.DrawText(
                            &rw,
                            &font_sm,
                            &D2D_RECT_F {
                                left: bar_r - tw - 2.0,
                                top: bar_y + 7.0,
                                right: bar_r,
                                bottom: bar_y + 23.0,
                            },
                            &sub_b,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }

                    // Minimalist Apple Now Playing Transport Controls (floating borderless glyphs + soft hover pill)
                    let cy = art_top + 132.0;
                    let cx = self.width * 0.5;
                    let btn_hover_fill =
                        color_with_alpha(tokens.surface_hover, (a * 1.45).min(1.0));
                    let btn_hover_b = self
                        .surface
                        .get_or_create_brush(btn_hover_fill)
                        .unwrap_or_else(|_| idle_b.clone());
                    let text_brush_base: ID2D1Brush = text_b.clone().into();
                    let sub_brush_base: ID2D1Brush = sub_b.clone().into();
                    let accent_brush_base: ID2D1Brush = accent_b.clone().into();

                    // Shuffle (left of Prev, only when shuffle_supported)
                    if shuffle_sup {
                        let sx = cx - 106.0;
                        if *hovered_btn == Some(7) {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: sx, y: cy },
                                    radiusX: 15.0,
                                    radiusY: 15.0,
                                },
                                &btn_hover_b,
                            );
                        }
                        let sh_b = if is_shuffle {
                            &accent_b
                        } else if *hovered_btn == Some(7) {
                            &text_b
                        } else {
                            &sub_b
                        };
                        let sh_base = if is_shuffle {
                            &accent_brush_base
                        } else if *hovered_btn == Some(7) {
                            &text_brush_base
                        } else {
                            &sub_brush_base
                        };
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: sx - 6.0,
                                y: cy + 4.0,
                            },
                            D2D_POINT_2F {
                                x: sx - 2.0,
                                y: cy + 4.0,
                            },
                            sh_b,
                            1.5,
                            None,
                        );
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: sx - 2.0,
                                y: cy + 4.0,
                            },
                            D2D_POINT_2F {
                                x: sx + 2.0,
                                y: cy - 4.0,
                            },
                            sh_b,
                            1.5,
                            None,
                        );
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: sx + 2.0,
                                y: cy - 4.0,
                            },
                            D2D_POINT_2F {
                                x: sx + 5.5,
                                y: cy - 4.0,
                            },
                            sh_b,
                            1.5,
                            None,
                        );
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: sx - 6.0,
                                y: cy - 4.0,
                            },
                            D2D_POINT_2F {
                                x: sx - 2.0,
                                y: cy - 4.0,
                            },
                            sh_b,
                            1.5,
                            None,
                        );
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: sx - 2.0,
                                y: cy - 4.0,
                            },
                            D2D_POINT_2F {
                                x: sx + 2.0,
                                y: cy + 4.0,
                            },
                            sh_b,
                            1.5,
                            None,
                        );
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: sx + 2.0,
                                y: cy + 4.0,
                            },
                            D2D_POINT_2F {
                                x: sx + 5.5,
                                y: cy + 4.0,
                            },
                            sh_b,
                            1.5,
                            None,
                        );
                        draw_filled_triangle(
                            &self.surface.d2d_factory,
                            ctx,
                            D2D_POINT_2F {
                                x: sx + 4.5,
                                y: cy - 6.4,
                            },
                            D2D_POINT_2F {
                                x: sx + 7.4,
                                y: cy - 4.0,
                            },
                            D2D_POINT_2F {
                                x: sx + 4.5,
                                y: cy - 1.6,
                            },
                            sh_base,
                        );
                        draw_filled_triangle(
                            &self.surface.d2d_factory,
                            ctx,
                            D2D_POINT_2F {
                                x: sx + 4.5,
                                y: cy + 1.6,
                            },
                            D2D_POINT_2F {
                                x: sx + 7.4,
                                y: cy + 4.0,
                            },
                            D2D_POINT_2F {
                                x: sx + 4.5,
                                y: cy + 6.4,
                            },
                            sh_base,
                        );
                        if is_shuffle {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: sx,
                                        y: cy + 12.5,
                                    },
                                    radiusX: 2.0,
                                    radiusY: 2.0,
                                },
                                &accent_b,
                            );
                        }
                    }

                    // Previous button (clean floating |◀◀, soft hover circle only on hover)
                    let px = cx - 54.0;
                    if *hovered_btn == Some(1) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: px, y: cy },
                                radiusX: 17.5,
                                radiusY: 17.5,
                            },
                            &btn_hover_b,
                        );
                    }
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: px - 8.2,
                                top: cy - 6.0,
                                right: px - 6.0,
                                bottom: cy + 6.0,
                            },
                            radiusX: 1.0,
                            radiusY: 1.0,
                        },
                        &text_b,
                    );
                    draw_filled_triangle(
                        &self.surface.d2d_factory,
                        ctx,
                        D2D_POINT_2F { x: px - 5.2, y: cy },
                        D2D_POINT_2F {
                            x: px + 2.0,
                            y: cy - 6.0,
                        },
                        D2D_POINT_2F {
                            x: px + 2.0,
                            y: cy + 6.0,
                        },
                        &text_brush_base,
                    );
                    draw_filled_triangle(
                        &self.surface.d2d_factory,
                        ctx,
                        D2D_POINT_2F { x: px + 1.4, y: cy },
                        D2D_POINT_2F {
                            x: px + 8.6,
                            y: cy - 6.0,
                        },
                        D2D_POINT_2F {
                            x: px + 8.6,
                            y: cy + 6.0,
                        },
                        &text_brush_base,
                    );

                    // Center Play / Pause (optically balanced Apple Music proportions)
                    if *hovered_btn == Some(2) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: 21.0,
                                radiusY: 21.0,
                            },
                            &btn_hover_b,
                        );
                    }
                    if is_playing {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: cx - 6.6,
                                    top: cy - 8.5,
                                    right: cx - 2.0,
                                    bottom: cy + 8.5,
                                },
                                radiusX: 1.8,
                                radiusY: 1.8,
                            },
                            &text_b,
                        );
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: cx + 2.0,
                                    top: cy - 8.5,
                                    right: cx + 6.6,
                                    bottom: cy + 8.5,
                                },
                                radiusX: 1.8,
                                radiusY: 1.8,
                            },
                            &text_b,
                        );
                    } else {
                        draw_filled_triangle(
                            &self.surface.d2d_factory,
                            ctx,
                            D2D_POINT_2F {
                                x: cx - 5.8,
                                y: cy - 9.0,
                            },
                            D2D_POINT_2F {
                                x: cx - 5.8,
                                y: cy + 9.0,
                            },
                            D2D_POINT_2F { x: cx + 8.8, y: cy },
                            &text_brush_base,
                        );
                    }

                    // Next button (clean floating ▶▶|, soft hover circle only on hover)
                    let nx = cx + 54.0;
                    if *hovered_btn == Some(3) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: nx, y: cy },
                                radiusX: 17.5,
                                radiusY: 17.5,
                            },
                            &btn_hover_b,
                        );
                    }
                    draw_filled_triangle(
                        &self.surface.d2d_factory,
                        ctx,
                        D2D_POINT_2F {
                            x: nx - 8.6,
                            y: cy - 6.0,
                        },
                        D2D_POINT_2F {
                            x: nx - 8.6,
                            y: cy + 6.0,
                        },
                        D2D_POINT_2F { x: nx - 1.4, y: cy },
                        &text_brush_base,
                    );
                    draw_filled_triangle(
                        &self.surface.d2d_factory,
                        ctx,
                        D2D_POINT_2F {
                            x: nx - 2.0,
                            y: cy - 6.0,
                        },
                        D2D_POINT_2F {
                            x: nx - 2.0,
                            y: cy + 6.0,
                        },
                        D2D_POINT_2F { x: nx + 5.2, y: cy },
                        &text_brush_base,
                    );
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: nx + 6.0,
                                top: cy - 6.0,
                                right: nx + 8.2,
                                bottom: cy + 6.0,
                            },
                            radiusX: 1.0,
                            radiusY: 1.0,
                        },
                        &text_b,
                    );

                    // Repeat (right of Next, only when repeat_supported)
                    if repeat_sup {
                        let rx = cx + 106.0;
                        let repeat_active = repeat_mode != MediaRepeatMode::None;
                        if *hovered_btn == Some(8) {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: rx, y: cy },
                                    radiusX: 15.0,
                                    radiusY: 15.0,
                                },
                                &btn_hover_b,
                            );
                        }
                        let rp_b = if repeat_active {
                            &accent_b
                        } else if *hovered_btn == Some(8) {
                            &text_b
                        } else {
                            &sub_b
                        };
                        let rp_base = if repeat_active {
                            &accent_brush_base
                        } else if *hovered_btn == Some(8) {
                            &text_brush_base
                        } else {
                            &sub_brush_base
                        };
                        ctx.DrawRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: rx - 6.0,
                                    top: cy - 4.2,
                                    right: rx + 6.0,
                                    bottom: cy + 4.2,
                                },
                                radiusX: 3.0,
                                radiusY: 3.0,
                            },
                            rp_b,
                            1.5,
                            None,
                        );
                        draw_filled_triangle(
                            &self.surface.d2d_factory,
                            ctx,
                            D2D_POINT_2F {
                                x: rx + 0.5,
                                y: cy - 6.6,
                            },
                            D2D_POINT_2F {
                                x: rx + 3.8,
                                y: cy - 4.2,
                            },
                            D2D_POINT_2F {
                                x: rx + 0.5,
                                y: cy - 1.8,
                            },
                            rp_base,
                        );
                        draw_filled_triangle(
                            &self.surface.d2d_factory,
                            ctx,
                            D2D_POINT_2F {
                                x: rx - 0.5,
                                y: cy + 1.8,
                            },
                            D2D_POINT_2F {
                                x: rx - 3.8,
                                y: cy + 4.2,
                            },
                            D2D_POINT_2F {
                                x: rx - 0.5,
                                y: cy + 6.6,
                            },
                            rp_base,
                        );
                        if repeat_mode == MediaRepeatMode::Track {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: rx + 9.5,
                                        y: cy - 9.5,
                                    },
                                    radiusX: 5.5,
                                    radiusY: 5.5,
                                },
                                &accent_b,
                            );
                            draw_text(
                                "1",
                                &font_badge,
                                D2D_RECT_F {
                                    left: rx + 4.0,
                                    top: cy - 15.5,
                                    right: rx + 15.0,
                                    bottom: cy - 3.5,
                                },
                                &white_b,
                            );
                        } else if repeat_active {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: rx,
                                        y: cy + 12.5,
                                    },
                                    radiusX: 2.0,
                                    radiusY: 2.0,
                                },
                                &accent_b,
                            );
                        }
                    }

                    // Hairline divider + Per-App / Per-Stream Volume Slider row (isolated from Master Volume)
                    let vol_div_y = art_top + 156.0;
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: 16.0,
                            y: vol_div_y,
                        },
                        D2D_POINT_2F {
                            x: self.width - 16.0,
                            y: vol_div_y,
                        },
                        &sep_b,
                        1.0,
                        None,
                    );
                    let vol_bound = vol_app_key.is_some();
                    let target_caption = if vol_bound && !vol_app_label.is_empty() {
                        vol_app_label.as_str()
                    } else if self.lang == UiLang::Ru {
                        "Аудиопоток приложения неактивен"
                    } else if self.lang == UiLang::Uk {
                        "Аудіопотік програми неактивний"
                    } else {
                        "App audio stream inactive"
                    };
                    let cap_w: Vec<u16> = target_caption.encode_utf16().collect();
                    ctx.DrawText(
                        &cap_w,
                        &font_sm,
                        &D2D_RECT_F {
                            left: 16.0,
                            top: vol_div_y + 3.0,
                            right: self.width - 16.0,
                            bottom: vol_div_y + 18.0,
                        },
                        &sub_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );

                    let vol_cy = art_top + 190.0;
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
                    draw_glass_compact_slider(
                        &self.surface,
                        vol_vis_r,
                        if vol_bound { *vol_level } else { 0.0 },
                        !vol_bound || *vol_muted,
                        tokens,
                        vol_alpha,
                    );

                    let vol_pct = if vol_bound {
                        format!("{}%", (*vol_level * 100.0).round() as u32)
                    } else {
                        "—".to_string()
                    };
                    let vw: Vec<u16> = vol_pct.encode_utf16().collect();
                    let vtw = self.surface.measure_text_width(&vol_pct, &font_sm);
                    ctx.DrawText(
                        &vw,
                        &font_sm,
                        &D2D_RECT_F {
                            left: (self.width - 16.0 - vtw - 2.0).max(self.width - 50.0),
                            top: vol_cy - 9.0,
                            right: self.width - 16.0,
                            bottom: vol_cy + 9.0,
                        },
                        if !vol_bound || *vol_muted {
                            &sub_b
                        } else {
                            &text_b
                        },
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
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
                                        radiusX: 8.0,
                                        radiusY: 8.0,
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
                                        radiusX: 8.5,
                                        radiusY: 8.5,
                                    },
                                    &accent_b,
                                );
                                draw_text("●", &font_badge, dest, &white_b);
                            }
                        }
                    }

                    // Only shown if the user explicitly tucked a window via Dock's "Hide Window" menu
                    if !hidden_apps.is_empty() {
                        let mut y = tray_grid_bottom_y(*cols, icons.len()) + 4.0;
                        draw_sep(y);
                        y += 6.0;
                        let hdr = match self.lang {
                            UiLang::Ru => format!("Скрытые окна ({})", hidden_apps.len()),
                            UiLang::Uk => format!("Приховані вікна ({})", hidden_apps.len()),
                            _ => format!("Hidden Windows ({})", hidden_apps.len()),
                        };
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
                                radiusX: 6.0,
                                radiusY: 6.0,
                            },
                            &idle_b,
                        );
                        draw_text(self.lang.t("common.all"), &font_badge, all_btn_r, &text_b);
                        y += 22.0;
                        for (i, app) in hidden_apps.iter().take(5).enumerate() {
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
                                        radiusX: 7.0,
                                        radiusY: 7.0,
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
                            if let Some(Some(bmp)) = self.app_icons.get(&app.exe_path) {
                                let src = D2D_RECT_F {
                                    left: 0.0,
                                    top: 0.0,
                                    right: bmp.width as f32,
                                    bottom: bmp.height as f32,
                                };
                                ctx.DrawBitmap(
                                    &bmp.bitmap,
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
                        self.lang.t("cc.network")
                    } else {
                        "Wi-Fi"
                    };
                    draw_text(
                        title_lbl,
                        &font_hdr,
                        D2D_RECT_F {
                            left: hdr_left,
                            top: 10.0,
                            right: self.width - 66.0,
                            bottom: 36.0,
                        },
                        &text_b,
                    );

                    if status.has_wifi_adapter {
                        let sw = D2D_RECT_F {
                            left: self.width - 56.0,
                            top: 12.0,
                            right: self.width - 14.0,
                            bottom: 34.0,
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
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: knob_x, y: 23.0 },
                                radiusX: 8.5,
                                radiusY: 8.5,
                            },
                            &white_b,
                        );
                    }

                    draw_sep(44.0);

                    // 1. Dedicated Ethernet card (only when Ethernet is active, completely separate from Wi-Fi!)
                    if let Some(ey) = wl.eth_y {
                        draw_text(
                            self.lang.t("wifi.ethernet"),
                            &font_sm,
                            D2D_RECT_F {
                                left: 16.0,
                                top: ey,
                                right: self.width - 16.0,
                                bottom: ey + 16.0,
                            },
                            &sub_b,
                        );
                        let eth_card = D2D_RECT_F {
                            left: 8.0,
                            top: ey + 17.0,
                            right: self.width - 8.0,
                            bottom: ey + 55.0,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: eth_card,
                                radiusX: tokens.radius_row,
                                radiusY: tokens.radius_row,
                            },
                            &hover_b,
                        );
                        let ecx = 29.0_f32;
                        let ecy = ey + 36.0_f32;
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: ecx, y: ecy },
                                radiusX: 12.0,
                                radiusY: 12.0,
                            },
                            &success_b,
                        );
                        let _ = draw_vec_ethernet(&self.surface, ecx, ecy, 13.0, vec_white);
                        let eth_title = if !status.ethernet_name.is_empty() {
                            status.ethernet_name.as_str()
                        } else {
                            self.lang.t("wifi.ethernet")
                        };
                        let conn_badge = self.lang.t("wifi.connected");
                        let badge_w =
                            self.surface.measure_text_width(conn_badge, &font_badge) + 12.0;
                        draw_text(
                            eth_title,
                            &font_reg,
                            D2D_RECT_F {
                                left: 48.0,
                                top: ey + 18.0,
                                right: self.width - 20.0 - badge_w,
                                bottom: ey + 37.0,
                            },
                            &text_b,
                        );
                        let sub_eth = match (
                            status.ethernet_ipv4.is_empty(),
                            status.ethernet_speed_mbps > 0,
                        ) {
                            (false, true) => format!(
                                "{}  •  {} Mbps",
                                status.ethernet_ipv4, status.ethernet_speed_mbps
                            ),
                            (false, false) => status.ethernet_ipv4.clone(),
                            (true, true) => format!("{} Mbps", status.ethernet_speed_mbps),
                            (true, false) => "LAN".to_string(),
                        };
                        draw_text(
                            &sub_eth,
                            &font_sm,
                            D2D_RECT_F {
                                left: 48.0,
                                top: ey + 36.0,
                                right: self.width - 20.0 - badge_w,
                                bottom: ey + 53.0,
                            },
                            &sub_b,
                        );
                        let badge_r = D2D_RECT_F {
                            left: self.width - 14.0 - badge_w,
                            top: ey + 26.0,
                            right: self.width - 14.0,
                            bottom: ey + 45.0,
                        };
                        if let Ok(sb) = self
                            .surface
                            .get_or_create_brush(color_with_alpha(tokens.success, 0.22 * a))
                        {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: badge_r,
                                    radiusX: 6.0,
                                    radiusY: 6.0,
                                },
                                &sb,
                            );
                        }
                        draw_text(conn_badge, &font_badge, badge_r, &success_b);
                        draw_sep(ey + 60.0);
                    }

                    // 2. Active Wi-Fi connection card (only when actually connected to a Wi-Fi SSID)
                    if let Some(wy) = wl.wifi_conn_y {
                        draw_text(
                            self.lang.t("wifi.preferred"),
                            &font_sm,
                            D2D_RECT_F {
                                left: 16.0,
                                top: wy,
                                right: self.width - 16.0,
                                bottom: wy + 16.0,
                            },
                            &sub_b,
                        );
                        let row_r = D2D_RECT_F {
                            left: 8.0,
                            top: wy + 17.0,
                            right: self.width - 8.0,
                            bottom: wy + 51.0,
                        };
                        if self.hover_row == Some(901) {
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
                        let cy = wy + 34.0_f32;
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
                        let ssid_right = if self.hover_row == Some(901) {
                            self.width - 144.0
                        } else {
                            self.width - 52.0
                        };
                        draw_text(
                            &status.ssid,
                            &font_reg,
                            D2D_RECT_F {
                                left: 49.0,
                                top: wy + 18.0,
                                right: ssid_right,
                                bottom: wy + 49.0,
                            },
                            &text_b,
                        );

                        if self.hover_row == Some(901) {
                            let forg_r = D2D_RECT_F {
                                left: self.width - 140.0,
                                top: wy + 24.0,
                                right: self.width - 88.0,
                                bottom: wy + 44.0,
                            };
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: forg_r,
                                    radiusX: 6.0,
                                    radiusY: 6.0,
                                },
                                &idle_b,
                            );
                            draw_text(self.lang.t("wifi.forget"), &font_badge, forg_r, &text_b);

                            let disc_r = D2D_RECT_F {
                                left: self.width - 84.0,
                                top: wy + 24.0,
                                right: self.width - 14.0,
                                bottom: wy + 44.0,
                            };
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: disc_r,
                                    radiusX: 6.0,
                                    radiusY: 6.0,
                                },
                                &idle_b,
                            );
                            draw_text(self.lang.t("bt.disconnect"), &font_badge, disc_r, &text_b);
                        } else {
                            let sig_txt = format!("{}%", status.signal_pct);
                            draw_text(
                                &sig_txt,
                                &font_badge,
                                D2D_RECT_F {
                                    left: self.width - 52.0,
                                    top: wy + 24.0,
                                    right: self.width - 14.0,
                                    bottom: wy + 44.0,
                                },
                                &sub_b,
                            );
                        }

                        let ip_str = if !status.wifi_ipv4.is_empty() {
                            status.wifi_ipv4.as_str()
                        } else {
                            status.ipv4.as_str()
                        };
                        let ip_txt = if let Some(ref c_ssid) = connecting_ssid {
                            c_ssid.as_str()
                        } else if !status_note.is_empty() {
                            status_note.as_str()
                        } else if !ip_str.is_empty() {
                            ip_str
                        } else {
                            "—"
                        };
                        draw_text(
                            ip_txt,
                            &font_sm,
                            D2D_RECT_F {
                                left: 16.0,
                                top: wy + 52.0,
                                right: self.width * 0.60,
                                bottom: wy + 70.0,
                            },
                            &sub_b,
                        );
                        if !status.link_speed.is_empty() && status_note.is_empty() {
                            let sp_w = self
                                .surface
                                .measure_text_width(&status.link_speed, &font_sm);
                            draw_text(
                                &status.link_speed,
                                &font_sm,
                                D2D_RECT_F {
                                    left: (self.width - 16.0 - sp_w - 2.0).max(self.width * 0.55),
                                    top: wy + 52.0,
                                    right: self.width - 14.0,
                                    bottom: wy + 70.0,
                                },
                                &sub_b,
                            );
                        }
                        let extra_line =
                            match (!status.radio_type.is_empty(), !status.bssid.is_empty()) {
                                (true, true) => {
                                    format!("{}  •  {}", status.radio_type, status.bssid)
                                }
                                (true, false) => status.radio_type.clone(),
                                (false, true) => status.bssid.clone(),
                                (false, false) => String::new(),
                            };
                        if !extra_line.is_empty() {
                            draw_text(
                                &extra_line,
                                &font_sm,
                                D2D_RECT_F {
                                    left: 16.0,
                                    top: wy + 70.0,
                                    right: self.width - 16.0,
                                    bottom: wy + 87.0,
                                },
                                &sub_b,
                            );
                        }
                        draw_sep(wy + wl.wifi_conn_h - 3.0);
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
                                radiusX: 6.0,
                                radiusY: 6.0,
                            },
                            &danger_b,
                        );
                        draw_text(err, &font_badge, er, &white_b);
                    }

                    if let (Some(py), Some((ref t_ssid, ref t_sec))) =
                        (wl.pwd_box_y, password_target)
                    {
                        let card = D2D_RECT_F {
                            left: 10.0,
                            top: py,
                            right: self.width - 10.0,
                            bottom: py + 90.0,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: card,
                                radiusX: 8.0,
                                radiusY: 8.0,
                            },
                            &hover_b,
                        );
                        let hdr = format!("{t_ssid} ({t_sec})");
                        draw_text(
                            &hdr,
                            &font_sm,
                            D2D_RECT_F {
                                left: 16.0,
                                top: py + 4.0,
                                right: self.width - 16.0,
                                bottom: py + 22.0,
                            },
                            &text_b,
                        );

                        let inp = D2D_RECT_F {
                            left: 16.0,
                            top: py + 24.0,
                            right: self.width - 72.0,
                            bottom: py + 50.0,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: inp,
                                radiusX: 6.0,
                                radiusY: 6.0,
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

                        let eye_r = D2D_RECT_F {
                            left: self.width - 68.0,
                            top: py + 24.0,
                            right: self.width - 16.0,
                            bottom: py + 50.0,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: eye_r,
                                radiusX: 6.0,
                                radiusY: 6.0,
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

                        let conn_r = D2D_RECT_F {
                            left: 16.0,
                            top: py + 56.0,
                            right: (self.width - 28.0) * 0.52,
                            bottom: py + 82.0,
                        };
                        let canc_r = D2D_RECT_F {
                            left: (self.width - 28.0) * 0.56,
                            top: py + 56.0,
                            right: self.width - 16.0,
                            bottom: py + 82.0,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: conn_r,
                                radiusX: 6.0,
                                radiusY: 6.0,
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
                                radiusX: 6.0,
                                radiusY: 6.0,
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
                        if status.radio_on {
                            let ref_r = D2D_RECT_F {
                                left: self.width - 38.0,
                                top: wl.other_hdr_y - 2.0,
                                right: self.width - 12.0,
                                bottom: wl.other_hdr_y + 22.0,
                            };
                            if self.hover_row == Some(902) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: ref_r,
                                        radiusX: 6.0,
                                        radiusY: 6.0,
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
                        } else if other_nets.is_empty() {
                            if !*scanning && !*loading {
                                let loc_r = D2D_RECT_F {
                                    left: 8.0,
                                    top: y,
                                    right: self.width - 8.0,
                                    bottom: y + 32.0,
                                };
                                if self.hover_row == Some(903) {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: loc_r,
                                            radiusX: tokens.radius_row,
                                            radiusY: tokens.radius_row,
                                        },
                                        &hover_b,
                                    );
                                }
                                let msg = match self.lang {
                                    UiLang::Uk => "Відкрити список мереж Windows…",
                                    UiLang::Ru => "Открыть список сетей Windows…",
                                    _ => "Browse nearby networks in Windows…",
                                };
                                draw_text(
                                    msg,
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
                            let max_vis = 5usize;
                            let start = (*net_scroll).min(other_nets.len().saturating_sub(1));
                            let end = (start + max_vis).min(other_nets.len());
                            for (slot, net) in other_nets[start..end].iter().enumerate() {
                                if self.hover_row == Some(slot) {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: 8.0,
                                                top: y,
                                                right: self.width - 8.0,
                                                bottom: y + 32.0,
                                            },
                                            radiusX: tokens.radius_row,
                                            radiusY: tokens.radius_row,
                                        },
                                        &hover_b,
                                    );
                                }
                                let cx = 29.0_f32;
                                let cy = y + 16.0_f32;
                                ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: cx, y: cy },
                                        radiusX: 12.0,
                                        radiusY: 12.0,
                                    },
                                    &idle_b,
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
                                        top: y + 2.0,
                                        right: self.width - 88.0,
                                        bottom: y + 30.0,
                                    },
                                    &text_b,
                                );
                                let sec_txt = if !net.secured {
                                    self.lang.t("wifi.open_network")
                                } else if !net.security_type.is_empty() {
                                    net.security_type.as_str()
                                } else {
                                    self.lang.t("wifi.secured")
                                };
                                draw_text(
                                    sec_txt,
                                    &font_badge,
                                    D2D_RECT_F {
                                        left: self.width - 86.0,
                                        top: y + 2.0,
                                        right: self.width - 36.0,
                                        bottom: y + 30.0,
                                    },
                                    &sub_b,
                                );
                                if net.secured {
                                    let _ = draw_vec_lock(
                                        &self.surface,
                                        self.width - 24.0,
                                        cy,
                                        12.5,
                                        sub_c,
                                    );
                                }
                                y += 34.0;
                            }
                        }
                    }

                    draw_sep(wl.footer_y - 3.0);
                    if self.hover_row == Some(900) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: 8.0,
                                    top: wl.footer_y,
                                    right: self.width - 8.0,
                                    bottom: wl.footer_y + 32.0,
                                },
                                radiusX: tokens.radius_row,
                                radiusY: tokens.radius_row,
                            },
                            &hover_b,
                        );
                    }
                    draw_text(
                        self.lang.t("ctx.network_settings"),
                        &font_reg,
                        D2D_RECT_F {
                            left: 16.0,
                            top: wl.footer_y + 1.0,
                            right: self.width - 32.0,
                            bottom: wl.footer_y + 31.0,
                        },
                        &text_b,
                    );
                    let _ = draw_vec_chevron_right(
                        &self.surface,
                        self.width - 20.0,
                        wl.footer_y + 16.0,
                        9.5,
                        sub_c,
                    );
                }

                FlyoutKind::Bluetooth {
                    available,
                    radio_on,
                    toggling,
                    loading,
                    spin_angle,
                    devices,
                    busy_addr,
                    status_note,
                } => {
                    draw_text(
                        "Bluetooth",
                        &font_hdr,
                        D2D_RECT_F {
                            left: hdr_left,
                            top: 12.0,
                            right: 165.0,
                            bottom: 38.0,
                        },
                        &text_b,
                    );
                    if *available && *radio_on {
                        let _ = draw_vec_refresh(
                            &self.surface,
                            self.width - 78.0,
                            24.0,
                            14.5,
                            sub_c,
                            if *toggling || *loading {
                                *spin_angle
                            } else {
                                0.0
                            },
                        );
                    }
                    let sw = D2D_RECT_F {
                        left: self.width - 60.0,
                        top: 13.0,
                        right: self.width - 16.0,
                        bottom: 35.0,
                    };
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: sw,
                            radiusX: 11.0,
                            radiusY: 11.0,
                        },
                        if *radio_on { &accent_b } else { &idle_b },
                    );
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: if *radio_on {
                                    sw.right - 11.0
                                } else {
                                    sw.left + 11.0
                                },
                                y: 24.0,
                            },
                            radiusX: 8.5,
                            radiusY: 8.5,
                        },
                        &white_b,
                    );
                    draw_sep(48.0);

                    if !*available || *loading || !*radio_on {
                        if self.hover_row == Some(0) {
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
                            if *radio_on { &accent_b } else { &idle_b },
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
                        if !status_note.is_empty() {
                            draw_text(
                                status_note,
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
                                self.lang.t("bt.no_devices"),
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
                            for (i, dev) in devices.iter().take(5).enumerate() {
                                let ry = 76.0 + i as f32 * 40.0;
                                let r = D2D_RECT_F {
                                    left: 8.0,
                                    top: ry,
                                    right: self.width - 8.0,
                                    bottom: ry + 36.0,
                                };
                                if self.hover_row == Some(i) {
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
                                ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F {
                                            x: 28.0,
                                            y: ry + 18.0,
                                        },
                                        radiusX: 12.0,
                                        radiusY: 12.0,
                                    },
                                    if is_conn { &accent_b } else { &idle_b },
                                );
                                draw_text(
                                    dev.device_type.short_tag(),
                                    &font_badge,
                                    D2D_RECT_F {
                                        left: 14.0,
                                        top: ry + 8.0,
                                        right: 42.0,
                                        bottom: ry + 28.0,
                                    },
                                    if is_conn || dark { &white_b } else { &text_b },
                                );
                                draw_text(
                                    &dev.name,
                                    &font_reg,
                                    D2D_RECT_F {
                                        left: 48.0,
                                        top: ry + 2.0,
                                        right: self.width - 96.0,
                                        bottom: ry + 20.0,
                                    },
                                    &text_b,
                                );
                                let state_txt = match dev.state {
                                    BtConnectionState::Connected => self.lang.t("bt.connected"),
                                    BtConnectionState::Paired => self.lang.t("bt.paired"),
                                    BtConnectionState::Disconnected => {
                                        self.lang.t("bt.disconnected")
                                    }
                                };
                                let sub_line = if let Some(bp) = dev.battery_pct {
                                    format!("{state_txt} • {} {bp}%", self.lang.t("bt.battery"))
                                } else {
                                    state_txt.to_string()
                                };
                                draw_text(
                                    &sub_line,
                                    &font_sm,
                                    D2D_RECT_F {
                                        left: 48.0,
                                        top: ry + 19.0,
                                        right: self.width - 96.0,
                                        bottom: ry + 34.0,
                                    },
                                    &sub_b,
                                );
                                let btn = D2D_RECT_F {
                                    left: self.width - 92.0,
                                    top: ry + 8.0,
                                    right: self.width - 14.0,
                                    bottom: ry + 28.0,
                                };
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: btn,
                                        radiusX: 6.0,
                                        radiusY: 6.0,
                                    },
                                    if is_conn { &idle_b } else { &accent_b },
                                );
                                let act_lbl = if *busy_addr == Some(dev.address) {
                                    "..."
                                } else if is_conn {
                                    self.lang.t("bt.disconnect")
                                } else {
                                    self.lang.t("bt.connect")
                                };
                                draw_text(
                                    act_lbl,
                                    &font_badge,
                                    btn,
                                    if is_conn { &text_b } else { &white_b },
                                );
                            }
                        }
                    }

                    draw_sep(self.height - 40.0);
                    if self.hover_row == Some(999) {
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
                        self.lang.t("ctx.bluetooth_settings"),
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
                        if *muted { &danger_b } else { &idle_b },
                    );
                    let mic_ic = if *muted || dark { vec_white } else { text_c };
                    let _ = draw_vec_mic(&self.surface, mcx, mcy, 13.5, mic_ic, *muted);

                    draw_glass_pill_slider(
                        &self.surface,
                        self.slider_rect(),
                        if *muted { 0.0 } else { *volume },
                        tokens,
                        a,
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
                        if self.hover_row == Some(i) {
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
                    if self.hover_row == Some(999) {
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
                    draw_text(
                        self.lang.t("cc.projection"),
                        &font_hdr,
                        D2D_RECT_F {
                            left: hdr_left,
                            top: 12.0,
                            right: self.width - 16.0,
                            bottom: 36.0,
                        },
                        &text_b,
                    );
                    draw_sep(42.0);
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
                        if self.hover_row == Some(idx) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: 8.0,
                                        top: ry - 1.0,
                                        right: self.width - 8.0,
                                        bottom: ry + 33.0,
                                    },
                                    radiusX: tokens.radius_row,
                                    radiusY: tokens.radius_row,
                                },
                                &hover_b,
                            );
                        }
                        let active = *current == topo;
                        let cy = ry + 16.0;
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: 30.0, y: cy },
                                radiusX: 13.0,
                                radiusY: 13.0,
                            },
                            if active { &accent_b } else { &idle_b },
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
                                right: self.width - 14.0,
                                bottom: ry + 30.0,
                            },
                            &text_b,
                        );
                    }
                }

                FlyoutKind::Display {
                    brightness,
                    ddc_available,
                    ddc_loading,
                    night_light,
                    hdr_supported,
                    hdr_enabled,
                    mode_info,
                    available_rates,
                    topology,
                } => {
                    let dl = compute_display_layout(*hdr_supported, available_rates.len());
                    draw_text(
                        self.lang.t("cc.display"),
                        &font_hdr,
                        D2D_RECT_F {
                            left: 16.0,
                            top: 12.0,
                            right: 120.0,
                            bottom: 36.0,
                        },
                        &text_b,
                    );
                    if mode_info.width > 0 {
                        let res_badge = format!(
                            "{}×{} · {} Hz",
                            mode_info.width, mode_info.height, mode_info.hz
                        );
                        let rw = self.surface.measure_text_width(&res_badge, &font_sm);
                        draw_text(
                            &res_badge,
                            &font_sm,
                            D2D_RECT_F {
                                left: (self.width - 16.0 - rw - 4.0).max(110.0),
                                top: 14.0,
                                right: self.width - 16.0,
                                bottom: 34.0,
                            },
                            &sub_b,
                        );
                    }
                    if *ddc_available {
                        draw_glass_pill_slider(
                            &self.surface,
                            self.slider_rect(),
                            *brightness,
                            tokens,
                            a,
                        );
                    } else {
                        let unavail_r = D2D_RECT_F {
                            left: 16.0,
                            top: 44.0,
                            right: self.width - 16.0,
                            bottom: 68.0,
                        };
                        let unavail_rr = D2D1_ROUNDED_RECT {
                            rect: unavail_r,
                            radiusX: 12.0,
                            radiusY: 12.0,
                        };
                        ctx.FillRoundedRectangle(&unavail_rr, &idle_b);
                        if let Ok(rb) = self
                            .surface
                            .get_or_create_brush(color_with_alpha(tokens.pill_glass_border, a))
                        {
                            ctx.DrawRoundedRectangle(&unavail_rr, &rb, 0.85, None);
                        }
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
                                    left: 26.0,
                                    top: 47.0,
                                    right: self.width - 24.0,
                                    bottom: 66.0,
                                },
                                &sec_b,
                            );
                        }
                    }
                    draw_sep(78.0);

                    // Toggle rows: Dark Mode, Night Light, and HDR (only when hdr_supported)
                    let mut toggle_rows: Vec<(usize, f32, bool, u8, &str, &str)> = vec![
                        (
                            0,
                            dl.rows_start_y,
                            dark,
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
                        if self.hover_row == Some(row_idx) {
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
                                radiusX: 12.5,
                                radiusY: 12.5,
                            },
                            if active { &accent_b } else { &idle_b },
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
                                draw_text(
                                    self.lang.t("cc.hdr"),
                                    &font_badge,
                                    D2D_RECT_F {
                                        left: 16.0,
                                        top: ry + 2.0,
                                        right: 44.0,
                                        bottom: ry + 28.0,
                                    },
                                    if active { &white_b } else { &text_b },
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

                    draw_sep(dl.sep_after_toggles_y);

                    // Dedicated Scale row (always rendered even if available_rates.len() <= 1)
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
                    draw_text(&scale_lbl, &font_badge, scale_pill, &text_b);

                    draw_sep(dl.sep_after_scale_y);

                    // Refresh Rate selector pills (ALL normalized rates, wrapped up to 4 per row)
                    if let Some(ry) = dl.rates_y {
                        draw_text(
                            self.lang.t("display.refresh_rate"),
                            &font_sm,
                            D2D_RECT_F {
                                left: 16.0,
                                top: ry - 2.0,
                                right: self.width - 16.0,
                                bottom: ry + 16.0,
                            },
                            &sub_b,
                        );
                        let cols = available_rates.len().clamp(1, 4);
                        let gap = 6.0_f32;
                        let pill_w = (self.width - 32.0 - gap * (cols - 1) as f32) / cols as f32;
                        for (ri, &hz) in available_rates.iter().enumerate() {
                            let row = ri / 4;
                            let col = ri % 4;
                            let pl = 16.0 + col as f32 * (pill_w + gap);
                            let pt = ry + 20.0 + row as f32 * 32.0;
                            let pr = D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: pl,
                                    top: pt,
                                    right: pl + pill_w,
                                    bottom: pt + 26.0,
                                },
                                radiusX: tokens.radius_pill,
                                radiusY: tokens.radius_pill,
                            };
                            let active_hz = hz == mode_info.hz;
                            ctx.FillRoundedRectangle(
                                &pr,
                                if active_hz {
                                    &accent_b
                                } else if self.hover_row == Some(10 + ri) {
                                    &hover_b
                                } else {
                                    &idle_b
                                },
                            );
                            let lbl = format!("{hz} Hz");
                            draw_text(
                                &lbl,
                                &font_badge,
                                pr.rect,
                                if active_hz { &white_b } else { &text_b },
                            );
                        }
                        if let Some(sep_y) = dl.sep_after_rates_y {
                            draw_sep(sep_y);
                        }
                    }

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

                    draw_sep(self.height - 40.0);
                    if self.hover_row == Some(999) {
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
                        self.lang.t("display.settings"),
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

                FlyoutKind::Battery {
                    details,
                    plans,
                    health_pct,
                    energy_saver,
                    awake,
                    loading,
                } => {
                    let bl = compute_battery_layout(details.present, plans.len());
                    let title = self.lang.t("mod.battery");
                    draw_text(
                        title,
                        &font_hdr,
                        D2D_RECT_F {
                            left: hdr_left,
                            top: 10.0,
                            right: self.width - 96.0,
                            bottom: 35.0,
                        },
                        &text_b,
                    );
                    let pct_lbl = if *loading {
                        "—".to_string()
                    } else if !details.present {
                        "AC".to_string()
                    } else {
                        format!("{}%", details.percent)
                    };
                    let pct_color = if *loading {
                        text_c
                    } else if details.is_charging || *energy_saver {
                        success_c
                    } else if details.present && details.percent <= 20 {
                        danger_c
                    } else {
                        text_c
                    };
                    let pct_w = self.surface.measure_text_width(&pct_lbl, &font_hdr);
                    if let Ok(pb) = self.surface.get_or_create_brush(pct_color) {
                        draw_text(
                            &pct_lbl,
                            &font_hdr,
                            D2D_RECT_F {
                                left: (self.width - 16.0 - pct_w - 4.0).max(self.width - 92.0),
                                top: 10.0,
                                right: self.width - 16.0,
                                bottom: 35.0,
                            },
                            &pb,
                        );
                    }
                    if details.present && !*loading {
                        let icon_x = (self.width - 16.0 - pct_w - 30.0).max(self.width - 120.0);
                        let _ = draw_vec_battery_status(
                            &self.surface,
                            icon_x,
                            22.5,
                            details.percent,
                            details.is_charging,
                            *energy_saver,
                            pct_color,
                        );
                    }

                    let status_line = if *loading {
                        self.lang.t("common.loading").to_string()
                    } else if !details.present {
                        self.lang.t("bat.plugged_in").to_string()
                    } else if details.is_charging && details.percent >= 100 {
                        self.lang.t("bat.fully_charged").to_string()
                    } else if details.is_charging {
                        self.lang.t("bat.charging").to_string()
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
                    let hp_badge = health_pct.map(|hp| {
                        self.lang
                            .t("bat.health_short")
                            .replace("{p}", &hp.to_string())
                    });
                    let hp_w = hp_badge
                        .as_ref()
                        .map(|s| self.surface.measure_text_width(s, &font_badge) + 12.0)
                        .unwrap_or(0.0);
                    draw_text(
                        &status_line,
                        &font_sm,
                        D2D_RECT_F {
                            left: 16.0,
                            top: 37.0,
                            right: if hp_w > 0.0 {
                                self.width - 22.0 - hp_w
                            } else {
                                self.width - 16.0
                            },
                            bottom: 54.0,
                        },
                        &sub_b,
                    );
                    if let Some(ref hp_str) = hp_badge {
                        let hr = D2D_RECT_F {
                            left: self.width - 16.0 - hp_w,
                            top: 36.0,
                            right: self.width - 16.0,
                            bottom: 53.0,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: hr,
                                radiusX: 5.5,
                                radiusY: 5.5,
                            },
                            &idle_b,
                        );
                        draw_text(hp_str, &font_badge, hr, &sub_b);
                    }

                    // Smooth battery charge level bar
                    if let Some(by) = bl.bar_y {
                        let bar_r = D2D_RECT_F {
                            left: 16.0,
                            top: by,
                            right: self.width - 16.0,
                            bottom: by + 7.5,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: bar_r,
                                radiusX: 3.75,
                                radiusY: 3.75,
                            },
                            &idle_b,
                        );
                        let frac = if *loading {
                            0.5
                        } else {
                            (details.percent as f32 / 100.0).clamp(0.04, 1.0)
                        };
                        let fill_w = (bar_r.right - bar_r.left) * frac;
                        let fill_col = if details.is_charging || *energy_saver {
                            success_c
                        } else if details.percent <= 15 {
                            danger_c
                        } else if details.percent <= 25 {
                            color_with_alpha(tokens.warning, a)
                        } else {
                            accent_c
                        };
                        if let Ok(fb) = self.surface.get_or_create_brush(fill_col) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        right: bar_r.left + fill_w,
                                        ..bar_r
                                    },
                                    radiusX: 3.75,
                                    radiusY: 3.75,
                                },
                                &fb,
                            );
                        }
                    }

                    draw_sep(bl.sep1_y);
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

                    if !plans.is_empty() {
                        for (row_idx, plan) in plans.iter().take(bl.visible_plans).enumerate() {
                            let ry = bl.plans_start_y + row_idx as f32 * bl.plan_row_h;
                            let row_r = D2D_RECT_F {
                                left: 8.0,
                                top: ry,
                                right: self.width - 8.0,
                                bottom: ry + 32.0,
                            };
                            if self.hover_row == Some(row_idx) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: row_r,
                                        radiusX: tokens.radius_row,
                                        radiusY: tokens.radius_row,
                                    },
                                    &hover_b,
                                );
                            } else if plan.is_active {
                                let tint = color_with_alpha(
                                    tokens.accent,
                                    if dark { 0.14 * a } else { 0.10 * a },
                                );
                                if let Ok(tb) = self.surface.get_or_create_brush(tint) {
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
                                if plan.is_active { &accent_b } else { &idle_b },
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
                    } else {
                        let modes = [
                            (
                                0usize,
                                PowerMode::PowerSaver,
                                self.lang.t("bat.power_saver"),
                            ),
                            (1usize, PowerMode::Balanced, self.lang.t("perf.balanced")),
                            (
                                2usize,
                                PowerMode::HighPerformance,
                                self.lang.t("bat.best_perf"),
                            ),
                        ];
                        for (row_idx, mode, label) in modes {
                            let ry = bl.plans_start_y + row_idx as f32 * bl.plan_row_h;
                            let active = details.power_mode == mode;
                            let row_r = D2D_RECT_F {
                                left: 8.0,
                                top: ry,
                                right: self.width - 8.0,
                                bottom: ry + 32.0,
                            };
                            if self.hover_row == Some(row_idx) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: row_r,
                                        radiusX: tokens.radius_row,
                                        radiusY: tokens.radius_row,
                                    },
                                    &hover_b,
                                );
                            } else if active {
                                let tint = color_with_alpha(
                                    tokens.accent,
                                    if dark { 0.14 * a } else { 0.10 * a },
                                );
                                if let Ok(tb) = self.surface.get_or_create_brush(tint) {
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
                                if active { &accent_b } else { &idle_b },
                            );
                            let ic = if active { vec_white } else { vec_idle };
                            match mode {
                                PowerMode::PowerSaver => {
                                    let _ = draw_vec_leaf(&self.surface, 29.0, cy, 13.5, ic);
                                }
                                PowerMode::Balanced => {
                                    let _ = draw_vec_balance(&self.surface, 29.0, cy, 13.5, ic);
                                }
                                PowerMode::HighPerformance => {
                                    let _ = draw_vec_bolt(&self.surface, 29.0, cy, 13.5, ic);
                                }
                            }
                            draw_text(
                                label,
                                &font_reg,
                                D2D_RECT_F {
                                    left: 48.0,
                                    top: ry + 1.0,
                                    right: self.width - 36.0,
                                    bottom: ry + 31.0,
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

                    draw_sep(bl.sep2_y);

                    // Toggle rows: Energy Saver & Keep Awake with sleek pill switches
                    let draw_bat_switch_row =
                        |ry: f32, hov_id: usize, active: bool, is_leaf: bool, label: &str| {
                            let row_r = D2D_RECT_F {
                                left: 8.0,
                                top: ry,
                                right: self.width - 8.0,
                                bottom: ry + 34.0,
                            };
                            if self.hover_row == Some(hov_id) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: row_r,
                                        radiusX: tokens.radius_row,
                                        radiusY: tokens.radius_row,
                                    },
                                    &hover_b,
                                );
                            }
                            let cy = ry + 17.0;
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: 29.0, y: cy },
                                    radiusX: 11.5,
                                    radiusY: 11.5,
                                },
                                if active { &accent_b } else { &idle_b },
                            );
                            let ic = if active { vec_white } else { vec_idle };
                            if is_leaf {
                                let _ = draw_vec_leaf(&self.surface, 29.0, cy, 13.5, ic);
                            } else {
                                let _ = draw_vec_coffee(&self.surface, 29.0, cy, 13.5, ic);
                            }
                            draw_text(
                                label,
                                &font_reg,
                                D2D_RECT_F {
                                    left: 48.0,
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
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: sw,
                                    radiusX: 9.0,
                                    radiusY: 9.0,
                                },
                                if active { &accent_b } else { &idle_b },
                            );
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: if active {
                                            sw.right - 9.0
                                        } else {
                                            sw.left + 9.0
                                        },
                                        y: cy,
                                    },
                                    radiusX: 6.8,
                                    radiusY: 6.8,
                                },
                                &white_b,
                            );
                        };

                    draw_bat_switch_row(
                        bl.saver_y,
                        10,
                        *energy_saver,
                        true,
                        self.lang.t("bat.energy_saver"),
                    );
                    draw_bat_switch_row(
                        bl.awake_y,
                        11,
                        *awake,
                        false,
                        self.lang.t("bat.keep_awake_label"),
                    );

                    draw_sep(bl.sep3_y);

                    let draw_bat_link_row =
                        |ry: f32, hov_id: usize, label: &str, with_gear: bool| {
                            let row_h = if with_gear { 32.0 } else { 30.0 };
                            if self.hover_row == Some(hov_id) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: D2D_RECT_F {
                                            left: 8.0,
                                            top: ry,
                                            right: self.width - 8.0,
                                            bottom: ry + row_h,
                                        },
                                        radiusX: tokens.radius_row,
                                        radiusY: tokens.radius_row,
                                    },
                                    &hover_b,
                                );
                            }
                            if with_gear {
                                let _ = draw_vec_gear(
                                    &self.surface,
                                    26.0,
                                    ry + row_h * 0.5,
                                    14.0,
                                    sub_c,
                                );
                            }
                            draw_text(
                                label,
                                &font_reg,
                                D2D_RECT_F {
                                    left: if with_gear { 44.0 } else { 16.0 },
                                    top: ry + 1.0,
                                    right: self.width - 32.0,
                                    bottom: ry + row_h - 1.0,
                                },
                                &text_b,
                            );
                            let _ = draw_vec_chevron_right(
                                &self.surface,
                                self.width - 20.0,
                                ry + row_h * 0.5,
                                9.5,
                                sub_c,
                            );
                        };

                    if let Some(ry) = bl.report_y {
                        draw_bat_link_row(ry, 12, self.lang.t("bat.health_report_dots"), false);
                    }
                    draw_bat_link_row(
                        bl.win_settings_y,
                        13,
                        self.lang.t("bat.win_battery_settings"),
                        false,
                    );
                    draw_bat_link_row(
                        bl.control_panel_y,
                        14,
                        self.lang.t("bat.control_panel_power"),
                        false,
                    );
                    draw_bat_link_row(bl.footer_y, 15, self.lang.t("bat.settings_dots"), true);
                }

                FlyoutKind::Calendar {
                    today_year,
                    today_month,
                    today_day,
                    today_weekday: _,
                    view_year,
                    view_month,
                    selected_date,
                    notifications_available: _,
                } => {
                    let header = format!(
                        "{} {}",
                        localized_month_name(*view_month as u16, self.lang),
                        view_year
                    );
                    draw_text(
                        &header,
                        &font_hdr,
                        D2D_RECT_F {
                            left: 16.0,
                            top: 14.0,
                            right: self.width - 128.0,
                            bottom: 40.0,
                        },
                        &text_b,
                    );
                    let today_btn = D2D_RECT_F {
                        left: self.width - 124.0,
                        top: 14.0,
                        right: self.width - 72.0,
                        bottom: 38.0,
                    };
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: today_btn,
                            radiusX: tokens.radius_pill,
                            radiusY: tokens.radius_pill,
                        },
                        if self.hover_row == Some(102) {
                            &hover_b
                        } else {
                            &idle_b
                        },
                    );
                    draw_text(self.lang.t("cal.today"), &font_badge, today_btn, &text_b);

                    let prev_r = D2D_RECT_F {
                        left: self.width - 68.0,
                        top: 12.0,
                        right: self.width - 42.0,
                        bottom: 40.0,
                    };
                    let next_r = D2D_RECT_F {
                        left: self.width - 40.0,
                        top: 12.0,
                        right: self.width - 14.0,
                        bottom: 40.0,
                    };
                    if self.hover_row == Some(100) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: prev_r,
                                radiusX: tokens.radius_pill,
                                radiusY: tokens.radius_pill,
                            },
                            &hover_b,
                        );
                    }
                    if self.hover_row == Some(101) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: next_r,
                                radiusX: tokens.radius_pill,
                                radiusY: tokens.radius_pill,
                            },
                            &hover_b,
                        );
                    }
                    draw_text("‹", &font_ctr_bold, prev_r, &text_b);
                    draw_text("›", &font_ctr_bold, next_r, &text_b);

                    let cols: [&str; 7] = match self.lang {
                        UiLang::Ru => ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"],
                        UiLang::Uk => ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Нд"],
                        _ => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
                    };
                    let cell_w = (self.width - 24.0) / 7.0;
                    for (i, name) in cols.iter().enumerate() {
                        let lx = 12.0 + i as f32 * cell_w;
                        draw_text(
                            name,
                            &font_ctr_bold,
                            D2D_RECT_F {
                                left: lx,
                                top: 48.0,
                                right: lx + cell_w,
                                bottom: 72.0,
                            },
                            &sub_b,
                        );
                    }

                    let (first_col, days) = calendar_month_layout(*view_year, *view_month);
                    let cell_h = 30.0_f32;
                    for d in 1..=days {
                        let idx = first_col + (d - 1);
                        let col = idx % 7;
                        let row = idx / 7;
                        let lx = 12.0 + col as f32 * cell_w;
                        let ty = 78.0 + row as f32 * cell_h;
                        let is_today = *view_year == *today_year
                            && *view_month == *today_month
                            && d == *today_day;
                        let is_selected = *selected_date == Some((*view_year, *view_month, d));

                        if is_today {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: lx + cell_w * 0.5,
                                        y: ty + cell_h * 0.5,
                                    },
                                    radiusX: 13.5,
                                    radiusY: 13.5,
                                },
                                &accent_b,
                            );
                        } else if is_selected {
                            let mut sel_c = tokens.accent;
                            sel_c.a = 0.22 * a;
                            if let Ok(sb) = self.surface.get_or_create_brush(sel_c) {
                                ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F {
                                            x: lx + cell_w * 0.5,
                                            y: ty + cell_h * 0.5,
                                        },
                                        radiusX: 13.5,
                                        radiusY: 13.5,
                                    },
                                    &sb,
                                );
                            }
                            ctx.DrawEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: lx + cell_w * 0.5,
                                        y: ty + cell_h * 0.5,
                                    },
                                    radiusX: 13.5,
                                    radiusY: 13.5,
                                },
                                &accent_b,
                                1.3,
                                None,
                            );
                        } else if self.hover_row == Some(d as usize) {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: lx + cell_w * 0.5,
                                        y: ty + cell_h * 0.5,
                                    },
                                    radiusX: 13.5,
                                    radiusY: 13.5,
                                },
                                &hover_b,
                            );
                        }
                        let ds = d.to_string();
                        draw_text(
                            &ds,
                            if is_today || is_selected {
                                &font_ctr_bold
                            } else {
                                &font_ctr
                            },
                            D2D_RECT_F {
                                left: lx,
                                top: ty,
                                right: lx + cell_w,
                                bottom: ty + cell_h,
                            },
                            if is_today { &white_b } else { &text_b },
                        );
                    }

                    // Notifications honest fallback footer
                    draw_sep(self.height - 88.0);
                    draw_text(
                        self.lang.t("cal.notifications_title"),
                        &font_sm,
                        D2D_RECT_F {
                            left: 16.0,
                            top: self.height - 82.0,
                            right: self.width - 16.0,
                            bottom: self.height - 64.0,
                        },
                        &text_b,
                    );
                    draw_text(
                        self.lang.t("cal.notifications_win_managed"),
                        &font_sm,
                        D2D_RECT_F {
                            left: 16.0,
                            top: self.height - 62.0,
                            right: self.width - 16.0,
                            bottom: self.height - 44.0,
                        },
                        &sub_b,
                    );
                    if self.hover_row == Some(200) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: 8.0,
                                    top: self.height - 39.0,
                                    right: self.width - 8.0,
                                    bottom: self.height - 8.0,
                                },
                                radiusX: tokens.radius_row,
                                radiusY: tokens.radius_row,
                            },
                            &hover_b,
                        );
                    }
                    draw_text(
                        self.lang.t("cal.open_notifications"),
                        &font_reg,
                        D2D_RECT_F {
                            left: 16.0,
                            top: self.height - 37.0,
                            right: self.width - 16.0,
                            bottom: self.height - 9.0,
                        },
                        &accent_b,
                    );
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
    }

    fn handle_click(&mut self, x: f32, y: f32) {
        if self.show_back
            && matches!(
                self.kind,
                FlyoutKind::Sound { .. }
                    | FlyoutKind::Wifi { .. }
                    | FlyoutKind::Bluetooth { .. }
                    | FlyoutKind::Battery { .. }
                    | FlyoutKind::Projection { .. }
            )
            && rect_hit(self.back_btn_rect(), x, y)
        {
            self.outcome = FlyoutOutcome::BackToControlCenter;
            self.request_close();
            return;
        }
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
                // 1. Master Mute toggle button
                if rect_hit(sl.mute_btn, x, y) {
                    toggle_master_mute();
                    let (v, m) = get_master_volume().unwrap_or((*volume, !*muted));
                    *volume = v;
                    *muted = m;
                    self.render();
                    return;
                }
                // 2. Footer Audio Settings button
                if y >= self.height - 40.0 {
                    WinXAction::SoundSettings.execute();
                    self.closed = true;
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
                                let def_prefix = if cur.is_none() { "✓ " } else { "   " };
                                entries.push(PopoverEntry::Item {
                                    id: 0,
                                    label: format!("{def_prefix}{sys_default_lbl}"),
                                    danger: false,
                                });
                                entry_device_ids.push(String::new());
                                entries.push(PopoverEntry::Separator);
                                entry_device_ids.push(String::new());
                                for dev in devices.iter() {
                                    let is_cur = cur
                                        .map(|id| id.eq_ignore_ascii_case(&dev.id))
                                        .unwrap_or(false);
                                    let prefix = if is_cur { "✓ " } else { "   " };
                                    let entry_id = entry_device_ids.len();
                                    entries.push(PopoverEntry::Item {
                                        id: entry_id,
                                        label: format!("{prefix}{}", dev.name),
                                        danger: false,
                                    });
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
                        std::thread::spawn(move || {
                            let _com = ComApartmentGuard::init_mta();
                            if set_default_audio_output_device(&dev_id) {
                                let snap = load_sound_snapshot(&off_lbl);
                                if let Ok(mut g) = SOUND_CACHED_SNAP.lock() {
                                    *g = Some(snap.clone());
                                }
                                push_async_update(
                                    hwnd_raw,
                                    FlyoutAsyncUpdate::Sound {
                                        open_settings: false,
                                        snap: Some(snap),
                                    },
                                );
                            } else {
                                push_async_update(
                                    hwnd_raw,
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
                        std::thread::spawn(move || {
                            let _com = ComApartmentGuard::init_mta();
                            if set_default_audio_input_device(&dev_id) {
                                let snap = load_sound_snapshot(&off_lbl);
                                if let Ok(mut g) = SOUND_CACHED_SNAP.lock() {
                                    *g = Some(snap.clone());
                                }
                                push_async_update(
                                    hwnd_raw,
                                    FlyoutAsyncUpdate::Sound {
                                        open_settings: false,
                                        snap: Some(snap),
                                    },
                                );
                            } else {
                                push_async_update(
                                    hwnd_raw,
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
                            std::thread::spawn(move || {
                                let _com = ComApartmentGuard::init_mta();
                                if set_spatial_audio_format(&target_id) {
                                    let snap = load_sound_snapshot(&off_lbl);
                                    if let Ok(mut g) = SOUND_CACHED_SNAP.lock() {
                                        *g = Some(snap.clone());
                                    }
                                    push_async_update(
                                        hwnd_raw,
                                        FlyoutAsyncUpdate::Sound {
                                            open_settings: false,
                                            snap: Some(snap),
                                        },
                                    );
                                } else {
                                    push_async_update(
                                        hwnd_raw,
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
                ..
            } => {
                let has_multi = sessions.len() > 1;
                let top_off = if has_multi { 34.0_f32 } else { 0.0_f32 };

                if has_multi && (8.0..=34.0).contains(&y) {
                    let need_nav = sessions.len() > 3;
                    let vis_count = sessions.len().min(3);
                    let max_scroll = sessions.len().saturating_sub(vis_count);
                    let scroll_off = (*source_scroll).min(max_scroll);
                    let left_x = if need_nav { 38.0_f32 } else { 14.0_f32 };
                    let right_x = if need_nav {
                        self.width - 74.0
                    } else {
                        self.width - 14.0
                    };
                    let avail_w = (right_x - left_x).max(60.0);
                    let chip_w = (avail_w - (vis_count - 1) as f32 * 5.0) / vis_count as f32;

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
                        let cx0 = left_x + slot as f32 * (chip_w + 5.0);
                        if x >= cx0 && x <= cx0 + chip_w {
                            let idx = scroll_off + slot;
                            if let Some(s) = sessions.get(idx) {
                                *selected = idx;
                                *live_pos_secs = s.info.position_secs as f32;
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
                                self.render();
                            }
                            return;
                        }
                    }
                }

                let sel_idx = (*selected).min(sessions.len().saturating_sub(1));
                let art_top = 16.0 + top_off;

                // Click Source App pill, Artwork, or Track Title -> switch straight to that exact window!
                if y >= art_top && y <= art_top + 78.0 && x >= 14.0 && x <= self.width - 14.0 {
                    if let Some(sess) = sessions.get(sel_idx) {
                        let src = sess.info.source_app.clone();
                        let title = sess.info.title.clone();
                        self.closed = true;
                        let _ = focus_media_source_window(&src, &title);
                    }
                    return;
                }

                // Per-app / per-stream volume mute toggle button (never mutes Master System Volume)
                let vol_cy = art_top + 190.0;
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
                let cy = art_top + 132.0;
                let cx = self.width * 0.5;
                if (y - cy).abs() <= 24.0 {
                    let (src_app, shuffle_sup, repeat_sup) = sessions
                        .get(sel_idx)
                        .map(|s| {
                            (
                                s.info.source_app.clone(),
                                s.info.shuffle_supported,
                                s.info.repeat_supported,
                            )
                        })
                        .unwrap_or_default();
                    if shuffle_sup && (x - (cx - 106.0)).abs() <= 16.0 {
                        control_media_session_async(&src_app, MediaControlCmd::ToggleShuffle);
                        if let Some(s) = sessions.get_mut(sel_idx) {
                            s.info.is_shuffle = !s.info.is_shuffle;
                        }
                        self.render();
                    } else if (x - (cx - 54.0)).abs() <= 19.0 {
                        control_media_session_async(&src_app, MediaControlCmd::Previous);
                        *live_pos_secs = 0.0;
                        *last_tick = Instant::now();
                        spawn_media_flyout_poll(self.hwnd);
                        self.render();
                    } else if (x - cx).abs() <= 23.0 {
                        control_media_session_async(&src_app, MediaControlCmd::TogglePlayPause);
                        if let Some(s) = sessions.get_mut(sel_idx) {
                            s.info.is_playing = !s.info.is_playing;
                        }
                        *last_tick = Instant::now();
                        self.render();
                    } else if (x - (cx + 54.0)).abs() <= 19.0 {
                        control_media_session_async(&src_app, MediaControlCmd::Next);
                        *live_pos_secs = 0.0;
                        *last_tick = Instant::now();
                        spawn_media_flyout_poll(self.hwnd);
                        self.render();
                    } else if repeat_sup && (x - (cx + 106.0)).abs() <= 16.0 {
                        control_media_session_async(&src_app, MediaControlCmd::CycleRepeat);
                        if let Some(s) = sessions.get_mut(sel_idx) {
                            s.info.repeat_mode = match s.info.repeat_mode {
                                MediaRepeatMode::None => MediaRepeatMode::List,
                                MediaRepeatMode::List => MediaRepeatMode::Track,
                                MediaRepeatMode::Track => MediaRepeatMode::None,
                            };
                        }
                        self.render();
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
                    let hidden_vis = hidden_apps.len().min(5);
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
                if status.has_wifi_adapter && (8.0..=40.0).contains(&y) && x >= self.width - 62.0 {
                    let next_on = !status.radio_on;
                    status.radio_on = next_on;
                    if !next_on {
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
                        *scanning = true;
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
                    std::thread::spawn(move || {
                        let ok = set_wifi_radio_enabled(next_on);
                        let fresh = if ok && next_on {
                            scan_wifi_and_wait(3200)
                        } else {
                            get_wifi_status()
                        };
                        if ok {
                            if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
                                *g = Some(fresh.clone());
                            }
                        }
                        push_async_update(
                            hwnd_raw,
                            FlyoutAsyncUpdate::Wifi {
                                open_settings: !ok,
                                status: fresh,
                            },
                        );
                    });
                    return;
                }
                if y >= wl.footer_y {
                    WinXAction::WifiSettings.execute();
                    self.closed = true;
                    return;
                }
                if let Some(wy) = wl.wifi_conn_y {
                    if status.connected
                        && !status.ssid.is_empty()
                        && y >= wy + 17.0
                        && y <= wy + 51.0
                    {
                        let cur_ssid = status.ssid.clone();
                        let is_forget = x >= self.width - 142.0 && x < self.width - 86.0;
                        *scanning = true;
                        *spin_angle = 0.0;
                        self.animating = true;
                        status_note.clear();
                        *error_msg = None;
                        self.render();
                        let hwnd_raw = self.hwnd.0 as isize;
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
                            push_async_update(
                                hwnd_raw,
                                FlyoutAsyncUpdate::Wifi {
                                    open_settings: false,
                                    status: fresh,
                                },
                            );
                        });
                        return;
                    }
                }
                if let Some(py) = wl.pwd_box_y {
                    if y >= py && y <= py + 90.0 {
                        if y >= py + 24.0 && y <= py + 50.0 && x >= self.width - 68.0 {
                            *password_masked = !*password_masked;
                            self.render();
                            return;
                        }
                        if y >= py + 56.0 && y <= py + 84.0 {
                            if x < (self.width - 28.0) * 0.54 {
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
                                            push_async_update(
                                                hwnd_raw,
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
                    && y >= wl.other_hdr_y - 4.0
                    && y <= wl.other_hdr_y + 24.0
                {
                    if !*scanning {
                        *scanning = true;
                        *spin_angle = 0.0;
                        self.animating = true;
                        spawn_wifi_refresh(self.hwnd);
                        self.render();
                    }
                    return;
                }
                let other_nets: Vec<WifiNetwork> =
                    wifi_other_networks(status).into_iter().cloned().collect();
                if wl.show_other_section
                    && status.radio_on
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
                    && y < wl.footer_y - 4.0
                    && !other_nets.is_empty()
                {
                    let slot = ((y - wl.other_list_y) / 34.0) as usize;
                    let idx = *net_scroll + slot;
                    if slot < 5 && idx < other_nets.len() {
                        let net = other_nets[idx].clone();
                        let ssid = net.ssid.clone();
                        let saved = net.saved;
                        if saved || !net.secured {
                            *password_target = None;
                            zeroize_string(password_buf);
                            *error_msg = None;
                            *status_note = match self.lang {
                                UiLang::Ru => format!("Подключение к {}…", net.ssid),
                                UiLang::Uk => format!("Підключення до {}…", net.ssid),
                                _ => format!("Connecting to {}…", net.ssid),
                            };
                            *scanning = true;
                            *spin_angle = 0.0;
                            self.animating = true;
                            let next_wl = compute_wifi_layout_ex(status, false, false);
                            self.resize_height_dip(next_wl.total_h);
                            self.render();
                            let hwnd_raw = self.hwnd.0 as isize;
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
                                push_async_update(
                                    hwnd_raw,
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
                spin_angle,
                devices,
                busy_addr,
                status_note,
            } => {
                if y >= self.height - 40.0 {
                    WinXAction::BluetoothSettings.execute();
                    self.closed = true;
                } else if *available
                    && *radio_on
                    && (8.0..=40.0).contains(&y)
                    && x >= self.width - 92.0
                    && x < self.width - 62.0
                {
                    if !*loading && !*toggling {
                        *loading = true;
                        *spin_angle = 0.0;
                        status_note.clear();
                        self.animating = true;
                        spawn_bt_refresh(self.hwnd, true);
                        self.render();
                    }
                } else if (8.0..=40.0).contains(&y) && x >= self.width - 62.0 {
                    if *available && !*toggling && !*loading {
                        *toggling = true;
                        *spin_angle = 0.0;
                        status_note.clear();
                        self.animating = true;
                        spawn_bt_toggle(self.hwnd, !*radio_on);
                        self.render();
                    } else if !*available && !*loading {
                        WinXAction::BluetoothSettings.execute();
                        self.closed = true;
                    }
                } else if *available
                    && *radio_on
                    && !devices.is_empty()
                    && y >= 74.0
                    && y < self.height - 42.0
                {
                    let slot = ((y - 74.0) / 40.0) as usize;
                    if slot < 5 {
                        if let Some(dev) = devices.get(slot).cloned() {
                            if busy_addr.is_none() {
                                let connect_target = dev.state != BtConnectionState::Connected;
                                *busy_addr = Some(dev.address);
                                status_note.clear();
                                self.render();
                                let hwnd_raw = self.hwnd.0 as isize;
                                let addr = dev.address;
                                std::thread::spawn(move || {
                                    let ok = request_bluetooth_device_connect(addr, connect_target);
                                    let fresh = list_bluetooth_devices(false);
                                    push_async_update(
                                        hwnd_raw,
                                        FlyoutAsyncUpdate::BtConnectResult { ok, devices: fresh },
                                    );
                                });
                            }
                        }
                    }
                } else if !*available && y >= 52.0 && y < self.height - 42.0 {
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
                        std::thread::spawn(move || {
                            let _com = ComApartmentGuard::init_mta();
                            if set_default_audio_input_device(&id) {
                                let (v, m) = get_master_mic_volume().unwrap_or((1.0, false));
                                let devs = list_audio_input_devices();
                                if let Ok(mut g) = MIC_CACHED_SNAP.lock() {
                                    *g = Some((v, m, devs.clone()));
                                }
                                push_async_update(
                                    hwnd_raw,
                                    FlyoutAsyncUpdate::Microphone {
                                        open_settings: false,
                                        volume: v,
                                        muted: m,
                                        devices: devs,
                                    },
                                );
                            } else {
                                push_async_update(
                                    hwnd_raw,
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
                if (48.0..=204.0).contains(&y) {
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
                night_light,
                hdr_supported,
                hdr_enabled,
                mode_info,
                available_rates,
                topology,
                ..
            } => {
                let dl = compute_display_layout(*hdr_supported, available_rates.len());
                if y >= dl.rows_start_y && y < dl.rows_start_y + 34.0 {
                    self.outcome = FlyoutOutcome::ToggleTheme;
                    self.closed = true;
                } else if y >= dl.rows_start_y + 34.0 && y < dl.rows_start_y + 68.0 {
                    if let Some(next_nl) = toggle_night_light() {
                        *night_light = next_nl;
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
                } else if let Some(ry) = dl
                    .rates_y
                    .filter(|&ry| y >= ry + 18.0 && y <= ry + 20.0 + dl.rate_rows as f32 * 32.0)
                {
                    let cols = available_rates.len().clamp(1, 4);
                    let gap = 6.0_f32;
                    let pill_w = (self.width - 32.0 - gap * (cols - 1) as f32) / cols as f32;
                    for (ri, &hz) in available_rates.iter().enumerate() {
                        let row = ri / 4;
                        let col = ri % 4;
                        let pl = 16.0 + col as f32 * (pill_w + gap);
                        let pt = ry + 20.0 + row as f32 * 32.0;
                        if x >= pl
                            && x <= pl + pill_w
                            && y >= pt - 2.0
                            && y <= pt + 28.0
                            && hz != mode_info.hz
                        {
                            if set_display_refresh_rate(hz) {
                                let (new_info, new_rates) = get_current_display_info();
                                *mode_info = new_info;
                                *available_rates = new_rates;
                                let next_dl =
                                    compute_display_layout(*hdr_supported, available_rates.len());
                                if (next_dl.total_h - self.height).abs() > 1.0 {
                                    self.resize_height_dip(next_dl.total_h);
                                }
                                self.render();
                            }
                            break;
                        }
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
                } else if y >= self.height - 40.0 {
                    WinXAction::DisplaySettings.execute();
                    self.closed = true;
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
                if y >= bl.plans_start_y && y < bl.plans_end_y {
                    let row_idx = ((y - bl.plans_start_y) / bl.plan_row_h) as usize;
                    if !plans.is_empty() {
                        if let Some(guid) = plans.get(row_idx).map(|p| p.guid.clone()) {
                            for (i, p) in plans.iter_mut().enumerate() {
                                p.is_active = i == row_idx;
                            }
                            let cached_hp = *health_pct;
                            let hwnd_raw = self.hwnd.0 as isize;
                            self.render();
                            std::thread::spawn(move || {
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
                                push_async_update(
                                    hwnd_raw,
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
                } else if y >= bl.saver_y && y < bl.saver_y + 34.0 {
                    let next_es = !*energy_saver;
                    *energy_saver = next_es;
                    details.battery_saver = next_es;
                    let cached_hp = *health_pct;
                    let hwnd_raw = self.hwnd.0 as isize;
                    self.render();
                    std::thread::spawn(move || {
                        let _ = toggle_energy_saver(next_es);
                        let fresh_details = get_battery_details();
                        let fresh_plans = list_power_plans();
                        let hp = cached_hp.or_else(get_battery_health_percent_blocking);
                        let es = fresh_details.battery_saver
                            || fresh_details.power_mode == PowerMode::PowerSaver
                            || is_energy_saver_effective();
                        if let Ok(mut g) = BATTERY_CACHED_SNAP.lock() {
                            *g = Some((fresh_details.clone(), fresh_plans.clone(), hp, es));
                        }
                        push_async_update(
                            hwnd_raw,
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
                } else if bl
                    .report_y
                    .map(|ry| y >= ry && y < ry + 30.0)
                    .unwrap_or(false)
                {
                    self.closed = true;
                    std::thread::spawn(|| {
                        if generate_and_open_battery_report().is_none() {
                            open_battery_settings();
                        }
                    });
                } else if y >= bl.win_settings_y && y < bl.win_settings_y + 30.0 {
                    self.closed = true;
                    open_battery_settings();
                } else if y >= bl.control_panel_y && y < bl.control_panel_y + 30.0 {
                    self.closed = true;
                    open_control_panel_power_options();
                } else if y >= bl.footer_y {
                    self.outcome = FlyoutOutcome::OpenBatterySettings;
                    self.closed = true;
                }
            }
            FlyoutKind::Calendar {
                today_year,
                today_month,
                today_day,
                view_year,
                view_month,
                selected_date,
                ..
            } => {
                if y >= self.height - 42.0 {
                    open_windows_notification_center();
                    self.closed = true;
                } else if (8.0..=44.0).contains(&y) {
                    if x >= self.width - 124.0 && x < self.width - 70.0 {
                        *view_year = *today_year;
                        *view_month = *today_month;
                        *selected_date = Some((*today_year, *today_month, *today_day));
                        self.render();
                    } else if x >= self.width - 70.0 && x < self.width - 41.0 {
                        if *view_month == 1 {
                            *view_month = 12;
                            *view_year -= 1;
                        } else {
                            *view_month -= 1;
                        }
                        self.render();
                    } else if x >= self.width - 41.0 && x <= self.width - 10.0 {
                        if *view_month == 12 {
                            *view_month = 1;
                            *view_year += 1;
                        } else {
                            *view_month += 1;
                        }
                        self.render();
                    }
                } else if y >= 78.0 && y < self.height - 92.0 && x >= 12.0 && x <= self.width - 12.0
                {
                    let cell_w = (self.width - 24.0) / 7.0;
                    let cell_h = 30.0_f32;
                    let col = ((x - 12.0) / cell_w) as u32;
                    let row = ((y - 78.0) / cell_h) as u32;
                    let (first_col, days) = calendar_month_layout(*view_year, *view_month);
                    let idx = row * 7 + col.min(6);
                    if idx >= first_col && idx < first_col + days {
                        let d = idx - first_col + 1;
                        *selected_date = Some((*view_year, *view_month, d));
                        self.render();
                    }
                }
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
        for item in &mut fresh {
            if let Some((w, h, px)) = item.thumbnail.take() {
                item.thumbnail = Some(glass_win_shell::downscale_premul_bgra(px, w, h, 128));
            }
        }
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

fn spawn_wifi_refresh(hwnd: HWND) {
    if WIFI_REFRESH_IN_FLIGHT.swap(true, Ordering::SeqCst) {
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
        let _guard = InFlightGuard(&WIFI_REFRESH_IN_FLIGHT);
        let quick = get_wifi_status();
        if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
            *g = Some(quick.clone());
        }
        let fresh = if quick.has_wifi_adapter && quick.radio_on {
            push_async_update(hwnd_raw, FlyoutAsyncUpdate::WifiQuick { status: quick });
            scan_wifi_and_wait(3200)
        } else {
            quick
        };
        if let Ok(mut g) = PENDING_WIFI_REFRESH.lock() {
            *g = Some(fresh);
        }
        drop(_guard);
        if FLYOUT_OPEN.load(Ordering::SeqCst) {
            unsafe {
                let h = HWND(hwnd_raw as *mut _);
                if windows::Win32::UI::WindowsAndMessaging::IsWindow(h).as_bool() {
                    let _ = PostMessageW(h, WM_APP_WIFI_REFRESH_DONE, WPARAM(0), LPARAM(0));
                }
            }
        }
    });
}

fn spawn_bt_toggle(hwnd: HWND, target_on: bool) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let _ = set_bluetooth_radio_enabled(target_on);
        let (avail, now_on) = query_bluetooth_radio_state();
        let devices = if avail && now_on {
            list_bluetooth_devices(false)
        } else {
            Vec::new()
        };
        if let Ok(mut g) = BT_CACHED_SNAP.lock() {
            *g = Some((avail, now_on));
        }
        if let Ok(mut g) = PENDING_BT_TOGGLE.lock() {
            *g = Some(now_on);
        }
        push_async_update(
            hwnd_raw,
            FlyoutAsyncUpdate::Bluetooth {
                available: avail,
                radio_on: now_on,
                devices,
            },
        );
    });
}

fn spawn_sound_refresh(hwnd: HWND, spatial_off_label: String) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let _com = ComApartmentGuard::init_mta();
        let snap = load_sound_snapshot(&spatial_off_label);
        if let Ok(mut g) = SOUND_CACHED_SNAP.lock() {
            *g = Some(snap.clone());
        }
        push_async_update(
            hwnd_raw,
            FlyoutAsyncUpdate::Sound {
                open_settings: false,
                snap: Some(snap),
            },
        );
    });
}

fn spawn_bt_refresh(hwnd: HWND, allow_inquiry: bool) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let (available, radio_on) = query_bluetooth_radio_state();
        let devices = if available && radio_on {
            list_bluetooth_devices(allow_inquiry)
        } else {
            Vec::new()
        };
        if let Ok(mut g) = BT_CACHED_SNAP.lock() {
            *g = Some((available, radio_on));
        }
        push_async_update(
            hwnd_raw,
            FlyoutAsyncUpdate::Bluetooth {
                available,
                radio_on,
                devices,
            },
        );
    });
}

fn spawn_mic_refresh(hwnd: HWND) {
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let _com = ComApartmentGuard::init_mta();
        let (volume, muted) = get_master_mic_volume().unwrap_or((1.0, false));
        let devices = list_audio_input_devices();
        if let Ok(mut g) = MIC_CACHED_SNAP.lock() {
            *g = Some((volume, muted, devices.clone()));
        }
        push_async_update(
            hwnd_raw,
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
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let details = get_battery_details();
        let plans = list_power_plans();
        let health_pct = get_battery_health_percent_blocking();
        let energy_saver = details.battery_saver
            || details.power_mode == PowerMode::PowerSaver
            || is_energy_saver_effective();
        if let Ok(mut g) = BATTERY_CACHED_SNAP.lock() {
            *g = Some((details.clone(), plans.clone(), health_pct, energy_saver));
        }
        push_async_update(
            hwnd_raw,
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
    let hwnd_raw = hwnd.0 as isize;
    std::thread::spawn(move || {
        let ddc = get_ddc_brightness();
        let night_light = is_night_light_enabled().unwrap_or(false);
        let (hdr_supported, hdr_enabled) = get_primary_hdr_state();
        let (mode_info, available_rates) = get_current_display_info();
        let topology = get_display_topology();
        let snap = DisplaySnapshot {
            brightness: ddc.unwrap_or(0.65),
            ddc_available: ddc.is_some(),
            night_light,
            hdr_supported,
            hdr_enabled,
            mode_info,
            available_rates,
            topology,
        };
        if let Ok(mut g) = DISPLAY_CACHED_SNAP.lock() {
            *g = Some(snap.clone());
        }
        push_async_update(hwnd_raw, FlyoutAsyncUpdate::Display(snap));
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
    match msg {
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
                        let has_master_slider = match st.kind {
                            FlyoutKind::Sound { .. } | FlyoutKind::Microphone { .. } => true,
                            FlyoutKind::Display { ddc_available, .. } => ddc_available,
                            _ => false,
                        };
                        if has_master_slider && rect_hit(st.slider_rect(), x, y) {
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
                        let mut dirty = st.hover_row.take().is_some();
                        if st.hover_route_slot.take().is_some() {
                            dirty = true;
                        }
                        if st.pressed_route_slot.take().is_some() {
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
                            let rad_px = (st.tokens.radius_popover * new_dpi / 96.0).round() as i32;
                            if let Some(ref bd) = st.backdrop {
                                bd.sync_pair_rounded(
                                    hwnd,
                                    HWND_TOPMOST,
                                    st.win_x_px,
                                    st.win_y_px,
                                    st.w_px,
                                    st.h_px,
                                    rad_px,
                                    SWP_NOZORDER | SWP_NOACTIVATE,
                                    true,
                                );
                            } else {
                                let _ = SetWindowPos(
                                    hwnd,
                                    HWND::default(),
                                    st.win_x_px,
                                    st.win_y_px,
                                    st.w_px,
                                    st.h_px,
                                    SWP_NOZORDER | SWP_NOACTIVATE,
                                );
                            }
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
                            )
                            && rect_hit(st.back_btn_rect(), x, y)
                        {
                            if st.hover_row != Some(998) {
                                st.hover_row = Some(998);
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
                                let next_row = if y >= st.height - 40.0 {
                                    Some(999)
                                } else if sl.has_spatial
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
                                    st.hover_row = next_row;
                                    st.hover_route_slot = next_route_slot;
                                    st.render();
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
                            ref devices,
                            ..
                        } = st.kind
                        {
                            let next = if y >= st.height - 40.0 {
                                Some(999)
                            } else if !available || !radio_on {
                                (y >= 52.0 && y < st.height - 42.0).then_some(0)
                            } else if !devices.is_empty() && y >= 74.0 && y < st.height - 42.0 {
                                let slot = ((y - 74.0) / 40.0) as usize;
                                (slot < devices.len().min(5)).then_some(slot)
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
                            ..
                        } = st.kind
                        {
                            let next = if y >= st.height - 42.0 {
                                Some(200)
                            } else if (8.0..=44.0).contains(&y) {
                                if x >= st.width - 124.0 && x < st.width - 70.0 {
                                    Some(102)
                                } else if x >= st.width - 70.0 && x < st.width - 41.0 {
                                    Some(100)
                                } else if x >= st.width - 41.0 && x <= st.width - 10.0 {
                                    Some(101)
                                } else {
                                    None
                                }
                            } else if y >= 78.0
                                && y < st.height - 92.0
                                && x >= 12.0
                                && x <= st.width - 12.0
                            {
                                let cell_w = (st.width - 24.0) / 7.0;
                                let cell_h = 30.0_f32;
                                let col = ((x - 12.0) / cell_w) as u32;
                                let row = ((y - 78.0) / cell_h) as u32;
                                let (first_col, days) =
                                    calendar_month_layout(view_year, view_month);
                                let idx = row * 7 + col.min(6);
                                if idx >= first_col && idx < first_col + days {
                                    Some((idx - first_col + 1) as usize)
                                } else {
                                    None
                                }
                            } else {
                                None
                            };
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
                            let next = if y >= wl.footer_y {
                                Some(900)
                            } else if let Some(wy) = wl
                                .wifi_conn_y
                                .filter(|&wy| status.connected && y >= wy + 17.0 && y <= wy + 51.0)
                            {
                                let _ = wy;
                                Some(901)
                            } else if wl.show_other_section
                                && status.radio_on
                                && x >= st.width - 42.0
                                && y >= wl.other_hdr_y - 4.0
                                && y <= wl.other_hdr_y + 24.0
                            {
                                Some(902)
                            } else if wl.show_other_section
                                && status.radio_on
                                && other_nets.is_empty()
                                && y >= wl.other_list_y
                                && y <= wl.other_list_y + 34.0
                            {
                                Some(903)
                            } else if wl.show_other_section
                                && status.radio_on
                                && y >= wl.other_list_y
                                && y < wl.footer_y - 4.0
                            {
                                let slot = ((y - wl.other_list_y) / 34.0) as usize;
                                (slot < 5 && net_scroll + slot < other_len).then_some(slot)
                            } else {
                                None
                            };
                            if next != st.hover_row {
                                st.hover_row = next;
                                st.render();
                            }
                        } else if let FlyoutKind::Display {
                            hdr_supported,
                            ref available_rates,
                            ..
                        } = st.kind
                        {
                            let dl = compute_display_layout(hdr_supported, available_rates.len());
                            let next = if y >= st.height - 40.0 {
                                Some(999)
                            } else if y >= dl.rows_start_y && y < dl.rows_start_y + 34.0 {
                                Some(0)
                            } else if y >= dl.rows_start_y + 34.0 && y < dl.rows_start_y + 68.0 {
                                Some(1)
                            } else if dl.hdr_y.map(|hy| y >= hy && y < hy + 34.0).unwrap_or(false) {
                                Some(2)
                            } else if let Some(ry) = dl.rates_y.filter(|&ry| {
                                y >= ry + 18.0 && y <= ry + 20.0 + dl.rate_rows as f32 * 32.0
                            }) {
                                let cols = available_rates.len().clamp(1, 4);
                                let gap = 6.0_f32;
                                let pill_w =
                                    (st.width - 32.0 - gap * (cols - 1) as f32) / cols as f32;
                                let mut hit = None;
                                for ri in 0..available_rates.len() {
                                    let row = ri / 4;
                                    let col = ri % 4;
                                    let pl = 16.0 + col as f32 * (pill_w + gap);
                                    let pt = ry + 20.0 + row as f32 * 32.0;
                                    if x >= pl
                                        && x <= pl + pill_w
                                        && y >= pt - 2.0
                                        && y <= pt + 28.0
                                    {
                                        hit = Some(10 + ri);
                                        break;
                                    }
                                }
                                hit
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
                            ..
                        } = st.kind
                        {
                            let top_off = if sessions.len() > 1 { 34.0 } else { 0.0 };
                            let art_top = 16.0 + top_off;
                            let bar_y = art_top + 88.0;
                            let cy = art_top + 132.0;
                            let vol_cy = art_top + 190.0;
                            let cx = st.width * 0.5;
                            let sel_idx = selected.min(sessions.len().saturating_sub(1));
                            let (shuffle_sup, repeat_sup) = sessions
                                .get(sel_idx)
                                .map(|s| (s.info.shuffle_supported, s.info.repeat_supported))
                                .unwrap_or((false, false));
                            let next = if shuffle_sup
                                && (y - cy).abs() <= 16.0
                                && (x - (cx - 106.0)).abs() <= 16.0
                            {
                                Some(7)
                            } else if (y - cy).abs() <= 20.0 && (x - (cx - 54.0)).abs() <= 19.0 {
                                Some(1)
                            } else if (y - cy).abs() <= 23.0 && (x - cx).abs() <= 23.0 {
                                Some(2)
                            } else if (y - cy).abs() <= 20.0 && (x - (cx + 54.0)).abs() <= 19.0 {
                                Some(3)
                            } else if repeat_sup
                                && (y - cy).abs() <= 16.0
                                && (x - (cx + 106.0)).abs() <= 16.0
                            {
                                Some(8)
                            } else if y >= art_top
                                && y <= art_top + 22.0
                                && x >= 102.0
                                && x <= st.width - 16.0
                            {
                                Some(4)
                            } else if y >= bar_y - 9.0
                                && y <= bar_y + 13.0
                                && x >= 16.0
                                && x <= st.width - 16.0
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
                                let he = hs + hidden_apps.len().min(5) as f32 * 34.0;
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
                                    Some((cx_px, by_px, txt, st.tokens.dark))
                                });
                                st.render();
                                if let Some((cx_px, by_px, txt, dark)) = tip_info {
                                    show_tray_tooltip(cx_px, by_px, &txt, dark);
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
                                Some(((y - bl.plans_start_y) / bl.plan_row_h) as usize)
                            } else if y >= bl.saver_y && y < bl.saver_y + 34.0 {
                                Some(10)
                            } else if y >= bl.awake_y && y < bl.awake_y + 34.0 {
                                Some(11)
                            } else if bl
                                .report_y
                                .map(|ry| y >= ry && y < ry + 30.0)
                                .unwrap_or(false)
                            {
                                Some(12)
                            } else if y >= bl.win_settings_y && y < bl.win_settings_y + 30.0 {
                                Some(13)
                            } else if y >= bl.control_panel_y && y < bl.control_panel_y + 30.0 {
                                Some(14)
                            } else if y >= bl.footer_y {
                                Some(15)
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
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        match &mut st.kind {
                            FlyoutKind::Sound {
                                volume,
                                muted,
                                app_sessions,
                                app_scroll,
                                ..
                            } => {
                                if app_sessions.len() > MAX_VISIBLE_AUDIO_APPS {
                                    let max_off = app_sessions.len() - MAX_VISIBLE_AUDIO_APPS;
                                    let next = if delta > 0 {
                                        app_scroll.saturating_sub(1)
                                    } else {
                                        (*app_scroll + 1).min(max_off)
                                    };
                                    if next != *app_scroll {
                                        *app_scroll = next;
                                        st.render();
                                    }
                                } else {
                                    let step = if delta > 0 { 0.04 } else { -0.04 };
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
                                        let step = if delta > 0 { 0.04 } else { -0.04 };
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
                                    let next = if delta > 0 {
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
                                            *live_pos_secs = s.info.position_secs as f32;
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
                                let other_len = wifi_other_networks(status).len();
                                if other_len > 5 {
                                    let max_off = other_len - 5;
                                    let next = if delta > 0 {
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
                            FlyoutKind::Microphone { volume, muted, .. } => {
                                let step = if delta > 0 { 0.05 } else { -0.05 };
                                *volume = (*volume + step).clamp(0.0, 1.0);
                                *muted = false;
                                set_master_mic_volume(*volume);
                                st.render();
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
                        if st.pressed_route_slot.take().is_some() {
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
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let shift_held = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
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
            if wparam.0 == TIMER_MEDIA_LIVE_ID {
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if let FlyoutKind::Media {
                                ref sessions,
                                selected,
                                scrub_frac,
                                ref mut live_pos_secs,
                                ref mut last_tick,
                                ref mut poll_ticks,
                                ..
                            } = st.kind
                            {
                                let now = Instant::now();
                                let dt = (now - *last_tick).as_secs_f32().clamp(0.0, 2.0);
                                *last_tick = now;
                                *poll_ticks = poll_ticks.wrapping_add(1);

                                let mut need_redraw = false;
                                if scrub_frac.is_none() {
                                    let sel = selected.min(sessions.len().saturating_sub(1));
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
                                if *poll_ticks % 5 == 0 && scrub_frac.is_none() {
                                    spawn_media_flyout_poll(hwnd);
                                }
                                if need_redraw {
                                    st.render();
                                }
                            }
                        }
                    }
                });
            } else if wparam.0 == TIMER_WIFI_MONITOR_ID {
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let start_scan = if let FlyoutKind::Wifi {
                                ref status,
                                ref mut scanning,
                                ref mut spin_angle,
                                ..
                            } = st.kind
                            {
                                if status.has_wifi_adapter && status.radio_on && !*scanning {
                                    *scanning = true;
                                    *spin_angle = 0.0;
                                    true
                                } else {
                                    false
                                }
                            } else {
                                false
                            };
                            if start_scan {
                                st.animating = true;
                                spawn_wifi_refresh(hwnd);
                                st.render();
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
                                        resize_target_h =
                                            Some(228.0 + if now_multi { 34.0 } else { 0.0 });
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
                                        *live_pos_secs = cur.info.position_secs as f32;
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
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_WIFI_REFRESH_DONE => {
            if let Some(fresh) = PENDING_WIFI_REFRESH.lock().ok().and_then(|mut g| g.take()) {
                if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
                    *g = Some(fresh.clone());
                }
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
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
                                let other_len = wifi_other_networks(status).len();
                                let max_off = other_len.saturating_sub(5);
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
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_BT_TOGGLE_DONE => {
            if let Some(now_on) = PENDING_BT_TOGGLE.lock().ok().and_then(|mut g| g.take()) {
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if let FlyoutKind::Bluetooth {
                                ref mut radio_on,
                                ref mut toggling,
                                ..
                            } = st.kind
                            {
                                *radio_on = now_on;
                                *toggling = false;
                            }
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_FLYOUT_ASYNC_READY => {
            let updates: Vec<FlyoutAsyncUpdate> = PENDING_ASYNC_UPDATES
                .lock()
                .map(|mut q| std::mem::take(&mut *q))
                .unwrap_or_default();
            if !updates.is_empty() {
                FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            for upd in updates {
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
                                            ref mut loading,
                                            ref password_target,
                                            ref error_msg,
                                            ..
                                        } = st.kind
                                        {
                                            *status = fresh;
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
                                    } => {
                                        let mut next_h: Option<f32> = None;
                                        if let FlyoutKind::Bluetooth {
                                            ref mut available,
                                            ref mut radio_on,
                                            ref mut toggling,
                                            ref mut loading,
                                            ref mut devices,
                                            ref mut busy_addr,
                                            ..
                                        } = st.kind
                                        {
                                            *available = avail;
                                            *radio_on = on;
                                            *toggling = false;
                                            *loading = false;
                                            *busy_addr = None;
                                            *devices = devs;
                                            let th = compute_bt_height(
                                                *available,
                                                *radio_on,
                                                *loading,
                                                devices.len(),
                                            );
                                            if (th - st.height).abs() > 1.0 {
                                                next_h = Some(th);
                                            }
                                        }
                                        if let Some(th) = next_h {
                                            st.resize_height_dip(th);
                                        }
                                    }
                                    FlyoutAsyncUpdate::BtConnectResult { ok, devices: devs } => {
                                        let mut open_settings_fallback = false;
                                        if let FlyoutKind::Bluetooth {
                                            ref mut devices,
                                            ref mut busy_addr,
                                            ref mut status_note,
                                            ..
                                        } = st.kind
                                        {
                                            *busy_addr = None;
                                            *devices = devs;
                                            if !ok {
                                                *status_note =
                                                    st.lang.t("bt.unavailable").to_string();
                                                open_settings_fallback = true;
                                            } else {
                                                status_note.clear();
                                            }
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
                                            ref mut night_light,
                                            ref mut hdr_supported,
                                            ref mut hdr_enabled,
                                            ref mut mode_info,
                                            ref mut available_rates,
                                            ref mut topology,
                                        } = st.kind
                                        {
                                            *brightness = snap.brightness;
                                            *ddc_available = snap.ddc_available;
                                            *ddc_loading = false;
                                            *night_light = snap.night_light;
                                            *hdr_supported = snap.hdr_supported;
                                            *hdr_enabled = snap.hdr_enabled;
                                            *mode_info = snap.mode_info;
                                            *available_rates = snap.available_rates;
                                            *topology = snap.topology;
                                            let dl = compute_display_layout(
                                                *hdr_supported,
                                                available_rates.len(),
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
                            st.render();
                        }
                    }
                });
            }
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
        WM_CHAR => {
            let ch = char::from_u32(wparam.0 as u32);
            if let Some(ch) = ch {
                if !ch.is_control() {
                    FLYOUT.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                if let FlyoutKind::Wifi {
                                    password_target: Some(_),
                                    ref mut password_buf,
                                    ref mut error_msg,
                                    ..
                                } = st.kind
                                {
                                    if password_buf.chars().count() < 63 {
                                        password_buf.push(ch);
                                        *error_msg = None;
                                        st.render();
                                    }
                                }
                            }
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let shift_held = unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };
            FLYOUT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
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
                                if vk == VK_BACK.0 {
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
                                            push_async_update(
                                                hwnd_raw,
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
                                    if let Some(s) = sessions.get(sel) {
                                        if s.info.duration_secs > 0 {
                                            let next_pos = ((*live_pos_secs + dir * 5.0).round()
                                                as i32)
                                                .clamp(0, s.info.duration_secs as i32)
                                                as u32;
                                            *live_pos_secs = next_pos as f32;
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
            if !*reg.borrow() {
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
                *reg.borrow_mut() = true;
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

        let tokens = DesignTokens::from_theme(theme);
        let mon = monitor_from_point(POINT {
            x: anchor_x_px,
            y: top_px,
        });
        let dpi = mon.dpi;
        let w_px = (width_dip * dpi / 96.0).round() as i32;
        let h_px = (height_dip * dpi / 96.0).round() as i32;
        let margin_px = (8.0 * dpi / 96.0).round() as i32;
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

        let backdrop = GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled);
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
        let wifi_auto_scan = matches!(
            kind,
            FlyoutKind::Wifi {
                ref status,
                ..
            } if status.has_wifi_adapter && status.radio_on
        );
        let anim_on = tokens.motion.enabled;
        let mut open_spring = Spring::new(0.0, tokens.motion.open_spring);
        if anim_on {
            open_spring.set_target(1.0);
        } else {
            open_spring.snap(1.0);
        }
        let mut st = FlyoutState {
            hwnd,
            backdrop,
            surface,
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
            hover_route_slot: None,
            pressed_route_slot: None,
            kb_focus_idx: None,
            kb_mode: false,
            app_icons: HashMap::new(),
            tray_bitmaps: HashMap::new(),
            tray_dispatcher,
            media_thumbs: Vec::new(),
            win_x_px: x_px,
            win_y_px: clamped_top_px + slide_y0,
            last_applied_y_px: clamped_top_px + slide_y0,
            open_spring,
            closing: false,
            animating: anim_on,
            last_frame: Instant::now(),
            activated: false,
            opened_at: Instant::now(),
            sub_popover_open: false,
            pending_route_popover: None,
            show_back,
            outcome: FlyoutOutcome::None,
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
        FLYOUT.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register_transient(hwnd);

        FLYOUT.with(|c| {
            if let Some(ref st_ref) = *c.borrow() {
                let rad_px = (st_ref.tokens.radius_popover * dpi / 96.0).round() as i32;
                if let Some(ref bd) = st_ref.backdrop {
                    bd.sync_pair_rounded(
                        hwnd,
                        HWND_TOPMOST,
                        x_px,
                        clamped_top_px + slide_y0,
                        w_px,
                        h_px,
                        rad_px,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        true,
                    );
                } else {
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        x_px,
                        clamped_top_px + slide_y0,
                        w_px,
                        h_px,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
        });
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);
        if is_sound_flyout {
            spawn_sound_refresh(hwnd, lang.t("sound.spatial_off").to_string());
        }
        if is_media_flyout {
            spawn_media_flyout_poll(hwnd);
            let _ = SetTimer(hwnd, TIMER_MEDIA_LIVE_ID, 250, None);
        }
        if is_wifi_flyout {
            let _ = SetTimer(hwnd, TIMER_WIFI_MONITOR_ID, 8000, None);
            let _ = wifi_auto_scan;
            spawn_wifi_refresh(hwnd);
        }
        if is_bt_flyout {
            spawn_bt_refresh(hwnd, false);
        }
        if is_mic_flyout {
            spawn_mic_refresh(hwnd);
        }
        if is_battery_flyout {
            spawn_battery_refresh(hwnd);
        }
        if is_display_flyout {
            spawn_display_refresh(hwnd);
        }

        FLYOUT.with(|c| {
            if let Some(st) = c.borrow_mut().as_mut() {
                st.last_frame = Instant::now();
            }
        });
        let mut msg = MSG::default();
        let mut quit_received = false;
        loop {
            let (closed, animating) = FLYOUT.with(|c| {
                c.borrow()
                    .as_ref()
                    .map(|s| (s.closed, s.animating))
                    .unwrap_or((true, false))
            });
            if closed {
                break;
            }
            if animating {
                while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        PostQuitMessage(msg.wParam.0 as i32);
                        quit_received = true;
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    let closed_now = FLYOUT.with(|c| {
                        c.try_borrow()
                            .ok()
                            .and_then(|g| g.as_ref().map(|s| s.closed))
                            .unwrap_or(true)
                    });
                    if closed_now {
                        break;
                    }
                }
                if quit_received {
                    break;
                }
                let still_anim = FLYOUT.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if !st.closed {
                                st.step_frame();
                            }
                            return st.animating && !st.closed;
                        }
                    }
                    false
                });
                if still_anim {
                    glass_gfx::wait_for_vblank_or_fallback();
                }
            } else {
                let _ = WaitMessage();
                while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        PostQuitMessage(msg.wParam.0 as i32);
                        quit_received = true;
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    let closed_now = FLYOUT.with(|c| {
                        c.try_borrow()
                            .ok()
                            .and_then(|g| g.as_ref().map(|s| s.closed))
                            .unwrap_or(true)
                    });
                    if closed_now {
                        break;
                    }
                }
                if quit_received {
                    break;
                }
            }
        }

        if is_media_flyout {
            let _ = KillTimer(hwnd, TIMER_MEDIA_LIVE_ID);
        }
        if is_wifi_flyout {
            let _ = KillTimer(hwnd, TIMER_WIFI_MONITOR_ID);
        }

        let outcome = FLYOUT.with(|c| {
            if let Some(mut s) = c.borrow_mut().take() {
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
        });
        drop(_modal_guard);
        let _ = DestroyWindow(hwnd);
        if let Ok(mut g) = PENDING_ASYNC_UPDATES.lock() {
            g.clear();
            g.shrink_to_fit();
        }
        if let Ok(mut g) = PENDING_WIFI_REFRESH.lock() {
            *g = None;
        }
        if let Ok(mut g) = PENDING_BT_TOGGLE.lock() {
            *g = None;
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
    if let Ok(mut g) = PENDING_WIFI_REFRESH.lock() {
        *g = None;
    }
    if let Ok(mut g) = PENDING_BT_TOGGLE.lock() {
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

fn sort_system_sounds_first(sessions: &mut [AppAudioSession]) {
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
) -> FlyoutOutcome {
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
    let extra_h = if sessions.len() > 1 { 34.0 } else { 0.0 };
    let init_pos = sessions
        .first()
        .map(|s| s.info.position_secs as f32)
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
    show_flyout_window(
        anchor_x_px,
        top_px,
        344.0,
        228.0 + extra_h,
        FlyoutKind::Media {
            sessions,
            selected: 0,
            source_scroll: 0,
            hovered_btn: None,
            scrub_frac: None,
            live_pos_secs: init_pos,
            last_tick: Instant::now(),
            poll_ticks: 0,
            vol_level,
            vol_muted,
            vol_app_key,
            vol_app_label,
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
    let hidden_vis = hidden_apps.len().min(5);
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
    let auto_scan = status.has_wifi_adapter && status.radio_on;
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
    let h = compute_bt_height(available, radio_on, loading, cached_devs.len());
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
            spin_angle: 0.0,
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
    let cached = DISPLAY_CACHED_SNAP.lock().ok().and_then(|g| g.clone());
    let (
        brightness,
        ddc_available,
        ddc_loading,
        night_light,
        hdr_supported,
        hdr_enabled,
        mode_info,
        available_rates,
        topology,
    ) = if let Some(snap) = cached {
        (
            snap.brightness,
            snap.ddc_available,
            false,
            snap.night_light,
            snap.hdr_supported,
            snap.hdr_enabled,
            snap.mode_info,
            snap.available_rates,
            snap.topology,
        )
    } else {
        let night_light = is_night_light_enabled().unwrap_or(false);
        let (hdr_supported, hdr_enabled) = get_primary_hdr_state();
        let (mode_info, available_rates) = get_current_display_info();
        let topology = get_display_topology();
        (
            0.65,
            false,
            true,
            night_light,
            hdr_supported,
            hdr_enabled,
            mode_info,
            available_rates,
            topology,
        )
    };
    let dl = compute_display_layout(hdr_supported, available_rates.len());
    show_flyout_window(
        anchor_x_px,
        top_px,
        296.0,
        dl.total_h,
        FlyoutKind::Display {
            brightness,
            ddc_available,
            ddc_loading,
            night_light,
            hdr_supported,
            hdr_enabled,
            mode_info,
            available_rates,
            topology,
        },
        lang,
        theme,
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
                present: true,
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

pub fn show_calendar_flyout(
    anchor_x_px: i32,
    top_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> FlyoutOutcome {
    let now = LocalDateTime::now();
    show_flyout_window(
        anchor_x_px,
        top_px,
        294.0,
        356.0,
        FlyoutKind::Calendar {
            today_year: now.year as i32,
            today_month: now.month as u32,
            today_day: now.day as u32,
            today_weekday: now.weekday_idx,
            view_year: now.year as i32,
            view_month: now.month as u32,
            selected_date: None,
            notifications_available: is_user_notification_listener_available(),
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
) -> Vec<D2D_RECT_F> {
    let mut rects = Vec::new();
    let has_multi = sessions.len() > 1;
    let top_off = if has_multi { 34.0_f32 } else { 0.0_f32 };
    if has_multi {
        let need_nav = sessions.len() > 3;
        let vis_count = sessions.len().min(3);
        let max_scroll = sessions.len().saturating_sub(vis_count);
        let _scroll_off = source_scroll.min(max_scroll);
        let left_x = if need_nav { 38.0_f32 } else { 14.0_f32 };
        let right_x = if need_nav { width - 74.0 } else { width - 14.0 };
        let avail_w = (right_x - left_x).max(60.0);
        let chip_w = (avail_w - (vis_count - 1) as f32 * 5.0) / vis_count as f32;
        if need_nav {
            rects.push(D2D_RECT_F {
                left: 10.0,
                top: 8.0,
                right: 36.0,
                bottom: 34.0,
            });
        }
        for slot in 0..vis_count {
            let cx0 = left_x + slot as f32 * (chip_w + 5.0);
            rects.push(D2D_RECT_F {
                left: cx0,
                top: 8.0,
                right: cx0 + chip_w,
                bottom: 34.0,
            });
        }
        if need_nav {
            rects.push(D2D_RECT_F {
                left: right_x + 2.0,
                top: 8.0,
                right: right_x + 28.0,
                bottom: 34.0,
            });
        }
    }
    let art_top = 16.0 + top_off;
    rects.push(D2D_RECT_F {
        left: 14.0,
        top: art_top,
        right: width - 14.0,
        bottom: art_top + 78.0,
    });
    let sel_idx = selected.min(sessions.len().saturating_sub(1));
    let (shuffle_sup, repeat_sup) = sessions
        .get(sel_idx)
        .map(|s| (s.info.shuffle_supported, s.info.repeat_supported))
        .unwrap_or((false, false));
    let cy = art_top + 132.0;
    let cx = width * 0.5;
    if shuffle_sup {
        rects.push(D2D_RECT_F {
            left: cx - 122.0,
            top: cy - 16.0,
            right: cx - 90.0,
            bottom: cy + 16.0,
        });
    }
    rects.push(D2D_RECT_F {
        left: cx - 73.0,
        top: cy - 20.0,
        right: cx - 35.0,
        bottom: cy + 20.0,
    });
    rects.push(D2D_RECT_F {
        left: cx - 23.0,
        top: cy - 23.0,
        right: cx + 23.0,
        bottom: cy + 23.0,
    });
    rects.push(D2D_RECT_F {
        left: cx + 35.0,
        top: cy - 20.0,
        right: cx + 73.0,
        bottom: cy + 20.0,
    });
    if repeat_sup {
        rects.push(D2D_RECT_F {
            left: cx + 90.0,
            top: cy - 16.0,
            right: cx + 122.0,
            bottom: cy + 16.0,
        });
    }
    let vol_cy = art_top + 190.0;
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
        assert!((one_in.total_h - (one_in.input_end_y + 46.0)).abs() < 0.01);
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
    fn display_layout_wraps_many_rates_and_hides_hdr_when_unsupported() {
        let no_hdr_one_rate = compute_display_layout(false, 1);
        let with_hdr_four_rates = compute_display_layout(true, 4);
        let with_hdr_six_rates = compute_display_layout(true, 6);
        assert!(no_hdr_one_rate.hdr_y.is_none());
        assert!(no_hdr_one_rate.rates_y.is_none());
        assert!(with_hdr_four_rates.hdr_y.is_some());
        assert_eq!(with_hdr_four_rates.rate_rows, 1);
        assert_eq!(with_hdr_six_rates.rate_rows, 2);
        assert!(with_hdr_six_rates.total_h > with_hdr_four_rates.total_h);
        assert!(with_hdr_four_rates.total_h > no_hdr_one_rate.total_h);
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
        assert!(two_plans.report_y.is_some());
        assert!(three_plans.total_h > two_plans.total_h);
        assert!(four_plans.total_h > three_plans.total_h);
        assert!((three_plans.total_h - two_plans.total_h - 34.0).abs() < 0.01);
        assert!(desktop.bar_y.is_none());
        assert!(desktop.report_y.is_none());
        assert!(desktop.total_h < two_plans.total_h);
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
        let rects = media_focus_rects(344.0, &[session], 0, 0);
        // 1 artwork/title card + 5 transport buttons (Shuffle, Prev, Play, Next, Repeat) + 1 volume mute button
        assert_eq!(rects.len(), 7);
        assert!((rects[0].top - 16.0).abs() < 0.01);
        let cy = 16.0 + 132.0;
        let cx = 172.0;
        // Play/Pause center at (cx, cy)
        assert!(((rects[3].left + rects[3].right) * 0.5 - cx).abs() < 0.01);
        assert!(((rects[3].top + rects[3].bottom) * 0.5 - cy).abs() < 0.01);
        // Prev at cx - 54, Next at cx + 54
        assert!(((rects[2].left + rects[2].right) * 0.5 - (cx - 54.0)).abs() < 0.01);
        assert!(((rects[4].left + rects[4].right) * 0.5 - (cx + 54.0)).abs() < 0.01);
        // Volume mute button centered at (28, 16 + 190)
        assert!(((rects[6].left + rects[6].right) * 0.5 - 28.0).abs() < 0.01);
        assert!(((rects[6].top + rects[6].bottom) * 0.5 - (16.0 + 190.0)).abs() < 0.01);
    }
}
