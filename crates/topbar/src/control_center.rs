use glass_core::{
    concentric_radius, ControlCenterConfig, Spring, SurfaceRole, ThemeConfig, UiLang, R_HERO,
};
use glass_gfx::{
    brush_ink, clamp_popup_rect_in_work_area, color_with_alpha, dpi_from_wm_dpichanged,
    draw_cursor_prism_rim, draw_glass_warmth_slider, draw_specular_rim, draw_symbol_text,
    draw_vec_accessibility, draw_vec_airplane, draw_vec_battery_status, draw_vec_bluetooth,
    draw_vec_camera_sparkles, draw_vec_chevron_left, draw_vec_chevron_right, draw_vec_coffee,
    draw_vec_display, draw_vec_drag_grip, draw_vec_ethernet, draw_vec_gear, draw_vec_hotspot,
    draw_vec_leaf, draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play,
    draw_vec_media_prev, draw_vec_mixer_sliders, draw_vec_moon, draw_vec_music_note,
    draw_vec_pencil, draw_vec_power, draw_vec_projection_mode, draw_vec_speaker, draw_vec_sun,
    draw_vec_theme, draw_vec_wifi, force_foreground_window, monitor_from_point, os_backdrop_tier,
    ActiveModalGuard, ControlAnims, DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow,
    IconBitmap, OsBackdropTier, PopupAlignX, PopupAlignY, RoundedBlurBackdrop, TextAlign,
    HAIRLINE_DARK, HAIRLINE_LIGHT, SPLIT_DARK, SPLIT_LIGHT,
};
use glass_powertools::{
    emit_system_status_with_tone, get_ddc_brightness_state, register_brightness_probe_listener,
    set_ddc_brightness, BrightnessState, SemanticBadgeTone, StatusEventKind, StatusNoticePayload,
};
use glass_win_shell::{
    control_media_session_async, crossed_slider_detent, extract_icon_from_path,
    focus_media_source_window, get_battery_details, get_cached_bt_devices,
    get_cached_network_state, get_master_mic_volume, get_master_volume, get_mobile_hotspot_state,
    get_network_summary_no_location, get_night_light_strength, is_awake_enabled, is_camera_in_use,
    is_color_filters_enabled, is_energy_saver_effective, is_focus_dnd_active,
    is_focus_dnd_supported, is_high_contrast_enabled, is_live_captions_running,
    is_magnifier_running, is_narrator_running, is_night_light_enabled, is_night_light_supported,
    is_osk_running, launch_app, list_bluetooth_devices, night_light_strength_to_kelvin,
    open_accessibility_settings, open_airplane_mode_settings, open_battery_saver_settings,
    open_camera_app, open_camera_settings, open_captions_settings, open_color_filters_settings,
    open_focus_assist, open_high_contrast_settings, open_hotspot_settings, open_narrator_settings,
    open_night_light, pick_executable_path, query_airplane_mode_effective,
    query_all_media_sessions_with_artwork, query_bluetooth_radio_state, set_airplane_mode_enabled,
    set_awake_enabled, set_bluetooth_radio_enabled, set_focus_dnd_active, set_master_volume,
    set_mobile_hotspot_enabled, set_night_light_enabled, set_night_light_strength_live,
    set_wifi_radio_enabled, toggle_color_filters, toggle_energy_saver_detailed,
    toggle_high_contrast, toggle_live_captions, toggle_magnifier, toggle_master_mic_mute,
    toggle_master_mute, toggle_narrator, toggle_osk, trigger_haptic, BtConnectionState,
    BtDeviceInfo, EnergySaverToggleOutcome, HapticCue, MediaControlCmd, MediaSessionItem,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_MEASURING_MODE_NATURAL};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_DOWN,
    VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IsWindow, LoadCursorW, PostMessageW,
    RegisterClassExW, SetCursor, SetWindowPos, SetWindowTextW, HMENU, HTCLIENT, HWND_TOPMOST,
    IDC_ARROW, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, WA_INACTIVE, WM_ACTIVATE, WM_APP,
    WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_CC_ASYNC_READY: u32 = WM_APP + 88;
const WM_APP_CC_BRIGHTNESS_READY: u32 = WM_APP + 92;
const CC_WIDTH_DIP: f32 = 368.0;
const OUTER_PAD: f32 = 18.0;
const MEDIA_TOP_PAD: f32 = 14.0;
const MEDIA_BOT_PAD: f32 = 13.0;
const MEDIA_ART_SZ: f32 = 42.0;
const MEDIA_ROW_H: f32 = MEDIA_TOP_PAD + MEDIA_ART_SZ + MEDIA_BOT_PAD;
const GRID_PAD_TOP: f32 = 14.0;
const GRID_PAD_BOT: f32 = 12.0;
const TILE_GAP_X: f32 = 12.0;
const TILE_GAP_Y: f32 = 14.0;
const TILE_BTN_H: f32 = 48.0;
const TILE_LABEL_H: f32 = 20.0;
const TILE_CELL_H: f32 = TILE_BTN_H + TILE_LABEL_H;
const PAGER_BAR_H: f32 = 18.0;
const SLIDERS_PAD_V: f32 = 14.0;
const SLIDER_ROW_H: f32 = 36.0;
const SLIDER_ROW_GAP: f32 = 11.0;
const FOOTER_H: f32 = 46.0;
const SUBPAGE_HEADER_H: f32 = 46.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlCenterAction {
    #[default]
    None,
    ToggleTheme,
    OpenWifi,
    OpenBluetooth,
    OpenSound,
    OpenDisplay,
    OpenBattery,
    OpenProjection,
    OpenSettings,
    OpenPowerMenu,
    OpenWidgetGallery,
}

#[derive(Debug, Clone, Default)]
pub struct ControlCenterOutcome {
    pub action: ControlCenterAction,
    pub last_page: usize,
    pub awake_changed: Option<bool>,
    pub theme_changed: Option<bool>,
    pub control_center_changed: Option<ControlCenterConfig>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CcView {
    Main,
    Accessibility,
    StudioEffects,
    NightLight,
    Customize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CcDragTarget {
    None,
    Brightness,
    Volume,
    NightLightStrength,
    CustomizeTile(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CcHitTarget {
    // Media section
    MediaSourcePill,
    MediaFocus,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    MediaOpen,
    // Page 0 tiles
    WifiToggle,
    WifiOpen,
    BtToggle,
    BtOpen,
    StudioEffects,
    Airplane,
    Accessibility,
    EnergySaver,
    // Page 1 tiles
    NightLight,
    NightLightOpen,
    FocusDnd,
    Hotspot,
    Projection,
    ProjectionOpen,
    ThemeToggle,
    Awake,
    // Pagination dots
    PageDot(usize),
    // Sliders
    BrightSlider,
    DisplayOpen,
    MuteToggle,
    VolumeSlider,
    VolumeMixer,
    // Footer
    BatteryPill,
    EditControlsBtn,
    PowerBtn,
    SettingsGear,
    // Custom Quick-Launch App tiles (.exe)
    CustomApp(usize),
    AddCustomApp,
    // Customize subview
    CustomizeBack,
    CustomizeReset,
    CustomizeToggleTile(usize),
    CustomizeGrip(usize),
    #[allow(dead_code)]
    CustomizeMoveTileUp(usize),
    #[allow(dead_code)]
    CustomizeMoveTileDown(usize),
    CustomizeRemoveApp(usize),
    // Accessibility subview
    A11yBack,
    A11yMagnifier,
    A11yColorFilters,
    A11yCaptions,
    A11yHighContrast,
    A11yNarrator,
    A11yOsk,
    A11yAllSettings,
    // Studio Effects subview
    StudioBack,
    StudioMicMute,
    StudioOpenCamera,
    StudioCameraSettings,
    // Night Light subview
    NlBack,
    NlToggle,
    NlStrengthSlider,
    NlPresetSubtle,
    NlPresetBalanced,
    NlPresetWarm,
    NlOpenWindowsSettings,
}

/// 2-step `Esc` state transition (`MOTION.md` §2):
/// first `Esc` inside any subpage returns to `CcView::Main`; second `Esc` closes Control Center.
fn handle_escape_step(view: CcView) -> (CcView, bool) {
    match view {
        CcView::Main => (CcView::Main, true),
        CcView::Accessibility | CcView::StudioEffects | CcView::NightLight | CcView::Customize => {
            (CcView::Main, false)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CcHardwareFlags {
    battery_present: bool,
    bt_available: bool,
    wifi_has_adapter: bool,
}

impl Default for CcHardwareFlags {
    fn default() -> Self {
        Self {
            battery_present: true,
            bt_available: true,
            wifi_has_adapter: true,
        }
    }
}

#[derive(Clone)]
struct CcAsyncSnapshot {
    wifi_has_adapter: bool,
    wifi_on: bool,
    wifi_connected: bool,
    wifi_ssid: String,
    ethernet_connected: bool,
    ethernet_name: String,
    bt_available: bool,
    bt_on: bool,
    bt_connected_name: Option<String>,
    camera_in_use: bool,
    mic_muted: bool,
    airplane_mode: bool,
    energy_saver: bool,
    hotspot_supported: bool,
    hotspot_enabled: bool,
    brightness_state: BrightnessState,
    volume: f32,
    muted: bool,
    battery_present: bool,
    battery_pct: u8,
    battery_charging: bool,
    night_light_supported: bool,
    night_light_enabled: bool,
    night_light_strength: f32,
    night_light_kelvin: u32,
    focus_supported: bool,
    dnd_active: bool,
    awake: bool,
    a11y_magnifier: bool,
    color_filters_enabled: bool,
    a11y_captions: bool,
    a11y_high_contrast: bool,
    a11y_narrator: bool,
    a11y_osk: bool,
    media_sessions: Vec<MediaSessionItem>,
}

impl Default for CcAsyncSnapshot {
    fn default() -> Self {
        Self {
            wifi_has_adapter: false,
            wifi_on: false,
            wifi_connected: false,
            wifi_ssid: String::new(),
            ethernet_connected: false,
            ethernet_name: String::new(),
            bt_available: true,
            bt_on: false,
            bt_connected_name: None,
            camera_in_use: false,
            mic_muted: false,
            airplane_mode: false,
            energy_saver: false,
            hotspot_supported: false,
            hotspot_enabled: false,
            brightness_state: BrightnessState::Probing,
            volume: 0.5,
            muted: false,
            battery_present: false,
            battery_pct: 100,
            battery_charging: false,
            night_light_supported: false,
            night_light_enabled: false,
            night_light_strength: 0.58,
            night_light_kelvin: 3400,
            focus_supported: true,
            dnd_active: false,
            awake: false,
            a11y_magnifier: false,
            color_filters_enabled: false,
            a11y_captions: false,
            a11y_high_contrast: false,
            a11y_narrator: false,
            a11y_osk: false,
            media_sessions: Vec::new(),
        }
    }
}

static CC_CACHED_SNAP: Mutex<Option<CcAsyncSnapshot>> = Mutex::new(None);
static CC_PENDING_SNAP: Mutex<Option<CcAsyncSnapshot>> = Mutex::new(None);
static CC_PENDING_ES_OUTCOME: Mutex<Option<EnergySaverToggleOutcome>> = Mutex::new(None);
static NIGHT_LIGHT_WORKER: OnceLock<glass_core::LatestValueWorker<(f32, bool)>> = OnceLock::new();

fn submit_night_light_strength(clamped: f32, auto_enable: bool) {
    let worker = NIGHT_LIGHT_WORKER.get_or_init(|| {
        glass_core::LatestValueWorker::spawn("glass-nightlight-worker", |(strength, enable)| {
            let _ = set_night_light_strength_live(strength, enable);
        })
    });
    worker.submit((clamped, auto_enable));
}

struct CachedCcFonts {
    gfx_gen: u64,
    ts_q: u16,
    rtl: bool,
    title: IDWriteTextFormat,
    sub: IDWriteTextFormat,
    sub_trailing: IDWriteTextFormat,
    label: IDWriteTextFormat,
    badge: IDWriteTextFormat,
}

/// Releases cached Control Center snapshots on shutdown.
pub fn clear_control_center_caches() {
    if let Ok(mut g) = CC_CACHED_SNAP.lock() {
        *g = None;
    }
    if let Ok(mut g) = CC_PENDING_SNAP.lock() {
        *g = None;
    }
}

fn collect_cc_snapshot_fast() -> CcAsyncSnapshot {
    let (wifi_has_adapter, wifi_on, wifi_connected, ethernet_connected) =
        get_cached_network_state();
    let (bt_available, bt_on) = query_bluetooth_radio_state();
    let bt_connected_name = bt_tile_label(get_cached_bt_devices().unwrap_or_default());
    let (volume, muted) = get_master_volume().unwrap_or((0.5, false));
    let (_, mic_muted) = get_master_mic_volume().unwrap_or((1.0, false));
    let bat = get_battery_details();
    let focus_supported = is_focus_dnd_supported();
    let dnd_active = if focus_supported {
        is_focus_dnd_active()
    } else {
        false
    };
    let energy_saver = bat.battery_saver || is_energy_saver_effective();
    let (nl_strength, nl_kelvin) = get_night_light_strength();
    CcAsyncSnapshot {
        wifi_has_adapter,
        wifi_on,
        wifi_connected,
        wifi_ssid: String::new(),
        ethernet_connected,
        ethernet_name: String::new(),
        bt_available,
        bt_on,
        bt_connected_name,
        camera_in_use: is_camera_in_use(),
        mic_muted,
        airplane_mode: query_airplane_mode_effective(),
        energy_saver,
        hotspot_supported: false,
        hotspot_enabled: false,
        brightness_state: get_ddc_brightness_state(),
        volume: volume.clamp(0.0, 1.0),
        muted,
        battery_present: bat.present,
        battery_pct: bat.percent,
        battery_charging: bat.is_charging,
        night_light_supported: is_night_light_supported(),
        night_light_enabled: is_night_light_enabled().unwrap_or(false),
        night_light_strength: nl_strength,
        night_light_kelvin: nl_kelvin,
        focus_supported,
        dnd_active,
        awake: is_awake_enabled(),
        a11y_magnifier: is_magnifier_running(),
        color_filters_enabled: is_color_filters_enabled(),
        a11y_captions: is_live_captions_running(),
        a11y_high_contrast: is_high_contrast_enabled(),
        a11y_narrator: is_narrator_running(),
        a11y_osk: is_osk_running(),
        media_sessions: Vec::new(),
    }
}

fn collect_cc_snapshot_full() -> CcAsyncSnapshot {
    let mut snap = collect_cc_snapshot_fast();
    let wifi = get_network_summary_no_location();
    snap.wifi_has_adapter = wifi.has_wifi_adapter;
    snap.wifi_on = wifi.radio_on;
    snap.wifi_connected = wifi.wifi_connected;
    snap.wifi_ssid = wifi.wifi_name;
    snap.ethernet_connected = wifi.ethernet_connected;
    snap.ethernet_name = wifi.ethernet_name;

    let (hs_sup, hs_on) = get_mobile_hotspot_state();
    snap.hotspot_supported = hs_sup;
    snap.hotspot_enabled = hs_on;

    let bt_devs = list_bluetooth_devices(false);
    snap.bt_connected_name = bt_tile_label(bt_devs);
    snap.media_sessions = query_all_media_sessions_with_artwork();
    snap
}

/// The first connected device on the Bluetooth tile, `+N` standing for the others.
fn bt_tile_label(devices: Vec<BtDeviceInfo>) -> Option<String> {
    let mut connected = devices
        .into_iter()
        .filter(|d| d.state == BtConnectionState::Connected);
    let first = connected.next()?;
    let mut label = match first.battery_pct {
        Some(pct) => format!("{} · {pct}%", first.name),
        None => first.name,
    };
    let others = connected.count();
    if others > 0 {
        label.push_str(&format!(" +{others}"));
    }
    Some(label)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum CcOpKey {
    MediaRefresh,
    WifiRadio,
    BtRadio,
    Airplane,
    EnergySaver,
    NightLight,
    FocusDnd,
    Hotspot,
    A11yMagnifier,
    A11yColorFilters,
    A11yCaptions,
    A11yHighContrast,
    A11yNarrator,
    A11yOsk,
    StudioMicMute,
}

#[derive(Debug, Clone, Copy)]
enum CcOp {
    MediaRefresh(isize),
    WifiRadio(isize, bool),
    BtRadio(isize, bool),
    Airplane(isize, bool),
    EnergySaver(isize, bool),
    NightLight(isize, bool),
    FocusDnd(isize, bool),
    Hotspot(isize, bool),
    Toggle(isize, CcOpKey),
}

struct CcOpsQueue {
    order: Vec<CcOpKey>,
    slots: HashMap<CcOpKey, CcOp>,
}

static CC_OPS_WORKER: OnceLock<Arc<(Mutex<CcOpsQueue>, Condvar)>> = OnceLock::new();
static CC_REFRESH_WORKER: OnceLock<glass_core::LatestValueWorker<isize>> = OnceLock::new();

fn spawn_async_refresh(hwnd_raw: isize) {
    let worker = CC_REFRESH_WORKER.get_or_init(|| {
        glass_core::LatestValueWorker::spawn("glass-cc-refresh-worker", |target_hwnd_raw: isize| {
            let snap = collect_cc_snapshot_full();
            if !CC_OPEN.load(Ordering::SeqCst) {
                return;
            }
            if let Ok(mut pending) = CC_PENDING_SNAP.lock() {
                *pending = Some(snap);
            }
            unsafe {
                let hwnd = HWND(target_hwnd_raw as *mut _);
                if IsWindow(hwnd).as_bool() {
                    let _ = PostMessageW(hwnd, WM_APP_CC_ASYNC_READY, WPARAM(0), LPARAM(0));
                }
            }
        })
    });
    worker.submit(hwnd_raw);
}

fn submit_cc_op(key: CcOpKey, op: CcOp) {
    let state = CC_OPS_WORKER.get_or_init(|| {
        let shared = Arc::new((
            Mutex::new(CcOpsQueue {
                order: Vec::new(),
                slots: HashMap::new(),
            }),
            Condvar::new(),
        ));
        let bg = Arc::clone(&shared);
        let _ = std::thread::Builder::new()
            .name("glass-cc-ops-worker".to_string())
            .spawn(move || loop {
                let next_op = {
                    let Ok(guard) = bg.0.lock() else {
                        break;
                    };
                    let Ok(mut guard) = bg.1.wait_while(guard, |q| q.order.is_empty()) else {
                        break;
                    };
                    let k = guard.order.remove(0);
                    guard.slots.remove(&k)
                };
                let Some(op) = next_op else {
                    continue;
                };
                let hwnd_raw = match op {
                    CcOp::MediaRefresh(h) => {
                        std::thread::sleep(Duration::from_millis(180));
                        h
                    }
                    CcOp::WifiRadio(h, en) => {
                        let _ = set_wifi_radio_enabled(en);
                        crate::flyouts::invalidate_connectivity_flyout_caches();
                        h
                    }
                    CcOp::BtRadio(h, en) => {
                        let _ = set_bluetooth_radio_enabled(en);
                        crate::flyouts::invalidate_connectivity_flyout_caches();
                        h
                    }
                    CcOp::Airplane(h, en) => {
                        let _ = set_airplane_mode_enabled(en);
                        h
                    }
                    CcOp::EnergySaver(h, en) => {
                        let outcome = toggle_energy_saver_detailed(en);
                        if let Ok(mut g) = CC_PENDING_ES_OUTCOME.lock() {
                            *g = Some(outcome);
                        }
                        h
                    }
                    CcOp::NightLight(h, en) => {
                        let _ = set_night_light_enabled(en);
                        h
                    }
                    CcOp::FocusDnd(h, en) => {
                        let _ = set_focus_dnd_active(en);
                        h
                    }
                    CcOp::Hotspot(h, en) => {
                        let _ = set_mobile_hotspot_enabled(en);
                        h
                    }
                    CcOp::Toggle(h, tk) => {
                        match tk {
                            CcOpKey::A11yMagnifier => {
                                let _ = toggle_magnifier();
                            }
                            CcOpKey::A11yColorFilters => {
                                let _ = toggle_color_filters();
                            }
                            CcOpKey::A11yCaptions => {
                                let _ = toggle_live_captions();
                            }
                            CcOpKey::A11yHighContrast => {
                                let _ = toggle_high_contrast();
                            }
                            CcOpKey::A11yNarrator => {
                                let _ = toggle_narrator();
                            }
                            CcOpKey::A11yOsk => {
                                let _ = toggle_osk();
                            }
                            CcOpKey::StudioMicMute => {
                                toggle_master_mic_mute();
                            }
                            _ => {}
                        }
                        h
                    }
                };
                spawn_async_refresh(hwnd_raw);
            });
        shared
    });
    if let Ok(mut q) = state.0.lock() {
        if !q.slots.contains_key(&key) {
            q.order.push(key);
        }
        // Coalesce rapid repeated toggles of the same control to the latest desired value.
        q.slots.insert(key, op);
        state.1.notify_one();
    }
}

#[derive(Clone)]
struct CcCustomizeRow {
    row_rect: D2D_RECT_F,
    label: String,
    kind: CcCustomizeRowKind,
}

#[derive(Clone, Copy)]
enum CcCustomizeRowKind {
    Tile {
        idx: usize,
        visible: bool,
        grip_rect: D2D_RECT_F,
        toggle_rect: D2D_RECT_F,
    },
    AddApp,
    CustomApp {
        app_idx: usize,
        remove_rect: D2D_RECT_F,
    },
}

#[derive(Clone)]
struct CcLayout {
    total_height: f32,
    media_rect: Option<D2D_RECT_F>,
    media_pill_rect: Option<D2D_RECT_F>,
    media_art_rect: Option<D2D_RECT_F>,
    media_info_rect: Option<D2D_RECT_F>,
    media_prev_rect: Option<D2D_RECT_F>,
    media_play_rect: Option<D2D_RECT_F>,
    media_next_rect: Option<D2D_RECT_F>,
    media_open_rect: Option<D2D_RECT_F>,
    media_divider_y: Option<f32>,
    panel_top: f32,
    grid_area: Option<D2D_RECT_F>,
    tiles: Vec<(CcHitTarget, Option<CcHitTarget>, D2D_RECT_F, D2D_RECT_F)>,
    pager_dots: Vec<(usize, D2D_RECT_F)>,
    sliders_divider_y: Option<f32>,
    sliders_visible: bool,
    bright_slider_rect: D2D_RECT_F,
    bright_pct_rect: D2D_RECT_F,
    display_drill_rect: D2D_RECT_F,
    mute_btn_rect: D2D_RECT_F,
    vol_slider_rect: D2D_RECT_F,
    vol_pct_rect: D2D_RECT_F,
    vol_mixer_rect: D2D_RECT_F,
    apps_divider_y: Option<f32>,
    custom_app_rects: Vec<(usize, D2D_RECT_F, D2D_RECT_F)>,
    add_app_rect: Option<D2D_RECT_F>,
    footer_divider_y: f32,
    battery_pill_rect: Option<D2D_RECT_F>,
    edit_controls_rect: D2D_RECT_F,
    power_btn_rect: D2D_RECT_F,
    settings_btn_rect: D2D_RECT_F,
    #[allow(dead_code)]
    subpage_header_bottom: Option<f32>,
    subpage_back_rect: Option<D2D_RECT_F>,
    subpage_gear_rect: Option<(CcHitTarget, D2D_RECT_F)>,
    subpage_rows: Vec<(CcHitTarget, D2D_RECT_F)>,
    customize_reset_rect: Option<D2D_RECT_F>,
    customize_rows: Vec<CcCustomizeRow>,
    customize_total_items: usize,
    customize_visible_items: usize,
}

fn tile_def_from_id(id: &str) -> Option<(CcHitTarget, Option<CcHitTarget>)> {
    match id {
        "wifi" => Some((CcHitTarget::WifiToggle, Some(CcHitTarget::WifiOpen))),
        "bluetooth" => Some((CcHitTarget::BtToggle, Some(CcHitTarget::BtOpen))),
        "studio" => Some((CcHitTarget::StudioEffects, None)),
        "airplane" => Some((CcHitTarget::Airplane, None)),
        "accessibility" => Some((CcHitTarget::Accessibility, None)),
        "energy_saver" => Some((CcHitTarget::EnergySaver, None)),
        "night_light" => Some((CcHitTarget::NightLight, Some(CcHitTarget::NightLightOpen))),
        "focus_dnd" => Some((CcHitTarget::FocusDnd, None)),
        "hotspot" => Some((CcHitTarget::Hotspot, None)),
        "projection" => Some((CcHitTarget::Projection, Some(CcHitTarget::ProjectionOpen))),
        "theme" => Some((CcHitTarget::ThemeToggle, None)),
        "awake" => Some((CcHitTarget::Awake, None)),
        _ => None,
    }
}

fn tile_display_name(id: &str, lang: UiLang) -> String {
    match id {
        "wifi" => lang.t("mod.wifi").to_string(),
        "bluetooth" => lang.t("mod.bluetooth").to_string(),
        "studio" => lang.t("cc.studio_effects").to_string(),
        "airplane" => lang.t("cc.airplane_mode").to_string(),
        "accessibility" => lang.t("cc.accessibility").to_string(),
        "energy_saver" => lang.t("cc.energy_saver").to_string(),
        "night_light" => lang.t("cc.night_light").to_string(),
        "focus_dnd" => lang.t("cc.focus_dnd").to_string(),
        "hotspot" => lang.t("cc.hotspot").to_string(),
        "projection" => lang.t("cc.project").to_string(),
        "theme" => lang.t("cc.theme_dark").to_string(),
        "awake" => lang.t("cc.keep_awake").to_string(),
        other => other.to_string(),
    }
}

/// Filters visible tiles for the active hardware matrix without mutating user preferences.
fn visible_tile_ids_for_hw(cfg: &ControlCenterConfig, hw: CcHardwareFlags) -> Vec<String> {
    cfg.visible_tiles()
        .into_iter()
        .filter(|id| match id.as_str() {
            "energy_saver" => hw.battery_present,
            "bluetooth" => hw.bt_available,
            _ => true,
        })
        .collect()
}

fn page_count_for_hw(cfg: &ControlCenterConfig, hw: CcHardwareFlags) -> usize {
    let n = visible_tile_ids_for_hw(cfg, hw).len().max(1);
    n.div_ceil(6)
}

#[cfg(test)]
fn page_count_for_cfg(cfg: &ControlCenterConfig) -> usize {
    page_count_for_hw(cfg, CcHardwareFlags::default())
}

fn page_tile_defs_for_hw(
    cfg: &ControlCenterConfig,
    hw: CcHardwareFlags,
    page: usize,
) -> Vec<(CcHitTarget, Option<CcHitTarget>)> {
    let vis = visible_tile_ids_for_hw(cfg, hw);
    let start = page.saturating_mul(6);
    if start >= vis.len() {
        return Vec::new();
    }
    let end = (start + 6).min(vis.len());
    vis[start..end]
        .iter()
        .filter_map(|id| tile_def_from_id(id))
        .collect()
}

fn all_tile_defs(page: usize) -> Vec<(CcHitTarget, Option<CcHitTarget>)> {
    let all_cfg = ControlCenterConfig {
        hidden_tiles: Vec::new(),
        ..ControlCenterConfig::default()
    };
    page_tile_defs_for_hw(&all_cfg, CcHardwareFlags::default(), page)
}

#[cfg(test)]
fn page_tile_defs(page: usize) -> Vec<(CcHitTarget, Option<CcHitTarget>)> {
    page_tile_defs_for_hw(
        &ControlCenterConfig::default(),
        CcHardwareFlags::default(),
        page,
    )
}

fn build_tiles_for_page(
    width: f32,
    gy: f32,
    cfg: &ControlCenterConfig,
    hw: CcHardwareFlags,
    page: usize,
) -> (
    D2D_RECT_F,
    Vec<(CcHitTarget, Option<CcHitTarget>, D2D_RECT_F, D2D_RECT_F)>,
) {
    let page_count = page_count_for_hw(cfg, hw);
    let defs = page_tile_defs_for_hw(cfg, hw, page);
    let cols = 3usize;
    let rows = if page_count == 1 && defs.len() <= 3 {
        1usize
    } else {
        2usize
    };
    // Full-width centered 3x2 grid (vertical right-side pager rail removed per Sheet 03).
    let grid_w = width - OUTER_PAD * 2.0;
    let col_w = (grid_w - TILE_GAP_X * (cols as f32 - 1.0)) / cols as f32;
    let grid_h = TILE_CELL_H * rows as f32 + if rows > 1 { TILE_GAP_Y } else { 0.0 };
    let grid_area = D2D_RECT_F {
        left: OUTER_PAD,
        top: gy,
        right: OUTER_PAD + grid_w,
        bottom: gy + grid_h,
    };
    let mut tiles = Vec::with_capacity(defs.len());
    for (i, &(primary, secondary)) in defs.iter().enumerate() {
        let r = i / cols;
        let c = i % cols;
        let bx = OUTER_PAD + c as f32 * (col_w + TILE_GAP_X);
        let by = gy + r as f32 * (TILE_CELL_H + TILE_GAP_Y);
        let btn_rect = D2D_RECT_F {
            left: bx,
            top: by,
            right: bx + col_w,
            bottom: by + TILE_BTN_H,
        };
        let label_rect = D2D_RECT_F {
            left: bx - 3.0,
            top: by + TILE_BTN_H + 5.0,
            right: bx + col_w + 3.0,
            bottom: by + TILE_CELL_H + 3.0,
        };
        tiles.push((primary, secondary, btn_rect, label_rect));
    }
    (grid_area, tiles)
}

fn customize_subview_layout(
    width: f32,
    panel_top: f32,
    cfg: &ControlCenterConfig,
    hw: CcHardwareFlags,
    lang: UiLang,
    scroll: usize,
) -> (
    D2D_RECT_F,
    D2D_RECT_F,
    f32,
    Vec<CcCustomizeRow>,
    usize,
    usize,
    f32,
) {
    let hy = panel_top + 10.0;
    let back_rect = D2D_RECT_F {
        left: OUTER_PAD,
        top: hy,
        right: OUTER_PAD + 28.0,
        bottom: hy + 28.0,
    };
    let reset_rect = D2D_RECT_F {
        left: width - OUTER_PAD - 62.0,
        top: hy + 1.0,
        right: width - OUTER_PAD,
        bottom: hy + 27.0,
    };
    let header_bottom = panel_top + SUBPAGE_HEADER_H;

    let order = cfg.normalized_tile_order();
    let mut all_items: Vec<(String, CcCustomizeRowKind)> =
        Vec::with_capacity(order.len() + 1 + cfg.custom_apps.len());
    for (idx, id) in order.iter().enumerate() {
        let display_label = if id == "wifi" && !hw.wifi_has_adapter {
            lang.t("wifi.ethernet").to_string()
        } else {
            tile_display_name(id, lang)
        };
        all_items.push((
            display_label,
            CcCustomizeRowKind::Tile {
                idx,
                visible: !cfg.is_tile_hidden(id),
                grip_rect: D2D_RECT_F::default(),
                toggle_rect: D2D_RECT_F::default(),
            },
        ));
    }
    all_items.push((
        lang.t("cc.add_app_exe").to_string(),
        CcCustomizeRowKind::AddApp,
    ));
    for (app_idx, app) in cfg.custom_apps.iter().enumerate() {
        all_items.push((
            app.name.clone(),
            CcCustomizeRowKind::CustomApp {
                app_idx,
                remove_rect: D2D_RECT_F::default(),
            },
        ));
    }

    let total_items = all_items.len();
    // Variant 1 hides Now Playing & Sliders so Edit Controls breathes cleanly with minimal scrolling.
    const MAX_VISIBLE_ROWS: usize = 12;
    let max_scroll = total_items.saturating_sub(MAX_VISIBLE_ROWS);
    let start = scroll.min(max_scroll);
    let end = (start + MAX_VISIBLE_ROWS).min(total_items);

    let mut ry = header_bottom + 4.0;
    let row_h = 33.0_f32;
    let mut rows = Vec::with_capacity(end.saturating_sub(start));
    for (label, kind) in all_items
        .into_iter()
        .skip(start)
        .take(end.saturating_sub(start))
    {
        let rr = D2D_RECT_F {
            left: OUTER_PAD,
            top: ry,
            right: width - OUTER_PAD,
            bottom: ry + row_h,
        };
        let resolved_kind = match kind {
            CcCustomizeRowKind::Tile { idx, visible, .. } => {
                let grip_rect = D2D_RECT_F {
                    left: rr.left,
                    top: rr.top,
                    right: rr.left + 26.0,
                    bottom: rr.bottom,
                };
                let toggle_rect = D2D_RECT_F {
                    left: rr.right - 38.0,
                    top: rr.top + 4.0,
                    right: rr.right,
                    bottom: rr.bottom - 4.0,
                };
                CcCustomizeRowKind::Tile {
                    idx,
                    visible,
                    grip_rect,
                    toggle_rect,
                }
            }
            CcCustomizeRowKind::AddApp => CcCustomizeRowKind::AddApp,
            CcCustomizeRowKind::CustomApp { app_idx, .. } => {
                let remove_rect = D2D_RECT_F {
                    left: rr.right - 28.0,
                    top: rr.top + 3.0,
                    right: rr.right - 2.0,
                    bottom: rr.bottom - 3.0,
                };
                CcCustomizeRowKind::CustomApp {
                    app_idx,
                    remove_rect,
                }
            }
        };
        rows.push(CcCustomizeRow {
            row_rect: rr,
            label,
            kind: resolved_kind,
        });
        ry += row_h;
    }

    let visible_items = rows.len();
    (
        back_rect,
        reset_rect,
        header_bottom,
        rows,
        total_items,
        visible_items,
        ry + 6.0,
    )
}

fn subview_rows_for(
    width: f32,
    panel_top: f32,
    view: CcView,
) -> (
    D2D_RECT_F,
    Option<(CcHitTarget, D2D_RECT_F)>,
    f32,
    Vec<(CcHitTarget, D2D_RECT_F)>,
    f32,
) {
    let hy = panel_top + 10.0;
    let back_rect = D2D_RECT_F {
        left: OUTER_PAD,
        top: hy,
        right: OUTER_PAD + 28.0,
        bottom: hy + 28.0,
    };
    let header_gear_rect = D2D_RECT_F {
        left: width - OUTER_PAD - 28.0,
        top: hy,
        right: width - OUTER_PAD,
        bottom: hy + 28.0,
    };
    let header_bottom = panel_top + SUBPAGE_HEADER_H;
    let mut ry = header_bottom + 6.0;
    let mut rows = Vec::new();
    let mut gear_action = None;
    match view {
        CcView::Accessibility => {
            gear_action = Some((CcHitTarget::A11yAllSettings, header_gear_rect));
            let row_targets = [
                CcHitTarget::A11yMagnifier,
                CcHitTarget::A11yColorFilters,
                CcHitTarget::A11yCaptions,
                CcHitTarget::A11yHighContrast,
                CcHitTarget::A11yNarrator,
                CcHitTarget::A11yOsk,
            ];
            for t in row_targets {
                let h = 38.0;
                rows.push((
                    t,
                    D2D_RECT_F {
                        left: OUTER_PAD,
                        top: ry,
                        right: width - OUTER_PAD,
                        bottom: ry + h,
                    },
                ));
                ry += h;
            }
        }
        CcView::StudioEffects => {
            gear_action = Some((CcHitTarget::StudioCameraSettings, header_gear_rect));
            let row_targets = [CcHitTarget::StudioMicMute, CcHitTarget::StudioOpenCamera];
            for t in row_targets {
                let h = 40.0;
                rows.push((
                    t,
                    D2D_RECT_F {
                        left: OUTER_PAD,
                        top: ry,
                        right: width - OUTER_PAD,
                        bottom: ry + h,
                    },
                ));
                ry += h;
            }
        }
        CcView::NightLight => {
            gear_action = Some((CcHitTarget::NlOpenWindowsSettings, header_gear_rect));
            // Header inline On/Off switch sits neatly to the left of the hollow settings gear.
            rows.push((
                CcHitTarget::NlToggle,
                D2D_RECT_F {
                    left: header_gear_rect.left - 44.0,
                    top: hy,
                    right: header_gear_rect.left - 8.0,
                    bottom: hy + 28.0,
                },
            ));
            // Warmth slider (caption sits neatly above track)
            ry += 28.0;
            rows.push((
                CcHitTarget::NlStrengthSlider,
                D2D_RECT_F {
                    left: OUTER_PAD,
                    top: ry,
                    right: width - OUTER_PAD,
                    bottom: ry + 32.0,
                },
            ));
            ry += 44.0;
            // Three compact warmth presets
            let total_w = width - OUTER_PAD * 2.0;
            let gap = 8.0_f32;
            let pill_w = (total_w - gap * 2.0) / 3.0;
            for (idx, target) in [
                CcHitTarget::NlPresetSubtle,
                CcHitTarget::NlPresetBalanced,
                CcHitTarget::NlPresetWarm,
            ]
            .into_iter()
            .enumerate()
            {
                let px = OUTER_PAD + idx as f32 * (pill_w + gap);
                rows.push((
                    target,
                    D2D_RECT_F {
                        left: px,
                        top: ry,
                        right: px + pill_w,
                        bottom: ry + 32.0,
                    },
                ));
            }
            ry += 40.0;
        }
        CcView::Main | CcView::Customize => {}
    }
    (back_rect, gear_action, header_bottom, rows, ry + 8.0)
}

#[cfg(test)]
fn compute_layout_for(
    width: f32,
    has_media: bool,
    view: CcView,
    page: usize,
    battery_present: bool,
    cc_cfg: &ControlCenterConfig,
    lang: UiLang,
    customize_scroll: usize,
) -> CcLayout {
    compute_layout_for_hw(
        width,
        has_media,
        view,
        page,
        CcHardwareFlags {
            battery_present,
            bt_available: true,
            wifi_has_adapter: true,
        },
        cc_cfg,
        lang,
        customize_scroll,
    )
}

fn compute_layout_for_hw(
    width: f32,
    has_media: bool,
    view: CcView,
    page: usize,
    hw: CcHardwareFlags,
    cc_cfg: &ControlCenterConfig,
    lang: UiLang,
    customize_scroll: usize,
) -> CcLayout {
    let mut y = 0.0_f32;
    let mut media_rect = None;
    let mut media_pill_rect = None;
    let mut media_art_rect = None;
    let mut media_info_rect = None;
    let mut media_prev_rect = None;
    let mut media_play_rect = None;
    let mut media_next_rect = None;
    let mut media_open_rect = None;
    let mut media_divider_y = None;

    // Variant 1 Full Subpage Morph: hide Now Playing and Sliders inside focused subpages!
    let is_main = view == CcView::Main;

    if is_main && has_media && cc_cfg.show_media_card {
        let mr = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: width,
            bottom: MEDIA_ROW_H,
        };
        media_rect = Some(mr);
        let art_y = MEDIA_TOP_PAD;
        let art_r = D2D_RECT_F {
            left: OUTER_PAD,
            top: art_y,
            right: OUTER_PAD + MEDIA_ART_SZ,
            bottom: art_y + MEDIA_ART_SZ,
        };
        media_art_rect = Some(art_r);

        // Right-aligned compact transport cluster: [|<] (>) [>|] [>]
        let cy = art_y + MEDIA_ART_SZ * 0.5;
        let chev_r = D2D_RECT_F {
            left: width - OUTER_PAD - 14.0,
            top: cy - 12.0,
            right: width - OUTER_PAD + 2.0,
            bottom: cy + 12.0,
        };
        let next_r = D2D_RECT_F {
            left: chev_r.left - 22.0,
            top: cy - 12.0,
            right: chev_r.left - 2.0,
            bottom: cy + 12.0,
        };
        let play_r = D2D_RECT_F {
            left: next_r.left - 32.0,
            top: cy - 14.0,
            right: next_r.left - 4.0,
            bottom: cy + 14.0,
        };
        let prev_r = D2D_RECT_F {
            left: play_r.left - 24.0,
            top: cy - 12.0,
            right: play_r.left - 4.0,
            bottom: cy + 12.0,
        };
        media_open_rect = Some(chev_r);
        media_next_rect = Some(next_r);
        media_play_rect = Some(play_r);
        media_prev_rect = Some(prev_r);

        let info_left = art_r.right + 12.0;
        let info_right = (prev_r.left - 8.0).max(info_left + 40.0);
        media_pill_rect = Some(D2D_RECT_F {
            left: info_left,
            top: art_y - 1.0,
            right: info_right.min(info_left + 128.0),
            bottom: art_y + 14.0,
        });
        media_info_rect = Some(D2D_RECT_F {
            left: info_left,
            top: art_y + 13.0,
            right: info_right,
            bottom: art_r.bottom + 1.0,
        });
        y = MEDIA_ROW_H;
        media_divider_y = Some(y);
    }

    let panel_top = y;
    let mut tiles = Vec::new();
    let mut pager_dots = Vec::new();
    let mut grid_area = None;
    let mut subpage_header_bottom = None;
    let mut subpage_back_rect = None;
    let mut subpage_gear_rect = None;
    let mut subpage_rows = Vec::new();
    let mut customize_reset_rect = None;
    let mut customize_rows = Vec::new();
    let mut customize_total_items = 0usize;
    let mut customize_visible_items = 0usize;

    match view {
        CcView::Main => {
            let gy = panel_top + GRID_PAD_TOP;
            let p_count = page_count_for_hw(cc_cfg, hw);
            let clamped_page = page.min(p_count.saturating_sub(1));
            let (ga, t) = build_tiles_for_page(width, gy, cc_cfg, hw, clamped_page);
            let grid_h = ga.bottom - ga.top;
            grid_area = Some(ga);
            tiles = t;
            y = gy + grid_h;

            if p_count > 1 {
                let dots_cy = y + 10.0;
                let dot_step = 11.0_f32;
                let total_w = (p_count.saturating_sub(1)) as f32 * dot_step;
                let start_cx = (width - total_w) * 0.5;
                for p_idx in 0..p_count {
                    let cx = start_cx + p_idx as f32 * dot_step;
                    pager_dots.push((
                        p_idx,
                        D2D_RECT_F {
                            left: cx - 5.0,
                            top: dots_cy - 6.0,
                            right: cx + 5.0,
                            bottom: dots_cy + 6.0,
                        },
                    ));
                }
                y += PAGER_BAR_H;
            }
            y += GRID_PAD_BOT;
        }
        CcView::Accessibility | CcView::StudioEffects | CcView::NightLight => {
            let (back_r, gear_r, hdr_bot, rows, next_y) = subview_rows_for(width, panel_top, view);
            subpage_back_rect = Some(back_r);
            subpage_gear_rect = gear_r;
            subpage_header_bottom = Some(hdr_bot);
            subpage_rows = rows;
            y = next_y;
        }
        CcView::Customize => {
            let (back_r, reset_r, hdr_bot, rows, tot, vis, next_y) =
                customize_subview_layout(width, panel_top, cc_cfg, hw, lang, customize_scroll);
            subpage_back_rect = Some(back_r);
            customize_reset_rect = Some(reset_r);
            subpage_header_bottom = Some(hdr_bot);
            customize_rows = rows;
            customize_total_items = tot;
            customize_visible_items = vis;
            y = next_y;
        }
    }

    let mut sliders_divider_y = None;
    let mut bright_slider_rect = D2D_RECT_F::default();
    let mut bright_pct_rect = D2D_RECT_F::default();
    let mut display_drill_rect = D2D_RECT_F::default();
    let mut mute_btn_rect = D2D_RECT_F::default();
    let mut vol_slider_rect = D2D_RECT_F::default();
    let mut vol_pct_rect = D2D_RECT_F::default();
    let mut vol_mixer_rect = D2D_RECT_F::default();

    if is_main {
        sliders_divider_y = Some(y);
        y += SLIDERS_PAD_V;
        let drill_w = 42.0_f32;
        let drill_h = 32.0_f32;
        let pct_w = 34.0_f32;
        let row_gap = 8.0_f32;

        // Brightness row: [Hero Spatial Slider] [65%] [[🖥 >]]
        display_drill_rect = D2D_RECT_F {
            left: width - OUTER_PAD - drill_w,
            top: y + (SLIDER_ROW_H - drill_h) * 0.5,
            right: width - OUTER_PAD,
            bottom: y + (SLIDER_ROW_H + drill_h) * 0.5,
        };
        bright_pct_rect = D2D_RECT_F {
            left: display_drill_rect.left - row_gap - pct_w,
            top: y,
            right: display_drill_rect.left - row_gap,
            bottom: y + SLIDER_ROW_H,
        };
        bright_slider_rect = D2D_RECT_F {
            left: OUTER_PAD,
            top: y,
            right: bright_pct_rect.left - row_gap,
            bottom: y + SLIDER_ROW_H,
        };
        y += SLIDER_ROW_H + SLIDER_ROW_GAP;

        // Volume row: [Hero Spatial Slider w/ left mute icon region] [40%] [[🎚 >]]
        vol_mixer_rect = D2D_RECT_F {
            left: width - OUTER_PAD - drill_w,
            top: y + (SLIDER_ROW_H - drill_h) * 0.5,
            right: width - OUTER_PAD,
            bottom: y + (SLIDER_ROW_H + drill_h) * 0.5,
        };
        vol_pct_rect = D2D_RECT_F {
            left: vol_mixer_rect.left - row_gap - pct_w,
            top: y,
            right: vol_mixer_rect.left - row_gap,
            bottom: y + SLIDER_ROW_H,
        };
        vol_slider_rect = D2D_RECT_F {
            left: OUTER_PAD,
            top: y,
            right: vol_pct_rect.left - row_gap,
            bottom: y + SLIDER_ROW_H,
        };
        mute_btn_rect = D2D_RECT_F {
            left: vol_slider_rect.left,
            top: vol_slider_rect.top,
            right: vol_slider_rect.left + 32.0,
            bottom: vol_slider_rect.bottom,
        };
        y += SLIDER_ROW_H + SLIDERS_PAD_V;
    }

    // Quick-Launch Custom Apps row (directly on shell separated by hairline, Main only)
    let mut apps_divider_y = None;
    let mut custom_app_rects = Vec::new();
    let mut add_app_rect = None;
    if is_main && !cc_cfg.custom_apps.is_empty() {
        apps_divider_y = Some(y);
        let app_count = cc_cfg.custom_apps.len();
        let cols = 5usize;
        let show_add = app_count < 16;
        let total_slots = app_count + usize::from(show_add);
        let rows = total_slots.div_ceil(cols).min(3);
        let inner_w = width - OUTER_PAD * 2.0;
        let gap_x = 8.0_f32;
        let cell_w = (inner_w - gap_x * (cols as f32 - 1.0)) / cols as f32;
        let icon_sz = 38.0_f32;
        let row_h = icon_sz + 18.0;
        let gap_y = 6.0_f32;
        let start_y = y + 12.0;
        let max_slots = (rows * cols).min(total_slots);
        for slot in 0..max_slots {
            let r = slot / cols;
            let c = slot % cols;
            let cx = OUTER_PAD + c as f32 * (cell_w + gap_x) + cell_w * 0.5;
            let top = start_y + r as f32 * (row_h + gap_y);
            let btn_r = D2D_RECT_F {
                left: cx - icon_sz * 0.5,
                top,
                right: cx + icon_sz * 0.5,
                bottom: top + icon_sz,
            };
            let lbl_r = D2D_RECT_F {
                left: cx - cell_w * 0.5 - 2.0,
                top: btn_r.bottom + 2.0,
                right: cx + cell_w * 0.5 + 2.0,
                bottom: btn_r.bottom + 17.0,
            };
            if slot < app_count {
                custom_app_rects.push((slot, btn_r, lbl_r));
            } else {
                add_app_rect = Some(btn_r);
            }
        }
        y = start_y + rows as f32 * row_h + (rows.saturating_sub(1)) as f32 * gap_y + 10.0;
    }

    // Footer (1 DIP hairline on top; battery pill left [hidden on Desktop PCs!]; 3 circular 28x28 buttons right)
    let footer_divider_y = y;
    let btn_sz = 28.0_f32;
    let btn_top = y + (FOOTER_H - btn_sz) * 0.5;
    let btn_bot = btn_top + btn_sz;
    let battery_pill_rect = hw.battery_present.then_some(D2D_RECT_F {
        left: OUTER_PAD,
        top: btn_top + 1.0,
        right: OUTER_PAD + 74.0,
        bottom: btn_bot - 1.0,
    });
    let settings_btn_rect = D2D_RECT_F {
        left: width - OUTER_PAD - btn_sz,
        top: btn_top,
        right: width - OUTER_PAD,
        bottom: btn_bot,
    };
    let power_btn_rect = D2D_RECT_F {
        left: settings_btn_rect.left - 8.0 - btn_sz,
        top: btn_top,
        right: settings_btn_rect.left - 8.0,
        bottom: btn_bot,
    };
    // Circular 28x28 pencil button on Main/subviews; ONE solid Primary CTA `Done` pill inside Customize.
    let edit_controls_rect = if view == CcView::Customize {
        let right = power_btn_rect.left - 8.0;
        let min_left = battery_pill_rect
            .map(|b| b.right + 10.0)
            .unwrap_or(OUTER_PAD);
        D2D_RECT_F {
            left: (right - 72.0).max(min_left),
            top: btn_top,
            right,
            bottom: btn_bot,
        }
    } else {
        D2D_RECT_F {
            left: power_btn_rect.left - 8.0 - btn_sz,
            top: btn_top,
            right: power_btn_rect.left - 8.0,
            bottom: btn_bot,
        }
    };
    y += FOOTER_H;

    CcLayout {
        total_height: y,
        media_rect,
        media_pill_rect,
        media_art_rect,
        media_info_rect,
        media_prev_rect,
        media_play_rect,
        media_next_rect,
        media_open_rect,
        media_divider_y,
        panel_top,
        grid_area,
        tiles,
        pager_dots,
        sliders_divider_y,
        sliders_visible: is_main,
        bright_slider_rect,
        bright_pct_rect,
        display_drill_rect,
        mute_btn_rect,
        vol_slider_rect,
        vol_pct_rect,
        vol_mixer_rect,
        apps_divider_y,
        custom_app_rects,
        add_app_rect,
        footer_divider_y,
        battery_pill_rect,
        edit_controls_rect,
        power_btn_rect,
        settings_btn_rect,
        subpage_header_bottom,
        subpage_back_rect,
        subpage_gear_rect,
        subpage_rows,
        customize_reset_rect,
        customize_rows,
        customize_total_items,
        customize_visible_items,
    }
}

fn rect_contains(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

unsafe fn draw_hairline_h(
    surface: &GfxSurface,
    x0: f32,
    x1: f32,
    y: f32,
    t: &DesignTokens,
    alpha: f32,
) {
    let base = if t.dark {
        HAIRLINE_DARK
    } else {
        HAIRLINE_LIGHT
    };
    if let Ok(b) = surface.get_or_create_brush(color_with_alpha(base, base.a * alpha)) {
        let py = y.round() + 0.5;
        surface.d2d_ctx.DrawLine(
            D2D_POINT_2F { x: x0, y: py },
            D2D_POINT_2F { x: x1, y: py },
            &b,
            1.0,
            None,
        );
    }
}

/// Sheet 02/03 Hero Spatial Slider: flush-capsule white fill inside frosted track, icon inside left,
/// NO black numbers inside fill (tabular `%` is rendered outside right!).
unsafe fn draw_hero_spatial_slider(
    surface: &GfxSurface,
    rect: D2D_RECT_F,
    value: f32,
    enabled: bool,
    t: &DesignTokens,
    alpha: f32,
    is_volume: bool,
    muted: bool,
) {
    let ctx = &surface.d2d_ctx;
    let h = (rect.bottom - rect.top).max(20.0);
    let rad = h * 0.5;
    let rr = D2D1_ROUNDED_RECT {
        rect,
        radiusX: rad,
        radiusY: rad,
    };
    let track_bg = if t.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: (if enabled { 0.085 } else { 0.11 }) * alpha,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: (if enabled { 0.08 } else { 0.09 }) * alpha,
        }
    };
    let track_border = if t.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: (if enabled { 0.10 } else { 0.20 }) * alpha,
        }
    } else {
        D2D1_COLOR_F {
            r: 12.0 / 255.0,
            g: 14.0 / 255.0,
            b: 18.0 / 255.0,
            a: (if enabled { 0.08 } else { 0.16 }) * alpha,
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
        let fill_c = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.94 * alpha,
        };
        if let Ok(fb) = surface.get_or_create_brush(fill_c) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: fill_r,
                    radiusX: rad,
                    radiusY: rad,
                },
                &fb,
            );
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
        color_with_alpha(t.text, 0.72 * alpha)
    } else if is_volume && muted {
        color_with_alpha(t.danger, 0.94 * alpha)
    } else {
        color_with_alpha(t.text, 0.72 * alpha)
    };
    if is_volume {
        let _ = draw_vec_speaker(surface, icx, icy, 14.5, icon_c, muted);
    } else {
        let _ = draw_vec_sun(surface, icx, icy, 14.5, icon_c);
    }
}

struct ControlCenterState {
    hwnd: HWND,
    comp_blur: Option<RoundedBlurBackdrop>,
    backdrop: Option<GlassBackdropWindow>,
    surface: GfxSurface,
    switch_anims: RefCell<ControlAnims>,
    cached_fonts: RefCell<Option<CachedCcFonts>>,
    lang: UiLang,
    theme_cfg: ThemeConfig,
    tokens: DesignTokens,
    prev_tokens: DesignTokens,
    theme_morph: f32,
    theme_icon_spin: f32,
    initial_dark_mode: bool,
    on_theme_live: Option<Box<dyn FnMut(bool)>>,
    pending_theme_live: Option<bool>,
    dpi: f32,
    monitor_work_rect: RECT,
    anchor_right_px: i32,
    anchor_bottom_px: i32,
    width: f32,
    height: f32,
    x_px: i32,
    target_y_px: i32,
    last_pos_y_px: i32,
    last_pos_h_px: i32,
    w_px: i32,
    h_px: i32,
    tracking_mouse: bool,
    cursor_dip: (f32, f32),
    view: CcView,
    last_subview: CcView,
    page: usize,
    cc_cfg: ControlCenterConfig,
    initial_cc_cfg: ControlCenterConfig,
    custom_app_icons: Vec<Option<IconBitmap>>,
    customize_scroll: usize,
    in_file_dialog: bool,
    pending_pick_app: bool,
    snap: CcAsyncSnapshot,
    media_idx: usize,
    media_art_bitmaps: Vec<Option<IconBitmap>>,
    hovered_target: Option<CcHitTarget>,
    hover_fade: RefCell<glass_gfx::HoverFade<CcHitTarget>>,
    pressed_target: Option<CcHitTarget>,
    kb_focus_idx: Option<usize>,
    kb_mode: bool,
    drag_target: CcDragTarget,
    open_spring: Spring,
    page_spring: Spring,
    view_spring: Spring,
    height_spring: Spring,
    tile_active_anim: [f32; 12],
    bright_disp: f32,
    vol_disp: f32,
    nl_strength_disp: f32,
    last_nl_write: Instant,
    initial_awake: bool,
    closing: bool,
    animating: bool,
    content_dirty: Cell<bool>,
    last_frame: Instant,
    activated: bool,
    opened_at: Instant,
    action: ControlCenterAction,
    closed: bool,
}

fn drain_pending_theme_live() {
    let payload = CC_STATE.with(|cell| {
        cell.try_borrow_mut().ok().and_then(|mut g| {
            let st = g.as_mut()?;
            let next_dark = st.pending_theme_live.take()?;
            let cb = st.on_theme_live.take()?;
            Some((next_dark, cb))
        })
    });
    if let Some((next_dark, mut cb)) = payload {
        cb(next_dark);
        CC_STATE.with(|cell| {
            if let Ok(mut g) = cell.try_borrow_mut() {
                if let Some(st) = g.as_mut() {
                    if st.on_theme_live.is_none() {
                        st.on_theme_live = Some(cb);
                    }
                }
            }
        });
    }
}

thread_local! {
    static CC_STATE: RefCell<Option<ControlCenterState>> = const { RefCell::new(None) };
    static CC_REG: RefCell<bool> = const { RefCell::new(false) };
}
static CC_OPEN: AtomicBool = AtomicBool::new(false);

impl ControlCenterState {
    fn hw_flags(&self) -> CcHardwareFlags {
        CcHardwareFlags {
            battery_present: self.snap.battery_present,
            bt_available: self.snap.bt_available,
            wifi_has_adapter: self.snap.wifi_has_adapter,
        }
    }

    fn shell_radius_dip(&self) -> f32 {
        (R_HERO * self.tokens.radii.scale).clamp(12.0, R_HERO + 6.0)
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
                    self.x_px,
                    y_px,
                    self.w_px,
                    self.h_px,
                    flags,
                );
            }
            if show_backdrop {
                cb.set_dark(self.tokens.dark);
                cb.update_pill(
                    0.0,
                    0.0,
                    self.w_px.max(1) as f32,
                    self.h_px.max(1) as f32,
                    rad_px,
                );
            } else {
                cb.set_visible(false);
            }
        } else if let Some(ref bd) = self.backdrop {
            if show_backdrop {
                bd.sync_pair_rounded(
                    self.hwnd,
                    HWND_TOPMOST,
                    self.x_px,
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
                        self.x_px,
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
                    self.x_px,
                    y_px,
                    self.w_px,
                    self.h_px,
                    flags,
                );
            }
        }
    }

    fn compute_layout(&self) -> CcLayout {
        compute_layout_for_hw(
            self.width,
            !self.snap.media_sessions.is_empty(),
            self.view,
            self.page,
            self.hw_flags(),
            &self.cc_cfg,
            self.lang,
            self.customize_scroll,
        )
    }

    fn rebuild_custom_app_icons(&mut self) {
        self.custom_app_icons.clear();
        for app in &self.cc_cfg.custom_apps {
            let bmp = extract_icon_from_path(&app.path, 48)
                .and_then(|(w, h, data)| self.surface.create_icon_bitmap(w, h, &data).ok());
            self.custom_app_icons.push(bmp);
        }
    }

    fn tile_is_active(&self, primary: CcHitTarget) -> bool {
        match primary {
            CcHitTarget::WifiToggle => {
                if self.snap.wifi_has_adapter {
                    self.snap.wifi_on
                } else {
                    self.snap.ethernet_connected
                }
            }
            CcHitTarget::BtToggle => self.snap.bt_available && self.snap.bt_on,
            CcHitTarget::StudioEffects => self.snap.camera_in_use,
            CcHitTarget::Airplane => self.snap.airplane_mode,
            CcHitTarget::EnergySaver => self.snap.energy_saver,
            CcHitTarget::NightLight => self.snap.night_light_enabled,
            CcHitTarget::FocusDnd => self.snap.dnd_active,
            CcHitTarget::Hotspot => self.snap.hotspot_enabled,
            CcHitTarget::ThemeToggle => user_theme_is_dark(self.tokens.dark, self.tokens.flipped),
            CcHitTarget::Awake => self.snap.awake,
            _ => false,
        }
    }

    fn tile_anim_index(primary: CcHitTarget) -> Option<usize> {
        match primary {
            CcHitTarget::WifiToggle => Some(0),
            CcHitTarget::BtToggle => Some(1),
            CcHitTarget::StudioEffects => Some(2),
            CcHitTarget::Airplane => Some(3),
            CcHitTarget::Accessibility => Some(4),
            CcHitTarget::EnergySaver => Some(5),
            CcHitTarget::NightLight => Some(6),
            CcHitTarget::FocusDnd => Some(7),
            CcHitTarget::Hotspot => Some(8),
            CcHitTarget::Projection => Some(9),
            CcHitTarget::ThemeToggle => Some(10),
            CcHitTarget::Awake => Some(11),
            _ => None,
        }
    }

    fn init_tile_anims(&mut self) {
        for p in 0..2 {
            for (primary, _) in all_tile_defs(p) {
                if let Some(idx) = Self::tile_anim_index(primary) {
                    self.tile_active_anim[idx] = if self.tile_is_active(primary) {
                        1.0
                    } else {
                        0.0
                    };
                }
            }
        }
    }

    fn rebuild_media_bitmaps(&mut self) {
        self.media_art_bitmaps.clear();
        for s in &self.snap.media_sessions {
            let bmp = s
                .thumbnail
                .as_ref()
                .and_then(|(w, h, data)| self.surface.create_icon_bitmap(*w, *h, data).ok());
            self.media_art_bitmaps.push(bmp);
        }
        if !self.snap.media_sessions.is_empty() && self.media_idx >= self.snap.media_sessions.len()
        {
            self.media_idx = 0;
        }
    }

    fn ensure_surface_height_at_least(&mut self, needed_h_dip: f32) {
        let desired_h_px = (needed_h_dip * self.dpi / 96.0).round() as i32;
        if desired_h_px <= self.h_px {
            return;
        }
        let margin_px = (8.0 * self.dpi / 96.0).round() as i32;
        let (nx, ny, nw, nh) = clamp_popup_rect_in_work_area(
            self.anchor_right_px,
            self.anchor_bottom_px,
            self.w_px,
            desired_h_px.max(10),
            self.monitor_work_rect,
            margin_px,
            PopupAlignX::AlignRightToAnchor,
            PopupAlignY::BelowAnchor,
        );
        if nh > self.h_px {
            self.x_px = nx;
            self.target_y_px = ny;
            self.w_px = nw;
            self.h_px = nh;
            self.last_pos_y_px = ny;
            self.last_pos_h_px = nh;
            let _ = self
                .surface
                .resize(self.w_px.max(1) as u32, self.h_px.max(1) as u32, self.dpi);
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    self.x_px,
                    self.target_y_px,
                    self.w_px,
                    self.h_px,
                    SWP_NOACTIVATE,
                );
            }
        }
    }

    fn apply_height_dip(&mut self, next_h_dip: f32) {
        let desired_h_px = (next_h_dip * self.dpi / 96.0).round() as i32;
        self.height = next_h_dip;
        let margin_px = (8.0 * self.dpi / 96.0).round() as i32;
        let (nx, ny, nw, nh) = clamp_popup_rect_in_work_area(
            self.anchor_right_px,
            self.anchor_bottom_px,
            self.w_px,
            desired_h_px.max(10),
            self.monitor_work_rect,
            margin_px,
            PopupAlignX::AlignRightToAnchor,
            PopupAlignY::BelowAnchor,
        );
        if (nh != self.h_px || ny != self.target_y_px || nx != self.x_px) && nh > 10 {
            self.x_px = nx;
            self.target_y_px = ny;
            self.w_px = nw;
            self.h_px = nh;
            let _ = self
                .surface
                .resize(self.w_px.max(1) as u32, self.h_px.max(1) as u32, self.dpi);
            let slide_offset = if self.comp_blur.is_some() {
                0
            } else {
                let t = self.open_spring.value.clamp(0.0, 1.0);
                ((1.0 - self.tokens.motion.travel(t))
                    * -glass_gfx::POPOVER_ENTER_SLIDE_DIP
                    * self.dpi
                    / 96.0)
                    .round() as i32
            };
            let cur_y = self.target_y_px + slide_offset;
            self.last_pos_y_px = cur_y;
            self.last_pos_h_px = self.h_px;
            self.sync_window_and_backdrop(cur_y, SWP_NOACTIVATE, true);
        }
    }

    fn sync_layout_size(&mut self) {
        let layout = self.compute_layout();
        let next_h_dip = layout.total_height;
        if (next_h_dip - self.height).abs() > 0.5 {
            if self.comp_blur.is_some() && next_h_dip > self.height + 0.5 {
                self.ensure_surface_height_at_least(next_h_dip);
            }
            self.height_spring.config = if self.view == CcView::Main {
                glass_gfx::morph_spring(false)
            } else {
                glass_gfx::morph_spring(true)
            };
            let bottom = self.target_y_px + self.h_px;
            let next_bottom = (self.target_y_px + (next_h_dip * self.dpi / 96.0).round() as i32)
                .min(self.monitor_work_rect.bottom);
            if next_bottom > bottom {
                self.tokens
                    .grow_over(self.x_px, bottom, self.w_px, next_bottom - bottom);
            }
            self.height_spring.set_target(next_h_dip);
            self.mark_animating();
        }
    }

    fn mark_animating(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
        }
        self.animating = true;
    }

    fn request_close(&mut self) {
        if !self.closing {
            self.closing = true;
            self.drag_target = CcDragTarget::None;
            self.open_spring.config = glass_gfx::popover_spring(false);
            self.open_spring.set_target(0.0);
            self.mark_animating();
        }
    }

    fn close_with_action(&mut self, action: ControlCenterAction) {
        self.action = action;
        self.closed = true;
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<CcHitTarget> {
        let layout = self.compute_layout();
        if let Some(r) = layout.media_pill_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::MediaSourcePill);
            }
        }
        if let Some(r) = layout.media_prev_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::MediaPrev);
            }
        }
        if let Some(r) = layout.media_play_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::MediaPlayPause);
            }
        }
        if let Some(r) = layout.media_next_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::MediaNext);
            }
        }
        if let Some(r) = layout.media_open_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::MediaOpen);
            }
        }
        if let Some(r) = layout.media_info_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::MediaFocus);
            }
        }
        if let Some(r) = layout.media_art_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::MediaFocus);
            }
        }

        for &(primary, secondary, r, _) in &layout.tiles {
            if rect_contains(r, x, y) {
                if let Some(sec) = secondary {
                    if x >= r.left + (r.right - r.left) * 0.62 {
                        return Some(sec);
                    }
                }
                return Some(primary);
            }
        }
        for &(p_idx, r) in &layout.pager_dots {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::PageDot(p_idx));
            }
        }
        if let Some(r) = layout.subpage_back_rect {
            if rect_contains(r, x, y) {
                return Some(match self.view {
                    CcView::StudioEffects => CcHitTarget::StudioBack,
                    CcView::NightLight => CcHitTarget::NlBack,
                    CcView::Customize => CcHitTarget::CustomizeBack,
                    _ => CcHitTarget::A11yBack,
                });
            }
        }
        if let Some((ht, r)) = layout.subpage_gear_rect {
            if rect_contains(r, x, y) {
                return Some(ht);
            }
        }
        if let Some(r) = layout.customize_reset_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::CustomizeReset);
            }
        }
        for row in &layout.customize_rows {
            match row.kind {
                CcCustomizeRowKind::Tile {
                    idx,
                    grip_rect,
                    toggle_rect,
                    ..
                } => {
                    if rect_contains(grip_rect, x, y) {
                        return Some(CcHitTarget::CustomizeGrip(idx));
                    }
                    if rect_contains(toggle_rect, x, y) || rect_contains(row.row_rect, x, y) {
                        return Some(CcHitTarget::CustomizeToggleTile(idx));
                    }
                }
                CcCustomizeRowKind::AddApp => {
                    if rect_contains(row.row_rect, x, y) {
                        return Some(CcHitTarget::AddCustomApp);
                    }
                }
                CcCustomizeRowKind::CustomApp {
                    app_idx,
                    remove_rect,
                } => {
                    if rect_contains(remove_rect, x, y) {
                        return Some(CcHitTarget::CustomizeRemoveApp(app_idx));
                    }
                }
            }
        }
        for &(t, r) in &layout.subpage_rows {
            if rect_contains(r, x, y) {
                return Some(t);
            }
        }

        if layout.sliders_visible {
            if rect_contains(layout.bright_slider_rect, x, y) {
                return Some(CcHitTarget::BrightSlider);
            }
            if rect_contains(layout.display_drill_rect, x, y) {
                return Some(CcHitTarget::DisplayOpen);
            }
            if rect_contains(layout.mute_btn_rect, x, y) {
                return Some(CcHitTarget::MuteToggle);
            }
            if rect_contains(layout.vol_slider_rect, x, y) {
                return Some(CcHitTarget::VolumeSlider);
            }
            if rect_contains(layout.vol_mixer_rect, x, y) {
                return Some(CcHitTarget::VolumeMixer);
            }
        }
        for &(idx, btn_r, lbl_r) in &layout.custom_app_rects {
            if rect_contains(btn_r, x, y) || rect_contains(lbl_r, x, y) {
                return Some(CcHitTarget::CustomApp(idx));
            }
        }
        if let Some(r) = layout.add_app_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::AddCustomApp);
            }
        }
        if let Some(r) = layout.battery_pill_rect {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::BatteryPill);
            }
        }
        if rect_contains(layout.edit_controls_rect, x, y) {
            return Some(CcHitTarget::EditControlsBtn);
        }
        if rect_contains(layout.power_btn_rect, x, y) {
            return Some(CcHitTarget::PowerBtn);
        }
        if rect_contains(layout.settings_btn_rect, x, y) {
            return Some(CcHitTarget::SettingsGear);
        }
        None
    }

    fn focusable_rects(&self) -> Vec<(CcHitTarget, D2D_RECT_F)> {
        let layout = self.compute_layout();
        let mut v = Vec::new();
        if let Some(r) = layout.media_pill_rect {
            v.push((CcHitTarget::MediaSourcePill, r));
        }
        if let Some(r) = layout.media_prev_rect {
            v.push((CcHitTarget::MediaPrev, r));
        }
        if let Some(r) = layout.media_play_rect {
            v.push((CcHitTarget::MediaPlayPause, r));
        }
        if let Some(r) = layout.media_next_rect {
            v.push((CcHitTarget::MediaNext, r));
        }
        if let Some(r) = layout.media_open_rect {
            v.push((CcHitTarget::MediaOpen, r));
        }
        for &(primary, secondary, r, _) in &layout.tiles {
            if let Some(sec) = secondary {
                let split_x = r.left + (r.right - r.left) * 0.62;
                v.push((
                    primary,
                    D2D_RECT_F {
                        right: split_x,
                        ..r
                    },
                ));
                v.push((sec, D2D_RECT_F { left: split_x, ..r }));
            } else {
                v.push((primary, r));
            }
        }
        if let Some(r) = layout.subpage_back_rect {
            v.push((
                match self.view {
                    CcView::StudioEffects => CcHitTarget::StudioBack,
                    CcView::NightLight => CcHitTarget::NlBack,
                    CcView::Customize => CcHitTarget::CustomizeBack,
                    _ => CcHitTarget::A11yBack,
                },
                r,
            ));
        }
        if let Some((ht, r)) = layout.subpage_gear_rect {
            v.push((ht, r));
        }
        if let Some(r) = layout.customize_reset_rect {
            v.push((CcHitTarget::CustomizeReset, r));
        }
        for row in &layout.customize_rows {
            match row.kind {
                CcCustomizeRowKind::Tile {
                    idx, toggle_rect, ..
                } => v.push((CcHitTarget::CustomizeToggleTile(idx), toggle_rect)),
                CcCustomizeRowKind::AddApp => v.push((CcHitTarget::AddCustomApp, row.row_rect)),
                CcCustomizeRowKind::CustomApp {
                    app_idx,
                    remove_rect,
                } => v.push((CcHitTarget::CustomizeRemoveApp(app_idx), remove_rect)),
            }
        }
        for &(t, r) in &layout.subpage_rows {
            v.push((t, r));
        }
        if layout.sliders_visible {
            v.push((CcHitTarget::DisplayOpen, layout.display_drill_rect));
            v.push((CcHitTarget::MuteToggle, layout.mute_btn_rect));
            v.push((CcHitTarget::VolumeMixer, layout.vol_mixer_rect));
        }
        for &(idx, btn_r, _) in &layout.custom_app_rects {
            v.push((CcHitTarget::CustomApp(idx), btn_r));
        }
        if let Some(r) = layout.add_app_rect {
            v.push((CcHitTarget::AddCustomApp, r));
        }
        if let Some(r) = layout.battery_pill_rect {
            v.push((CcHitTarget::BatteryPill, r));
        }
        v.push((CcHitTarget::EditControlsBtn, layout.edit_controls_rect));
        v.push((CcHitTarget::PowerBtn, layout.power_btn_rect));
        v.push((CcHitTarget::SettingsGear, layout.settings_btn_rect));
        v
    }

    fn set_brightness_from_x(&mut self, x: f32) {
        let BrightnessState::Supported(prev) = self.snap.brightness_state else {
            return;
        };
        let r = self.compute_layout().bright_slider_rect;
        let v = ((x - r.left) / (r.right - r.left).max(1.0)).clamp(0.0, 1.0);
        if crossed_slider_detent(prev, v) {
            trigger_haptic(HapticCue::SliderDetent);
        }
        self.snap.brightness_state = BrightnessState::Supported(v);
        self.bright_disp = v;
        set_ddc_brightness(v);
        self.render();
    }

    fn set_volume_from_x(&mut self, x: f32) {
        let prev = self.snap.volume;
        let r = self.compute_layout().vol_slider_rect;
        let v = ((x - r.left) / (r.right - r.left).max(1.0)).clamp(0.0, 1.0);
        if crossed_slider_detent(prev, v) {
            trigger_haptic(HapticCue::SliderDetent);
        }
        self.snap.volume = v;
        self.vol_disp = v;
        if v > 0.005 && self.snap.muted {
            self.snap.muted = false;
            toggle_master_mute();
        }
        set_master_volume(v);
        self.render();
    }

    fn set_night_light_strength_from_x(&mut self, x: f32, force_write: bool) {
        let layout = self.compute_layout();
        let Some(&(_, r)) = layout
            .subpage_rows
            .iter()
            .find(|(t, _)| *t == CcHitTarget::NlStrengthSlider)
        else {
            return;
        };
        let v = ((x - r.left) / (r.right - r.left).max(1.0)).clamp(0.0, 1.0);
        self.apply_night_light_strength(v, force_write);
    }

    fn apply_night_light_strength(&mut self, v: f32, _force_write: bool) {
        let clamped = v.clamp(0.0, 1.0);
        let auto_enable = clamped > 0.01;
        if auto_enable && !self.snap.night_light_enabled {
            self.snap.night_light_enabled = true;
        }
        self.snap.night_light_strength = clamped;
        self.snap.night_light_kelvin = night_light_strength_to_kelvin(clamped);
        self.nl_strength_disp = clamped;
        self.last_nl_write = Instant::now();
        submit_night_light_strength(clamped, auto_enable);
        self.mark_animating();
        self.render();
    }

    fn toggle_theme_inline(&mut self) {
        let next_dark = !self.theme_cfg.dark_mode;
        // One picture over the whole screen dissolves; the panel must not fade a second time.
        let covered = glass_gfx::theme_fade::cover_for_popup();
        self.prev_tokens = self.effective_tokens();
        self.theme_cfg.dark_mode = next_dark;
        self.theme_cfg.mode = Some(if next_dark {
            glass_core::ThemeMode::Dark
        } else {
            glass_core::ThemeMode::Light
        });
        let backdrop = self.tokens.backdrop;
        self.tokens = DesignTokens::over_backdrop(&self.theme_cfg, backdrop);
        self.theme_morph = if self.tokens.motion.enabled && !covered {
            0.0
        } else {
            1.0
        };
        self.theme_icon_spin = if self.tokens.motion.enabled { 1.0 } else { 0.0 };
        if let Some(ref bd) = self.backdrop {
            bd.set_dark_mode(self.tokens.dark);
        }
        // Defer external theme callback until after CC_STATE RefCell borrow is released.
        self.pending_theme_live = Some(next_dark);
        self.mark_animating();
        self.render();
    }

    fn effective_tokens(&self) -> DesignTokens {
        let raw = self.theme_morph.clamp(0.0, 1.0);
        if raw >= 0.999 {
            return self.tokens;
        }
        // Smooth ease-out cubic morph between previous and target theme tokens
        let f = 1.0 - (1.0 - raw).powi(3);
        let lc = |a: D2D1_COLOR_F, b: D2D1_COLOR_F| D2D1_COLOR_F {
            r: a.r + (b.r - a.r) * f,
            g: a.g + (b.g - a.g) * f,
            b: a.b + (b.b - a.b) * f,
            a: a.a + (b.a - a.a) * f,
        };
        let p = &self.prev_tokens;
        let t = &self.tokens;
        let mut out = *t;
        out.surface_elevated = lc(p.surface_elevated, t.surface_elevated);
        out.surface_glass = lc(p.surface_glass, t.surface_glass);
        out.surface_idle = lc(p.surface_idle, t.surface_idle);
        out.surface_hover = lc(p.surface_hover, t.surface_hover);
        out.control_pressed = lc(p.control_pressed, t.control_pressed);
        out.card = lc(p.card, t.card);
        out.card_top = lc(p.card_top, t.card_top);
        out.card_hover = lc(p.card_hover, t.card_hover);
        out.bg = lc(p.bg, t.bg);
        out.border = lc(p.border, t.border);
        out.rim = lc(p.rim, t.rim);
        out.specular_top = lc(p.specular_top, t.specular_top);
        out.specular_bottom = lc(p.specular_bottom, t.specular_bottom);
        out.pill_glass_bg = lc(p.pill_glass_bg, t.pill_glass_bg);
        out.pill_glass_border = lc(p.pill_glass_border, t.pill_glass_border);
        out.separator = lc(p.separator, t.separator);
        out.divider = lc(p.divider, t.divider);
        out.text = lc(p.text, t.text);
        out.text_secondary = lc(p.text_secondary, t.text_secondary);
        out.text_inverse = lc(p.text_inverse, t.text_inverse);
        out.muted = lc(p.muted, t.muted);
        out.accent = lc(p.accent, t.accent);
        out.accent_soft = lc(p.accent_soft, t.accent_soft);
        out
    }

    fn handle_click(&mut self, x: f32, y: f32, right_click: bool) {
        let Some(target) = self.hit_test(x, y) else {
            return;
        };
        let hwnd_raw = self.hwnd.0 as isize;
        match target {
            CcHitTarget::MediaSourcePill => {
                if self.snap.media_sessions.len() > 1 {
                    self.media_idx = (self.media_idx + 1) % self.snap.media_sessions.len();
                    self.render();
                } else if let Some(s) = self.snap.media_sessions.get(self.media_idx) {
                    let src = s.info.source_app.clone();
                    let title = s.info.title.clone();
                    focus_media_source_window(&src, &title);
                }
            }
            CcHitTarget::MediaFocus | CcHitTarget::MediaOpen => {
                if let Some(s) = self.snap.media_sessions.get(self.media_idx) {
                    let src = s.info.source_app.clone();
                    let title = s.info.title.clone();
                    focus_media_source_window(&src, &title);
                }
            }
            CcHitTarget::MediaPrev | CcHitTarget::MediaPlayPause | CcHitTarget::MediaNext => {
                let Some(s) = self.snap.media_sessions.get_mut(self.media_idx) else {
                    return;
                };
                let allowed = match target {
                    CcHitTarget::MediaPrev => s.info.prev_enabled,
                    CcHitTarget::MediaPlayPause => s.info.play_pause_enabled,
                    _ => s.info.next_enabled,
                };
                if !allowed {
                    return;
                }
                let src = s.info.source_app.clone();
                let cmd = match target {
                    CcHitTarget::MediaPrev => MediaControlCmd::Previous,
                    CcHitTarget::MediaPlayPause => {
                        s.info.is_playing = !s.info.is_playing;
                        MediaControlCmd::TogglePlayPause
                    }
                    _ => MediaControlCmd::Next,
                };
                self.render();
                control_media_session_async(&src, cmd);
                submit_cc_op(CcOpKey::MediaRefresh, CcOp::MediaRefresh(hwnd_raw));
            }
            CcHitTarget::WifiToggle => {
                if right_click || !self.snap.wifi_has_adapter {
                    self.close_with_action(ControlCenterAction::OpenWifi);
                    return;
                }
                let next = !self.snap.wifi_on;
                self.snap.wifi_on = next;
                trigger_haptic(HapticCue::Toggle);
                if !next {
                    self.snap.wifi_connected = false;
                } else {
                    self.snap.airplane_mode = false;
                }
                self.mark_animating();
                self.render();
                submit_cc_op(CcOpKey::WifiRadio, CcOp::WifiRadio(hwnd_raw, next));
            }
            CcHitTarget::WifiOpen => self.close_with_action(ControlCenterAction::OpenWifi),
            CcHitTarget::BtToggle => {
                if right_click || !self.snap.bt_available {
                    self.close_with_action(ControlCenterAction::OpenBluetooth);
                    return;
                }
                let next = !self.snap.bt_on;
                self.snap.bt_on = next;
                trigger_haptic(HapticCue::Toggle);
                if !next {
                    self.snap.bt_connected_name = None;
                } else {
                    self.snap.airplane_mode = false;
                }
                self.mark_animating();
                self.render();
                submit_cc_op(CcOpKey::BtRadio, CcOp::BtRadio(hwnd_raw, next));
            }
            CcHitTarget::BtOpen => self.close_with_action(ControlCenterAction::OpenBluetooth),
            CcHitTarget::StudioEffects => {
                if right_click {
                    open_camera_settings();
                    return;
                }
                self.view = CcView::StudioEffects;
                self.last_subview = CcView::StudioEffects;
                self.hovered_target = None;
                self.view_spring.config = glass_gfx::morph_spring(true);
                self.view_spring.set_target(1.0);
                self.sync_layout_size();
                self.mark_animating();
                self.render();
            }
            CcHitTarget::Airplane => {
                if right_click {
                    open_airplane_mode_settings();
                    return;
                }
                let enable_airplane = !self.snap.airplane_mode;
                self.snap.airplane_mode = enable_airplane;
                trigger_haptic(HapticCue::Toggle);
                if enable_airplane {
                    self.snap.wifi_on = false;
                    self.snap.wifi_connected = false;
                    self.snap.bt_on = false;
                    self.snap.bt_connected_name = None;
                } else if self.snap.wifi_has_adapter {
                    self.snap.wifi_on = true;
                }
                self.mark_animating();
                self.render();
                submit_cc_op(CcOpKey::Airplane, CcOp::Airplane(hwnd_raw, enable_airplane));
            }
            CcHitTarget::Accessibility => {
                if right_click {
                    open_accessibility_settings();
                    return;
                }
                self.view = CcView::Accessibility;
                self.last_subview = CcView::Accessibility;
                self.hovered_target = None;
                self.view_spring.config = glass_gfx::morph_spring(true);
                self.view_spring.set_target(1.0);
                self.sync_layout_size();
                self.mark_animating();
                self.render();
            }
            CcHitTarget::EnergySaver => {
                if right_click {
                    open_battery_saver_settings();
                    return;
                }
                let next = !self.snap.energy_saver;
                self.snap.energy_saver = next;
                trigger_haptic(HapticCue::Toggle);
                self.mark_animating();
                self.render();
                submit_cc_op(CcOpKey::EnergySaver, CcOp::EnergySaver(hwnd_raw, next));
            }
            CcHitTarget::NightLight => {
                if right_click {
                    self.view = CcView::NightLight;
                    self.last_subview = CcView::NightLight;
                    self.hovered_target = None;
                    self.view_spring.config = glass_gfx::morph_spring(true);
                    self.view_spring.set_target(1.0);
                    self.sync_layout_size();
                    self.mark_animating();
                    self.render();
                    return;
                }
                let next = !self.snap.night_light_enabled;
                self.snap.night_light_enabled = next;
                trigger_haptic(HapticCue::Toggle);
                self.snap.night_light_supported = true;
                self.mark_animating();
                self.render();
                submit_cc_op(CcOpKey::NightLight, CcOp::NightLight(hwnd_raw, next));
            }
            CcHitTarget::NightLightOpen => {
                self.view = CcView::NightLight;
                self.last_subview = CcView::NightLight;
                self.hovered_target = None;
                self.view_spring.config = glass_gfx::morph_spring(true);
                self.view_spring.set_target(1.0);
                self.sync_layout_size();
                self.mark_animating();
                self.render();
            }
            CcHitTarget::FocusDnd => {
                if right_click || !self.snap.focus_supported {
                    open_focus_assist();
                    return;
                }
                let next = !self.snap.dnd_active;
                self.snap.dnd_active = next;
                trigger_haptic(HapticCue::Toggle);
                self.mark_animating();
                self.render();
                submit_cc_op(CcOpKey::FocusDnd, CcOp::FocusDnd(hwnd_raw, next));
            }
            CcHitTarget::Hotspot => {
                if right_click || !self.snap.hotspot_supported {
                    open_hotspot_settings();
                    return;
                }
                let next = !self.snap.hotspot_enabled;
                self.snap.hotspot_enabled = next;
                trigger_haptic(HapticCue::Toggle);
                self.mark_animating();
                self.render();
                submit_cc_op(CcOpKey::Hotspot, CcOp::Hotspot(hwnd_raw, next));
            }
            CcHitTarget::Projection | CcHitTarget::ProjectionOpen => {
                self.close_with_action(ControlCenterAction::OpenProjection)
            }
            CcHitTarget::ThemeToggle => {
                trigger_haptic(HapticCue::Toggle);
                self.toggle_theme_inline();
            }
            CcHitTarget::Awake => {
                let next = !self.snap.awake;
                self.snap.awake = next;
                trigger_haptic(HapticCue::Toggle);
                set_awake_enabled(next);
                self.mark_animating();
                self.render();
            }
            CcHitTarget::PageDot(idx) => {
                let p_count = page_count_for_hw(&self.cc_cfg, self.hw_flags());
                if idx < p_count && self.page != idx {
                    self.page = idx;
                    self.page_spring.config = glass_gfx::morph_spring(true);
                    self.page_spring.set_target(idx as f32);
                    self.mark_animating();
                    self.render();
                }
            }
            CcHitTarget::BrightSlider | CcHitTarget::VolumeSlider => {}
            CcHitTarget::DisplayOpen => self.close_with_action(ControlCenterAction::OpenDisplay),
            CcHitTarget::MuteToggle => {
                self.snap.muted = !self.snap.muted;
                trigger_haptic(HapticCue::Toggle);
                toggle_master_mute();
                self.mark_animating();
                self.render();
            }
            CcHitTarget::VolumeMixer => self.close_with_action(ControlCenterAction::OpenSound),
            CcHitTarget::BatteryPill => self.close_with_action(ControlCenterAction::OpenBattery),
            CcHitTarget::EditControlsBtn => {
                if self.view == CcView::Customize {
                    self.view = CcView::Main;
                    self.view_spring.config = glass_gfx::morph_spring(false);
                    self.view_spring.set_target(0.0);
                } else {
                    self.view = CcView::Customize;
                    self.last_subview = CcView::Customize;
                    self.customize_scroll = 0;
                    self.view_spring.config = glass_gfx::morph_spring(true);
                    self.view_spring.set_target(1.0);
                }
                self.hovered_target = None;
                self.sync_layout_size();
                self.mark_animating();
                self.render();
            }
            CcHitTarget::CustomizeGrip(_) => {}
            CcHitTarget::CustomApp(idx) => {
                if right_click {
                    if idx < self.cc_cfg.custom_apps.len() {
                        self.cc_cfg.custom_apps.remove(idx);
                        self.rebuild_custom_app_icons();
                        self.sync_layout_size();
                        self.mark_animating();
                        self.render();
                    }
                } else if let Some(app) = self.cc_cfg.custom_apps.get(idx) {
                    let p = app.path.clone();
                    let a = app.args.clone();
                    launch_app(&p, &a);
                    self.request_close();
                }
            }
            CcHitTarget::AddCustomApp => {
                // Handled outside the CC_STATE RefCell borrow right after WndProc exits borrow.
                self.in_file_dialog = true;
                self.pending_pick_app = true;
            }
            CcHitTarget::CustomizeReset => {
                let saved_apps = self.cc_cfg.custom_apps.clone();
                self.cc_cfg = ControlCenterConfig::default();
                self.cc_cfg.custom_apps = saved_apps;
                self.page = 0;
                self.page_spring.set_target(0.0);
                self.sync_layout_size();
                self.mark_animating();
                self.render();
            }
            CcHitTarget::CustomizeToggleTile(idx) => {
                let order = self.cc_cfg.normalized_tile_order();
                if let Some(id) = order.get(idx) {
                    self.cc_cfg.toggle_tile_visibility(id);
                    let max_p = page_count_for_hw(&self.cc_cfg, self.hw_flags()).saturating_sub(1);
                    if self.page > max_p {
                        self.page = max_p;
                        self.page_spring.set_target(self.page as f32);
                    }
                    self.sync_layout_size();
                    self.mark_animating();
                    self.render();
                }
            }
            CcHitTarget::CustomizeMoveTileUp(idx) => {
                let order = self.cc_cfg.normalized_tile_order();
                if let Some(id) = order.get(idx) {
                    self.cc_cfg.move_tile(id, -1);
                    self.render();
                }
            }
            CcHitTarget::CustomizeMoveTileDown(idx) => {
                let order = self.cc_cfg.normalized_tile_order();
                if let Some(id) = order.get(idx) {
                    self.cc_cfg.move_tile(id, 1);
                    self.render();
                }
            }
            CcHitTarget::CustomizeRemoveApp(idx) => {
                if idx < self.cc_cfg.custom_apps.len() {
                    self.cc_cfg.custom_apps.remove(idx);
                    self.rebuild_custom_app_icons();
                    self.sync_layout_size();
                    self.mark_animating();
                    self.render();
                }
            }
            CcHitTarget::PowerBtn => self.close_with_action(ControlCenterAction::OpenPowerMenu),
            CcHitTarget::SettingsGear => self.close_with_action(ControlCenterAction::OpenSettings),
            CcHitTarget::A11yBack
            | CcHitTarget::StudioBack
            | CcHitTarget::NlBack
            | CcHitTarget::CustomizeBack => {
                self.view = CcView::Main;
                self.hovered_target = None;
                self.view_spring.config = glass_gfx::morph_spring(false);
                self.view_spring.set_target(0.0);
                self.sync_layout_size();
                self.mark_animating();
                self.render();
            }
            CcHitTarget::NlToggle => {
                let next = !self.snap.night_light_enabled;
                self.snap.night_light_enabled = next;
                trigger_haptic(HapticCue::Toggle);
                self.mark_animating();
                self.render();
                submit_cc_op(CcOpKey::NightLight, CcOp::NightLight(hwnd_raw, next));
            }
            CcHitTarget::NlStrengthSlider => {}
            CcHitTarget::NlPresetSubtle => {
                self.apply_night_light_strength(0.30, true);
            }
            CcHitTarget::NlPresetBalanced => {
                self.apply_night_light_strength(0.55, true);
            }
            CcHitTarget::NlPresetWarm => {
                self.apply_night_light_strength(0.85, true);
            }
            CcHitTarget::NlOpenWindowsSettings => {
                open_night_light();
            }
            CcHitTarget::A11yMagnifier => {
                self.snap.a11y_magnifier = !self.snap.a11y_magnifier;
                self.render();
                submit_cc_op(
                    CcOpKey::A11yMagnifier,
                    CcOp::Toggle(hwnd_raw, CcOpKey::A11yMagnifier),
                );
            }
            CcHitTarget::A11yColorFilters => {
                if right_click {
                    open_color_filters_settings();
                    return;
                }
                self.snap.color_filters_enabled = !self.snap.color_filters_enabled;
                self.render();
                submit_cc_op(
                    CcOpKey::A11yColorFilters,
                    CcOp::Toggle(hwnd_raw, CcOpKey::A11yColorFilters),
                );
            }
            CcHitTarget::A11yCaptions => {
                if right_click {
                    open_captions_settings();
                    return;
                }
                self.snap.a11y_captions = !self.snap.a11y_captions;
                self.render();
                submit_cc_op(
                    CcOpKey::A11yCaptions,
                    CcOp::Toggle(hwnd_raw, CcOpKey::A11yCaptions),
                );
            }
            CcHitTarget::A11yHighContrast => {
                if right_click {
                    open_high_contrast_settings();
                    return;
                }
                self.snap.a11y_high_contrast = !self.snap.a11y_high_contrast;
                self.render();
                submit_cc_op(
                    CcOpKey::A11yHighContrast,
                    CcOp::Toggle(hwnd_raw, CcOpKey::A11yHighContrast),
                );
            }
            CcHitTarget::A11yNarrator => {
                if right_click {
                    open_narrator_settings();
                    return;
                }
                self.snap.a11y_narrator = !self.snap.a11y_narrator;
                self.render();
                submit_cc_op(
                    CcOpKey::A11yNarrator,
                    CcOp::Toggle(hwnd_raw, CcOpKey::A11yNarrator),
                );
            }
            CcHitTarget::A11yOsk => {
                self.snap.a11y_osk = !self.snap.a11y_osk;
                self.render();
                submit_cc_op(CcOpKey::A11yOsk, CcOp::Toggle(hwnd_raw, CcOpKey::A11yOsk));
            }
            CcHitTarget::A11yAllSettings => open_accessibility_settings(),
            CcHitTarget::StudioMicMute => {
                self.snap.mic_muted = !self.snap.mic_muted;
                self.render();
                submit_cc_op(
                    CcOpKey::StudioMicMute,
                    CcOp::Toggle(hwnd_raw, CcOpKey::StudioMicMute),
                );
            }
            CcHitTarget::StudioOpenCamera => open_camera_app(),
            CcHitTarget::StudioCameraSettings => open_camera_settings(),
        }
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = glass_gfx::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
        self.last_frame = now;

        let motion = self.tokens.motion;
        let open_still = motion.step_presence(&mut self.open_spring, dt);
        let page_still = motion.step_spring(&mut self.page_spring, dt);
        let view_still = motion.step_spring(&mut self.view_spring, dt);
        let height_still = motion.step_spring(&mut self.height_spring, dt);
        // Redrawn below with everything else; the frame loop keeps running while they move.
        self.switch_anims.borrow_mut().step(&motion);

        let t = self.open_spring.value.clamp(0.0, 1.0);
        if self.closing && t <= 0.05 {
            self.closed = true;
            self.animating = false;
            return;
        }

        // Interpolate tile active animations and slider display values
        const ALL_ANIM_TILES: [CcHitTarget; 12] = [
            CcHitTarget::WifiToggle,
            CcHitTarget::BtToggle,
            CcHitTarget::StudioEffects,
            CcHitTarget::Airplane,
            CcHitTarget::Accessibility,
            CcHitTarget::EnergySaver,
            CcHitTarget::NightLight,
            CcHitTarget::FocusDnd,
            CcHitTarget::Hotspot,
            CcHitTarget::Projection,
            CcHitTarget::ThemeToggle,
            CcHitTarget::Awake,
        ];
        let mut tile_still = false;
        for (idx, &primary) in ALL_ANIM_TILES.iter().enumerate() {
            let tgt = if self.tile_is_active(primary) {
                1.0
            } else {
                0.0
            };
            let cur = self.tile_active_anim[idx];
            let (next, mv) = motion.approach(cur, tgt, dt, motion.fast_ms);
            self.tile_active_anim[idx] = next;
            if mv {
                tile_still = true;
            }
        }

        let b_tgt = match self.snap.brightness_state {
            BrightnessState::Supported(v) => v,
            _ => 0.5,
        };
        let v_tgt = if self.snap.muted {
            0.0
        } else {
            self.snap.volume
        };
        let mut slider_still = false;
        if self.drag_target != CcDragTarget::Brightness {
            let (next_b, b_mv) = motion.approach(self.bright_disp, b_tgt, dt, motion.fast_ms);
            self.bright_disp = next_b;
            if b_mv {
                slider_still = true;
            }
        }
        if self.drag_target != CcDragTarget::Volume {
            let (next_v, v_mv) = motion.approach(self.vol_disp, v_tgt, dt, motion.fast_ms);
            self.vol_disp = next_v;
            if v_mv {
                slider_still = true;
            }
        }
        if self.drag_target != CcDragTarget::NightLightStrength {
            let (next_nl, nl_mv) = motion.approach(
                self.nl_strength_disp,
                self.snap.night_light_strength,
                dt,
                motion.fast_ms,
            );
            self.nl_strength_disp = next_nl;
            if nl_mv {
                slider_still = true;
            }
        }
        let mut theme_still = false;
        if self.theme_morph < 1.0 {
            self.theme_morph = (self.theme_morph + dt / 0.28).min(1.0);
            if self.theme_morph < 1.0 {
                theme_still = true;
            }
        }
        if self.theme_icon_spin > 0.0 {
            self.theme_icon_spin = (self.theme_icon_spin - dt / 0.32).max(0.0);
            if self.theme_icon_spin > 0.0 {
                theme_still = true;
            }
        }

        let layout = self.compute_layout();
        let target_h_dip = layout.total_height;
        let cur_h_dip = self.height_spring.value.max(120.0);
        let show_bd = !(self.closing && t <= 0.20);
        if self.comp_blur.is_some() {
            let mut height_changed = false;
            if height_still {
                self.height = cur_h_dip;
                height_changed = true;
                if (cur_h_dip * self.dpi / 96.0).round() as i32 > self.h_px {
                    self.ensure_surface_height_at_least(cur_h_dip);
                }
            } else {
                let target_h_px = (target_h_dip * self.dpi / 96.0).round() as i32;
                if (target_h_dip - self.height).abs() > 0.4 || target_h_px != self.h_px {
                    height_changed = true;
                    self.apply_height_dip(target_h_dip);
                }
            }
            let slide_y_px = (1.0 - self.tokens.motion.travel(t))
                * -glass_gfx::POPOVER_ENTER_SLIDE_DIP
                * self.dpi
                / 96.0;
            let rad_px = (self.shell_radius_dip() * self.dpi / 96.0).round();
            let pill_h_px =
                ((self.height * self.dpi / 96.0).round() + slide_y_px.min(0.0)).max(1.0);
            let _ = self
                .surface
                .set_visual_transform_and_opacity(1.0, 1.0, 0.0, 0.0, 0.0, slide_y_px, t);
            if let Some(ref mut cb) = self.comp_blur {
                if show_bd {
                    cb.set_dark(self.tokens.dark);
                    cb.update_pill_opacity(
                        0.0,
                        slide_y_px.max(0.0),
                        self.w_px.max(1) as f32,
                        pill_h_px,
                        rad_px,
                        t,
                    );
                } else {
                    cb.set_visible(false);
                }
            }
            if self.content_dirty.get()
                || self.hover_fade.borrow().is_moving()
                || page_still
                || view_still
                || height_still
                || height_changed
                || tile_still
                || slider_still
                || theme_still
            {
                self.render_with_layout(&layout);
            }
        } else {
            if (cur_h_dip - self.height).abs() > 0.4
                || (!height_still && (target_h_dip - self.height).abs() > 0.4)
            {
                self.apply_height_dip(if height_still {
                    cur_h_dip
                } else {
                    target_h_dip
                });
            }

            let slide_offset = ((1.0 - self.tokens.motion.travel(t))
                * -glass_gfx::POPOVER_ENTER_SLIDE_DIP
                * self.dpi
                / 96.0)
                .round() as i32;
            let new_y_px = self.target_y_px + slide_offset;
            let moved = new_y_px != self.last_pos_y_px || self.h_px != self.last_pos_h_px;
            if moved {
                self.last_pos_y_px = new_y_px;
                self.last_pos_h_px = self.h_px;
                self.sync_window_and_backdrop(new_y_px, SWP_NOACTIVATE, show_bd);
            } else if !show_bd {
                if let Some(ref bd) = self.backdrop {
                    bd.hide();
                }
            }
            self.render_with_layout(&layout);
        }
        self.animating = open_still
            || page_still
            || view_still
            || height_still
            || tile_still
            || slider_still
            || theme_still
            || self.closing;
    }

    fn render(&self) {
        let layout = self.compute_layout();
        self.render_with_layout(&layout);
    }

    fn render_with_layout(&self, layout: &CcLayout) {
        self.content_dirty.set(false);
        self.hover_fade
            .borrow_mut()
            .follow(self.hovered_target, &self.tokens.motion);
        let ctx = &self.surface.d2d_ctx;
        let eff_tokens = self.effective_tokens();
        let t = &eff_tokens;
        let a = if self.comp_blur.is_some() {
            1.0
        } else {
            self.open_spring.value.clamp(0.0, 1.0)
        };

        let frame = self.surface.begin_frame_guard();
        unsafe {
            let rtl = self.lang.is_rtl();
            let subview_floor = if self.view != CcView::Main {
                if t.dark {
                    0.74
                } else {
                    0.86
                }
            } else {
                0.0
            };
            let mut top_c = color_with_alpha(
                t.surface_elevated,
                t.surface_elevated.a.max(subview_floor) * a,
            );
            let mut bot_c =
                color_with_alpha(t.surface_glass, t.surface_glass.a.max(subview_floor) * a);
            if self.view != CcView::Main {
                top_c.a = top_c.a.max(subview_floor * a);
                bot_c.a = bot_c.a.max(subview_floor * a);
            }
            let card_c = color_with_alpha(t.card, a);
            let tile_idle_c = color_with_alpha(t.surface_idle, a);
            let tile_hover_c =
                color_with_alpha(t.surface_hover, if t.dark { 1.35 * a } else { 1.25 * a });
            let border_c = color_with_alpha(t.border, a);
            let rim_c = color_with_alpha(t.rim, a);
            let sep_c = color_with_alpha(t.separator, a);
            let text_c = color_with_alpha(t.text, 0.98 * a);
            let muted_c = color_with_alpha(t.muted, a);
            let accent_c = color_with_alpha(t.accent, a);
            let on_accent_c = color_with_alpha(t.accent_text, 0.98 * a);
            let lerp_c = |c0: D2D1_COLOR_F, c1: D2D1_COLOR_F, f: f32| D2D1_COLOR_F {
                r: c0.r + (c1.r - c0.r) * f,
                g: c0.g + (c1.g - c0.g) * f,
                b: c0.b + (c1.b - c0.b) * f,
                a: c0.a + (c1.a - c0.a) * f,
            };
            let draw_pill_switch = |key: &str, rr: D2D_RECT_F, on: bool, alpha_f: f32| {
                let sw_w = 34.0_f32;
                let sw_h = 18.0_f32;
                let sw_cy = (rr.top + rr.bottom) * 0.5;
                let sw_left = rr.right - 26.0 - sw_w;
                let sw_r = D2D_RECT_F {
                    left: sw_left,
                    top: sw_cy - sw_h * 0.5,
                    right: sw_left + sw_w,
                    bottom: sw_cy + sw_h * 0.5,
                };
                let progress = self.switch_anims.borrow_mut().value(
                    ControlAnims::key_of(key),
                    if on { 1.0 } else { 0.0 },
                    t.motion.toggle_spring,
                );
                glass_gfx::draw_toggle(
                    &self.surface,
                    sw_r,
                    progress,
                    glass_gfx::ControlState::normal(),
                    t,
                    alpha_f,
                );
            };
            let footer_c = if t.dark {
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.22 * a,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.05 * a,
                }
            };

            let Ok(bg_b) =
                self.surface
                    .get_or_create_vertical_gradient(top_c, bot_c, 0.0, self.height)
            else {
                return;
            };
            let _ = card_c;
            let _ = rim_c;
            let text_sec_c = color_with_alpha(t.text_secondary, a);
            let pill_bg_c = t.frosted(color_with_alpha(t.pill_glass_bg, a), false, a);
            let pill_border_c = color_with_alpha(t.pill_glass_border, a);
            let pressed_c = color_with_alpha(t.control_pressed, a);
            let scale_rect = |r: D2D_RECT_F, pressed: bool| -> D2D_RECT_F {
                if !pressed || !t.motion.enabled {
                    return r;
                }
                let s = t.motion.press_scale;
                let dx = (r.right - r.left) * (1.0 - s) * 0.5;
                let dy = (r.bottom - r.top) * (1.0 - s) * 0.5;
                D2D_RECT_F {
                    left: r.left + dx,
                    top: r.top + dy,
                    right: r.right - dx,
                    bottom: r.bottom - dy,
                }
            };
            let _ = (&tile_idle_c, &muted_c);
            let Ok(tile_hover_b) = self.surface.get_or_create_brush(tile_hover_c) else {
                return;
            };
            let Ok(pressed_b) = self.surface.get_or_create_brush(pressed_c) else {
                return;
            };
            let Ok(pill_bg_b) = self.surface.get_or_create_brush(pill_bg_c) else {
                return;
            };
            let Ok(pill_border_b) = self.surface.get_or_create_brush(pill_border_c) else {
                return;
            };
            let Ok(border_b) = self.surface.get_or_create_brush(border_c) else {
                return;
            };
            let Ok(sep_b) = self.surface.get_or_create_brush(sep_c) else {
                return;
            };
            let Ok(text_b) = self.surface.get_or_create_brush(text_c) else {
                return;
            };
            let Ok(text_sec_b) = self.surface.get_or_create_brush(text_sec_c) else {
                return;
            };
            let Ok(_accent_b) = self.surface.get_or_create_brush(accent_c) else {
                return;
            };
            let _ = footer_c;

            let txt_scale = t.typography.secondary / 12.5;
            let ts_q = (txt_scale * 100.0).round() as u16;
            let gfx_gen = self.surface.generation();
            let (font_title, font_sub, _font_sub_trailing, font_label, font_badge) = {
                let Ok(mut slot) = self.cached_fonts.try_borrow_mut() else {
                    return;
                };
                let need = slot
                    .as_ref()
                    .map(|f| f.gfx_gen != gfx_gen || f.ts_q != ts_q || f.rtl != rtl)
                    .unwrap_or(true);
                if need {
                    let (Ok(title), Ok(sub), Ok(sub_trailing), Ok(label), Ok(badge)) = (
                        self.surface.create_font_ex(
                            glass_core::T_BODY * txt_scale,
                            FontWeight::SemiBold,
                            TextAlign::Leading,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            glass_core::T_CAPTION * txt_scale,
                            FontWeight::Regular,
                            TextAlign::Leading,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            glass_core::T_CAPTION * txt_scale,
                            FontWeight::Medium,
                            TextAlign::Trailing,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            glass_core::T_CAPTION * txt_scale,
                            FontWeight::Medium,
                            TextAlign::Center,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            glass_core::T_CAPTION * txt_scale,
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            rtl,
                        ),
                    ) else {
                        return;
                    };
                    *slot = Some(CachedCcFonts {
                        gfx_gen,
                        ts_q,
                        rtl,
                        title,
                        sub,
                        sub_trailing,
                        label,
                        badge,
                    });
                }
                let Some(ref cf) = *slot else {
                    return;
                };
                (
                    cf.title.clone(),
                    cf.sub.clone(),
                    cf.sub_trailing.clone(),
                    cf.label.clone(),
                    cf.badge.clone(),
                )
            };

            let shell_rad = self.shell_radius_dip();
            let shell_fill_c = if t.effects.high_contrast {
                t.bg_primary
            } else if !t.effects.blur_enabled {
                color_with_alpha(t.popover_bg, 0.97)
            } else {
                t.panel_glass()
            };
            let full_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: self.width - 0.5,
                    bottom: self.height - 0.5,
                },
                radiusX: shell_rad,
                radiusY: shell_rad,
            };
            if let Ok(sb) = self
                .surface
                .get_or_create_brush(color_with_alpha(shell_fill_c, a))
            {
                ctx.FillRoundedRectangle(&full_rr, &sb);
            } else {
                ctx.FillRoundedRectangle(&full_rr, &bg_b);
            }

            let inactive_tile_fill = t.frosted(
                if t.dark {
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.09 * a,
                    }
                } else {
                    t.surface_idle
                },
                false,
                a,
            );
            let inactive_tile_border = if t.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.10 * a,
                }
            } else {
                // Delicate dark-ink hairline (zero harsh chalk-white outline!).
                D2D1_COLOR_F {
                    r: 12.0 / 255.0,
                    g: 14.0 / 255.0,
                    b: 18.0 / 255.0,
                    a: 0.08 * a,
                }
            };
            let split_div_inactive = if t.dark {
                color_with_alpha(SPLIT_DARK, SPLIT_DARK.a * a)
            } else {
                color_with_alpha(SPLIT_LIGHT, SPLIT_LIGHT.a * a)
            };
            let circle_btn_fill = t.frosted(
                if t.dark {
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.09 * a,
                    }
                } else {
                    t.surface_idle
                },
                false,
                a,
            );
            let circle_btn_border = if t.dark {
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
                    a: 0.08 * a,
                }
            };
            let _ = (&tile_idle_c, &sep_b, &border_b, &pill_bg_b, &pill_border_b);

            // 1. TOP SECTION: Compact Borderless Now Playing (Main view only — zero nested box!)
            if let (Some(_mr), Some(session)) = (
                layout.media_rect,
                self.snap.media_sessions.get(self.media_idx),
            ) {
                if let Some(art_r) = layout.media_art_rect {
                    let art_rad = concentric_radius(shell_rad, 17.0); // 11 DIP at R_HERO=28
                    let art_rr = D2D1_ROUNDED_RECT {
                        rect: art_r,
                        radiusX: art_rad,
                        radiusY: art_rad,
                    };
                    if let Some(Some(bmp)) = self.media_art_bitmaps.get(self.media_idx) {
                        if let Ok(clip_geom) =
                            self.surface.get_or_create_rounded_rect_geometry(art_rr)
                        {
                            let mut lp = D2D1_LAYER_PARAMETERS1 {
                                contentBounds: art_r,
                                geometricMask: std::mem::ManuallyDrop::new(Some(clip_geom.into())),
                                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                maskTransform: Matrix3x2::identity(),
                                opacity: a,
                                opacityBrush: std::mem::ManuallyDrop::new(None),
                                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                            };
                            ctx.PushLayer(&lp, None);
                            let bw = bmp.width as f32;
                            let bh = bmp.height as f32;
                            let side = bw.min(bh);
                            let sx = (bw - side) * 0.5;
                            let sy = (bh - side) * 0.5;
                            ctx.DrawBitmap(
                                &bmp.bitmap,
                                Some(&art_r),
                                1.0,
                                D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                Some(&D2D_RECT_F {
                                    left: sx,
                                    top: sy,
                                    right: sx + side,
                                    bottom: sy + side,
                                }),
                                None,
                            );
                            ctx.PopLayer();
                            std::mem::ManuallyDrop::drop(&mut lp.geometricMask);
                        }
                    } else if let Ok(fb) = self.surface.get_or_create_vertical_gradient(
                        D2D1_COLOR_F {
                            r: 0.85,
                            g: 0.37,
                            b: 0.22,
                            a: 0.92 * a,
                        },
                        D2D1_COLOR_F {
                            r: 0.56,
                            g: 0.14,
                            b: 0.27,
                            a: 0.92 * a,
                        },
                        art_r.top,
                        art_r.bottom,
                    ) {
                        ctx.FillRoundedRectangle(&art_rr, &fb);
                        let _ = draw_vec_music_note(
                            &self.surface,
                            (art_r.left + art_r.right) * 0.5,
                            (art_r.top + art_r.bottom) * 0.5,
                            17.0,
                            D2D1_COLOR_F {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: 0.92 * a,
                            },
                        );
                    }
                    if let Ok(ab) = self.surface.get_or_create_brush(inactive_tile_border) {
                        ctx.DrawRoundedRectangle(&art_rr, &ab, 0.75, None);
                    }
                }

                // Compact source switcher pill (`Source ‹ ›` when multiple SMTC sessions)
                let app_name = session.info.pretty_source_app();
                if let Some(raw_pr) = layout.media_pill_rect {
                    let multi = self.snap.media_sessions.len() > 1;
                    let pill_txt = if multi {
                        format!("{app_name}  ‹ ›")
                    } else {
                        app_name.clone()
                    };
                    let pw = self
                        .surface
                        .measure_text_width(&pill_txt, &font_badge)
                        .clamp(36.0, (raw_pr.right - raw_pr.left).max(40.0) - 12.0)
                        + 12.0;
                    let pr = D2D_RECT_F {
                        left: raw_pr.left,
                        top: raw_pr.top,
                        right: (raw_pr.left + pw).min(raw_pr.right),
                        bottom: raw_pr.bottom,
                    };
                    let hov = self.hovered_target == Some(CcHitTarget::MediaSourcePill);
                    let p_bg = if hov {
                        tile_hover_c
                    } else if t.dark {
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
                            a: 0.07 * a,
                        }
                    };
                    if let Ok(pb) = self.surface.get_or_create_brush(p_bg) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: pr,
                                radiusX: t.radii.control,
                                radiusY: t.radii.control,
                            },
                            &pb,
                        );
                    }
                    let pw_u: Vec<u16> = pill_txt.encode_utf16().collect();
                    ctx.DrawText(
                        &pw_u,
                        &font_badge,
                        &D2D_RECT_F {
                            left: pr.left + 4.0,
                            top: pr.top,
                            right: pr.right - 4.0,
                            bottom: pr.bottom,
                        },
                        &text_sec_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }

                // Tight title + artist
                if let Some(info_r) = layout.media_info_rect {
                    let text_b_base: ID2D1Brush = text_b.clone().into();
                    let title_str = if session.info.title.trim().is_empty() {
                        &app_name
                    } else {
                        session.info.title.as_str()
                    };
                    let has_artist = !session.info.artist.trim().is_empty();
                    self.surface.draw_text_wrapped_ellipsis(
                        title_str,
                        &font_title,
                        D2D_RECT_F {
                            left: info_r.left,
                            top: info_r.top + 1.0,
                            right: info_r.right,
                            bottom: if has_artist {
                                info_r.top + 17.5
                            } else {
                                info_r.bottom
                            },
                        },
                        &text_b_base,
                    );
                    if has_artist {
                        let art_w: Vec<u16> = session.info.artist.encode_utf16().collect();
                        ctx.DrawText(
                            &art_w,
                            &font_sub,
                            &D2D_RECT_F {
                                left: info_r.left,
                                top: info_r.top + 16.5,
                                right: info_r.right,
                                bottom: info_r.bottom + 1.0,
                            },
                            &text_sec_b,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }

                // Right-side compact transport buttons (`⏮ ▶ ⏭ >`)
                let tr_btns = [
                    (
                        CcHitTarget::MediaPrev,
                        layout.media_prev_rect,
                        0u8,
                        false,
                        session.info.prev_enabled,
                    ),
                    (
                        CcHitTarget::MediaPlayPause,
                        layout.media_play_rect,
                        if session.info.is_playing { 1u8 } else { 2u8 },
                        true,
                        session.info.play_pause_enabled,
                    ),
                    (
                        CcHitTarget::MediaNext,
                        layout.media_next_rect,
                        3u8,
                        false,
                        session.info.next_enabled,
                    ),
                ];
                for (ht, r_opt, glyph_kind, is_primary, enabled) in tr_btns {
                    if let Some(raw_br) = r_opt {
                        let hov = enabled && self.hovered_target == Some(ht);
                        let pressed = enabled && self.pressed_target == Some(ht) && hov;
                        let br = scale_rect(raw_br, pressed);
                        let rad = (br.bottom - br.top) * 0.5;
                        let br_rr = D2D1_ROUNDED_RECT {
                            rect: br,
                            radiusX: rad,
                            radiusY: rad,
                        };
                        if pressed {
                            ctx.FillRoundedRectangle(&br_rr, &pressed_b);
                        } else if hov {
                            ctx.FillRoundedRectangle(&br_rr, &tile_hover_b);
                        } else if is_primary {
                            if let Ok(pb) = self.surface.get_or_create_brush(circle_btn_fill) {
                                let _op = GfxSurface::with_brush_opacity(
                                    &pb,
                                    if enabled { 1.0 } else { 0.45 },
                                );
                                ctx.FillRoundedRectangle(&br_rr, &pb);
                            }
                        }
                        let _glyph_op = GfxSurface::with_brush_opacity(
                            &text_b,
                            if enabled { 1.0 } else { 0.34 },
                        );
                        let draw = match glyph_kind {
                            0 => draw_vec_media_prev,
                            1 => draw_vec_media_pause,
                            2 => draw_vec_media_play,
                            _ => draw_vec_media_next,
                        };
                        let _ = draw(
                            &self.surface,
                            (br.left + br.right) * 0.5,
                            (br.top + br.bottom) * 0.5,
                            if is_primary { 13.5 } else { 12.0 },
                            brush_ink(&text_b),
                        );
                    }
                }
                if let Some(open_r) = layout.media_open_rect {
                    let hov = self.hovered_target == Some(CcHitTarget::MediaOpen);
                    let _ = draw_vec_chevron_right(
                        &self.surface,
                        (open_r.left + open_r.right) * 0.5,
                        (open_r.top + open_r.bottom) * 0.5,
                        10.5,
                        if hov { text_c } else { muted_c },
                    );
                }
            }
            if let Some(div_y) = layout.media_divider_y {
                draw_hairline_h(&self.surface, 0.0, self.width, div_y, t, a);
            }

            // 2. MIDDLE SECTION: Borderless 3x2 Tiles OR Variant 1 Focused Subpage directly on single shell!
            let clip_top = layout.panel_top;
            let clip_bot = layout.sliders_divider_y.unwrap_or(layout.footer_divider_y);
            ctx.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: 0.0,
                    top: clip_top,
                    right: self.width,
                    bottom: clip_bot.max(clip_top + 1.0),
                },
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );

            let view_t = self.view_spring.value.clamp(0.0, 1.0);
            let page_t = self.page_spring.value.clamp(-0.15, 1.15);
            let main_alpha = (1.0 - view_t * 1.15).clamp(0.0, 1.0);
            let sub_alpha = ((view_t - 0.1) * 1.12).clamp(0.0, 1.0);
            let hw = self.hw_flags();

            if main_alpha > 0.01 && self.view == CcView::Main {
                let p_count = page_count_for_hw(&self.cc_cfg, hw);
                let gy = layout.panel_top + GRID_PAD_TOP;
                let page_span = self.width;
                let tile_rad = concentric_radius(shell_rad, 12.0); // 16 DIP at R_HERO=28
                let accent_top_c = D2D1_COLOR_F {
                    r: (accent_c.r + (1.0 - accent_c.r) * 0.14).min(1.0),
                    g: (accent_c.g + (1.0 - accent_c.g) * 0.14).min(1.0),
                    b: (accent_c.b + (1.0 - accent_c.b) * 0.14).min(1.0),
                    a: accent_c.a,
                };
                for p_idx in 0..p_count {
                    let dx = (p_idx as f32 - page_t) * page_span;
                    if dx.abs() >= page_span * 1.05 {
                        continue;
                    }
                    let page_fade =
                        (1.0 - (p_idx as f32 - page_t).abs() * 0.65).clamp(0.0, 1.0) * main_alpha;
                    ctx.SetTransform(&Matrix3x2::translation(dx, 0.0));
                    let (_, page_tiles) =
                        build_tiles_for_page(self.width, gy, &self.cc_cfg, hw, p_idx);
                    for (primary, secondary, raw_btn_r, lbl_r) in page_tiles {
                        let hov_left = self.hovered_target == Some(primary);
                        let hov_right = secondary
                            .map(|s| self.hovered_target == Some(s))
                            .unwrap_or(false);
                        let is_hovered = hov_left || hov_right;
                        let pressed_this = is_hovered
                            && (self.pressed_target == Some(primary)
                                || secondary
                                    .map(|s| self.pressed_target == Some(s))
                                    .unwrap_or(false));
                        let btn_r = scale_rect(raw_btn_r, pressed_this);
                        let anim_f = Self::tile_anim_index(primary)
                            .map(|idx| self.tile_active_anim[idx].clamp(0.0, 1.0))
                            .unwrap_or(0.0);
                        let tile_rr = D2D1_ROUNDED_RECT {
                            rect: btn_r,
                            radiusX: tile_rad,
                            radiusY: tile_rad,
                        };

                        let top_fill = lerp_c(inactive_tile_fill, accent_top_c, anim_f);
                        let bot_fill = lerp_c(inactive_tile_fill, accent_c, anim_f);
                        let draw_top = D2D1_COLOR_F {
                            a: top_fill.a * page_fade,
                            ..top_fill
                        };
                        let draw_bot = D2D1_COLOR_F {
                            a: bot_fill.a * page_fade,
                            ..bot_fill
                        };
                        if let Ok(gb) = self.surface.get_or_create_vertical_gradient(
                            draw_top,
                            draw_bot,
                            btn_r.top,
                            btn_r.bottom,
                        ) {
                            ctx.FillRoundedRectangle(&tile_rr, &gb);
                        } else if let Ok(fb) = self.surface.get_or_create_brush(draw_bot) {
                            ctx.FillRoundedRectangle(&tile_rr, &fb);
                        }

                        let glow_left = self.hover_fade.borrow().level(primary);
                        let glow_right =
                            secondary.map_or(0.0, |s| self.hover_fade.borrow().level(s));
                        for (left_half, glow) in [(true, glow_left), (false, glow_right)] {
                            let pressed_here = pressed_this && hov_left == left_half;
                            if glow <= 0.0 && !pressed_here {
                                continue;
                            }
                            let hi_c = if pressed_here {
                                D2D1_COLOR_F {
                                    r: 0.0,
                                    g: 0.0,
                                    b: 0.0,
                                    a: (if t.dark { 0.16 } else { 0.08 }) * a * page_fade,
                                }
                            } else {
                                D2D1_COLOR_F {
                                    r: 1.0,
                                    g: 1.0,
                                    b: 1.0,
                                    a: (if anim_f > 0.5 {
                                        0.14
                                    } else if t.dark {
                                        0.09
                                    } else {
                                        0.22
                                    }) * a
                                        * page_fade,
                                }
                            };
                            if let Ok(hi_b) = self.surface.get_or_create_brush(hi_c) {
                                let _glow = GfxSurface::with_brush_opacity(
                                    &hi_b,
                                    if pressed_here { 1.0 } else { glow },
                                );
                                if secondary.is_some() {
                                    let mid = btn_r.left + (btn_r.right - btn_r.left) * 0.62;
                                    let sub_r = if left_half {
                                        D2D_RECT_F {
                                            right: mid,
                                            ..btn_r
                                        }
                                    } else {
                                        D2D_RECT_F { left: mid, ..btn_r }
                                    };
                                    if let Ok(clip_geom) =
                                        self.surface.get_or_create_rounded_rect_geometry(tile_rr)
                                    {
                                        let mut lp = D2D1_LAYER_PARAMETERS1 {
                                            contentBounds: btn_r,
                                            geometricMask: std::mem::ManuallyDrop::new(Some(
                                                clip_geom.into(),
                                            )),
                                            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                            maskTransform: Matrix3x2::identity(),
                                            opacity: 1.0,
                                            opacityBrush: std::mem::ManuallyDrop::new(None),
                                            layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                                        };
                                        ctx.PushLayer(&lp, None);
                                        ctx.FillRectangle(&sub_r, &hi_b);
                                        ctx.PopLayer();
                                        std::mem::ManuallyDrop::drop(&mut lp.geometricMask);
                                    }
                                } else {
                                    ctx.FillRoundedRectangle(&tile_rr, &hi_b);
                                }
                            }
                        }

                        // Inactive subtle border vs active catchlight, plus cursor-tracked prism rim on hover!
                        if is_hovered && !pressed_this {
                            draw_cursor_prism_rim(
                                &self.surface,
                                btn_r,
                                tile_rad,
                                D2D_POINT_2F {
                                    x: self.cursor_dip.0 - dx,
                                    y: self.cursor_dip.1,
                                },
                                t,
                                0.88 * a * page_fade,
                            );
                        } else if anim_f < 0.95 {
                            if let Ok(bb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                                a: inactive_tile_border.a * (1.0 - anim_f) * page_fade,
                                ..inactive_tile_border
                            }) {
                                ctx.DrawRoundedRectangle(&tile_rr, &bb, 0.9, None);
                            }
                        }

                        let fg_c = lerp_c(
                            D2D1_COLOR_F {
                                a: text_c.a * page_fade,
                                ..text_c
                            },
                            D2D1_COLOR_F {
                                a: on_accent_c.a * page_fade,
                                ..on_accent_c
                            },
                            anim_f,
                        );
                        let has_split = secondary.is_some();
                        let icon_cx = if has_split {
                            btn_r.left + (btn_r.right - btn_r.left) * 0.31
                        } else {
                            (btn_r.left + btn_r.right) * 0.5
                        };
                        let icon_cy = (btn_r.top + btn_r.bottom) * 0.5;

                        // Whisper-thin 1 DIP vertical split divider inside ALL inactive AND active split tiles!
                        if has_split {
                            let div_x =
                                (btn_r.left + (btn_r.right - btn_r.left) * 0.62).round() + 0.5;
                            let div_c = lerp_c(
                                D2D1_COLOR_F {
                                    a: split_div_inactive.a * page_fade,
                                    ..split_div_inactive
                                },
                                D2D1_COLOR_F {
                                    r: on_accent_c.r,
                                    g: on_accent_c.g,
                                    b: on_accent_c.b,
                                    a: 0.25 * a * page_fade,
                                },
                                anim_f,
                            );
                            if let Ok(db) = self.surface.get_or_create_brush(div_c) {
                                ctx.DrawLine(
                                    D2D_POINT_2F {
                                        x: div_x,
                                        y: icon_cy - 12.0,
                                    },
                                    D2D_POINT_2F {
                                        x: div_x,
                                        y: icon_cy + 12.0,
                                    },
                                    &db,
                                    1.0,
                                    None,
                                );
                            }
                            let chev_cx = btn_r.left + (btn_r.right - btn_r.left) * 0.81;
                            let _ = draw_vec_chevron_right(
                                &self.surface,
                                chev_cx,
                                icon_cy,
                                10.5,
                                D2D1_COLOR_F {
                                    a: fg_c.a * 0.82,
                                    ..fg_c
                                },
                            );
                        } else if matches!(
                            primary,
                            CcHitTarget::StudioEffects | CcHitTarget::Accessibility
                        ) {
                            let chev_cx = btn_r.right - 13.0;
                            let _ = draw_vec_chevron_right(
                                &self.surface,
                                chev_cx,
                                icon_cy,
                                9.5,
                                D2D1_COLOR_F {
                                    a: fg_c.a * 0.72,
                                    ..fg_c
                                },
                            );
                        }

                        match primary {
                            CcHitTarget::WifiToggle => {
                                if !self.snap.wifi_has_adapter {
                                    let _ = draw_vec_ethernet(
                                        &self.surface,
                                        icon_cx,
                                        icon_cy,
                                        15.5,
                                        fg_c,
                                    );
                                } else {
                                    let _ =
                                        draw_vec_wifi(&self.surface, icon_cx, icon_cy, 15.5, fg_c);
                                }
                            }
                            CcHitTarget::BtToggle => {
                                let _ =
                                    draw_vec_bluetooth(&self.surface, icon_cx, icon_cy, 15.0, fg_c);
                            }
                            CcHitTarget::StudioEffects => {
                                let _ = draw_vec_camera_sparkles(
                                    &self.surface,
                                    icon_cx - 6.0,
                                    icon_cy,
                                    15.0,
                                    fg_c,
                                );
                            }
                            CcHitTarget::Airplane => {
                                let _ =
                                    draw_vec_airplane(&self.surface, icon_cx, icon_cy, 15.5, fg_c);
                            }
                            CcHitTarget::Accessibility => {
                                let _ = draw_vec_accessibility(
                                    &self.surface,
                                    icon_cx - 6.0,
                                    icon_cy,
                                    15.5,
                                    fg_c,
                                );
                            }
                            CcHitTarget::EnergySaver => {
                                let _ = draw_vec_leaf(&self.surface, icon_cx, icon_cy, 15.0, fg_c);
                            }
                            CcHitTarget::NightLight => {
                                let _ = draw_vec_sun(&self.surface, icon_cx, icon_cy, 15.0, fg_c);
                            }
                            CcHitTarget::FocusDnd => {
                                let _ = draw_vec_moon(&self.surface, icon_cx, icon_cy, 14.5, fg_c);
                            }
                            CcHitTarget::Hotspot => {
                                let _ =
                                    draw_vec_hotspot(&self.surface, icon_cx, icon_cy, 15.0, fg_c);
                            }
                            CcHitTarget::Projection => {
                                let _ = draw_vec_projection_mode(
                                    &self.surface,
                                    icon_cx,
                                    icon_cy,
                                    15.0,
                                    fg_c,
                                    1,
                                );
                            }
                            CcHitTarget::ThemeToggle => {
                                let spin = self.theme_icon_spin.clamp(0.0, 1.0);
                                if spin > 0.001 {
                                    let ease = 1.0 - (1.0 - spin).powi(2);
                                    let angle_deg = (1.0 - ease) * 180.0;
                                    let pulse = 1.0 + (spin * std::f32::consts::PI).sin() * 0.16;
                                    let mut cur_xf = Matrix3x2::identity();
                                    ctx.GetTransform(&mut cur_xf);
                                    let scale_xf = Matrix3x2 {
                                        M11: pulse,
                                        M12: 0.0,
                                        M21: 0.0,
                                        M22: pulse,
                                        M31: 0.0,
                                        M32: 0.0,
                                    };
                                    let local = Matrix3x2::translation(-icon_cx, -icon_cy)
                                        * scale_xf
                                        * Matrix3x2::rotation(angle_deg, 0.0, 0.0)
                                        * Matrix3x2::translation(icon_cx, icon_cy);
                                    ctx.SetTransform(&(local * cur_xf));
                                    let _ =
                                        draw_vec_theme(&self.surface, icon_cx, icon_cy, 15.0, fg_c);
                                    ctx.SetTransform(&cur_xf);
                                } else {
                                    let _ =
                                        draw_vec_theme(&self.surface, icon_cx, icon_cy, 15.0, fg_c);
                                }
                            }
                            CcHitTarget::Awake => {
                                let _ =
                                    draw_vec_coffee(&self.surface, icon_cx, icon_cy, 15.5, fg_c);
                            }
                            _ => {}
                        }

                        // Centered caption below tile (100% i18n, zero hardcoded English strings!)
                        let caption: String = match primary {
                            CcHitTarget::WifiToggle => {
                                if !self.snap.wifi_has_adapter {
                                    if self.snap.ethernet_connected {
                                        self.lang.t("wifi.ethernet").into()
                                    } else {
                                        self.lang.t("cc.network").into()
                                    }
                                } else if !self.snap.wifi_on {
                                    self.lang.t("cc.wifi_off").into()
                                } else if !self.snap.wifi_ssid.is_empty() {
                                    self.snap.wifi_ssid.clone()
                                } else {
                                    self.lang.t("mod.wifi").into()
                                }
                            }
                            CcHitTarget::BtToggle => {
                                if !self.snap.bt_available {
                                    self.lang.t("cc.no_bt").into()
                                } else if !self.snap.bt_on {
                                    self.lang.t("cc.bt_off").into()
                                } else if let Some(ref dev) = self.snap.bt_connected_name {
                                    dev.clone()
                                } else {
                                    self.lang.t("mod.bluetooth").into()
                                }
                            }
                            CcHitTarget::StudioEffects => self.lang.t("cc.studio_effects").into(),
                            CcHitTarget::Airplane => self.lang.t("cc.airplane_mode").into(),
                            CcHitTarget::Accessibility => self.lang.t("cc.accessibility").into(),
                            CcHitTarget::EnergySaver => self.lang.t("cc.energy_saver").into(),
                            CcHitTarget::NightLight => self.lang.t("cc.night_light").into(),
                            CcHitTarget::FocusDnd => self.lang.t("cc.focus_dnd").into(),
                            CcHitTarget::Hotspot => self.lang.t("cc.hotspot").into(),
                            CcHitTarget::Projection => self.lang.t("cc.project").into(),
                            CcHitTarget::ThemeToggle => {
                                if t.dark {
                                    self.lang.t("cc.theme_dark").into()
                                } else {
                                    self.lang.t("cc.theme_light").into()
                                }
                            }
                            CcHitTarget::Awake => self.lang.t("cc.keep_awake").into(),
                            _ => String::new(),
                        };
                        let cw: Vec<u16> = caption.encode_utf16().collect();
                        let cap_hi =
                            (anim_f.max(if is_hovered { 0.85 } else { 0.0 })).clamp(0.0, 1.0);
                        let base_cap = lerp_c(text_sec_c, text_c, cap_hi);
                        let cap_c = D2D1_COLOR_F {
                            a: base_cap.a * page_fade,
                            ..base_cap
                        };
                        if let Ok(cb) = self.surface.get_or_create_brush(cap_c) {
                            ctx.DrawText(
                                &cw,
                                &font_label,
                                &lbl_r,
                                &cb,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                    }
                }
                ctx.SetTransform(&Matrix3x2::identity());

                // Centered horizontal pagination dots directly BELOW the 6 tiles (`• ·`)
                for &(p_idx, dr) in &layout.pager_dots {
                    let dcx = (dr.left + dr.right) * 0.5;
                    let dcy = (dr.top + dr.bottom) * 0.5;
                    let focus = (1.0 - (p_idx as f32 - page_t).abs()).clamp(0.0, 1.0);
                    let dot_r = 2.6 + focus * 0.4;
                    let dot_c = D2D1_COLOR_F {
                        r: t.text.r,
                        g: t.text.g,
                        b: t.text.b,
                        a: (0.28 + 0.62 * focus) * a * main_alpha,
                    };
                    if let Ok(db) = self.surface.get_or_create_brush(dot_c) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: dcx, y: dcy },
                                radiusX: dot_r,
                                radiusY: dot_r,
                            },
                            &db,
                        );
                    }
                }
            }

            let active_subview = if self.view != CcView::Main {
                self.view
            } else {
                self.last_subview
            };
            if sub_alpha > 0.01
                && matches!(
                    active_subview,
                    CcView::Accessibility
                        | CcView::StudioEffects
                        | CcView::NightLight
                        | CcView::Customize
                )
            {
                let sub_slide_x = (1.0 - view_t) * (self.width * 0.35);
                ctx.SetTransform(&Matrix3x2::translation(sub_slide_x, 0.0));
                let sub_text_c = D2D1_COLOR_F {
                    a: text_c.a * sub_alpha,
                    ..text_c
                };
                let sub_muted_c = D2D1_COLOR_F {
                    a: muted_c.a * sub_alpha,
                    ..muted_c
                };

                if active_subview == CcView::Customize {
                    let (back_r, reset_r, hdr_bot, c_rows, total_items, vis_items, _) =
                        customize_subview_layout(
                            self.width,
                            layout.panel_top,
                            &self.cc_cfg,
                            hw,
                            self.lang,
                            self.customize_scroll,
                        );
                    // Circular 28x28 Back button (`‹`)
                    let back_hov = self.hovered_target == Some(CcHitTarget::CustomizeBack);
                    let back_col = if back_hov {
                        D2D1_COLOR_F {
                            a: tile_hover_c.a * sub_alpha,
                            ..tile_hover_c
                        }
                    } else {
                        D2D1_COLOR_F {
                            a: circle_btn_fill.a * sub_alpha,
                            ..circle_btn_fill
                        }
                    };
                    if let Ok(bb) = self.surface.get_or_create_brush(back_col) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: (back_r.left + back_r.right) * 0.5,
                                    y: (back_r.top + back_r.bottom) * 0.5,
                                },
                                radiusX: 14.0,
                                radiusY: 14.0,
                            },
                            &bb,
                        );
                    }
                    if let Ok(brb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                        a: circle_btn_border.a * sub_alpha,
                        ..circle_btn_border
                    }) {
                        ctx.DrawEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: (back_r.left + back_r.right) * 0.5,
                                    y: (back_r.top + back_r.bottom) * 0.5,
                                },
                                radiusX: 13.5,
                                radiusY: 13.5,
                            },
                            &brb,
                            0.85,
                            None,
                        );
                    }
                    let _ = draw_vec_chevron_left(
                        &self.surface,
                        (back_r.left + back_r.right) * 0.5,
                        (back_r.top + back_r.bottom) * 0.5,
                        12.0,
                        sub_text_c,
                    );
                    let hdr_txt = self.lang.t("cc.edit_controls");
                    let hw_u: Vec<u16> = hdr_txt.encode_utf16().collect();
                    if let Ok(tb) = self.surface.get_or_create_brush(sub_text_c) {
                        ctx.DrawText(
                            &hw_u,
                            &font_title,
                            &D2D_RECT_F {
                                left: back_r.right + 10.0,
                                top: back_r.top,
                                right: reset_r.left - 8.0,
                                bottom: back_r.bottom,
                            },
                            &tb,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                    // Header secondary Reset pill
                    let rst_hov = self.hovered_target == Some(CcHitTarget::CustomizeReset);
                    let rst_col = if rst_hov {
                        D2D1_COLOR_F {
                            a: tile_hover_c.a * sub_alpha,
                            ..tile_hover_c
                        }
                    } else {
                        D2D1_COLOR_F {
                            a: circle_btn_fill.a * sub_alpha,
                            ..circle_btn_fill
                        }
                    };
                    let rst_rr = D2D1_ROUNDED_RECT {
                        rect: reset_r,
                        radiusX: (reset_r.bottom - reset_r.top) * 0.5,
                        radiusY: (reset_r.bottom - reset_r.top) * 0.5,
                    };
                    if let Ok(rb) = self.surface.get_or_create_brush(rst_col) {
                        ctx.FillRoundedRectangle(&rst_rr, &rb);
                    }
                    if let Ok(rbb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                        a: circle_btn_border.a * sub_alpha,
                        ..circle_btn_border
                    }) {
                        ctx.DrawRoundedRectangle(&rst_rr, &rbb, 0.85, None);
                    }
                    let rst_w: Vec<u16> = self.lang.t("common.reset").encode_utf16().collect();
                    if let Ok(tb) = self.surface.get_or_create_brush(sub_text_c) {
                        ctx.DrawText(
                            &rst_w,
                            &font_badge,
                            &reset_r,
                            &tb,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                    draw_hairline_h(&self.surface, 0.0, self.width, hdr_bot, t, a * sub_alpha);

                    for (row_i, row) in c_rows.iter().enumerate() {
                        let rr = row.row_rect;
                        if row_i > 0 {
                            draw_hairline_h(
                                &self.surface,
                                OUTER_PAD,
                                self.width - OUTER_PAD,
                                rr.top,
                                t,
                                a * sub_alpha,
                            );
                        }
                        let is_add = matches!(row.kind, CcCustomizeRowKind::AddApp);
                        let dragging_this = match (row.kind, self.drag_target) {
                            (
                                CcCustomizeRowKind::Tile { idx, .. },
                                CcDragTarget::CustomizeTile(di),
                            ) => idx == di,
                            _ => false,
                        };
                        let row_hov = match row.kind {
                            CcCustomizeRowKind::Tile { idx, .. } => {
                                self.hovered_target == Some(CcHitTarget::CustomizeToggleTile(idx))
                                    || self.hovered_target == Some(CcHitTarget::CustomizeGrip(idx))
                            }
                            CcCustomizeRowKind::AddApp => {
                                self.hovered_target == Some(CcHitTarget::AddCustomApp)
                            }
                            CcCustomizeRowKind::CustomApp { app_idx, .. } => {
                                self.hovered_target
                                    == Some(CcHitTarget::CustomizeRemoveApp(app_idx))
                            }
                        };
                        if dragging_this || row_hov || is_add {
                            let bg_col = if is_add {
                                D2D1_COLOR_F {
                                    a: (if row_hov { 0.28 } else { 0.16 }) * a * sub_alpha,
                                    ..accent_c
                                }
                            } else if dragging_this {
                                D2D1_COLOR_F {
                                    a: 0.22 * a * sub_alpha,
                                    ..accent_c
                                }
                            } else {
                                D2D1_COLOR_F {
                                    a: tile_hover_c.a * 0.55 * sub_alpha,
                                    ..tile_hover_c
                                }
                            };
                            if let Ok(rb) = self.surface.get_or_create_brush(bg_col) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: D2D_RECT_F {
                                            left: rr.left - 4.0,
                                            top: rr.top + 2.0,
                                            right: rr.right + 4.0,
                                            bottom: rr.bottom - 2.0,
                                        },
                                        radiusX: t.radii.control,
                                        radiusY: t.radii.control,
                                    },
                                    &rb,
                                );
                            }
                        }
                        match row.kind {
                            CcCustomizeRowKind::Tile {
                                idx: _,
                                visible,
                                grip_rect,
                                toggle_rect,
                            } => {
                                let grip_c = if dragging_this { accent_c } else { sub_muted_c };
                                let _ = draw_vec_drag_grip(
                                    &self.surface,
                                    (grip_rect.left + grip_rect.right) * 0.5 - 2.0,
                                    (rr.top + rr.bottom) * 0.5,
                                    14.0,
                                    grip_c,
                                );
                                let lw: Vec<u16> = row.label.encode_utf16().collect();
                                if let Ok(tb) = self.surface.get_or_create_brush(if visible {
                                    sub_text_c
                                } else {
                                    sub_muted_c
                                }) {
                                    ctx.DrawText(
                                        &lw,
                                        &font_sub,
                                        &D2D_RECT_F {
                                            left: grip_rect.right,
                                            top: rr.top,
                                            right: toggle_rect.left - 6.0,
                                            bottom: rr.bottom,
                                        },
                                        &tb,
                                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                        DWRITE_MEASURING_MODE_NATURAL,
                                    );
                                }
                                draw_pill_switch(
                                    &row.label,
                                    D2D_RECT_F {
                                        left: toggle_rect.left,
                                        top: rr.top,
                                        right: rr.right + 26.0,
                                        bottom: rr.bottom,
                                    },
                                    visible,
                                    a * sub_alpha,
                                );
                            }
                            CcCustomizeRowKind::AddApp => {
                                let txt = format!("+ {}", row.label);
                                draw_symbol_text(
                                    &self.surface,
                                    &txt,
                                    &font_label,
                                    rr,
                                    13.0,
                                    sub_text_c,
                                    true,
                                    self.lang.is_rtl(),
                                );
                            }
                            CcCustomizeRowKind::CustomApp {
                                app_idx,
                                remove_rect,
                            } => {
                                let mut text_left = rr.left + 6.0;
                                if let Some(Some(bmp)) = self.custom_app_icons.get(app_idx) {
                                    let ir = D2D_RECT_F {
                                        left: rr.left + 4.0,
                                        top: (rr.top + rr.bottom) * 0.5 - 9.0,
                                        right: rr.left + 22.0,
                                        bottom: (rr.top + rr.bottom) * 0.5 + 9.0,
                                    };
                                    ctx.DrawBitmap(
                                        &bmp.bitmap,
                                        Some(&ir),
                                        a * sub_alpha,
                                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                        None,
                                        None,
                                    );
                                    text_left = ir.right + 8.0;
                                }
                                let lw: Vec<u16> = row.label.encode_utf16().collect();
                                if let Ok(tb) = self.surface.get_or_create_brush(sub_text_c) {
                                    ctx.DrawText(
                                        &lw,
                                        &font_sub,
                                        &D2D_RECT_F {
                                            left: text_left,
                                            top: rr.top,
                                            right: remove_rect.left - 4.0,
                                            bottom: rr.bottom,
                                        },
                                        &tb,
                                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                        DWRITE_MEASURING_MODE_NATURAL,
                                    );
                                }
                                let rcx = (remove_rect.left + remove_rect.right) * 0.5;
                                let rcy = (remove_rect.top + remove_rect.bottom) * 0.5;
                                let rm_col = if row_hov {
                                    color_with_alpha(t.danger, a * sub_alpha)
                                } else {
                                    sub_muted_c
                                };
                                if let Ok(xb) = self.surface.get_or_create_brush(rm_col) {
                                    ctx.DrawLine(
                                        D2D_POINT_2F {
                                            x: rcx - 3.5,
                                            y: rcy - 3.5,
                                        },
                                        D2D_POINT_2F {
                                            x: rcx + 3.5,
                                            y: rcy + 3.5,
                                        },
                                        &xb,
                                        1.4,
                                        None,
                                    );
                                    ctx.DrawLine(
                                        D2D_POINT_2F {
                                            x: rcx + 3.5,
                                            y: rcy - 3.5,
                                        },
                                        D2D_POINT_2F {
                                            x: rcx - 3.5,
                                            y: rcy + 3.5,
                                        },
                                        &xb,
                                        1.4,
                                        None,
                                    );
                                }
                            }
                        }
                    }

                    // Thin subtle scroll bar only when custom apps push past 12 rows
                    if total_items > vis_items && vis_items > 0 {
                        let track_top = hdr_bot + 8.0;
                        let track_bot = layout.footer_divider_y - 8.0;
                        let track_h = (track_bot - track_top).max(20.0);
                        let frac = vis_items as f32 / total_items as f32;
                        let thumb_h = (track_h * frac).max(20.0);
                        let max_scroll = total_items.saturating_sub(vis_items).max(1) as f32;
                        let prog = (self.customize_scroll as f32 / max_scroll).clamp(0.0, 1.0);
                        let ty = track_top + (track_h - thumb_h) * prog;
                        if let Ok(sb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                            a: muted_c.a * 0.50 * sub_alpha,
                            ..muted_c
                        }) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: self.width - 6.0,
                                        top: ty,
                                        right: self.width - 3.0,
                                        bottom: ty + thumb_h,
                                    },
                                    radiusX: 1.5,
                                    radiusY: 1.5,
                                },
                                &sb,
                            );
                        }
                    }
                    ctx.SetTransform(&Matrix3x2::identity());
                } else {
                    let (back_r, gear_opt, hdr_bot, rows, _) =
                        subview_rows_for(self.width, layout.panel_top, active_subview);

                    let back_ht = match active_subview {
                        CcView::Accessibility => CcHitTarget::A11yBack,
                        CcView::StudioEffects => CcHitTarget::StudioBack,
                        _ => CcHitTarget::NlBack,
                    };
                    let back_hov = self.hovered_target == Some(back_ht);
                    let back_col = if back_hov {
                        D2D1_COLOR_F {
                            a: tile_hover_c.a * sub_alpha,
                            ..tile_hover_c
                        }
                    } else {
                        D2D1_COLOR_F {
                            a: circle_btn_fill.a * sub_alpha,
                            ..circle_btn_fill
                        }
                    };
                    if let Ok(bb) = self.surface.get_or_create_brush(back_col) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: (back_r.left + back_r.right) * 0.5,
                                    y: (back_r.top + back_r.bottom) * 0.5,
                                },
                                radiusX: 14.0,
                                radiusY: 14.0,
                            },
                            &bb,
                        );
                    }
                    if let Ok(brb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                        a: circle_btn_border.a * sub_alpha,
                        ..circle_btn_border
                    }) {
                        ctx.DrawEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: (back_r.left + back_r.right) * 0.5,
                                    y: (back_r.top + back_r.bottom) * 0.5,
                                },
                                radiusX: 13.5,
                                radiusY: 13.5,
                            },
                            &brb,
                            0.85,
                            None,
                        );
                    }
                    let _ = draw_vec_chevron_left(
                        &self.surface,
                        (back_r.left + back_r.right) * 0.5,
                        (back_r.top + back_r.bottom) * 0.5,
                        12.0,
                        sub_text_c,
                    );
                    let header_title = match active_subview {
                        CcView::Accessibility => self.lang.t("cc.a11y_title"),
                        CcView::StudioEffects => self.lang.t("cc.studio_title"),
                        _ => self.lang.t("cc.night_light"),
                    };
                    let title_w: Vec<u16> = header_title.encode_utf16().collect();
                    let title_right = if active_subview == CcView::NightLight {
                        self.width - OUTER_PAD - 84.0
                    } else {
                        self.width - OUTER_PAD - 36.0
                    };
                    if let Ok(tb) = self.surface.get_or_create_brush(sub_text_c) {
                        ctx.DrawText(
                            &title_w,
                            &font_title,
                            &D2D_RECT_F {
                                left: back_r.right + 10.0,
                                top: back_r.top,
                                right: title_right,
                                bottom: back_r.bottom,
                            },
                            &tb,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }

                    // Header hollow Settings gear (`⚙`) moving legacy bottom links into unified chrome!
                    if let Some((gear_ht, gr)) = gear_opt {
                        let g_hov = self.hovered_target == Some(gear_ht);
                        let g_col = if g_hov {
                            D2D1_COLOR_F {
                                a: tile_hover_c.a * sub_alpha,
                                ..tile_hover_c
                            }
                        } else {
                            D2D1_COLOR_F {
                                a: circle_btn_fill.a * sub_alpha,
                                ..circle_btn_fill
                            }
                        };
                        if let Ok(gb) = self.surface.get_or_create_brush(g_col) {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: (gr.left + gr.right) * 0.5,
                                        y: (gr.top + gr.bottom) * 0.5,
                                    },
                                    radiusX: 14.0,
                                    radiusY: 14.0,
                                },
                                &gb,
                            );
                        }
                        if let Ok(grb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                            a: circle_btn_border.a * sub_alpha,
                            ..circle_btn_border
                        }) {
                            ctx.DrawEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: (gr.left + gr.right) * 0.5,
                                        y: (gr.top + gr.bottom) * 0.5,
                                    },
                                    radiusX: 13.5,
                                    radiusY: 13.5,
                                },
                                &grb,
                                0.85,
                                None,
                            );
                        }
                        let _ = draw_vec_gear(
                            &self.surface,
                            (gr.left + gr.right) * 0.5,
                            (gr.top + gr.bottom) * 0.5,
                            13.5,
                            if g_hov { sub_text_c } else { sub_muted_c },
                        );
                    }
                    draw_hairline_h(&self.surface, 0.0, self.width, hdr_bot, t, a * sub_alpha);

                    if active_subview == CcView::NightLight {
                        for &(ht, rr) in &rows {
                            let hov = self.hovered_target == Some(ht);
                            match ht {
                                CcHitTarget::NlToggle => {
                                    draw_pill_switch(
                                        "night_light",
                                        D2D_RECT_F {
                                            left: rr.left,
                                            top: rr.top,
                                            right: rr.right + 26.0,
                                            bottom: rr.bottom,
                                        },
                                        self.snap.night_light_enabled,
                                        a * sub_alpha,
                                    );
                                }
                                CcHitTarget::NlStrengthSlider => {
                                    let pct = (self.nl_strength_disp * 100.0).round() as u32;
                                    let kelvin = self.snap.night_light_kelvin;
                                    let cap_left = self.lang.t("cc.nl_warmth");
                                    let cap_right = if self.snap.night_light_enabled {
                                        format!("{pct}% · {kelvin}K")
                                    } else {
                                        self.lang.t("common.off").to_string()
                                    };
                                    let clw: Vec<u16> = cap_left.encode_utf16().collect();
                                    if let Ok(mb) = self.surface.get_or_create_brush(sub_muted_c) {
                                        ctx.DrawText(
                                            &clw,
                                            &font_sub,
                                            &D2D_RECT_F {
                                                left: rr.left + 2.0,
                                                top: rr.top - 22.0,
                                                right: rr.left + 150.0,
                                                bottom: rr.top - 4.0,
                                            },
                                            &mb,
                                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                            DWRITE_MEASURING_MODE_NATURAL,
                                        );
                                    }
                                    let val_col = if self.snap.night_light_enabled {
                                        sub_text_c
                                    } else {
                                        sub_muted_c
                                    };
                                    self.surface.draw_tabular_line(
                                        &cap_right,
                                        glass_core::T_CAPTION * txt_scale,
                                        FontWeight::Medium,
                                        TextAlign::Trailing,
                                        rtl,
                                        D2D_RECT_F {
                                            left: rr.left + 140.0,
                                            top: rr.top - 22.0,
                                            right: rr.right - 2.0,
                                            bottom: rr.top - 4.0,
                                        },
                                        val_col,
                                    );
                                    draw_glass_warmth_slider(
                                        &self.surface,
                                        rr,
                                        self.nl_strength_disp,
                                        self.snap.night_light_enabled,
                                        t,
                                        a * sub_alpha,
                                    );
                                }
                                CcHitTarget::NlPresetSubtle
                                | CcHitTarget::NlPresetBalanced
                                | CcHitTarget::NlPresetWarm => {
                                    let (preset_val, lbl) = match ht {
                                        CcHitTarget::NlPresetSubtle => {
                                            (0.30_f32, self.lang.t("cc.nl_soft"))
                                        }
                                        CcHitTarget::NlPresetBalanced => {
                                            (0.55_f32, self.lang.t("cc.nl_balanced"))
                                        }
                                        _ => (0.85_f32, self.lang.t("cc.nl_warm")),
                                    };
                                    let selected = self.snap.night_light_enabled
                                        && (self.snap.night_light_strength - preset_val).abs()
                                            < 0.08;
                                    let pill_col = if selected {
                                        D2D1_COLOR_F {
                                            a: 0.22 * a * sub_alpha,
                                            ..accent_c
                                        }
                                    } else if hov {
                                        D2D1_COLOR_F {
                                            a: tile_hover_c.a * sub_alpha,
                                            ..tile_hover_c
                                        }
                                    } else {
                                        D2D1_COLOR_F {
                                            a: inactive_tile_fill.a * sub_alpha,
                                            ..inactive_tile_fill
                                        }
                                    };
                                    let pill_rr = D2D1_ROUNDED_RECT {
                                        rect: rr,
                                        radiusX: 16.0,
                                        radiusY: 16.0,
                                    };
                                    if let Ok(pb) = self.surface.get_or_create_brush(pill_col) {
                                        ctx.FillRoundedRectangle(&pill_rr, &pb);
                                    }
                                    if selected {
                                        if let Ok(rb) =
                                            self.surface.get_or_create_brush(D2D1_COLOR_F {
                                                a: 0.50 * a * sub_alpha,
                                                ..accent_c
                                            })
                                        {
                                            ctx.DrawRoundedRectangle(&pill_rr, &rb, 1.2, None);
                                        }
                                    }
                                    let lw: Vec<u16> = lbl.encode_utf16().collect();
                                    if let Ok(tb) = self.surface.get_or_create_brush(sub_text_c) {
                                        ctx.DrawText(
                                            &lw,
                                            &font_label,
                                            &rr,
                                            &tb,
                                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                            DWRITE_MEASURING_MODE_NATURAL,
                                        );
                                    }
                                }
                                _ => {}
                            }
                        }
                    } else {
                        for (row_i, &(ht, rr)) in rows.iter().enumerate() {
                            if row_i > 0 {
                                draw_hairline_h(
                                    &self.surface,
                                    OUTER_PAD,
                                    self.width - OUTER_PAD,
                                    rr.top,
                                    t,
                                    a * sub_alpha,
                                );
                            }
                            let hov = self.hovered_target == Some(ht);
                            if hov {
                                if let Ok(rb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                                    a: tile_hover_c.a * 0.65 * sub_alpha,
                                    ..tile_hover_c
                                }) {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: rr.left - 4.0,
                                                top: rr.top + 2.0,
                                                right: rr.right + 4.0,
                                                bottom: rr.bottom - 2.0,
                                            },
                                            radiusX: t.radii.control,
                                            radiusY: t.radii.control,
                                        },
                                        &rb,
                                    );
                                }
                            }
                            let label = match ht {
                                CcHitTarget::A11yMagnifier => self.lang.t("cc.a11y_magnifier"),
                                CcHitTarget::A11yColorFilters => {
                                    self.lang.t("cc.a11y_color_filters")
                                }
                                CcHitTarget::A11yCaptions => self.lang.t("cc.a11y_captions"),
                                CcHitTarget::A11yHighContrast => {
                                    self.lang.t("cc.a11y_high_contrast")
                                }
                                CcHitTarget::A11yNarrator => self.lang.t("cc.a11y_narrator"),
                                CcHitTarget::A11yOsk => self.lang.t("cc.a11y_osk"),
                                CcHitTarget::StudioMicMute => self.lang.t("cc.studio_mic_active"),
                                _ => self.lang.t("cc.studio_open_camera"),
                            };
                            let toggle_state = match ht {
                                CcHitTarget::A11yMagnifier => Some(self.snap.a11y_magnifier),
                                CcHitTarget::A11yColorFilters => {
                                    Some(self.snap.color_filters_enabled)
                                }
                                CcHitTarget::A11yCaptions => Some(self.snap.a11y_captions),
                                CcHitTarget::A11yHighContrast => Some(self.snap.a11y_high_contrast),
                                CcHitTarget::A11yNarrator => Some(self.snap.a11y_narrator),
                                CcHitTarget::A11yOsk => Some(self.snap.a11y_osk),
                                CcHitTarget::StudioMicMute => Some(!self.snap.mic_muted),
                                _ => None,
                            };
                            let lw: Vec<u16> = label.encode_utf16().collect();
                            if let Ok(tb) = self.surface.get_or_create_brush(sub_text_c) {
                                ctx.DrawText(
                                    &lw,
                                    &font_sub,
                                    &D2D_RECT_F {
                                        left: rr.left + 4.0,
                                        top: rr.top,
                                        right: rr.right
                                            - if toggle_state.is_some() { 54.0 } else { 22.0 },
                                        bottom: rr.bottom,
                                    },
                                    &tb,
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                    DWRITE_MEASURING_MODE_NATURAL,
                                );
                            }
                            if let Some(on) = toggle_state {
                                draw_pill_switch(
                                    label,
                                    D2D_RECT_F {
                                        left: rr.left,
                                        top: rr.top,
                                        right: rr.right + 26.0,
                                        bottom: rr.bottom,
                                    },
                                    on,
                                    a * sub_alpha,
                                );
                            } else {
                                let _ = draw_vec_chevron_right(
                                    &self.surface,
                                    rr.right - 8.0,
                                    (rr.top + rr.bottom) * 0.5,
                                    9.5,
                                    sub_muted_c,
                                );
                            }
                        }
                    }
                    ctx.SetTransform(&Matrix3x2::identity());
                }
            }

            ctx.PopAxisAlignedClip();

            // 3. SLIDERS SECTION: Symmetric Hero Spatial Sliders directly on shell (Main view only!)
            if let Some(div_y) = layout.sliders_divider_y {
                draw_hairline_h(&self.surface, 0.0, self.width, div_y, t, a);
            }
            if layout.sliders_visible {
                let b_sr = layout.bright_slider_rect;
                let b_supported =
                    matches!(self.snap.brightness_state, BrightnessState::Supported(_));
                let b_val = if b_supported { self.bright_disp } else { 0.0 };
                draw_hero_spatial_slider(
                    &self.surface,
                    b_sr,
                    b_val,
                    b_supported,
                    t,
                    a,
                    false,
                    false,
                );
                let b_pct_txt = if b_supported {
                    format!("{}%", (self.bright_disp * 100.0).round() as i32)
                } else {
                    "—".to_string()
                };
                self.surface.draw_tabular_line(
                    &b_pct_txt,
                    glass_core::T_SECONDARY * txt_scale,
                    FontWeight::Medium,
                    TextAlign::Trailing,
                    rtl,
                    layout.bright_pct_rect,
                    text_c,
                );

                // Symmetric Display DDC/CI drill-down pill `[🖥 >]`
                let disp_hov = self.hovered_target == Some(CcHitTarget::DisplayOpen);
                let disp_press = self.pressed_target == Some(CcHitTarget::DisplayOpen) && disp_hov;
                let dr = scale_rect(layout.display_drill_rect, disp_press);
                let dr_rad = (dr.bottom - dr.top) * 0.5;
                let dr_rr = D2D1_ROUNDED_RECT {
                    rect: dr,
                    radiusX: dr_rad,
                    radiusY: dr_rad,
                };
                if let Ok(db) = self.surface.get_or_create_brush(if disp_press {
                    pressed_c
                } else {
                    lerp_c(
                        circle_btn_fill,
                        tile_hover_c,
                        self.hover_fade.borrow().level(CcHitTarget::DisplayOpen),
                    )
                }) {
                    ctx.FillRoundedRectangle(&dr_rr, &db);
                }
                if let Ok(dbb) = self.surface.get_or_create_brush(circle_btn_border) {
                    ctx.DrawRoundedRectangle(&dr_rr, &dbb, 0.85, None);
                }
                let _ = draw_vec_display(
                    &self.surface,
                    dr.left + 15.0,
                    (dr.top + dr.bottom) * 0.5,
                    13.0,
                    text_c,
                );
                let _ = draw_vec_chevron_right(
                    &self.surface,
                    dr.right - 9.5,
                    (dr.top + dr.bottom) * 0.5,
                    9.0,
                    text_sec_c,
                );

                // Volume Hero Spatial Slider + tabular % + symmetric `[🎚 >]` drill-down
                let v_sr = layout.vol_slider_rect;
                draw_hero_spatial_slider(
                    &self.surface,
                    v_sr,
                    self.vol_disp,
                    true,
                    t,
                    a,
                    true,
                    self.snap.muted,
                );
                let v_pct_txt = if self.snap.muted {
                    "0%".to_string()
                } else {
                    format!("{}%", (self.vol_disp * 100.0).round() as i32)
                };
                self.surface.draw_tabular_line(
                    &v_pct_txt,
                    glass_core::T_SECONDARY * txt_scale,
                    FontWeight::Medium,
                    TextAlign::Trailing,
                    rtl,
                    layout.vol_pct_rect,
                    text_c,
                );

                let mix_hov = self.hovered_target == Some(CcHitTarget::VolumeMixer);
                let mix_press = self.pressed_target == Some(CcHitTarget::VolumeMixer) && mix_hov;
                let mix_r = scale_rect(layout.vol_mixer_rect, mix_press);
                let mix_rad = (mix_r.bottom - mix_r.top) * 0.5;
                let mix_rr = D2D1_ROUNDED_RECT {
                    rect: mix_r,
                    radiusX: mix_rad,
                    radiusY: mix_rad,
                };
                if let Ok(mb) = self.surface.get_or_create_brush(if mix_press {
                    pressed_c
                } else {
                    lerp_c(
                        circle_btn_fill,
                        tile_hover_c,
                        self.hover_fade.borrow().level(CcHitTarget::VolumeMixer),
                    )
                }) {
                    ctx.FillRoundedRectangle(&mix_rr, &mb);
                }
                if let Ok(mbb) = self.surface.get_or_create_brush(circle_btn_border) {
                    ctx.DrawRoundedRectangle(&mix_rr, &mbb, 0.85, None);
                }
                let _ = draw_vec_mixer_sliders(
                    &self.surface,
                    mix_r.left + 15.0,
                    (mix_r.top + mix_r.bottom) * 0.5,
                    13.0,
                    text_c,
                );
                let _ = draw_vec_chevron_right(
                    &self.surface,
                    mix_r.right - 9.5,
                    (mix_r.top + mix_r.bottom) * 0.5,
                    9.0,
                    text_sec_c,
                );
            }

            // 3b. Optional Quick-Launch Custom Apps row directly on shell (separated by hairline!)
            if let Some(div_y) = layout.apps_divider_y {
                draw_hairline_h(&self.surface, 0.0, self.width, div_y, t, a);
                for &(app_idx, raw_br, lbl_r) in &layout.custom_app_rects {
                    let ht = CcHitTarget::CustomApp(app_idx);
                    let hov = self.hovered_target == Some(ht);
                    let press = self.pressed_target == Some(ht) && hov;
                    let br = scale_rect(raw_br, press);
                    let br_rad = 12.0;
                    let br_rr = D2D1_ROUNDED_RECT {
                        rect: br,
                        radiusX: br_rad,
                        radiusY: br_rad,
                    };
                    if let Ok(ab) = self.surface.get_or_create_brush(if press {
                        pressed_c
                    } else if hov {
                        tile_hover_c
                    } else {
                        inactive_tile_fill
                    }) {
                        ctx.FillRoundedRectangle(&br_rr, &ab);
                    }
                    if let Some(Some(bmp)) = self.custom_app_icons.get(app_idx) {
                        let ir = D2D_RECT_F {
                            left: br.left + 7.0,
                            top: br.top + 7.0,
                            right: br.right - 7.0,
                            bottom: br.bottom - 7.0,
                        };
                        ctx.DrawBitmap(
                            &bmp.bitmap,
                            Some(&ir),
                            a,
                            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                            None,
                            None,
                        );
                    } else if let Some(app) = self.cc_cfg.custom_apps.get(app_idx) {
                        let ch = app
                            .name
                            .chars()
                            .next()
                            .unwrap_or('A')
                            .to_uppercase()
                            .to_string();
                        let cw: Vec<u16> = ch.encode_utf16().collect();
                        ctx.DrawText(
                            &cw,
                            &font_title,
                            &br,
                            &text_b,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                    if let Some(app) = self.cc_cfg.custom_apps.get(app_idx) {
                        let lw: Vec<u16> = app.name.encode_utf16().collect();
                        ctx.DrawText(
                            &lw,
                            &font_badge,
                            &lbl_r,
                            if hov { &text_b } else { &text_sec_b },
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
                if let Some(raw_ar) = layout.add_app_rect {
                    let hov = self.hovered_target == Some(CcHitTarget::AddCustomApp);
                    let press = self.pressed_target == Some(CcHitTarget::AddCustomApp) && hov;
                    let ar = scale_rect(raw_ar, press);
                    let ar_rad = (ar.bottom - ar.top) * 0.5;
                    if let Ok(ab) = self.surface.get_or_create_brush(if press {
                        pressed_c
                    } else {
                        lerp_c(
                            circle_btn_fill,
                            tile_hover_c,
                            self.hover_fade.borrow().level(CcHitTarget::AddCustomApp),
                        )
                    }) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: ar,
                                radiusX: ar_rad,
                                radiusY: ar_rad,
                            },
                            &ab,
                        );
                    }
                    let cx = (ar.left + ar.right) * 0.5;
                    let cy = (ar.top + ar.bottom) * 0.5;
                    let pb = if hov { &text_b } else { &text_sec_b };
                    ctx.DrawLine(
                        D2D_POINT_2F { x: cx - 5.5, y: cy },
                        D2D_POINT_2F { x: cx + 5.5, y: cy },
                        pb,
                        1.5,
                        None,
                    );
                    ctx.DrawLine(
                        D2D_POINT_2F { x: cx, y: cy - 5.5 },
                        D2D_POINT_2F { x: cx, y: cy + 5.5 },
                        pb,
                        1.5,
                        None,
                    );
                }
            }

            // 4. FOOTER (`1 DIP` hairline; battery pill left [auto-hidden on Desktop PCs!]; 3 circular 28x28 buttons right)
            draw_hairline_h(
                &self.surface,
                0.0,
                self.width,
                layout.footer_divider_y,
                t,
                a,
            );
            if let Some(raw_br) = layout.battery_pill_rect {
                let bat_hov = self.hovered_target == Some(CcHitTarget::BatteryPill);
                let bat_press = self.pressed_target == Some(CcHitTarget::BatteryPill) && bat_hov;
                let br = scale_rect(raw_br, bat_press);
                let br_rad = (br.bottom - br.top) * 0.5;
                let br_rr = D2D1_ROUNDED_RECT {
                    rect: br,
                    radiusX: br_rad,
                    radiusY: br_rad,
                };
                if let Ok(bb) = self.surface.get_or_create_brush(if bat_press {
                    pressed_c
                } else {
                    lerp_c(
                        circle_btn_fill,
                        tile_hover_c,
                        self.hover_fade.borrow().level(CcHitTarget::BatteryPill),
                    )
                }) {
                    ctx.FillRoundedRectangle(&br_rr, &bb);
                }
                if let Ok(bbb) = self.surface.get_or_create_brush(circle_btn_border) {
                    ctx.DrawRoundedRectangle(&br_rr, &bbb, 0.85, None);
                }
                let cy = (br.top + br.bottom) * 0.5;
                // Icon and text are one group, centered in the capsule.
                const ICON_W: f32 = 23.8;
                const ICON_GAP: f32 = 5.0;
                let pct_txt = format!("{}%", self.snap.battery_pct);
                let pct_size = glass_core::T_CAPTION * txt_scale;
                let pct_w = self
                    .surface
                    .create_font_ex(pct_size, FontWeight::SemiBold, TextAlign::Leading, rtl)
                    .map(|font| self.surface.measure_text_width(&pct_txt, &font).ceil())
                    .unwrap_or(26.0);
                let group_left = (br.left + br.right - ICON_W - ICON_GAP - pct_w) * 0.5;
                let _ = draw_vec_battery_status(
                    &self.surface,
                    group_left,
                    cy,
                    self.snap.battery_pct,
                    self.snap.battery_charging,
                    self.snap.energy_saver,
                    text_c,
                );
                let text_left = group_left + ICON_W + ICON_GAP;
                self.surface.draw_tabular_line(
                    &pct_txt,
                    pct_size,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    rtl,
                    D2D_RECT_F {
                        left: text_left - 2.0,
                        top: br.top,
                        right: text_left + pct_w + 2.0,
                        bottom: br.bottom,
                    },
                    text_c,
                );
            }

            // `✎` circular button (Main / subpages) OR ONE Primary Accent `Done` pill (Customize)
            let ed_hov = self.hovered_target == Some(CcHitTarget::EditControlsBtn);
            let ed_press = self.pressed_target == Some(CcHitTarget::EditControlsBtn) && ed_hov;
            let ed_active = self.view == CcView::Customize;
            let er = scale_rect(layout.edit_controls_rect, ed_press);
            let er_rad = (er.bottom - er.top) * 0.5;
            let er_rr = D2D1_ROUNDED_RECT {
                rect: er,
                radiusX: er_rad,
                radiusY: er_rad,
            };
            if let Ok(eb) = self.surface.get_or_create_brush(if ed_active {
                accent_c
            } else if ed_press {
                pressed_c
            } else {
                lerp_c(
                    circle_btn_fill,
                    tile_hover_c,
                    self.hover_fade.borrow().level(CcHitTarget::EditControlsBtn),
                )
            }) {
                ctx.FillRoundedRectangle(&er_rr, &eb);
            }
            if !ed_active {
                if let Ok(ebb) = self.surface.get_or_create_brush(circle_btn_border) {
                    ctx.DrawRoundedRectangle(&er_rr, &ebb, 0.85, None);
                }
                let _ = draw_vec_pencil(
                    &self.surface,
                    (er.left + er.right) * 0.5,
                    (er.top + er.bottom) * 0.5,
                    13.0,
                    if ed_hov { text_c } else { text_sec_c },
                );
            } else {
                let done_w: Vec<u16> = self.lang.t("common.done").encode_utf16().collect();
                if let Ok(db) = self.surface.get_or_create_brush(on_accent_c) {
                    ctx.DrawText(
                        &done_w,
                        &font_badge,
                        &er,
                        &db,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }

            let pwr_hov = self.hovered_target == Some(CcHitTarget::PowerBtn);
            let pwr_press = self.pressed_target == Some(CcHitTarget::PowerBtn) && pwr_hov;
            let pr = scale_rect(layout.power_btn_rect, pwr_press);
            let pr_rr = D2D1_ROUNDED_RECT {
                rect: pr,
                radiusX: 14.0,
                radiusY: 14.0,
            };
            if let Ok(pb) = self.surface.get_or_create_brush(if pwr_press {
                pressed_c
            } else {
                lerp_c(
                    circle_btn_fill,
                    tile_hover_c,
                    self.hover_fade.borrow().level(CcHitTarget::PowerBtn),
                )
            }) {
                ctx.FillRoundedRectangle(&pr_rr, &pb);
            }
            if let Ok(pbb) = self.surface.get_or_create_brush(circle_btn_border) {
                ctx.DrawRoundedRectangle(&pr_rr, &pbb, 0.85, None);
            }
            let _ = draw_vec_power(
                &self.surface,
                (pr.left + pr.right) * 0.5,
                (pr.top + pr.bottom) * 0.5,
                13.0,
                if pwr_hov { text_c } else { text_sec_c },
            );

            let set_hov = self.hovered_target == Some(CcHitTarget::SettingsGear);
            let set_press = self.pressed_target == Some(CcHitTarget::SettingsGear) && set_hov;
            let sr = scale_rect(layout.settings_btn_rect, set_press);
            let sr_rr = D2D1_ROUNDED_RECT {
                rect: sr,
                radiusX: 14.0,
                radiusY: 14.0,
            };
            if let Ok(sb) = self.surface.get_or_create_brush(if set_press {
                pressed_c
            } else {
                lerp_c(
                    circle_btn_fill,
                    tile_hover_c,
                    self.hover_fade.borrow().level(CcHitTarget::SettingsGear),
                )
            }) {
                ctx.FillRoundedRectangle(&sr_rr, &sb);
            }
            if let Ok(sbb) = self.surface.get_or_create_brush(circle_btn_border) {
                ctx.DrawRoundedRectangle(&sr_rr, &sbb, 0.85, None);
            }
            let _ = draw_vec_gear(
                &self.surface,
                (sr.left + sr.right) * 0.5,
                (sr.top + sr.bottom) * 0.5,
                13.5,
                if set_hov { text_c } else { text_sec_c },
            );

            // Keyboard focus ring (`:focus-visible` only: 2.0 DIP outer accent @ 75%, 2 DIP offset)
            if self.kb_mode {
                if let Some(idx) = self.kb_focus_idx {
                    let rects = self.focusable_rects();
                    if let Some((_, kr)) = rects.get(idx) {
                        let ring_r = D2D_RECT_F {
                            left: kr.left - 2.0,
                            top: kr.top - 2.0,
                            right: kr.right + 2.0,
                            bottom: kr.bottom + 2.0,
                        };
                        if let Ok(fb) = self
                            .surface
                            .get_or_create_brush(color_with_alpha(accent_c, 0.75 * a))
                        {
                            ctx.DrawRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: ring_r,
                                    radiusX: 12.0,
                                    radiusY: 12.0,
                                },
                                &fb,
                                2.0,
                                None,
                            );
                        }
                    }
                }
            }

            // Crisp Liquid Glass tooltip above footer & header icon buttons
            let tip_info = match self.hovered_target {
                Some(CcHitTarget::BatteryPill) => layout
                    .battery_pill_rect
                    .map(|r| (self.lang.t("mod.battery"), r)),
                Some(CcHitTarget::EditControlsBtn) if self.view != CcView::Customize => {
                    Some((self.lang.t("cc.edit_controls"), layout.edit_controls_rect))
                }
                Some(CcHitTarget::PowerBtn) => {
                    Some((self.lang.t("power.title"), layout.power_btn_rect))
                }
                Some(CcHitTarget::SettingsGear) => {
                    Some((self.lang.t("settings.title"), layout.settings_btn_rect))
                }
                Some(CcHitTarget::DisplayOpen) => {
                    Some((self.lang.t("cc.display"), layout.display_drill_rect))
                }
                Some(CcHitTarget::VolumeMixer) => {
                    Some((self.lang.t("sound.title"), layout.vol_mixer_rect))
                }
                Some(CcHitTarget::A11yAllSettings) => layout
                    .subpage_gear_rect
                    .map(|(_, r)| (self.lang.t("cc.a11y_all_settings"), r)),
                Some(CcHitTarget::StudioCameraSettings) => layout
                    .subpage_gear_rect
                    .map(|(_, r)| (self.lang.t("cc.studio_settings"), r)),
                Some(CcHitTarget::NlOpenWindowsSettings) => layout
                    .subpage_gear_rect
                    .map(|(_, r)| (self.lang.t("cc.win_settings"), r)),
                _ => None,
            };
            if let Some((tip_txt, anchor_r)) = tip_info {
                let tw = self
                    .surface
                    .measure_text_width(tip_txt, &font_badge)
                    .clamp(40.0, 180.0)
                    + 18.0;
                let th = 22.0;
                let acx = (anchor_r.left + anchor_r.right) * 0.5;
                let t_left = (acx - tw * 0.5).clamp(8.0, (self.width - tw - 8.0).max(8.0));
                let tr = if anchor_r.top < 80.0 {
                    D2D_RECT_F {
                        left: t_left,
                        top: anchor_r.bottom + 6.0,
                        right: t_left + tw,
                        bottom: anchor_r.bottom + 6.0 + th,
                    }
                } else {
                    D2D_RECT_F {
                        left: t_left,
                        top: (anchor_r.top - 6.0 - th).max(4.0),
                        right: t_left + tw,
                        bottom: anchor_r.top - 6.0,
                    }
                };
                if let Ok(tbg) = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.popover_bg, 0.96 * a))
                {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: tr,
                            radiusX: th * 0.5,
                            radiusY: th * 0.5,
                        },
                        &tbg,
                    );
                }
                draw_specular_rim(&self.surface, tr, th * 0.5, t, 0.85 * a);
                let tip_w: Vec<u16> = tip_txt.encode_utf16().collect();
                ctx.DrawText(
                    &tip_w,
                    &font_badge,
                    &tr,
                    &text_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }

            // Single outer specular rim (R_HERO = 28 DIP, zero inner nested wireframe boxes!)
            draw_specular_rim(
                &self.surface,
                D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: self.width,
                    bottom: self.height,
                },
                shell_rad,
                t,
                0.85 * a,
            );
        }
        let _ = frame.finish_immediate(&self.surface);
    }
}

unsafe extern "system" fn cc_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        cc_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn cc_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if glass_gfx::is_user_input(msg)
        && CC_STATE.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|st| st.as_ref().is_some_and(|st| st.closing || st.closed))
        })
    {
        return glass_gfx::ignore_input_while_closing(msg);
    }
    match msg {
        windows::Win32::UI::WindowsAndMessaging::WM_MOUSEACTIVATE
            if glass_gfx::is_quiet_popup(hwnd) =>
        {
            LRESULT(windows::Win32::UI::WindowsAndMessaging::MA_NOACTIVATE as isize)
        }
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            CC_STATE.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.surface.recover_from_device_loss(hwnd, "control_center") {
                            st.rebuild_custom_app_icons();
                            st.rebuild_media_bitmaps();
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_CC_ASYNC_READY => {
            let fresh = CC_PENDING_SNAP.lock().ok().and_then(|mut g| g.take());
            if let Some(snap) = fresh {
                if let Ok(mut g) = CC_CACHED_SNAP.lock() {
                    let mut cached = snap.clone();
                    for m in &mut cached.media_sessions {
                        m.thumbnail = None;
                    }
                    *g = Some(cached);
                }
                let es_outcome = CC_PENDING_ES_OUTCOME.lock().ok().and_then(|mut g| g.take());
                let mut toast_args: Option<(String, SemanticBadgeTone, ThemeConfig, bool)> = None;
                CC_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if let Some(out) = es_outcome {
                                let key_and_tone = match out {
                                    EnergySaverToggleOutcome::Enabled => {
                                        st.snap.energy_saver = true;
                                        Some(("es.enabled", SemanticBadgeTone::Success))
                                    }
                                    EnergySaverToggleOutcome::Disabled => {
                                        st.snap.energy_saver = false;
                                        Some(("es.disabled", SemanticBadgeTone::Amber))
                                    }
                                    EnergySaverToggleOutcome::AcOnlyUnsupported => {
                                        Some(("es.ac_unsupported", SemanticBadgeTone::Amber))
                                    }
                                    EnergySaverToggleOutcome::Failed => None,
                                };
                                if let Some((k, tone)) = key_and_tone {
                                    toast_args = Some((
                                        st.lang.t(k).to_string(),
                                        tone,
                                        st.theme_cfg.clone(),
                                        st.lang.is_rtl(),
                                    ));
                                }
                            }
                            let keep_nl = st.last_nl_write.elapsed() < Duration::from_millis(1800);
                            let prev_nl_en = st.snap.night_light_enabled;
                            let prev_nl_s = st.snap.night_light_strength;
                            let prev_nl_k = st.snap.night_light_kelvin;
                            let prev_b_state = st.snap.brightness_state;
                            let keep_b = st.drag_target == CcDragTarget::Brightness;
                            let prev_media_src = st
                                .snap
                                .media_sessions
                                .get(st.media_idx)
                                .map(|s| s.info.source_app.clone());
                            st.snap = snap;
                            if let Some(src) = prev_media_src {
                                if let Some(idx) = st
                                    .snap
                                    .media_sessions
                                    .iter()
                                    .position(|s| s.info.source_app == src)
                                {
                                    st.media_idx = idx;
                                }
                            }
                            if keep_nl {
                                st.snap.night_light_enabled = prev_nl_en;
                                st.snap.night_light_strength = prev_nl_s;
                                st.snap.night_light_kelvin = prev_nl_k;
                            }
                            if keep_b {
                                st.snap.brightness_state = prev_b_state;
                            }
                            if let Some(EnergySaverToggleOutcome::Enabled) = es_outcome {
                                st.snap.energy_saver = true;
                            } else if let Some(EnergySaverToggleOutcome::Disabled) = es_outcome {
                                st.snap.energy_saver = false;
                            }
                            st.rebuild_media_bitmaps();
                            st.sync_layout_size();
                            st.mark_animating();
                            st.render();
                        }
                    }
                });
                if let Some((msg, tone, theme, rtl)) = toast_args {
                    let _ = emit_system_status_with_tone(
                        StatusNoticePayload {
                            kind: StatusEventKind::Power,
                            title: &msg,
                            subtitle: "",
                            dwell_ms: 2_400,
                            theme: &theme,
                            rtl,
                            suppressed: is_focus_dnd_active(),
                        },
                        Some(tone),
                    );
                }
            }
            LRESULT(0)
        }
        WM_APP_CC_BRIGHTNESS_READY => {
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.drag_target != CcDragTarget::Brightness {
                            st.snap.brightness_state = get_ddc_brightness_state();
                            st.mark_animating();
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let _ = SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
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
                        st.cursor_dip = (x, y);
                        match st.drag_target {
                            CcDragTarget::Brightness => st.set_brightness_from_x(x),
                            CcDragTarget::Volume => st.set_volume_from_x(x),
                            CcDragTarget::NightLightStrength => {
                                st.set_night_light_strength_from_x(x, false)
                            }
                            CcDragTarget::CustomizeTile(drag_idx) => {
                                let layout = st.compute_layout();
                                let mut target_idx = None;
                                for row in &layout.customize_rows {
                                    if let CcCustomizeRowKind::Tile { idx, .. } = row.kind {
                                        if y >= row.row_rect.top && y <= row.row_rect.bottom {
                                            target_idx = Some(idx);
                                            break;
                                        }
                                    }
                                }
                                if let Some(t_idx) = target_idx {
                                    if t_idx != drag_idx {
                                        let order = st.cc_cfg.normalized_tile_order();
                                        if let Some(id) = order.get(drag_idx).cloned() {
                                            let delta = t_idx as isize - drag_idx as isize;
                                            let step = if delta > 0 { 1 } else { -1 };
                                            for _ in 0..delta.unsigned_abs() {
                                                st.cc_cfg.move_tile(&id, step);
                                            }
                                            st.drag_target = CcDragTarget::CustomizeTile(t_idx);
                                            st.render();
                                        }
                                    }
                                }
                            }
                            CcDragTarget::None => {
                                let next = st.hit_test(x, y);
                                let on_tile = matches!(
                                    next,
                                    Some(
                                        CcHitTarget::WifiToggle
                                            | CcHitTarget::WifiOpen
                                            | CcHitTarget::BtToggle
                                            | CcHitTarget::BtOpen
                                            | CcHitTarget::StudioEffects
                                            | CcHitTarget::Airplane
                                            | CcHitTarget::Accessibility
                                            | CcHitTarget::EnergySaver
                                            | CcHitTarget::NightLight
                                            | CcHitTarget::NightLightOpen
                                            | CcHitTarget::FocusDnd
                                            | CcHitTarget::Hotspot
                                            | CcHitTarget::Projection
                                            | CcHitTarget::ProjectionOpen
                                            | CcHitTarget::ThemeToggle
                                            | CcHitTarget::Awake
                                    )
                                );
                                if next != st.hovered_target || on_tile || st.kb_mode {
                                    st.hovered_target = next;
                                    st.kb_mode = false;
                                    st.render();
                                }
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking_mouse = false;
                        if st.hovered_target.is_some() || st.pressed_target.is_some() {
                            st.hovered_target = None;
                            st.pressed_target = None;
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                CC_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.dpi = new_dpi;
                            st.x_px = r.left;
                            st.target_y_px = r.top;
                            st.w_px = (st.width * new_dpi / 96.0).round().max(1.0) as i32;
                            st.h_px = (st.height * new_dpi / 96.0).round().max(1.0) as i32;
                            st.last_pos_y_px = r.top;
                            st.last_pos_h_px = st.h_px;
                            st.sync_window_and_backdrop(
                                st.target_y_px,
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
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        match st.hit_test(x, y) {
                            Some(CcHitTarget::BrightSlider)
                                if matches!(
                                    st.snap.brightness_state,
                                    BrightnessState::Supported(_)
                                ) =>
                            {
                                st.drag_target = CcDragTarget::Brightness;
                                let _ = SetCapture(hwnd);
                                st.set_brightness_from_x(x);
                            }
                            Some(CcHitTarget::VolumeSlider) => {
                                st.drag_target = CcDragTarget::Volume;
                                let _ = SetCapture(hwnd);
                                st.set_volume_from_x(x);
                            }
                            Some(CcHitTarget::NlStrengthSlider) => {
                                st.drag_target = CcDragTarget::NightLightStrength;
                                let _ = SetCapture(hwnd);
                                st.set_night_light_strength_from_x(x, false);
                            }
                            Some(CcHitTarget::CustomizeGrip(idx)) => {
                                st.drag_target = CcDragTarget::CustomizeTile(idx);
                                let _ = SetCapture(hwnd);
                                st.render();
                            }
                            other => {
                                st.pressed_target = other;
                                if other.is_some() {
                                    let _ = SetCapture(hwnd);
                                }
                                st.render();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut need_pick_app = false;
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let prev_pressed = st.pressed_target.take();
                        if st.drag_target != CcDragTarget::None {
                            let was_nl = st.drag_target == CcDragTarget::NightLightStrength;
                            st.drag_target = CcDragTarget::None;
                            let _ = ReleaseCapture();
                            if was_nl {
                                let x = x_px as f32 * 96.0 / st.dpi;
                                st.set_night_light_strength_from_x(x, true);
                            }
                        } else {
                            if prev_pressed.is_some() {
                                let _ = ReleaseCapture();
                            }
                            let x = x_px as f32 * 96.0 / st.dpi;
                            let y = y_px as f32 * 96.0 / st.dpi;
                            let hit_now = st.hit_test(x, y);
                            st.hovered_target = hit_now;
                            if prev_pressed.is_some() && hit_now == prev_pressed {
                                st.handle_click(x, y, false);
                                if st.pending_pick_app {
                                    st.pending_pick_app = false;
                                    need_pick_app = true;
                                }
                            }
                            if prev_pressed.is_some() && !st.closing {
                                st.render();
                            }
                        }
                    }
                }
            });
            if need_pick_app {
                run_pick_custom_app_dialog(hwnd);
            }
            drain_pending_theme_live();
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = x_px as f32 * 96.0 / st.dpi;
                        let y = y_px as f32 * 96.0 / st.dpi;
                        st.handle_click(x, y, true);
                    }
                }
            });
            drain_pending_theme_live();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let raw_delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let items = glass_gfx::wheel_notches(hwnd.0 as isize, raw_delta);
            let level = glass_gfx::wheel_slider_notches(hwnd.0 as isize, raw_delta);
            if items == 0 && level == 0 {
                return LRESULT(0);
            }
            let pt_x = (lparam.0 & 0xFFFF) as i16 as i32;
            let pt_y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = windows::Win32::Foundation::POINT { x: pt_x, y: pt_y };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x = pt.x as f32 * 96.0 / st.dpi;
                        let y = pt.y as f32 * 96.0 / st.dpi;
                        let layout = st.compute_layout();
                        let dir = level as f32;
                        if st.view == CcView::Customize
                            && y >= layout.panel_top
                            && y <= layout.footer_divider_y
                        {
                            if items == 0 {
                                return;
                            }
                            let max_scroll = layout
                                .customize_total_items
                                .saturating_sub(layout.customize_visible_items);
                            let next = if items > 0 {
                                st.customize_scroll.saturating_sub(1)
                            } else {
                                (st.customize_scroll + 1).min(max_scroll)
                            };
                            if next != st.customize_scroll {
                                st.customize_scroll = next;
                                st.render();
                            }
                            return;
                        }
                        if st.view == CcView::NightLight {
                            if let Some(&(_, nl_r)) = layout
                                .subpage_rows
                                .iter()
                                .find(|(t, _)| *t == CcHitTarget::NlStrengthSlider)
                            {
                                if rect_contains(nl_r, x, y) {
                                    if level == 0 {
                                        return;
                                    }
                                    let next =
                                        (st.snap.night_light_strength + dir * 0.05).clamp(0.0, 1.0);
                                    st.apply_night_light_strength(next, true);
                                    return;
                                }
                            }
                        }
                        if layout.sliders_visible && rect_contains(layout.bright_slider_rect, x, y)
                        {
                            if level == 0 {
                                return;
                            }
                            if let BrightnessState::Supported(v) = st.snap.brightness_state {
                                let next = (v + dir * 0.05).clamp(0.0, 1.0);
                                if crossed_slider_detent(v, next) {
                                    trigger_haptic(HapticCue::SliderDetent);
                                }
                                st.snap.brightness_state = BrightnessState::Supported(next);
                                set_ddc_brightness(next);
                                st.mark_animating();
                                st.render();
                            }
                        } else if layout.sliders_visible
                            && rect_contains(layout.vol_slider_rect, x, y)
                        {
                            if level == 0 {
                                return;
                            }
                            let prev = st.snap.volume;
                            let next = (prev + dir * 0.04).clamp(0.0, 1.0);
                            if crossed_slider_detent(prev, next) {
                                trigger_haptic(HapticCue::SliderDetent);
                            }
                            st.snap.volume = next;
                            if next > 0.005 && st.snap.muted {
                                st.snap.muted = false;
                                toggle_master_mute();
                            }
                            set_master_volume(next);
                            st.mark_animating();
                            st.render();
                        } else if let Some(ga) = layout.grid_area {
                            if rect_contains(ga, x, y) && st.view == CcView::Main {
                                if items == 0 {
                                    return;
                                }
                                let p_count = page_count_for_hw(&st.cc_cfg, st.hw_flags());
                                if p_count > 1 && glass_gfx::wheel_page_ready() {
                                    let next_p = if items > 0 {
                                        st.page.saturating_sub(1)
                                    } else {
                                        (st.page + 1).min(p_count - 1)
                                    };
                                    if st.page != next_p {
                                        st.page = next_p;
                                        st.page_spring.config = glass_gfx::morph_spring(true);
                                        st.page_spring.set_target(next_p as f32);
                                        st.mark_animating();
                                        st.render();
                                    }
                                }
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.drag_target = CcDragTarget::None;
                        st.pressed_target = None;
                    }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let shift_held = glass_gfx::is_key_down(VK_SHIFT.0);
            let mut need_pick_app = false;
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if vk == VK_ESCAPE.0 || (vk == VK_BACK.0 && st.view != CcView::Main) {
                            let (next_view, should_close) = handle_escape_step(st.view);
                            if next_view != st.view {
                                st.view = next_view;
                                st.hovered_target = None;
                                st.view_spring.config = glass_gfx::morph_spring(false);
                                st.view_spring.set_target(0.0);
                                st.sync_layout_size();
                                st.mark_animating();
                                st.render();
                            } else if should_close && vk == VK_ESCAPE.0 {
                                st.request_close();
                            }
                        } else if vk == VK_DOWN.0
                            || vk == VK_RIGHT.0
                            || (vk == VK_TAB.0 && !shift_held)
                        {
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
                        } else if vk == VK_UP.0 || vk == VK_LEFT.0 || (vk == VK_TAB.0 && shift_held)
                        {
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
                        } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                            let rects = st.focusable_rects();
                            if let Some(idx) = st.kb_focus_idx {
                                if let Some(&(_, fr)) = rects.get(idx) {
                                    st.kb_mode = true;
                                    st.handle_click(
                                        (fr.left + fr.right) * 0.5,
                                        (fr.top + fr.bottom) * 0.5,
                                        false,
                                    );
                                    if st.pending_pick_app {
                                        st.pending_pick_app = false;
                                        need_pick_app = true;
                                    }
                                }
                            }
                        }
                    }
                }
            });
            if need_pick_app {
                run_pick_custom_app_dialog(hwnd);
            }
            drain_pending_theme_live();
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            CC_STATE.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if state != WA_INACTIVE {
                            st.activated = true;
                        } else if !st.in_file_dialog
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
            CC_STATE.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.drag_target = CcDragTarget::None;
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Shows the flagship Windows 11-inspired glass Control Center below the TopBar with live
/// SMTC media controls, split Wi-Fi/Bluetooth tiles, Studio effects, Airplane mode, inline
/// Accessibility subview, Energy saver, Brightness/Volume sliders + Mixer shortcut, Battery & Settings.
pub fn show_control_center(
    anchor_right_px: i32,
    bar_bottom_px: i32,
    lang: UiLang,
    theme: &ThemeConfig,
) -> ControlCenterOutcome {
    show_control_center_ex(anchor_right_px, bar_bottom_px, 0, lang, theme)
}

/// Shows the Control Center anchored below the TopBar starting on `initial_page` (0 or 1),
/// returning the chosen action, final page index, and whether Keep Awake was toggled.
pub fn show_control_center_ex(
    anchor_right_px: i32,
    bar_bottom_px: i32,
    initial_page: usize,
    lang: UiLang,
    theme: &ThemeConfig,
) -> ControlCenterOutcome {
    show_control_center_live(
        anchor_right_px,
        bar_bottom_px,
        initial_page,
        lang,
        theme,
        None,
    )
}

fn run_pick_custom_app_dialog(hwnd: HWND) {
    let title = CC_STATE.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|st| st.lang))
            .unwrap_or(UiLang::En)
            .t("cc.add_app_exe")
            .trim_end_matches(['.', '…'])
            .to_string()
    });
    let picked = pick_executable_path(hwnd, &title);
    CC_STATE.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.in_file_dialog = false;
                if let Some(path) = picked {
                    let name = path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("App")
                        .to_string();
                    let path_str = path.to_string_lossy().to_string();
                    if st.cc_cfg.add_custom_app(name, path_str, String::new()) {
                        st.rebuild_custom_app_icons();
                        st.sync_layout_size();
                        st.mark_animating();
                    }
                }
                st.render();
            }
        }
    });
    force_foreground_window(hwnd);
}

/// Shows the Control Center anchored below the TopBar with an optional live theme-change callback
/// so toggling Dark/Light Mode animates smoothly in place without closing the Control Center panel.
pub fn show_control_center_live(
    anchor_right_px: i32,
    bar_bottom_px: i32,
    initial_page: usize,
    lang: UiLang,
    theme: &ThemeConfig,
    on_theme_live: Option<Box<dyn FnMut(bool)>>,
) -> ControlCenterOutcome {
    show_control_center_with_config(
        anchor_right_px,
        bar_bottom_px,
        initial_page,
        lang,
        theme,
        &ControlCenterConfig::default(),
        on_theme_live,
    )
}

/// Shows the customizable Control Center with persisted tile order/visibility and custom `.exe` app tiles.
pub fn show_control_center_with_config(
    anchor_right_px: i32,
    bar_bottom_px: i32,
    initial_page: usize,
    lang: UiLang,
    theme: &ThemeConfig,
    cc_cfg: &ControlCenterConfig,
    on_theme_live: Option<Box<dyn FnMut(bool)>>,
) -> ControlCenterOutcome {
    if CC_OPEN.swap(true, Ordering::SeqCst) {
        return ControlCenterOutcome::default();
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            CC_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _g = Guard;

    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return ControlCenterOutcome::default();
        };
        CC_REG.with(|reg| {
            if !*reg.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(cc_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellControlCenter"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellControlCenter"),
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
            return ControlCenterOutcome::default();
        };

        let cached = CC_CACHED_SNAP
            .lock()
            .ok()
            .and_then(|mut g| g.take())
            .unwrap_or_else(collect_cc_snapshot_fast);
        let tokens = DesignTokens::from_theme(theme);
        let mon = monitor_from_point(POINT {
            x: anchor_right_px,
            y: bar_bottom_px,
        });
        let dpi = mon.dpi;
        let width_dip = CC_WIDTH_DIP;

        let mut open_spring = Spring::new(0.0, glass_gfx::popover_spring(true));
        open_spring.set_target(1.0);
        let motion_enabled = tokens.motion.enabled;

        let w_px = (width_dip * dpi / 96.0).round() as i32;
        let margin_px = (crate::bar::TOPBAR_POPOVER_GAP_DIP * dpi / 96.0).round() as i32;
        // `bar_bottom_px` already includes `TOPBAR_POPOVER_GAP_DIP` when launched from TopBar.
        let (x_px, clamped_y_px, w_px, _) = clamp_popup_rect_in_work_area(
            anchor_right_px,
            bar_bottom_px,
            w_px,
            320,
            mon.work_rect,
            margin_px,
            PopupAlignX::AlignRightToAnchor,
            PopupAlignY::BelowAnchor,
        );

        let want_blur = tokens.effects.blur_enabled && !tokens.effects.high_contrast;
        let comp_blur = if want_blur && os_backdrop_tier() == OsBackdropTier::Win11RoundedBlur {
            RoundedBlurBackdrop::new(hwnd, SurfaceRole::FloatingPopover.blur_dip()).ok()
        } else {
            None
        };
        let backdrop = if comp_blur.is_none() {
            GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled)
        } else {
            None
        };
        let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, 320, dpi) else {
            drop(comp_blur);
            if let Some(ref bd) = backdrop {
                bd.hide();
            }
            let _ = DestroyWindow(hwnd);
            return ControlCenterOutcome::default();
        };

        let mut normalized_cc_cfg = cc_cfg.clone();
        normalized_cc_cfg.validate_and_clamp();
        let initial_cc_cfg = normalized_cc_cfg.clone();
        let init_hw = CcHardwareFlags {
            battery_present: cached.battery_present,
            bt_available: cached.bt_available,
            wifi_has_adapter: cached.wifi_has_adapter,
        };
        let init_page =
            initial_page.min(page_count_for_hw(&normalized_cc_cfg, init_hw).saturating_sub(1));
        let initial_awake = cached.awake;
        let init_bright = match cached.brightness_state {
            BrightnessState::Supported(v) => v,
            _ => 0.5,
        };
        let init_vol = if cached.muted { 0.0 } else { cached.volume };
        let init_nl_strength = cached.night_light_strength;
        let prev_tokens = tokens;
        let initial_dark_mode = theme.dark_mode;
        let mut st = ControlCenterState {
            hwnd,
            comp_blur,
            backdrop,
            surface,
            switch_anims: RefCell::default(),
            cached_fonts: RefCell::new(None),
            lang,
            theme_cfg: theme.clone(),
            tokens,
            prev_tokens,
            theme_morph: 1.0,
            theme_icon_spin: 0.0,
            initial_dark_mode,
            on_theme_live,
            pending_theme_live: None,
            dpi,
            monitor_work_rect: mon.work_rect,
            anchor_right_px,
            anchor_bottom_px: bar_bottom_px,
            width: width_dip,
            height: 320.0,
            x_px,
            target_y_px: clamped_y_px,
            last_pos_y_px: clamped_y_px,
            last_pos_h_px: 320,
            w_px,
            h_px: 320,
            tracking_mouse: false,
            cursor_dip: (0.0, 0.0),
            view: CcView::Main,
            last_subview: CcView::Main,
            page: init_page,
            cc_cfg: normalized_cc_cfg,
            initial_cc_cfg,
            custom_app_icons: Vec::new(),
            customize_scroll: 0,
            in_file_dialog: false,
            pending_pick_app: false,
            snap: cached,
            media_idx: 0,
            media_art_bitmaps: Vec::new(),
            hovered_target: None,
            hover_fade: RefCell::default(),
            pressed_target: None,
            kb_focus_idx: None,
            kb_mode: false,
            drag_target: CcDragTarget::None,
            open_spring,
            page_spring: Spring::new(init_page as f32, glass_gfx::morph_spring(true)),
            view_spring: Spring::new(0.0, glass_gfx::morph_spring(true)),
            height_spring: Spring::new(320.0, glass_gfx::morph_spring(true)),
            tile_active_anim: [0.0; 12],
            bright_disp: init_bright,
            vol_disp: init_vol,
            nl_strength_disp: init_nl_strength,
            last_nl_write: Instant::now() - Duration::from_secs(1),
            initial_awake,
            closing: false,
            animating: true,
            content_dirty: Cell::new(true),
            last_frame: Instant::now(),
            activated: false,
            opened_at: Instant::now(),
            action: ControlCenterAction::None,
            closed: false,
        };
        st.init_tile_anims();
        st.rebuild_media_bitmaps();
        st.rebuild_custom_app_icons();
        let initial_layout = st.compute_layout();
        st.height = initial_layout.total_height;
        st.height_spring.snap(initial_layout.total_height);
        let desired_h_px = (st.height * dpi / 96.0).round() as i32;
        let (init_x, init_y, init_w, init_h) = clamp_popup_rect_in_work_area(
            anchor_right_px,
            bar_bottom_px,
            st.w_px,
            desired_h_px.max(10),
            mon.work_rect,
            margin_px,
            PopupAlignX::AlignRightToAnchor,
            PopupAlignY::BelowAnchor,
        );
        st.x_px = init_x;
        st.target_y_px = init_y;
        st.w_px = init_w;
        st.h_px = init_h;
        let _ = st
            .surface
            .resize(st.w_px.max(1) as u32, st.h_px.max(1) as u32, dpi);
        // Read once, while the window is still hidden.
        st.tokens = DesignTokens::sampled(theme, init_x, init_y, st.w_px, st.h_px);
        st.prev_tokens = st.tokens;
        if let Some(ref bd) = st.backdrop {
            bd.set_dark_mode(st.tokens.dark);
        }
        let use_gpu_slide = st.comp_blur.is_some();
        let slide_y0 = if motion_enabled && !use_gpu_slide {
            (-14.0 * dpi / 96.0).round() as i32
        } else {
            0
        };
        st.last_pos_y_px = init_y + slide_y0;
        st.last_pos_h_px = st.h_px;
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            init_x,
            init_y + slide_y0,
            st.w_px,
            st.h_px,
            SWP_NOACTIVATE,
        );
        if use_gpu_slide {
            let t0 = st.open_spring.value.clamp(0.0, 1.0);
            let slide_y_px = (1.0 - t0) * -8.0 * dpi / 96.0;
            let _ = st
                .surface
                .set_visual_transform_and_opacity(1.0, 1.0, 0.0, 0.0, 0.0, slide_y_px, t0);
        }
        st.render();
        CC_STATE.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register_transient(hwnd);

        spawn_async_refresh(hwnd.0 as isize);
        register_brightness_probe_listener(hwnd.0 as isize, WM_APP_CC_BRIGHTNESS_READY);

        let _ = SetWindowTextW(hwnd, w!("GlassShell Control Center"));
        CC_STATE.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(st_ref) = g.as_mut() {
                    st_ref.sync_window_and_backdrop(
                        init_y + slide_y0,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        true,
                    );
                    if st_ref.comp_blur.is_some() {
                        let t0 = st_ref.open_spring.value.clamp(0.0, 1.0);
                        let slide_y_px = (1.0 - t0) * -8.0 * st_ref.dpi / 96.0;
                        let rad_px = (st_ref.shell_radius_dip() * st_ref.dpi / 96.0).round();
                        let pill_h_px = ((st_ref.height * st_ref.dpi / 96.0).round()
                            + slide_y_px.min(0.0))
                        .max(1.0);
                        if let Some(ref mut cb) = st_ref.comp_blur {
                            cb.set_dark(tokens.dark);
                            cb.update_pill_opacity(
                                0.0,
                                slide_y_px.max(0.0),
                                st_ref.w_px.max(1) as f32,
                                pill_h_px,
                                rad_px,
                                t0,
                            );
                        }
                    }
                }
            }
        });
        let _quiet = glass_gfx::present_popup(hwnd);
        CC_STATE.with(|c| {
            if let Some(st) = c.borrow_mut().as_mut() {
                st.last_frame = Instant::now();
            }
        });

        glass_gfx::run_modal_frame_loop(
            || {
                CC_STATE.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| {
                            g.as_ref().map(|s| {
                                (
                                    s.closed,
                                    s.animating
                                        || s.switch_anims.borrow().is_moving()
                                        || s.hover_fade.borrow().is_moving(),
                                )
                            })
                        })
                        .unwrap_or((true, false))
                })
            },
            || {
                CC_STATE.with(|c| {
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

        register_brightness_probe_listener(0, 0);
        let outcome = CC_STATE.with(|c| {
            if let Some(mut s) = c.borrow_mut().take() {
                s.media_art_bitmaps.clear();
                s.custom_app_icons.clear();
                for m in &mut s.snap.media_sessions {
                    m.thumbnail = None;
                }
                let awake_changed = (s.snap.awake != s.initial_awake).then_some(s.snap.awake);
                let theme_changed =
                    (s.theme_cfg.dark_mode != s.initial_dark_mode).then_some(s.theme_cfg.dark_mode);
                let control_center_changed =
                    (s.cc_cfg != s.initial_cc_cfg).then_some(s.cc_cfg.clone());
                let last_page = s.page;
                let action = s.action;
                if let Ok(mut cache) = CC_CACHED_SNAP.lock() {
                    *cache = Some(s.snap);
                }
                ControlCenterOutcome {
                    action,
                    last_page,
                    awake_changed,
                    theme_changed,
                    control_center_changed,
                }
            } else {
                ControlCenterOutcome::default()
            }
        });
        drop(_modal_guard);
        let _ = DestroyWindow(hwnd);
        if let Ok(mut pending) = CC_PENDING_SNAP.lock() {
            *pending = None;
        }
        glass_gfx::trim_gpu_memory();
        outcome
    }
}

/// The theme the user picked. `flipped` means the backdrop turned the look of the panel around.
fn user_theme_is_dark(panel_dark: bool, flipped: bool) -> bool {
    panel_dark ^ flipped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_mode_tile_is_on_only_in_the_dark_theme() {
        assert!(user_theme_is_dark(true, false));
        assert!(user_theme_is_dark(false, true));
        assert!(!user_theme_is_dark(false, false));
        assert!(!user_theme_is_dark(true, true));
    }

    #[test]
    fn control_center_layout_adapts_cleanly_to_media_pages_and_accessibility() {
        let cfg = ControlCenterConfig::default();
        let mut all_cfg = ControlCenterConfig::default();
        all_cfg.hidden_tiles.clear();
        let lang = UiLang::En;
        let no_media =
            compute_layout_for(CC_WIDTH_DIP, false, CcView::Main, 0, true, &cfg, lang, 0);
        let with_media =
            compute_layout_for(CC_WIDTH_DIP, true, CcView::Main, 0, true, &cfg, lang, 0);
        let page1 = compute_layout_for(
            CC_WIDTH_DIP,
            false,
            CcView::Main,
            1,
            false,
            &all_cfg,
            lang,
            0,
        );
        let a11y = compute_layout_for(
            CC_WIDTH_DIP,
            false,
            CcView::Accessibility,
            0,
            true,
            &cfg,
            lang,
            0,
        );
        let studio = compute_layout_for(
            CC_WIDTH_DIP,
            false,
            CcView::StudioEffects,
            0,
            true,
            &cfg,
            lang,
            0,
        );
        let custom = compute_layout_for(
            CC_WIDTH_DIP,
            false,
            CcView::Customize,
            0,
            true,
            &cfg,
            lang,
            0,
        );

        assert!(no_media.media_rect.is_none());
        assert!(with_media.media_rect.is_some());
        assert!(with_media.total_height > no_media.total_height);
        assert_eq!(page_count_for_cfg(&cfg), 2);
        assert_eq!(no_media.tiles.len(), 6);
        assert_eq!(no_media.pager_dots.len(), 2);
        assert_eq!(page_count_for_cfg(&all_cfg), 2);
        // `page1` uses `battery_present = false`, so Energy Saver is cleanly auto-hidden (11 tiles -> 6 + 5).
        assert_eq!(page1.tiles.len(), 5);
        assert!(no_media.battery_pill_rect.is_some());
        assert!(page1.battery_pill_rect.is_none());
        assert!(no_media.apps_divider_y.is_none());
        assert!(no_media.add_app_rect.is_none());
        // Variant 1 Full Subpage Morph hides Now Playing & Sliders and moves Settings links into header gear!
        assert!(a11y.subpage_back_rect.is_some());
        assert!(a11y.subpage_gear_rect.is_some());
        assert!(!a11y.sliders_visible);
        assert_eq!(a11y.subpage_rows.len(), 6);
        assert!(studio.subpage_back_rect.is_some());
        assert!(studio.subpage_gear_rect.is_some());
        assert!(!studio.sliders_visible);
        assert_eq!(studio.subpage_rows.len(), 2);
        assert!(custom.subpage_back_rect.is_some());
        assert!(custom.customize_reset_rect.is_some());
        assert!(!custom.sliders_visible);
        assert!(!custom.customize_rows.is_empty());
        assert_eq!(page_tile_defs(0).len(), 6);
        assert_eq!(all_tile_defs(0).len(), 6);
        assert_eq!(all_tile_defs(1).len(), 6);
        assert!(no_media.vol_slider_rect.right < no_media.vol_pct_rect.left);
        assert!(no_media.vol_pct_rect.right < no_media.vol_mixer_rect.left);
        assert!(no_media.bright_slider_rect.right < no_media.bright_pct_rect.left);
        assert!(no_media.bright_pct_rect.right < no_media.display_drill_rect.left);
    }

    #[test]
    fn control_center_escape_stack_and_desktop_hardware_matrix() {
        // 2-step Esc stack: first Esc returns from any subpage to Main; second Esc closes CC.
        for sub in [
            CcView::Accessibility,
            CcView::StudioEffects,
            CcView::NightLight,
            CcView::Customize,
        ] {
            assert_eq!(handle_escape_step(sub), (CcView::Main, false));
        }
        assert_eq!(handle_escape_step(CcView::Main), (CcView::Main, true));

        // Hardware matrix: Desktop PC without battery or Bluetooth hides Energy Saver, BT tile, and battery pill.
        let cfg = ControlCenterConfig::default();
        let desktop_hw = CcHardwareFlags {
            battery_present: false,
            bt_available: false,
            wifi_has_adapter: false,
        };
        let ids = visible_tile_ids_for_hw(&cfg, desktop_hw);
        assert!(!ids.iter().any(|id| id == "energy_saver"));
        assert!(!ids.iter().any(|id| id == "bluetooth"));
        assert!(ids.iter().any(|id| id == "wifi")); // Swapped dynamically to Ethernet!

        let layout = compute_layout_for_hw(
            CC_WIDTH_DIP,
            false,
            CcView::Main,
            0,
            desktop_hw,
            &cfg,
            UiLang::En,
            0,
        );
        assert!(layout.battery_pill_rect.is_none());
    }

    #[test]
    fn desktop_pc_promotes_tile_7_to_fill_all_6_page_1_slots() {
        let cfg = ControlCenterConfig::default();
        let desktop_only_no_bat = CcHardwareFlags {
            battery_present: false,
            bt_available: true,
            wifi_has_adapter: true,
        };
        let p0 = page_tile_defs_for_hw(&cfg, desktop_only_no_bat, 0);
        let p1 = page_tile_defs_for_hw(&cfg, desktop_only_no_bat, 1);
        assert_eq!(
            p0.len(),
            6,
            "Page 1 must stay full 3x2 without Energy Saver"
        );
        assert!(
            !p0.iter().any(|(t, _)| *t == CcHitTarget::EnergySaver),
            "Energy Saver must be hidden on battery-less Desktop PC"
        );
        // Tile #7 from default order ("awake") is auto-promoted to slot 6 of page 1.
        assert_eq!(p0[5].0, CcHitTarget::Awake);
        assert_eq!(p1.len(), 5);
    }

    #[test]
    fn control_center_custom_apps_and_hidden_tiles_resize_grid() {
        let mut cfg = ControlCenterConfig::default();
        assert_eq!(page_count_for_cfg(&cfg), 2);
        assert!(cfg.add_custom_app(
            "Spotify".into(),
            r"C:\Apps\Spotify\Spotify.exe".into(),
            String::new()
        ));
        let layout = compute_layout_for(
            CC_WIDTH_DIP,
            false,
            CcView::Main,
            0,
            false,
            &cfg,
            UiLang::En,
            0,
        );
        assert_eq!(layout.pager_dots.len(), 2);
        assert!(layout.apps_divider_y.is_some());
        assert_eq!(layout.custom_app_rects.len(), 1);
        assert!(layout.add_app_rect.is_some());

        cfg.hidden_tiles = [
            "awake",
            "airplane",
            "hotspot",
            "projection",
            "accessibility",
            "studio",
        ]
        .iter()
        .map(|s| (*s).to_string())
        .collect();
        assert_eq!(page_count_for_cfg(&cfg), 1);
        let compact = compute_layout_for(
            CC_WIDTH_DIP,
            false,
            CcView::Main,
            0,
            false,
            &cfg,
            UiLang::En,
            0,
        );
        assert!(compact.pager_dots.is_empty());
    }
}
