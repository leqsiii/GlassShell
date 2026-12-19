use glass_core::{ControlCenterConfig, Spring, ThemeConfig, UiLang};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, dpi_from_wm_dpichanged,
    draw_glass_pill_slider_state, draw_glass_warmth_slider, draw_liquid_glass_card,
    draw_specular_rim, draw_vec_accessibility, draw_vec_airplane, draw_vec_battery_status,
    draw_vec_bluetooth, draw_vec_camera_sparkles, draw_vec_chevron_left, draw_vec_chevron_right,
    draw_vec_coffee, draw_vec_ethernet, draw_vec_gear, draw_vec_hotspot, draw_vec_leaf,
    draw_vec_mixer_sliders, draw_vec_moon, draw_vec_music_note, draw_vec_power,
    draw_vec_projection_mode, draw_vec_speaker, draw_vec_sun, draw_vec_theme, draw_vec_wifi,
    force_foreground_window, monitor_from_point, ActiveModalGuard, DesignTokens, FontWeight,
    GfxSurface, GlassBackdropWindow, IconBitmap, PopupAlignX, PopupAlignY, TextAlign,
};
use glass_powertools::{get_ddc_brightness_state, set_ddc_brightness, BrightnessState};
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
    set_wifi_radio_enabled, toggle_color_filters, toggle_energy_saver, toggle_high_contrast,
    toggle_live_captions, toggle_magnifier, toggle_master_mic_mute, toggle_master_mute,
    toggle_narrator, toggle_osk, trigger_haptic, BtConnectionState, HapticCue, MediaControlCmd,
    MediaSessionItem,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Brush, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_LAYER_OPTIONS1_NONE, D2D1_LAYER_PARAMETERS1,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_MEASURING_MODE_NATURAL};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK,
    VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, IsWindow, LoadCursorW,
    PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassExW, SetCursor, SetWindowPos,
    SetWindowTextW, ShowWindow, TranslateMessage, WaitMessage, HMENU, HTCLIENT, HWND_TOPMOST,
    IDC_ARROW, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_SHOW, WA_INACTIVE,
    WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONUP, WM_SETCURSOR,
    WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_CC_ASYNC_READY: u32 = WM_APP + 88;
const CC_WIDTH_DIP: f32 = 364.0;
const SECTION_INSET: f32 = 8.0;
const SECTION_GAP: f32 = 7.0;
const OUTER_PAD: f32 = 16.0;
const CARD_PAD: f32 = 11.0;
const TILE_GAP_X: f32 = 9.0;
const TILE_GAP_Y: f32 = 9.0;
const PAGER_W: f32 = 15.0;
const TILE_BTN_H: f32 = 44.0;
const TILE_LABEL_H: f32 = 21.0;
const TILE_CELL_H: f32 = TILE_BTN_H + TILE_LABEL_H;
const SLIDER_ROW_H: f32 = 32.0;
const FOOTER_H: f32 = 38.0;
const MEDIA_CARD_H: f32 = 110.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlCenterAction {
    #[default]
    None,
    ToggleTheme,
    OpenWifi,
    OpenBluetooth,
    OpenSound,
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CcHitTarget {
    // Media card
    MediaSourcePill,
    MediaFocus,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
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
    ThemeToggle,
    Awake,
    // Pagination dots / arrow
    PageDot(usize),
    PageToggle,
    // Sliders
    BrightSlider,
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
    CustomizeMoveTileUp(usize),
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
    let bt_connected_name = get_cached_bt_devices()
        .unwrap_or_default()
        .into_iter()
        .find(|d| d.state == BtConnectionState::Connected)
        .map(|d| d.name);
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
        night_light_strength: get_night_light_strength().0,
        night_light_kelvin: get_night_light_strength().1,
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
    snap.bt_connected_name = bt_devs
        .into_iter()
        .find(|d| d.state == BtConnectionState::Connected)
        .map(|d| d.name);
    snap.media_sessions = query_all_media_sessions_with_artwork();
    snap
}

fn spawn_async_refresh(hwnd_raw: isize) {
    std::thread::spawn(move || {
        let snap = collect_cc_snapshot_full();
        if !CC_OPEN.load(Ordering::SeqCst) {
            return;
        }
        if let Ok(mut pending) = CC_PENDING_SNAP.lock() {
            *pending = Some(snap);
        }
        unsafe {
            let hwnd = HWND(hwnd_raw as *mut _);
            if IsWindow(hwnd).as_bool() {
                let _ = PostMessageW(hwnd, WM_APP_CC_ASYNC_READY, WPARAM(0), LPARAM(0));
            }
        }
    });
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
        toggle_rect: D2D_RECT_F,
        up_rect: D2D_RECT_F,
        down_rect: D2D_RECT_F,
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
    panel_top: f32,
    body_card_rect: D2D_RECT_F,
    grid_area: Option<D2D_RECT_F>,
    tiles: Vec<(CcHitTarget, Option<CcHitTarget>, D2D_RECT_F, D2D_RECT_F)>,
    pager_dots: Vec<(usize, D2D_RECT_F)>,
    pager_arrow: Option<D2D_RECT_F>,
    sliders_card_rect: D2D_RECT_F,
    bright_slider_rect: D2D_RECT_F,
    mute_btn_rect: D2D_RECT_F,
    vol_slider_rect: D2D_RECT_F,
    vol_mixer_rect: D2D_RECT_F,
    apps_card_rect: Option<D2D_RECT_F>,
    custom_app_rects: Vec<(usize, D2D_RECT_F, D2D_RECT_F)>,
    add_app_rect: Option<D2D_RECT_F>,
    battery_pill_rect: Option<D2D_RECT_F>,
    edit_controls_rect: D2D_RECT_F,
    power_btn_rect: D2D_RECT_F,
    settings_btn_rect: D2D_RECT_F,
    a11y_back_rect: Option<D2D_RECT_F>,
    a11y_rows: Vec<(CcHitTarget, D2D_RECT_F)>,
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
        "projection" => Some((CcHitTarget::Projection, None)),
        "theme" => Some((CcHitTarget::ThemeToggle, None)),
        "awake" => Some((CcHitTarget::Awake, None)),
        _ => None,
    }
}

fn tile_display_name(id: &str, lang: UiLang) -> String {
    match id {
        "wifi" => "Wi-Fi".to_string(),
        "bluetooth" => "Bluetooth".to_string(),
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

fn page_count_for_cfg(cfg: &ControlCenterConfig) -> usize {
    let n = cfg.visible_tiles().len().max(1);
    n.div_ceil(6)
}

fn page_tile_defs_for_cfg(
    cfg: &ControlCenterConfig,
    page: usize,
) -> Vec<(CcHitTarget, Option<CcHitTarget>)> {
    let vis = cfg.visible_tiles();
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
    page_tile_defs_for_cfg(&all_cfg, page)
}

#[cfg(test)]
fn page_tile_defs(page: usize) -> Vec<(CcHitTarget, Option<CcHitTarget>)> {
    page_tile_defs_for_cfg(&ControlCenterConfig::default(), page)
}

fn build_tiles_for_page(
    width: f32,
    gy: f32,
    cfg: &ControlCenterConfig,
    page: usize,
) -> (
    D2D_RECT_F,
    Vec<(CcHitTarget, Option<CcHitTarget>, D2D_RECT_F, D2D_RECT_F)>,
) {
    let page_count = page_count_for_cfg(cfg);
    let defs = page_tile_defs_for_cfg(cfg, page);
    let cols = 3usize;
    let rows = if page_count == 1 && defs.len() <= 3 {
        1usize
    } else {
        2usize
    };
    let right_reserve = if page_count > 1 { PAGER_W + 4.0 } else { 0.0 };
    let grid_w = width - OUTER_PAD * 2.0 - right_reserve;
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
            top: by + TILE_BTN_H + 3.0,
            right: bx + col_w + 3.0,
            bottom: by + TILE_CELL_H + 2.0,
        };
        tiles.push((primary, secondary, btn_rect, label_rect));
    }
    (grid_area, tiles)
}

fn customize_subview_layout(
    width: f32,
    panel_top: f32,
    cfg: &ControlCenterConfig,
    lang: UiLang,
    scroll: usize,
) -> (
    D2D_RECT_F,
    D2D_RECT_F,
    Vec<CcCustomizeRow>,
    usize,
    usize,
    f32,
) {
    let hy = panel_top + 10.0;
    let back_rect = D2D_RECT_F {
        left: OUTER_PAD,
        top: hy,
        right: OUTER_PAD + 30.0,
        bottom: hy + 28.0,
    };
    let reset_rect = D2D_RECT_F {
        left: width - OUTER_PAD - 64.0,
        top: hy + 2.0,
        right: width - OUTER_PAD,
        bottom: hy + 26.0,
    };

    let order = cfg.normalized_tile_order();
    let mut all_items: Vec<(String, CcCustomizeRowKind)> =
        Vec::with_capacity(order.len() + 1 + cfg.custom_apps.len());
    for (idx, id) in order.iter().enumerate() {
        all_items.push((
            tile_display_name(id, lang),
            CcCustomizeRowKind::Tile {
                idx,
                visible: !cfg.is_tile_hidden(id),
                toggle_rect: D2D_RECT_F::default(),
                up_rect: D2D_RECT_F::default(),
                down_rect: D2D_RECT_F::default(),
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
    const MAX_VISIBLE_ROWS: usize = 7;
    let max_scroll = total_items.saturating_sub(MAX_VISIBLE_ROWS);
    let start = scroll.min(max_scroll);
    let end = (start + MAX_VISIBLE_ROWS).min(total_items);

    let mut ry = hy + 36.0;
    let row_h = 30.0_f32;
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
                let down_rect = D2D_RECT_F {
                    left: rr.right - 24.0,
                    top: rr.top + 3.0,
                    right: rr.right - 2.0,
                    bottom: rr.bottom - 3.0,
                };
                let up_rect = D2D_RECT_F {
                    left: down_rect.left - 24.0,
                    top: rr.top + 3.0,
                    right: down_rect.left - 2.0,
                    bottom: rr.bottom - 3.0,
                };
                let toggle_rect = D2D_RECT_F {
                    left: up_rect.left - 40.0,
                    top: rr.top + 3.0,
                    right: up_rect.left - 4.0,
                    bottom: rr.bottom - 3.0,
                };
                CcCustomizeRowKind::Tile {
                    idx,
                    visible,
                    toggle_rect,
                    up_rect,
                    down_rect,
                }
            }
            CcCustomizeRowKind::AddApp => CcCustomizeRowKind::AddApp,
            CcCustomizeRowKind::CustomApp { app_idx, .. } => {
                let remove_rect = D2D_RECT_F {
                    left: rr.right - 28.0,
                    top: rr.top + 3.0,
                    right: rr.right - 4.0,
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
        ry += row_h + 4.0;
    }

    let visible_items = rows.len();
    (
        back_rect,
        reset_rect,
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
) -> (D2D_RECT_F, Vec<(CcHitTarget, D2D_RECT_F)>, f32) {
    let hy = panel_top + 10.0;
    let back_rect = D2D_RECT_F {
        left: OUTER_PAD,
        top: hy,
        right: OUTER_PAD + 30.0,
        bottom: hy + 28.0,
    };
    let mut ry = hy + 36.0;
    let mut rows = Vec::new();
    match view {
        CcView::Accessibility => {
            let row_targets = [
                CcHitTarget::A11yMagnifier,
                CcHitTarget::A11yColorFilters,
                CcHitTarget::A11yCaptions,
                CcHitTarget::A11yHighContrast,
                CcHitTarget::A11yNarrator,
                CcHitTarget::A11yOsk,
                CcHitTarget::A11yAllSettings,
            ];
            for (idx, t) in row_targets.into_iter().enumerate() {
                let h = if idx + 1 == row_targets.len() {
                    30.0
                } else {
                    32.0
                };
                rows.push((
                    t,
                    D2D_RECT_F {
                        left: OUTER_PAD,
                        top: ry,
                        right: width - OUTER_PAD,
                        bottom: ry + h,
                    },
                ));
                ry += h + 4.0;
            }
        }
        CcView::StudioEffects => {
            let row_targets = [
                CcHitTarget::StudioMicMute,
                CcHitTarget::StudioOpenCamera,
                CcHitTarget::StudioCameraSettings,
            ];
            for t in row_targets {
                let h = 34.0;
                rows.push((
                    t,
                    D2D_RECT_F {
                        left: OUTER_PAD,
                        top: ry,
                        right: width - OUTER_PAD,
                        bottom: ry + h,
                    },
                ));
                ry += h + 5.0;
            }
        }
        CcView::NightLight => {
            // Header right: inline On/Off switch directly next to "< Night Light"
            rows.push((
                CcHitTarget::NlToggle,
                D2D_RECT_F {
                    left: width - OUTER_PAD - 44.0,
                    top: hy,
                    right: width - OUTER_PAD,
                    bottom: hy + 28.0,
                },
            ));
            // Warmth slider (caption sits neatly above track)
            ry += 22.0;
            rows.push((
                CcHitTarget::NlStrengthSlider,
                D2D_RECT_F {
                    left: OUTER_PAD,
                    top: ry,
                    right: width - OUTER_PAD,
                    bottom: ry + 28.0,
                },
            ));
            ry += 38.0;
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
                        bottom: ry + 30.0,
                    },
                ));
            }
            ry += 36.0;
            // Minimal settings link
            rows.push((
                CcHitTarget::NlOpenWindowsSettings,
                D2D_RECT_F {
                    left: OUTER_PAD,
                    top: ry,
                    right: width - OUTER_PAD,
                    bottom: ry + 28.0,
                },
            ));
            ry += 30.0;
        }
        CcView::Main | CcView::Customize => {}
    }
    (back_rect, rows, ry + 6.0)
}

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
    let mut y = SECTION_INSET;
    let mut media_rect = None;
    let mut media_pill_rect = None;
    let mut media_art_rect = None;
    let mut media_info_rect = None;
    let mut media_prev_rect = None;
    let mut media_play_rect = None;
    let mut media_next_rect = None;

    if has_media && cc_cfg.show_media_card {
        let mr = D2D_RECT_F {
            left: SECTION_INSET,
            top: y,
            right: width - SECTION_INSET,
            bottom: y + MEDIA_CARD_H,
        };
        media_rect = Some(mr);
        media_pill_rect = Some(D2D_RECT_F {
            left: mr.right - 34.0,
            top: mr.top + 8.0,
            right: mr.right - 10.0,
            bottom: mr.top + 26.0,
        });
        let art_sz = 46.0_f32;
        let art_top = mr.top + 28.0;
        let art_r = D2D_RECT_F {
            left: mr.right - CARD_PAD - art_sz,
            top: art_top,
            right: mr.right - CARD_PAD,
            bottom: art_top + art_sz,
        };
        media_art_rect = Some(art_r);
        media_info_rect = Some(D2D_RECT_F {
            left: mr.left + CARD_PAD,
            top: art_top,
            right: art_r.left - 10.0,
            bottom: art_top + art_sz,
        });
        let ctrl_y = mr.bottom - 18.0;
        let cx = width * 0.5;
        let step = 50.0_f32;
        media_prev_rect = Some(D2D_RECT_F {
            left: cx - step - 16.0,
            top: ctrl_y - 14.0,
            right: cx - step + 16.0,
            bottom: ctrl_y + 14.0,
        });
        media_play_rect = Some(D2D_RECT_F {
            left: cx - 19.0,
            top: ctrl_y - 15.0,
            right: cx + 19.0,
            bottom: ctrl_y + 15.0,
        });
        media_next_rect = Some(D2D_RECT_F {
            left: cx + step - 16.0,
            top: ctrl_y - 14.0,
            right: cx + step + 16.0,
            bottom: ctrl_y + 14.0,
        });
        y += MEDIA_CARD_H + SECTION_GAP;
    }

    let panel_top = y;
    let mut tiles = Vec::new();
    let mut pager_dots = Vec::new();
    let mut pager_arrow = None;
    let mut grid_area = None;
    let mut a11y_back_rect = None;
    let mut a11y_rows = Vec::new();
    let mut customize_reset_rect = None;
    let mut customize_rows = Vec::new();
    let mut customize_total_items = 0usize;
    let mut customize_visible_items = 0usize;

    match view {
        CcView::Main => {
            let gy = panel_top + 11.0;
            let p_count = page_count_for_cfg(cc_cfg);
            let clamped_page = page.min(p_count.saturating_sub(1));
            let (ga, t) = build_tiles_for_page(width, gy, cc_cfg, clamped_page);
            let grid_h = ga.bottom - ga.top;
            grid_area = Some(ga);
            tiles = t;

            if p_count > 1 {
                let rail_cx = width - SECTION_INSET - 9.5;
                let rail_cy = gy + grid_h * 0.42;
                for p_idx in 0..p_count {
                    let dy = rail_cy - 13.0 + p_idx as f32 * 14.0;
                    pager_dots.push((
                        p_idx,
                        D2D_RECT_F {
                            left: rail_cx - 7.5,
                            top: dy - 6.0,
                            right: rail_cx + 7.5,
                            bottom: dy + 6.0,
                        },
                    ));
                }
                pager_arrow = Some(D2D_RECT_F {
                    left: rail_cx - 8.5,
                    top: rail_cy + 14.0,
                    right: rail_cx + 8.5,
                    bottom: rail_cy + 31.0,
                });
            }
            y = gy + grid_h + 9.0;
        }
        CcView::Accessibility | CcView::StudioEffects | CcView::NightLight => {
            let (back_r, rows, next_y) = subview_rows_for(width, panel_top, view);
            a11y_back_rect = Some(back_r);
            a11y_rows = rows;
            y = next_y + 2.0;
        }
        CcView::Customize => {
            let (back_r, reset_r, rows, tot, vis, next_y) =
                customize_subview_layout(width, panel_top, cc_cfg, lang, customize_scroll);
            a11y_back_rect = Some(back_r);
            customize_reset_rect = Some(reset_r);
            customize_rows = rows;
            customize_total_items = tot;
            customize_visible_items = vis;
            y = next_y + 2.0;
        }
    }

    let body_card_rect = D2D_RECT_F {
        left: SECTION_INSET,
        top: panel_top,
        right: width - SECTION_INSET,
        bottom: y,
    };

    y += SECTION_GAP;
    let sliders_top = y;
    y += 9.0;
    let bright_slider_rect = D2D_RECT_F {
        left: OUTER_PAD + 32.0,
        top: y,
        right: width - OUTER_PAD,
        bottom: y + SLIDER_ROW_H,
    };
    y += SLIDER_ROW_H + 7.0;

    let mute_btn_rect = D2D_RECT_F {
        left: OUTER_PAD,
        top: y + 2.0,
        right: OUTER_PAD + 28.0,
        bottom: y + SLIDER_ROW_H - 2.0,
    };
    let vol_mixer_rect = D2D_RECT_F {
        left: width - OUTER_PAD - 34.0,
        top: y + 2.0,
        right: width - OUTER_PAD,
        bottom: y + SLIDER_ROW_H - 2.0,
    };
    let vol_slider_rect = D2D_RECT_F {
        left: mute_btn_rect.right + 4.0,
        top: y,
        right: vol_mixer_rect.left - 6.0,
        bottom: y + SLIDER_ROW_H,
    };
    y += SLIDER_ROW_H + 9.0;
    let sliders_card_rect = D2D_RECT_F {
        left: SECTION_INSET,
        top: sliders_top,
        right: width - SECTION_INSET,
        bottom: y,
    };

    // Quick-Launch Custom Apps Card — only shown on Main view once the user has added apps
    // (new apps are added inside Customize / Edit Controls so Main stays clean and uncluttered).
    let mut apps_card_rect = None;
    let mut custom_app_rects = Vec::new();
    let mut add_app_rect = None;
    if view == CcView::Main && !cc_cfg.custom_apps.is_empty() {
        y += SECTION_GAP;
        let apps_top = y;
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
        let start_y = apps_top + 10.0;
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
        let card_bottom =
            start_y + rows as f32 * row_h + (rows.saturating_sub(1)) as f32 * gap_y + 8.0;
        apps_card_rect = Some(D2D_RECT_F {
            left: SECTION_INSET,
            top: apps_top,
            right: width - SECTION_INSET,
            bottom: card_bottom,
        });
        y = card_bottom;
    }

    y += 4.0;
    let footer_top = y + 4.0;
    let footer_bot = y + FOOTER_H - 6.0;
    let battery_pill_rect = battery_present.then_some(D2D_RECT_F {
        left: SECTION_INSET + 2.0,
        top: footer_top + 1.0,
        right: SECTION_INSET + 76.0,
        bottom: footer_bot - 1.0,
    });
    let settings_btn_rect = D2D_RECT_F {
        left: width - SECTION_INSET - 30.0,
        top: footer_top,
        right: width - SECTION_INSET - 2.0,
        bottom: footer_bot,
    };
    let power_btn_rect = D2D_RECT_F {
        left: settings_btn_rect.left - 34.0,
        top: footer_top,
        right: settings_btn_rect.left - 6.0,
        bottom: footer_bot,
    };
    // Refined compact right-aligned "Edit" / "Done" capsule beside Power & Settings
    let edit_min_left = battery_pill_rect
        .map(|b| b.right + 10.0)
        .unwrap_or(SECTION_INSET + 2.0);
    let edit_right = power_btn_rect.left - 8.0;
    let edit_left = (edit_right - 108.0).max(edit_min_left);
    let edit_controls_rect = D2D_RECT_F {
        left: edit_left,
        top: footer_top + 1.0,
        right: edit_right.max(edit_left + 72.0),
        bottom: footer_bot - 1.0,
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
        panel_top,
        body_card_rect,
        grid_area,
        tiles,
        pager_dots,
        pager_arrow,
        sliders_card_rect,
        bright_slider_rect,
        mute_btn_rect,
        vol_slider_rect,
        vol_mixer_rect,
        apps_card_rect,
        custom_app_rects,
        add_app_rect,
        battery_pill_rect,
        edit_controls_rect,
        power_btn_rect,
        settings_btn_rect,
        a11y_back_rect,
        a11y_rows,
        customize_reset_rect,
        customize_rows,
        customize_total_items,
        customize_visible_items,
    }
}

fn rect_contains(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn draw_transport_glyph(
    surface: &GfxSurface,
    kind: u8,
    cx: f32,
    cy: f32,
    sz: f32,
    brush: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
) {
    const KEY_PREV_TRI: u64 = 0xCC_7201;
    const KEY_PLAY_TRI: u64 = 0xCC_7202;
    const KEY_NEXT_TRI: u64 = 0xCC_7203;
    unsafe {
        let ctx = &surface.d2d_ctx;
        let r = sz * 0.44;
        let fill_unit_geom = |key: u64, pts: [D2D_POINT_2F; 3]| {
            if let Ok(g) = surface.get_or_create_path_geometry(key, |s| {
                s.BeginFigure(pts[0], D2D1_FIGURE_BEGIN_FILLED);
                s.AddLines(&pts[1..]);
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
                Ok(())
            }) {
                let mut prev_xf = Matrix3x2::identity();
                ctx.GetTransform(&mut prev_xf);
                let local = Matrix3x2 {
                    M11: r,
                    M12: 0.0,
                    M21: 0.0,
                    M22: r,
                    M31: cx,
                    M32: cy,
                };
                ctx.SetTransform(&(local * prev_xf));
                ctx.FillGeometry(&g, brush, None);
                ctx.SetTransform(&prev_xf);
            }
        };
        match kind {
            // Previous: vertical bar + left triangle
            0 => {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cx - r,
                            top: cy - r * 0.9,
                            right: cx - r + 2.2,
                            bottom: cy + r * 0.9,
                        },
                        radiusX: 1.0,
                        radiusY: 1.0,
                    },
                    brush,
                );
                fill_unit_geom(
                    KEY_PREV_TRI,
                    [
                        D2D_POINT_2F { x: 1.0, y: -0.85 },
                        D2D_POINT_2F { x: -0.60, y: 0.0 },
                        D2D_POINT_2F { x: 1.0, y: 0.85 },
                    ],
                );
            }
            // Pause: two crisp rounded bars
            1 => {
                let bw = 3.1;
                let gap = 3.2;
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cx - gap * 0.5 - bw,
                            top: cy - r * 0.88,
                            right: cx - gap * 0.5,
                            bottom: cy + r * 0.88,
                        },
                        radiusX: 1.2,
                        radiusY: 1.2,
                    },
                    brush,
                );
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cx + gap * 0.5,
                            top: cy - r * 0.88,
                            right: cx + gap * 0.5 + bw,
                            bottom: cy + r * 0.88,
                        },
                        radiusX: 1.2,
                        radiusY: 1.2,
                    },
                    brush,
                );
            }
            // Play: right-pointing triangle
            2 => {
                fill_unit_geom(
                    KEY_PLAY_TRI,
                    [
                        D2D_POINT_2F { x: -0.62, y: -0.92 },
                        D2D_POINT_2F { x: 0.98, y: 0.0 },
                        D2D_POINT_2F { x: -0.62, y: 0.92 },
                    ],
                );
            }
            // Next: right triangle + vertical bar
            _ => {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cx + r - 2.2,
                            top: cy - r * 0.9,
                            right: cx + r,
                            bottom: cy + r * 0.9,
                        },
                        radiusX: 1.0,
                        radiusY: 1.0,
                    },
                    brush,
                );
                fill_unit_geom(
                    KEY_NEXT_TRI,
                    [
                        D2D_POINT_2F { x: -1.0, y: -0.85 },
                        D2D_POINT_2F { x: 0.60, y: 0.0 },
                        D2D_POINT_2F { x: -1.0, y: 0.85 },
                    ],
                );
            }
        }
    }
}

struct ControlCenterState {
    hwnd: HWND,
    backdrop: Option<GlassBackdropWindow>,
    surface: GfxSurface,
    cached_fonts: RefCell<Option<CachedCcFonts>>,
    lang: UiLang,
    theme_cfg: ThemeConfig,
    tokens: DesignTokens,
    prev_tokens: DesignTokens,
    theme_morph: f32,
    theme_icon_spin: f32,
    initial_dark_mode: bool,
    on_theme_live: Option<Box<dyn FnMut(bool)>>,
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
    last_frame: Instant,
    activated: bool,
    opened_at: Instant,
    action: ControlCenterAction,
    closed: bool,
}

thread_local! {
    static CC_STATE: RefCell<Option<ControlCenterState>> = const { RefCell::new(None) };
    static CC_REG: RefCell<bool> = const { RefCell::new(false) };
}
static CC_OPEN: AtomicBool = AtomicBool::new(false);

impl ControlCenterState {
    fn compute_layout(&self) -> CcLayout {
        compute_layout_for(
            self.width,
            !self.snap.media_sessions.is_empty(),
            self.view,
            self.page,
            self.snap.battery_present,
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
            CcHitTarget::ThemeToggle => !self.tokens.dark,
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
            let t = self.open_spring.value.clamp(0.0, 1.0);
            let slide_offset = ((1.0 - t) * -14.0 * self.dpi / 96.0).round() as i32;
            let cur_y = self.target_y_px + slide_offset;
            self.last_pos_y_px = cur_y;
            self.last_pos_h_px = self.h_px;
            let rad_px = (self.tokens.radius_window * self.dpi / 96.0).round() as i32;
            if let Some(ref bd) = self.backdrop {
                bd.sync_pair_rounded(
                    self.hwnd,
                    HWND_TOPMOST,
                    self.x_px,
                    cur_y,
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
                        self.x_px,
                        cur_y,
                        self.w_px,
                        self.h_px,
                        SWP_NOACTIVATE,
                    );
                }
            }
        }
    }

    fn sync_layout_size(&mut self) {
        let layout = self.compute_layout();
        let next_h_dip = layout.total_height;
        if (next_h_dip - self.height).abs() > 0.5 {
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
                    if x >= r.left + (r.right - r.left) * 0.52 {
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
        if let Some(r) = layout.pager_arrow {
            if rect_contains(r, x, y) {
                return Some(CcHitTarget::PageToggle);
            }
        }
        if let Some(r) = layout.a11y_back_rect {
            if rect_contains(r, x, y) {
                return Some(match self.view {
                    CcView::StudioEffects => CcHitTarget::StudioBack,
                    CcView::NightLight => CcHitTarget::NlBack,
                    CcView::Customize => CcHitTarget::CustomizeBack,
                    _ => CcHitTarget::A11yBack,
                });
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
                    toggle_rect,
                    up_rect,
                    down_rect,
                    ..
                } => {
                    if rect_contains(down_rect, x, y) {
                        return Some(CcHitTarget::CustomizeMoveTileDown(idx));
                    }
                    if rect_contains(up_rect, x, y) {
                        return Some(CcHitTarget::CustomizeMoveTileUp(idx));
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
        for &(t, r) in &layout.a11y_rows {
            if rect_contains(r, x, y) {
                return Some(t);
            }
        }

        if rect_contains(layout.bright_slider_rect, x, y) {
            return Some(CcHitTarget::BrightSlider);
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
        for &(primary, secondary, r, _) in &layout.tiles {
            if let Some(sec) = secondary {
                let mid = (r.left + r.right) * 0.5;
                v.push((primary, D2D_RECT_F { right: mid, ..r }));
                v.push((sec, D2D_RECT_F { left: mid, ..r }));
            } else {
                v.push((primary, r));
            }
        }
        if let Some(r) = layout.a11y_back_rect {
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
        for &(t, r) in &layout.a11y_rows {
            v.push((t, r));
        }
        v.push((CcHitTarget::MuteToggle, layout.mute_btn_rect));
        v.push((CcHitTarget::VolumeMixer, layout.vol_mixer_rect));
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
            .a11y_rows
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
        self.prev_tokens = self.effective_tokens();
        self.theme_cfg.dark_mode = next_dark;
        self.theme_cfg.mode = Some(if next_dark {
            glass_core::ThemeMode::Dark
        } else {
            glass_core::ThemeMode::Light
        });
        self.tokens = DesignTokens::from_theme(&self.theme_cfg);
        self.theme_morph = if self.tokens.motion.enabled { 0.0 } else { 1.0 };
        self.theme_icon_spin = if self.tokens.motion.enabled { 1.0 } else { 0.0 };
        if let Some(ref bd) = self.backdrop {
            bd.set_dark_mode(next_dark);
        }
        if let Some(ref mut cb) = self.on_theme_live {
            cb(next_dark);
        }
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
            CcHitTarget::MediaFocus => {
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
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(200));
                    spawn_async_refresh(hwnd_raw);
                });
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
                std::thread::spawn(move || {
                    let _ = set_wifi_radio_enabled(next);
                    spawn_async_refresh(hwnd_raw);
                });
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
                std::thread::spawn(move || {
                    let _ = set_bluetooth_radio_enabled(next);
                    spawn_async_refresh(hwnd_raw);
                });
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
                std::thread::spawn(move || {
                    let _ = set_airplane_mode_enabled(enable_airplane);
                    spawn_async_refresh(hwnd_raw);
                });
            }
            CcHitTarget::Accessibility => {
                if right_click {
                    open_accessibility_settings();
                    return;
                }
                self.view = CcView::Accessibility;
                self.last_subview = CcView::Accessibility;
                self.hovered_target = None;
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
                std::thread::spawn(move || {
                    let _ = toggle_energy_saver(next);
                    spawn_async_refresh(hwnd_raw);
                });
            }
            CcHitTarget::NightLight => {
                if right_click {
                    self.view = CcView::NightLight;
                    self.last_subview = CcView::NightLight;
                    self.hovered_target = None;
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
                std::thread::spawn(move || {
                    let _ = set_night_light_enabled(next);
                    spawn_async_refresh(hwnd_raw);
                });
            }
            CcHitTarget::NightLightOpen => {
                self.view = CcView::NightLight;
                self.last_subview = CcView::NightLight;
                self.hovered_target = None;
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
                std::thread::spawn(move || {
                    let _ = set_focus_dnd_active(next);
                    spawn_async_refresh(hwnd_raw);
                });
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
                std::thread::spawn(move || {
                    let _ = set_mobile_hotspot_enabled(next);
                    spawn_async_refresh(hwnd_raw);
                });
            }
            CcHitTarget::Projection => self.close_with_action(ControlCenterAction::OpenProjection),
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
                let p_count = page_count_for_cfg(&self.cc_cfg);
                if idx < p_count && self.page != idx {
                    self.page = idx;
                    self.page_spring.set_target(idx as f32);
                    self.mark_animating();
                    self.render();
                }
            }
            CcHitTarget::PageToggle => {
                let p_count = page_count_for_cfg(&self.cc_cfg);
                if p_count > 1 {
                    self.page = (self.page + 1) % p_count;
                    self.page_spring.set_target(self.page as f32);
                    self.mark_animating();
                    self.render();
                }
            }
            CcHitTarget::BrightSlider | CcHitTarget::VolumeSlider => {}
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
                    self.view_spring.set_target(0.0);
                } else {
                    self.view = CcView::Customize;
                    self.last_subview = CcView::Customize;
                    self.customize_scroll = 0;
                    self.view_spring.set_target(1.0);
                }
                self.hovered_target = None;
                self.sync_layout_size();
                self.mark_animating();
                self.render();
            }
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
                    let max_p = page_count_for_cfg(&self.cc_cfg).saturating_sub(1);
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
                std::thread::spawn(move || {
                    let _ = set_night_light_enabled(next);
                    spawn_async_refresh(hwnd_raw);
                });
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
                std::thread::spawn(move || {
                    let _ = toggle_magnifier();
                    spawn_async_refresh(hwnd_raw);
                });
            }
            CcHitTarget::A11yColorFilters => {
                if right_click {
                    open_color_filters_settings();
                    return;
                }
                self.snap.color_filters_enabled = !self.snap.color_filters_enabled;
                self.render();
                std::thread::spawn(move || {
                    let _ = toggle_color_filters();
                    spawn_async_refresh(hwnd_raw);
                });
            }
            CcHitTarget::A11yCaptions => {
                if right_click {
                    open_captions_settings();
                    return;
                }
                self.snap.a11y_captions = !self.snap.a11y_captions;
                self.render();
                std::thread::spawn(move || {
                    let _ = toggle_live_captions();
                    spawn_async_refresh(hwnd_raw);
                });
            }
            CcHitTarget::A11yHighContrast => {
                if right_click {
                    open_high_contrast_settings();
                    return;
                }
                self.snap.a11y_high_contrast = !self.snap.a11y_high_contrast;
                self.render();
                std::thread::spawn(move || {
                    let _ = toggle_high_contrast();
                    spawn_async_refresh(hwnd_raw);
                });
            }
            CcHitTarget::A11yNarrator => {
                if right_click {
                    open_narrator_settings();
                    return;
                }
                self.snap.a11y_narrator = !self.snap.a11y_narrator;
                self.render();
                std::thread::spawn(move || {
                    let _ = toggle_narrator();
                    spawn_async_refresh(hwnd_raw);
                });
            }
            CcHitTarget::A11yOsk => {
                self.snap.a11y_osk = !self.snap.a11y_osk;
                self.render();
                std::thread::spawn(move || {
                    let _ = toggle_osk();
                    spawn_async_refresh(hwnd_raw);
                });
            }
            CcHitTarget::A11yAllSettings => open_accessibility_settings(),
            CcHitTarget::StudioMicMute => {
                self.snap.mic_muted = !self.snap.mic_muted;
                self.render();
                std::thread::spawn(move || {
                    toggle_master_mic_mute();
                    spawn_async_refresh(hwnd_raw);
                });
            }
            CcHitTarget::StudioOpenCamera => open_camera_app(),
            CcHitTarget::StudioCameraSettings => open_camera_settings(),
        }
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0002, 0.05);
        self.last_frame = now;

        let motion = self.tokens.motion;
        let open_still = motion.step_spring(&mut self.open_spring, dt);
        let page_still = motion.step_spring(&mut self.page_spring, dt);
        let view_still = motion.step_spring(&mut self.view_spring, dt);
        let height_still = motion.step_spring(&mut self.height_spring, dt);

        let t = self.open_spring.value.clamp(0.0, 1.0);
        if self.closing && t <= 0.05 {
            self.closed = true;
            self.animating = false;
            return;
        }

        // Interpolate tile active animations and slider display values
        let mut tile_still = false;
        for p in 0..2 {
            for (primary, _) in all_tile_defs(p) {
                if let Some(idx) = Self::tile_anim_index(primary) {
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

        let target_h_dip = self.compute_layout().total_height;
        let cur_h_dip = self.height_spring.value.max(120.0);
        if (cur_h_dip - self.height).abs() > 0.4
            || (!height_still && (target_h_dip - self.height).abs() > 0.4)
        {
            self.apply_height_dip(if height_still {
                cur_h_dip
            } else {
                target_h_dip
            });
        }

        let slide_offset = ((1.0 - t) * -14.0 * self.dpi / 96.0).round() as i32;
        let new_y_px = self.target_y_px + slide_offset;
        let moved = new_y_px != self.last_pos_y_px || self.h_px != self.last_pos_h_px;
        if moved {
            self.last_pos_y_px = new_y_px;
            self.last_pos_h_px = self.h_px;
            if let Some(ref bd) = self.backdrop {
                if self.closing && t <= 0.25 {
                    bd.hide();
                    unsafe {
                        let _ = SetWindowPos(
                            self.hwnd,
                            HWND_TOPMOST,
                            self.x_px,
                            new_y_px,
                            self.w_px,
                            self.h_px,
                            SWP_NOACTIVATE,
                        );
                    }
                } else {
                    bd.move_pair_behind(
                        self.hwnd,
                        HWND_TOPMOST,
                        self.x_px,
                        new_y_px,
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
                        self.x_px,
                        new_y_px,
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
        let ctx = &self.surface.d2d_ctx;
        let eff_tokens = self.effective_tokens();
        let t = &eff_tokens;
        let a = self.open_spring.value.clamp(0.0, 1.0);
        let layout = self.compute_layout();

        let frame = self.surface.begin_frame_guard();
        unsafe {
            let rtl = self.lang.is_rtl();
            let top_c = color_with_alpha(t.surface_elevated, a);
            let bot_c = color_with_alpha(t.surface_glass, a);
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
            let accent_luma = 0.299 * t.accent.r + 0.587 * t.accent.g + 0.114 * t.accent.b;
            let on_accent_c = if accent_luma <= 0.68 {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.98 * a,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.08,
                    g: 0.08,
                    b: 0.10,
                    a: 0.96 * a,
                }
            };
            let lerp_c = |c0: D2D1_COLOR_F, c1: D2D1_COLOR_F, f: f32| D2D1_COLOR_F {
                r: c0.r + (c1.r - c0.r) * f,
                g: c0.g + (c1.g - c0.g) * f,
                b: c0.b + (c1.b - c0.b) * f,
                a: c0.a + (c1.a - c0.a) * f,
            };
            let draw_pill_switch = |rr: D2D_RECT_F, on: bool, alpha_f: f32| {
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
                let track_c = if on {
                    color_with_alpha(t.accent, alpha_f)
                } else {
                    color_with_alpha(t.surface_idle, alpha_f)
                };
                if let Ok(tb) = self.surface.get_or_create_brush(track_c) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: sw_r,
                            radiusX: sw_h * 0.5,
                            radiusY: sw_h * 0.5,
                        },
                        &tb,
                    );
                }
                if !on {
                    if let Ok(sw_bb) = self
                        .surface
                        .get_or_create_brush(color_with_alpha(t.border, alpha_f))
                    {
                        ctx.DrawRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: sw_r,
                                radiusX: sw_h * 0.5,
                                radiusY: sw_h * 0.5,
                            },
                            &sw_bb,
                            0.8,
                            None,
                        );
                    }
                }
                let knob_cx = if on {
                    sw_r.right - 9.0
                } else {
                    sw_r.left + 9.0
                };
                let knob_c = if on {
                    on_accent_c
                } else {
                    color_with_alpha(t.text, 0.85 * alpha_f)
                };
                if let Ok(kb) = self.surface.get_or_create_brush(knob_c) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: knob_cx,
                                y: sw_cy,
                            },
                            radiusX: 6.2,
                            radiusY: 6.2,
                        },
                        &kb,
                    );
                }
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
            let pill_bg_c = color_with_alpha(t.pill_glass_bg, a);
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
            let Ok(accent_b) = self.surface.get_or_create_brush(accent_c) else {
                return;
            };
            let _ = footer_c;

            let txt_scale = t.typography.secondary / 12.5;
            let ts_q = (txt_scale * 100.0).round() as u16;
            let gfx_gen = self.surface.generation();
            let (font_title, font_sub, font_sub_trailing, font_label, font_badge) = {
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
                            12.5 * txt_scale,
                            FontWeight::SemiBold,
                            TextAlign::Leading,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            11.0 * txt_scale,
                            FontWeight::Regular,
                            TextAlign::Leading,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            11.0 * txt_scale,
                            FontWeight::Medium,
                            TextAlign::Trailing,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            11.0 * txt_scale,
                            FontWeight::Medium,
                            TextAlign::Center,
                            rtl,
                        ),
                        self.surface.create_font_ex(
                            10.5 * txt_scale,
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

            let full_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 0.5,
                    top: 0.5,
                    right: self.width - 0.5,
                    bottom: self.height - 0.5,
                },
                radiusX: t.radius_window,
                radiusY: t.radius_window,
            };
            ctx.FillRoundedRectangle(&full_rr, &bg_b);

            // 1. Optional Now Playing Media Liquid-Glass Card at top
            if let (Some(mr), Some(session)) = (
                layout.media_rect,
                self.snap.media_sessions.get(self.media_idx),
            ) {
                draw_liquid_glass_card(&self.surface, mr, t.radius_card, t, false, false, a);

                // Source app header + badge
                let app_name = session.info.pretty_source_app();
                let is_spotify = app_name.eq_ignore_ascii_case("Spotify");
                let app_dot_c = if is_spotify {
                    D2D1_COLOR_F {
                        r: 0.12,
                        g: 0.84,
                        b: 0.38,
                        a,
                    }
                } else {
                    accent_c
                };
                if let Ok(dot_b) = self.surface.get_or_create_brush(app_dot_c) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: mr.left + 16.5,
                                y: mr.top + 17.0,
                            },
                            radiusX: 5.8,
                            radiusY: 5.8,
                        },
                        &dot_b,
                    );
                }
                let _ = draw_vec_music_note(
                    &self.surface,
                    mr.left + 16.5,
                    mr.top + 17.0,
                    7.8,
                    D2D1_COLOR_F {
                        r: 0.04,
                        g: 0.06,
                        b: 0.08,
                        a,
                    },
                );
                let aw: Vec<u16> = app_name.encode_utf16().collect();
                ctx.DrawText(
                    &aw,
                    &font_sub,
                    &D2D_RECT_F {
                        left: mr.left + 28.0,
                        top: mr.top + 8.0,
                        right: mr.right - 40.0,
                        bottom: mr.top + 26.0,
                    },
                    &text_sec_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );

                if let Some(raw_pr) = layout.media_pill_rect {
                    let hovered = self.hovered_target == Some(CcHitTarget::MediaSourcePill);
                    let pressed =
                        self.pressed_target == Some(CcHitTarget::MediaSourcePill) && hovered;
                    let pr = scale_rect(raw_pr, pressed);
                    let pr_rr = D2D1_ROUNDED_RECT {
                        rect: pr,
                        radiusX: 6.0,
                        radiusY: 6.0,
                    };
                    ctx.FillRoundedRectangle(
                        &pr_rr,
                        if pressed {
                            &pressed_b
                        } else if hovered {
                            &tile_hover_b
                        } else {
                            &pill_bg_b
                        },
                    );
                    ctx.DrawRoundedRectangle(&pr_rr, &pill_border_b, 0.8, None);
                    let _ = draw_vec_chevron_right(
                        &self.surface,
                        (pr.left + pr.right) * 0.5,
                        (pr.top + pr.bottom) * 0.5,
                        9.5,
                        text_c,
                    );
                }

                // Track title + artist + right-side rounded artwork (tight optical grouping)
                if let Some(info_r) = layout.media_info_rect {
                    let text_b_base: ID2D1Brush = text_b.clone().into();
                    let title_str = if session.info.title.trim().is_empty() {
                        &app_name
                    } else {
                        session.info.title.as_str()
                    };
                    let has_artist = !session.info.artist.trim().is_empty();
                    let title_bot = if has_artist {
                        info_r.top + 21.0
                    } else {
                        info_r.top + 38.0
                    };
                    self.surface.draw_text_wrapped_ellipsis(
                        title_str,
                        &font_title,
                        D2D_RECT_F {
                            left: info_r.left,
                            top: info_r.top + 1.0,
                            right: info_r.right,
                            bottom: title_bot,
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
                                top: info_r.top + 22.0,
                                right: info_r.right,
                                bottom: info_r.bottom - 2.0,
                            },
                            &text_sec_b,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }

                if let Some(art_r) = layout.media_art_rect {
                    let art_rr = D2D1_ROUNDED_RECT {
                        rect: art_r,
                        radiusX: 8.5,
                        radiusY: 8.5,
                    };
                    if let Some(Some(bmp)) = self.media_art_bitmaps.get(self.media_idx) {
                        if let Ok(clip_geom) = self
                            .surface
                            .d2d_factory
                            .CreateRoundedRectangleGeometry(&art_rr)
                        {
                            let mut lp = D2D1_LAYER_PARAMETERS1 {
                                contentBounds: art_r,
                                geometricMask: std::mem::ManuallyDrop::new(Some(clip_geom.into())),
                                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                maskTransform: windows::Foundation::Numerics::Matrix3x2::identity(),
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
                    } else {
                        ctx.FillRoundedRectangle(&art_rr, &pill_bg_b);
                        let _ = draw_vec_music_note(
                            &self.surface,
                            (art_r.left + art_r.right) * 0.5,
                            (art_r.top + art_r.bottom) * 0.5,
                            20.0,
                            muted_c,
                        );
                    }
                    draw_specular_rim(&self.surface, art_r, 8.5, t, a);
                }

                // Centered tactile transport buttons (|<  ||  >|)
                let tr_btns = [
                    (CcHitTarget::MediaPrev, layout.media_prev_rect, 0u8, false),
                    (
                        CcHitTarget::MediaPlayPause,
                        layout.media_play_rect,
                        if session.info.is_playing { 1u8 } else { 2u8 },
                        true,
                    ),
                    (CcHitTarget::MediaNext, layout.media_next_rect, 3u8, false),
                ];
                for (ht, r_opt, glyph_kind, is_primary) in tr_btns {
                    if let Some(raw_br) = r_opt {
                        let hov = self.hovered_target == Some(ht);
                        let pressed = self.pressed_target == Some(ht) && hov;
                        let br = scale_rect(raw_br, pressed);
                        let rad = if is_primary { 10.0 } else { 8.0 };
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
                            ctx.FillRoundedRectangle(&br_rr, &pill_bg_b);
                        }
                        if is_primary || hov || pressed {
                            draw_specular_rim(
                                &self.surface,
                                br,
                                rad,
                                t,
                                if is_primary { a } else { a * 0.75 },
                            );
                        }
                        draw_transport_glyph(
                            &self.surface,
                            glyph_kind,
                            (br.left + br.right) * 0.5,
                            (br.top + br.bottom) * 0.5,
                            if is_primary { 16.0 } else { 14.5 },
                            &text_b,
                        );
                    }
                }
            }

            // 2. Quick Settings Liquid-Glass Card (animated page slide & Main <-> Subview slide)
            draw_liquid_glass_card(
                &self.surface,
                layout.body_card_rect,
                t.radius_card,
                t,
                false,
                false,
                a,
            );
            let body_clip = D2D_RECT_F {
                left: layout.body_card_rect.left + 1.0,
                top: layout.body_card_rect.top + 1.0,
                right: layout.body_card_rect.right - 1.0,
                bottom: layout.body_card_rect.bottom - 1.0,
            };
            ctx.PushAxisAlignedClip(&body_clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            let view_t = self.view_spring.value.clamp(0.0, 1.0);
            let page_t = self.page_spring.value.clamp(-0.15, 1.15);
            let main_alpha = (1.0 - view_t * 1.15).clamp(0.0, 1.0);
            let sub_alpha = ((view_t - 0.1) * 1.12).clamp(0.0, 1.0);

            if main_alpha > 0.01 {
                let main_layout = if self.view == CcView::Main {
                    None
                } else {
                    Some(compute_layout_for(
                        self.width,
                        !self.snap.media_sessions.is_empty(),
                        CcView::Main,
                        self.page,
                        self.snap.battery_present,
                        &self.cc_cfg,
                        self.lang,
                        self.customize_scroll,
                    ))
                };
                let ml = main_layout.as_ref().unwrap_or(&layout);
                let slide_x = -view_t * (self.width * 0.28);
                let gy = layout.panel_top + 11.0;
                let p_count = page_count_for_cfg(&self.cc_cfg);
                let page_span = (TILE_CELL_H * 2.0 + TILE_GAP_Y) + 18.0;

                if let Some(ga) = ml.grid_area {
                    ctx.PushAxisAlignedClip(
                        &D2D_RECT_F {
                            left: layout.body_card_rect.left + 2.0,
                            top: ga.top - 4.0,
                            right: if p_count > 1 {
                                layout.body_card_rect.right - 22.0
                            } else {
                                layout.body_card_rect.right - 2.0
                            },
                            bottom: ga.bottom + 4.0,
                        },
                        D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                    );
                    let accent_top_c = D2D1_COLOR_F {
                        r: (accent_c.r + (1.0 - accent_c.r) * 0.18).min(1.0),
                        g: (accent_c.g + (1.0 - accent_c.g) * 0.18).min(1.0),
                        b: (accent_c.b + (1.0 - accent_c.b) * 0.18).min(1.0),
                        a: accent_c.a,
                    };
                    let idle_top_c =
                        color_with_alpha(t.card_top, if t.dark { 0.72 * a } else { 0.88 * a });
                    for p_idx in 0..p_count {
                        let dy = (p_idx as f32 - page_t) * page_span;
                        if dy.abs() >= page_span * 1.05 {
                            continue;
                        }
                        let page_fade = (1.0 - (p_idx as f32 - page_t).abs() * 0.65)
                            .clamp(0.0, 1.0)
                            * main_alpha;
                        ctx.SetTransform(&Matrix3x2::translation(slide_x, dy));
                        let (_, page_tiles) =
                            build_tiles_for_page(self.width, gy, &self.cc_cfg, p_idx);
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
                            let tile_rad = 10.0;
                            let tile_rr = D2D1_ROUNDED_RECT {
                                rect: btn_r,
                                radiusX: tile_rad,
                                radiusY: tile_rad,
                            };

                            let top_fill = lerp_c(idle_top_c, accent_top_c, anim_f);
                            let bot_fill = lerp_c(tile_idle_c, accent_c, anim_f);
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

                            if is_hovered || pressed_this {
                                let hi_c = if pressed_this {
                                    D2D1_COLOR_F {
                                        r: 0.0,
                                        g: 0.0,
                                        b: 0.0,
                                        a: (if t.dark { 0.16 } else { 0.09 }) * a * page_fade,
                                    }
                                } else if anim_f > 0.5 {
                                    D2D1_COLOR_F {
                                        r: 1.0,
                                        g: 1.0,
                                        b: 1.0,
                                        a: 0.14 * a * page_fade,
                                    }
                                } else {
                                    D2D1_COLOR_F {
                                        r: tile_hover_c.r,
                                        g: tile_hover_c.g,
                                        b: tile_hover_c.b,
                                        a: (tile_hover_c.a - tile_idle_c.a).max(0.08) * page_fade,
                                    }
                                };
                                if let Ok(hi_b) = self.surface.get_or_create_brush(hi_c) {
                                    if secondary.is_some() {
                                        let mid = btn_r.left + (btn_r.right - btn_r.left) * 0.54;
                                        let sub_r = if hov_left {
                                            D2D_RECT_F {
                                                right: mid,
                                                ..btn_r
                                            }
                                        } else {
                                            D2D_RECT_F { left: mid, ..btn_r }
                                        };
                                        if let Ok(clip_geom) = self
                                            .surface
                                            .d2d_factory
                                            .CreateRoundedRectangleGeometry(&tile_rr)
                                        {
                                            let mut lp = D2D1_LAYER_PARAMETERS1 {
                                                contentBounds: btn_r,
                                                geometricMask: std::mem::ManuallyDrop::new(Some(
                                                    clip_geom.into(),
                                                )),
                                                maskAntialiasMode:
                                                    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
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
                            draw_specular_rim(
                                &self.surface,
                                btn_r,
                                tile_rad,
                                t,
                                (if anim_f > 0.5 { 1.1 } else { 0.85 }) * a * page_fade,
                            );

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
                                btn_r.left + (btn_r.right - btn_r.left) * 0.27
                            } else {
                                (btn_r.left + btn_r.right) * 0.5
                            };
                            let icon_cy = (btn_r.top + btn_r.bottom) * 0.5;

                            if has_split {
                                let div_x = btn_r.left + (btn_r.right - btn_r.left) * 0.54;
                                let div_c = lerp_c(
                                    D2D1_COLOR_F {
                                        a: sep_c.a * page_fade,
                                        ..sep_c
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
                                            y: btn_r.top + 9.0,
                                        },
                                        D2D_POINT_2F {
                                            x: div_x,
                                            y: btn_r.bottom - 9.0,
                                        },
                                        &db,
                                        1.0,
                                        None,
                                    );
                                }
                                let chev_cx = btn_r.left + (btn_r.right - btn_r.left) * 0.77;
                                let _ = draw_vec_chevron_right(
                                    &self.surface,
                                    chev_cx,
                                    icon_cy,
                                    10.5,
                                    fg_c,
                                );
                            } else if matches!(
                                primary,
                                CcHitTarget::StudioEffects
                                    | CcHitTarget::Accessibility
                                    | CcHitTarget::Projection
                            ) {
                                let chev_cx = btn_r.right - 13.0;
                                let _ = draw_vec_chevron_right(
                                    &self.surface,
                                    chev_cx,
                                    icon_cy,
                                    9.5,
                                    fg_c,
                                );
                            }

                            match primary {
                                CcHitTarget::WifiToggle => {
                                    if !self.snap.wifi_has_adapter && self.snap.ethernet_connected {
                                        let _ = draw_vec_ethernet(
                                            &self.surface,
                                            icon_cx,
                                            icon_cy,
                                            15.0,
                                            fg_c,
                                        );
                                    } else {
                                        let _ = draw_vec_wifi(
                                            &self.surface,
                                            icon_cx,
                                            icon_cy,
                                            15.0,
                                            fg_c,
                                        );
                                    }
                                }
                                CcHitTarget::BtToggle => {
                                    let _ = draw_vec_bluetooth(
                                        &self.surface,
                                        icon_cx,
                                        icon_cy,
                                        15.0,
                                        fg_c,
                                    );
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
                                    let _ = draw_vec_airplane(
                                        &self.surface,
                                        icon_cx,
                                        icon_cy,
                                        15.5,
                                        fg_c,
                                    );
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
                                    let _ =
                                        draw_vec_leaf(&self.surface, icon_cx, icon_cy, 15.0, fg_c);
                                }
                                CcHitTarget::NightLight => {
                                    let _ =
                                        draw_vec_sun(&self.surface, icon_cx, icon_cy, 15.0, fg_c);
                                }
                                CcHitTarget::FocusDnd => {
                                    let _ =
                                        draw_vec_moon(&self.surface, icon_cx, icon_cy, 14.5, fg_c);
                                }
                                CcHitTarget::Hotspot => {
                                    let _ = draw_vec_hotspot(
                                        &self.surface,
                                        icon_cx,
                                        icon_cy,
                                        15.0,
                                        fg_c,
                                    );
                                }
                                CcHitTarget::Projection => {
                                    let _ = draw_vec_projection_mode(
                                        &self.surface,
                                        icon_cx - 6.0,
                                        icon_cy,
                                        15.0,
                                        fg_c,
                                        1,
                                    );
                                }
                                CcHitTarget::ThemeToggle => {
                                    // Smooth spin + pulse animation when switching dark/light theme!
                                    let spin = self.theme_icon_spin.clamp(0.0, 1.0);
                                    if spin > 0.001 {
                                        let ease = 1.0 - (1.0 - spin).powi(2);
                                        let angle_deg = (1.0 - ease) * 180.0;
                                        let pulse =
                                            1.0 + (spin * std::f32::consts::PI).sin() * 0.16;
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
                                        let _ = draw_vec_theme(
                                            &self.surface,
                                            icon_cx,
                                            icon_cy,
                                            15.0,
                                            fg_c,
                                        );
                                        ctx.SetTransform(&cur_xf);
                                    } else {
                                        let _ = draw_vec_theme(
                                            &self.surface,
                                            icon_cx,
                                            icon_cy,
                                            15.0,
                                            fg_c,
                                        );
                                    }
                                }
                                CcHitTarget::Awake => {
                                    let _ = draw_vec_coffee(
                                        &self.surface,
                                        icon_cx,
                                        icon_cy,
                                        15.0,
                                        fg_c,
                                    );
                                }
                                _ => {}
                            }

                            // Centered caption below tile
                            let caption: String = match primary {
                                CcHitTarget::WifiToggle => {
                                    if !self.snap.wifi_has_adapter {
                                        if self.snap.ethernet_connected {
                                            "Ethernet".into()
                                        } else {
                                            self.lang.t("cc.network").into()
                                        }
                                    } else if !self.snap.wifi_on {
                                        self.lang.t("cc.wifi_off").into()
                                    } else if !self.snap.wifi_ssid.is_empty() {
                                        self.snap.wifi_ssid.clone()
                                    } else {
                                        "Wi-Fi".into()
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
                                        "Bluetooth".into()
                                    }
                                }
                                CcHitTarget::StudioEffects => {
                                    self.lang.t("cc.studio_effects").into()
                                }
                                CcHitTarget::Airplane => self.lang.t("cc.airplane_mode").into(),
                                CcHitTarget::Accessibility => {
                                    self.lang.t("cc.accessibility").into()
                                }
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
                    ctx.PopAxisAlignedClip();
                }

                // Vertical pagination indicator on right edge (smooth pill morphing)
                ctx.SetTransform(&Matrix3x2::translation(slide_x, 0.0));
                for &(p_idx, dr) in &ml.pager_dots {
                    let dcx = (dr.left + dr.right) * 0.5;
                    let dcy = (dr.top + dr.bottom) * 0.5;
                    let focus = (1.0 - (p_idx as f32 - page_t).abs()).clamp(0.0, 1.0);
                    let half_w = 2.2;
                    let half_h = 2.2 + focus * 2.6;
                    let dot_c = lerp_c(
                        D2D1_COLOR_F {
                            a: muted_c.a * 0.75 * main_alpha,
                            ..muted_c
                        },
                        D2D1_COLOR_F {
                            a: accent_c.a * main_alpha,
                            ..accent_c
                        },
                        focus,
                    );
                    if let Ok(db) = self.surface.get_or_create_brush(dot_c) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: dcx - half_w,
                                    top: dcy - half_h,
                                    right: dcx + half_w,
                                    bottom: dcy + half_h,
                                },
                                radiusX: half_w,
                                radiusY: half_w,
                            },
                            &db,
                        );
                    }
                }
                if let Some(ar) = ml.pager_arrow {
                    let acx = (ar.left + ar.right) * 0.5;
                    let acy = (ar.top + ar.bottom) * 0.5;
                    let mut dir_col = if self.hovered_target == Some(CcHitTarget::PageToggle) {
                        text_c
                    } else {
                        muted_c
                    };
                    dir_col.a *= main_alpha;
                    if let Ok(b) = self.surface.get_or_create_brush(dir_col) {
                        if self.page == 0 {
                            ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: acx - 3.0,
                                    y: acy - 1.5,
                                },
                                D2D_POINT_2F {
                                    x: acx,
                                    y: acy + 2.0,
                                },
                                &b,
                                1.3,
                                None,
                            );
                            ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: acx,
                                    y: acy + 2.0,
                                },
                                D2D_POINT_2F {
                                    x: acx + 3.0,
                                    y: acy - 1.5,
                                },
                                &b,
                                1.3,
                                None,
                            );
                        } else {
                            ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: acx - 3.0,
                                    y: acy + 1.5,
                                },
                                D2D_POINT_2F {
                                    x: acx,
                                    y: acy - 2.0,
                                },
                                &b,
                                1.3,
                                None,
                            );
                            ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: acx,
                                    y: acy - 2.0,
                                },
                                D2D_POINT_2F {
                                    x: acx + 3.0,
                                    y: acy + 1.5,
                                },
                                &b,
                                1.3,
                                None,
                            );
                        }
                    }
                }
                ctx.SetTransform(&Matrix3x2::identity());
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
                    let (back_r, reset_r, c_rows, total_items, vis_items, _) =
                        customize_subview_layout(
                            self.width,
                            layout.panel_top,
                            &self.cc_cfg,
                            self.lang,
                            self.customize_scroll,
                        );
                    let back_hov = self.hovered_target == Some(CcHitTarget::CustomizeBack);
                    let back_col = if back_hov {
                        D2D1_COLOR_F {
                            a: tile_hover_c.a * sub_alpha,
                            ..tile_hover_c
                        }
                    } else {
                        D2D1_COLOR_F {
                            a: tile_idle_c.a * sub_alpha,
                            ..tile_idle_c
                        }
                    };
                    if let Ok(bb) = self.surface.get_or_create_brush(back_col) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: back_r,
                                radiusX: t.radii.sm,
                                radiusY: t.radii.sm,
                            },
                            &bb,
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
                    let hw: Vec<u16> = hdr_txt.encode_utf16().collect();
                    if let Ok(tb) = self.surface.get_or_create_brush(sub_text_c) {
                        ctx.DrawText(
                            &hw,
                            &font_title,
                            &D2D_RECT_F {
                                left: back_r.right + 10.0,
                                top: back_r.top,
                                right: reset_r.left - 6.0,
                                bottom: back_r.bottom,
                            },
                            &tb,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                    // Reset pill button
                    let rst_hov = self.hovered_target == Some(CcHitTarget::CustomizeReset);
                    let rst_col = if rst_hov {
                        D2D1_COLOR_F {
                            a: tile_hover_c.a * sub_alpha,
                            ..tile_hover_c
                        }
                    } else {
                        D2D1_COLOR_F {
                            a: pill_bg_c.a * sub_alpha,
                            ..pill_bg_c
                        }
                    };
                    if let Ok(rb) = self.surface.get_or_create_brush(rst_col) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: reset_r,
                                radiusX: t.radii.control,
                                radiusY: t.radii.control,
                            },
                            &rb,
                        );
                    }
                    draw_specular_rim(&self.surface, reset_r, 10.0, t, a * sub_alpha * 0.8);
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

                    for row in &c_rows {
                        let rr = row.row_rect;
                        let is_add = matches!(row.kind, CcCustomizeRowKind::AddApp);
                        let row_hov = match row.kind {
                            CcCustomizeRowKind::Tile { idx, .. } => {
                                self.hovered_target == Some(CcHitTarget::CustomizeToggleTile(idx))
                            }
                            CcCustomizeRowKind::AddApp => {
                                self.hovered_target == Some(CcHitTarget::AddCustomApp)
                            }
                            CcCustomizeRowKind::CustomApp { app_idx, .. } => {
                                self.hovered_target
                                    == Some(CcHitTarget::CustomizeRemoveApp(app_idx))
                            }
                        };
                        let bg_col = if is_add {
                            D2D1_COLOR_F {
                                a: if row_hov { 0.34 } else { 0.22 } * a * sub_alpha,
                                ..accent_c
                            }
                        } else if row_hov {
                            D2D1_COLOR_F {
                                a: tile_hover_c.a * sub_alpha,
                                ..tile_hover_c
                            }
                        } else {
                            D2D1_COLOR_F {
                                a: tile_idle_c.a * sub_alpha,
                                ..tile_idle_c
                            }
                        };
                        if let Ok(rb) = self.surface.get_or_create_brush(bg_col) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: rr,
                                    radiusX: 7.0,
                                    radiusY: 7.0,
                                },
                                &rb,
                            );
                        }
                        match row.kind {
                            CcCustomizeRowKind::Tile {
                                idx,
                                visible,
                                toggle_rect,
                                up_rect,
                                down_rect,
                            } => {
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
                                            left: rr.left + 10.0,
                                            top: rr.top,
                                            right: toggle_rect.left - 4.0,
                                            bottom: rr.bottom,
                                        },
                                        &tb,
                                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                        DWRITE_MEASURING_MODE_NATURAL,
                                    );
                                }
                                // Inline pill switch aligned to toggle_rect
                                draw_pill_switch(
                                    D2D_RECT_F {
                                        left: toggle_rect.left,
                                        top: toggle_rect.top,
                                        right: toggle_rect.right + 26.0,
                                        bottom: toggle_rect.bottom,
                                    },
                                    visible,
                                    a * sub_alpha,
                                );
                                // Up / Down micro arrows
                                for (btn_r, target, is_up) in [
                                    (up_rect, CcHitTarget::CustomizeMoveTileUp(idx), true),
                                    (down_rect, CcHitTarget::CustomizeMoveTileDown(idx), false),
                                ] {
                                    let bhov = self.hovered_target == Some(target);
                                    if bhov {
                                        if let Ok(hb) =
                                            self.surface.get_or_create_brush(D2D1_COLOR_F {
                                                a: tile_hover_c.a * sub_alpha,
                                                ..tile_hover_c
                                            })
                                        {
                                            ctx.FillRoundedRectangle(
                                                &D2D1_ROUNDED_RECT {
                                                    rect: btn_r,
                                                    radiusX: 5.0,
                                                    radiusY: 5.0,
                                                },
                                                &hb,
                                            );
                                        }
                                    }
                                    let acx = (btn_r.left + btn_r.right) * 0.5;
                                    let acy = (btn_r.top + btn_r.bottom) * 0.5;
                                    if let Ok(ab) = self.surface.get_or_create_brush(if bhov {
                                        sub_text_c
                                    } else {
                                        sub_muted_c
                                    }) {
                                        let dy = if is_up { -2.2 } else { 2.2 };
                                        ctx.DrawLine(
                                            D2D_POINT_2F {
                                                x: acx - 3.5,
                                                y: acy - dy * 0.5,
                                            },
                                            D2D_POINT_2F {
                                                x: acx,
                                                y: acy + dy * 0.8,
                                            },
                                            &ab,
                                            1.3,
                                            None,
                                        );
                                        ctx.DrawLine(
                                            D2D_POINT_2F {
                                                x: acx,
                                                y: acy + dy * 0.8,
                                            },
                                            D2D_POINT_2F {
                                                x: acx + 3.5,
                                                y: acy - dy * 0.5,
                                            },
                                            &ab,
                                            1.3,
                                            None,
                                        );
                                    }
                                }
                            }
                            CcCustomizeRowKind::AddApp => {
                                let txt = format!("+ {}", row.label);
                                let lw: Vec<u16> = txt.encode_utf16().collect();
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
                            CcCustomizeRowKind::CustomApp {
                                app_idx,
                                remove_rect,
                            } => {
                                let mut text_left = rr.left + 10.0;
                                if let Some(Some(bmp)) = self.custom_app_icons.get(app_idx) {
                                    let ir = D2D_RECT_F {
                                        left: rr.left + 7.0,
                                        top: (rr.top + rr.bottom) * 0.5 - 9.0,
                                        right: rr.left + 25.0,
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

                    // Minimal scrollbar indicator when list scrolls
                    if total_items > vis_items && vis_items > 0 {
                        let track_top = layout.panel_top + 46.0;
                        let track_bot = layout.body_card_rect.bottom - 10.0;
                        let track_h = (track_bot - track_top).max(20.0);
                        let frac = vis_items as f32 / total_items as f32;
                        let thumb_h = (track_h * frac).max(20.0);
                        let max_scroll = total_items.saturating_sub(vis_items).max(1) as f32;
                        let prog = (self.customize_scroll as f32 / max_scroll).clamp(0.0, 1.0);
                        let ty = track_top + (track_h - thumb_h) * prog;
                        if let Ok(sb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                            a: muted_c.a * 0.65 * sub_alpha,
                            ..muted_c
                        }) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: self.width - SECTION_INSET - 5.0,
                                        top: ty,
                                        right: self.width - SECTION_INSET - 2.0,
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
                    let (back_r, rows, _) =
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
                            a: tile_idle_c.a * sub_alpha,
                            ..tile_idle_c
                        }
                    };
                    if let Ok(bb) = self.surface.get_or_create_brush(back_col) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: back_r,
                                radiusX: t.radii.sm,
                                radiusY: t.radii.sm,
                            },
                            &bb,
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
                    if let Ok(tb) = self.surface.get_or_create_brush(sub_text_c) {
                        ctx.DrawText(
                            &title_w,
                            &font_title,
                            &D2D_RECT_F {
                                left: back_r.right + 10.0,
                                top: back_r.top,
                                right: if active_subview == CcView::NightLight {
                                    self.width - OUTER_PAD - 48.0
                                } else {
                                    self.width - OUTER_PAD
                                },
                                bottom: back_r.bottom,
                            },
                            &tb,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }

                    if active_subview == CcView::NightLight {
                        for &(ht, rr) in &rows {
                            let hov = self.hovered_target == Some(ht);
                            match ht {
                                CcHitTarget::NlToggle => {
                                    let sw_rr = D2D_RECT_F {
                                        left: rr.left,
                                        top: rr.top,
                                        right: rr.right + 26.0,
                                        bottom: rr.bottom,
                                    };
                                    draw_pill_switch(
                                        sw_rr,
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
                                    let crw: Vec<u16> = cap_right.encode_utf16().collect();
                                    if let Ok(mb) = self.surface.get_or_create_brush(sub_muted_c) {
                                        ctx.DrawText(
                                            &clw,
                                            &font_sub,
                                            &D2D_RECT_F {
                                                left: rr.left + 2.0,
                                                top: rr.top - 19.0,
                                                right: rr.left + 150.0,
                                                bottom: rr.top - 2.0,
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
                                    if let Ok(tb) = self.surface.get_or_create_brush(val_col) {
                                        ctx.DrawText(
                                            &crw,
                                            &font_sub_trailing,
                                            &D2D_RECT_F {
                                                left: rr.left + 140.0,
                                                top: rr.top - 19.0,
                                                right: rr.right - 2.0,
                                                bottom: rr.top - 2.0,
                                            },
                                            &tb,
                                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                            DWRITE_MEASURING_MODE_NATURAL,
                                        );
                                    }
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
                                            a: accent_c.a * sub_alpha,
                                            ..accent_c
                                        }
                                    } else if hov {
                                        D2D1_COLOR_F {
                                            a: tile_hover_c.a * sub_alpha,
                                            ..tile_hover_c
                                        }
                                    } else {
                                        D2D1_COLOR_F {
                                            a: tile_idle_c.a * sub_alpha,
                                            ..tile_idle_c
                                        }
                                    };
                                    if let Ok(pb) = self.surface.get_or_create_brush(pill_col) {
                                        ctx.FillRoundedRectangle(
                                            &D2D1_ROUNDED_RECT {
                                                rect: rr,
                                                radiusX: 7.0,
                                                radiusY: 7.0,
                                            },
                                            &pb,
                                        );
                                    }
                                    let txt_col = if selected {
                                        D2D1_COLOR_F {
                                            a: on_accent_c.a * sub_alpha,
                                            ..on_accent_c
                                        }
                                    } else {
                                        sub_text_c
                                    };
                                    let lw: Vec<u16> = lbl.encode_utf16().collect();
                                    if let Ok(tb) = self.surface.get_or_create_brush(txt_col) {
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
                                CcHitTarget::NlOpenWindowsSettings => {
                                    if hov {
                                        let row_col = D2D1_COLOR_F {
                                            a: tile_hover_c.a * sub_alpha,
                                            ..tile_hover_c
                                        };
                                        if let Ok(rb) = self.surface.get_or_create_brush(row_col) {
                                            ctx.FillRoundedRectangle(
                                                &D2D1_ROUNDED_RECT {
                                                    rect: rr,
                                                    radiusX: 7.0,
                                                    radiusY: 7.0,
                                                },
                                                &rb,
                                            );
                                        }
                                    }
                                    let lbl = self.lang.t("cc.win_settings");
                                    let lw: Vec<u16> = lbl.encode_utf16().collect();
                                    if let Ok(tb) = self.surface.get_or_create_brush(sub_muted_c) {
                                        ctx.DrawText(
                                            &lw,
                                            &font_sub,
                                            &D2D_RECT_F {
                                                left: rr.left + 4.0,
                                                top: rr.top,
                                                right: rr.right - 22.0,
                                                bottom: rr.bottom,
                                            },
                                            &tb,
                                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                            DWRITE_MEASURING_MODE_NATURAL,
                                        );
                                    }
                                    let _ = draw_vec_chevron_right(
                                        &self.surface,
                                        rr.right - 10.0,
                                        (rr.top + rr.bottom) * 0.5,
                                        9.0,
                                        sub_muted_c,
                                    );
                                }
                                _ => {}
                            }
                        }
                    } else {
                        for &(ht, rr) in &rows {
                            let hov = self.hovered_target == Some(ht);
                            let row_col = if hov {
                                D2D1_COLOR_F {
                                    a: tile_hover_c.a * sub_alpha,
                                    ..tile_hover_c
                                }
                            } else {
                                D2D1_COLOR_F {
                                    a: tile_idle_c.a * sub_alpha,
                                    ..tile_idle_c
                                }
                            };
                            if let Ok(rb) = self.surface.get_or_create_brush(row_col) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: rr,
                                        radiusX: 7.0,
                                        radiusY: 7.0,
                                    },
                                    &rb,
                                );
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
                                CcHitTarget::A11yAllSettings => self.lang.t("cc.a11y_all_settings"),
                                CcHitTarget::StudioMicMute => self.lang.t("cc.studio_mic_active"),
                                CcHitTarget::StudioOpenCamera => {
                                    self.lang.t("cc.studio_open_camera")
                                }
                                _ => self.lang.t("cc.studio_settings"),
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
                                        left: rr.left + 12.0,
                                        top: rr.top,
                                        right: rr.right
                                            - if toggle_state.is_some() { 68.0 } else { 28.0 },
                                        bottom: rr.bottom,
                                    },
                                    &tb,
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                    DWRITE_MEASURING_MODE_NATURAL,
                                );
                            }
                            if let Some(on) = toggle_state {
                                draw_pill_switch(rr, on, a * sub_alpha);
                            }
                            let _ = draw_vec_chevron_right(
                                &self.surface,
                                rr.right - 14.0,
                                (rr.top + rr.bottom) * 0.5,
                                9.5,
                                sub_muted_c,
                            );
                        }
                    }
                    ctx.SetTransform(&Matrix3x2::identity());
                }
            }

            ctx.PopAxisAlignedClip();

            // 3. Brightness & Volume Sliders Liquid-Glass Card
            draw_liquid_glass_card(
                &self.surface,
                layout.sliders_card_rect,
                t.radius_card,
                t,
                false,
                false,
                a,
            );

            // Brightness row (high-contrast WCAG AA disabled state when DDC is unavailable)
            let b_sr = layout.bright_slider_rect;
            let b_supported = matches!(self.snap.brightness_state, BrightnessState::Supported(_));
            let b_val = if b_supported { self.bright_disp } else { 0.5 };
            let sun_alpha = if b_supported { 0.94 * a } else { 0.56 * a };
            let _ = draw_vec_sun(
                &self.surface,
                OUTER_PAD + 14.0,
                (b_sr.top + b_sr.bottom) * 0.5,
                15.0,
                color_with_alpha(t.text, sun_alpha),
            );
            draw_glass_pill_slider_state(&self.surface, b_sr, b_val, b_supported, t, a);

            // Volume row
            let v_sr = layout.vol_slider_rect;
            let mute_hov = self.hovered_target == Some(CcHitTarget::MuteToggle);
            let mute_press = self.pressed_target == Some(CcHitTarget::MuteToggle) && mute_hov;
            let mute_r = scale_rect(layout.mute_btn_rect, mute_press);
            if mute_press || mute_hov || self.snap.muted {
                let mb_c = if self.snap.muted {
                    color_with_alpha(t.danger, (if mute_hov { 0.28 } else { 0.20 }) * a)
                } else if mute_press {
                    pressed_c
                } else {
                    tile_hover_c
                };
                if let Ok(mb_b) = self.surface.get_or_create_brush(mb_c) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: mute_r,
                            radiusX: 7.5,
                            radiusY: 7.5,
                        },
                        &mb_b,
                    );
                }
            }
            let _ = draw_vec_speaker(
                &self.surface,
                (mute_r.left + mute_r.right) * 0.5,
                (mute_r.top + mute_r.bottom) * 0.5,
                15.0,
                if self.snap.muted {
                    color_with_alpha(t.danger, a)
                } else {
                    text_c
                },
                self.snap.muted,
            );
            let vol_disp = self.vol_disp;
            draw_glass_pill_slider_state(&self.surface, v_sr, vol_disp, true, t, a);

            let mix_hov = self.hovered_target == Some(CcHitTarget::VolumeMixer);
            let mix_press = self.pressed_target == Some(CcHitTarget::VolumeMixer) && mix_hov;
            let mix_r = scale_rect(layout.vol_mixer_rect, mix_press);
            let mix_rr = D2D1_ROUNDED_RECT {
                rect: mix_r,
                radiusX: 8.0,
                radiusY: 8.0,
            };
            ctx.FillRoundedRectangle(
                &mix_rr,
                if mix_press {
                    &pressed_b
                } else if mix_hov {
                    &tile_hover_b
                } else {
                    &pill_bg_b
                },
            );
            ctx.DrawRoundedRectangle(&mix_rr, &pill_border_b, 0.8, None);
            let _ = draw_vec_mixer_sliders(
                &self.surface,
                mix_r.left + 12.0,
                (mix_r.top + mix_r.bottom) * 0.5,
                13.5,
                text_c,
            );
            let _ = draw_vec_chevron_right(
                &self.surface,
                mix_r.right - 6.5,
                (mix_r.top + mix_r.bottom) * 0.5,
                9.0,
                text_sec_c,
            );

            // 3b. Custom Quick-Launch Apps Liquid-Glass Card (macOS 27 circular/squircle launcher row)
            if let Some(apps_r) = layout.apps_card_rect {
                draw_liquid_glass_card(&self.surface, apps_r, t.radius_card, t, false, false, a);
                if layout.custom_app_rects.is_empty() {
                    if let Some(raw_ar) = layout.add_app_rect {
                        let hov = self.hovered_target == Some(CcHitTarget::AddCustomApp);
                        let press = self.pressed_target == Some(CcHitTarget::AddCustomApp) && hov;
                        let ar = scale_rect(raw_ar, press);
                        let ar_rr = D2D1_ROUNDED_RECT {
                            rect: ar,
                            radiusX: 10.0,
                            radiusY: 10.0,
                        };
                        if press || hov {
                            ctx.FillRoundedRectangle(
                                &ar_rr,
                                if press { &pressed_b } else { &tile_hover_b },
                            );
                        }
                        let txt = format!("+  {}", self.lang.t("cc.add_app_exe"));
                        let tw: Vec<u16> = txt.encode_utf16().collect();
                        ctx.DrawText(
                            &tw,
                            &font_label,
                            &ar,
                            if hov { &text_b } else { &text_sec_b },
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                } else {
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
                        ctx.FillRoundedRectangle(
                            &br_rr,
                            if press {
                                &pressed_b
                            } else if hov {
                                &tile_hover_b
                            } else {
                                &pill_bg_b
                            },
                        );
                        draw_specular_rim(&self.surface, br, br_rad, t, a * 0.85);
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
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: ar,
                                radiusX: ar_rad,
                                radiusY: ar_rad,
                            },
                            if press {
                                &pressed_b
                            } else if hov {
                                &tile_hover_b
                            } else {
                                &pill_bg_b
                            },
                        );
                        draw_specular_rim(&self.surface, ar, ar_rad, t, a * 0.8);
                        let cx = (ar.left + ar.right) * 0.5;
                        let cy = (ar.top + ar.bottom) * 0.5;
                        let pb = if hov { &text_b } else { &text_sec_b };
                        ctx.DrawLine(
                            D2D_POINT_2F { x: cx - 5.5, y: cy },
                            D2D_POINT_2F { x: cx + 5.5, y: cy },
                            pb,
                            1.6,
                            None,
                        );
                        ctx.DrawLine(
                            D2D_POINT_2F { x: cx, y: cy - 5.5 },
                            D2D_POINT_2F { x: cx, y: cy + 5.5 },
                            pb,
                            1.6,
                            None,
                        );
                    }
                }
            }

            // 4. Refined Status Footer Bar (battery capsule on left; compact "Edit Controls" pill + Power & Settings on right)
            let _ = &sep_b;
            let _ = &border_b;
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
                ctx.FillRoundedRectangle(
                    &br_rr,
                    if bat_press {
                        &pressed_b
                    } else if bat_hov {
                        &tile_hover_b
                    } else {
                        &pill_bg_b
                    },
                );
                draw_specular_rim(&self.surface, br, br_rad, t, a * 0.9);
                let cy = (br.top + br.bottom) * 0.5;
                let _ = draw_vec_battery_status(
                    &self.surface,
                    br.left + 8.0,
                    cy,
                    self.snap.battery_pct,
                    self.snap.battery_charging,
                    self.snap.energy_saver,
                    text_c,
                );
                let pct_txt = format!("{}%", self.snap.battery_pct);
                let pw: Vec<u16> = pct_txt.encode_utf16().collect();
                ctx.DrawText(
                    &pw,
                    &font_badge,
                    &D2D_RECT_F {
                        left: br.left + 32.0,
                        top: br.top,
                        right: br.right - 4.0,
                        bottom: br.bottom,
                    },
                    &text_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }

            // Compact right-aligned frosted "Edit Controls" / "Done" capsule
            let ed_hov = self.hovered_target == Some(CcHitTarget::EditControlsBtn);
            let ed_press = self.pressed_target == Some(CcHitTarget::EditControlsBtn) && ed_hov;
            let ed_active = self.view == CcView::Customize;
            let er = scale_rect(layout.edit_controls_rect, ed_press);
            let er_rad = (er.bottom - er.top) * 0.5;
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: er,
                    radiusX: er_rad,
                    radiusY: er_rad,
                },
                if ed_active {
                    &accent_b
                } else if ed_press {
                    &pressed_b
                } else if ed_hov {
                    &tile_hover_b
                } else {
                    &pill_bg_b
                },
            );
            draw_specular_rim(&self.surface, er, er_rad, t, a * 0.9);
            let ed_lbl = if ed_active {
                self.lang.t("common.done")
            } else {
                self.lang.t("cc.edit_controls")
            };
            let ed_w: Vec<u16> = ed_lbl.encode_utf16().collect();
            let ed_txt_b = if ed_active {
                self.surface.get_or_create_brush(on_accent_c).ok()
            } else {
                None
            };
            ctx.DrawText(
                &ed_w,
                &font_badge,
                &D2D_RECT_F {
                    left: er.left + 6.0,
                    top: er.top,
                    right: er.right - 6.0,
                    bottom: er.bottom,
                },
                ed_txt_b
                    .as_ref()
                    .unwrap_or(if ed_hov { &text_b } else { &text_sec_b }),
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );

            let pwr_hov = self.hovered_target == Some(CcHitTarget::PowerBtn);
            let pwr_press = self.pressed_target == Some(CcHitTarget::PowerBtn) && pwr_hov;
            let pr = scale_rect(layout.power_btn_rect, pwr_press);
            let pr_rad = (pr.bottom - pr.top) * 0.5;
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: pr,
                    radiusX: pr_rad,
                    radiusY: pr_rad,
                },
                if pwr_press {
                    &pressed_b
                } else if pwr_hov {
                    &tile_hover_b
                } else {
                    &pill_bg_b
                },
            );
            draw_specular_rim(&self.surface, pr, pr_rad, t, a * 0.9);
            let _ = draw_vec_power(
                &self.surface,
                (pr.left + pr.right) * 0.5,
                (pr.top + pr.bottom) * 0.5,
                14.0,
                if pwr_hov { text_c } else { text_sec_c },
            );

            let set_hov = self.hovered_target == Some(CcHitTarget::SettingsGear);
            let set_press = self.pressed_target == Some(CcHitTarget::SettingsGear) && set_hov;
            let sr = scale_rect(layout.settings_btn_rect, set_press);
            let sr_rad = (sr.bottom - sr.top) * 0.5;
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: sr,
                    radiusX: sr_rad,
                    radiusY: sr_rad,
                },
                if set_press {
                    &pressed_b
                } else if set_hov {
                    &tile_hover_b
                } else {
                    &pill_bg_b
                },
            );
            draw_specular_rim(&self.surface, sr, sr_rad, t, a * 0.9);
            let _ = draw_vec_gear(
                &self.surface,
                (sr.left + sr.right) * 0.5,
                (sr.top + sr.bottom) * 0.5,
                14.5,
                if set_hov { text_c } else { text_sec_c },
            );

            // Keyboard focus ring
            if self.kb_mode {
                if let Some(idx) = self.kb_focus_idx {
                    let rects = self.focusable_rects();
                    if let Some((_, kr)) = rects.get(idx) {
                        ctx.DrawRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: *kr,
                                radiusX: 8.5,
                                radiusY: 8.5,
                            },
                            &accent_b,
                            1.8,
                            None,
                        );
                    }
                }
            }

            // Crisp frosted hover tooltip above footer icon buttons
            let footer_tip = match self.hovered_target {
                Some(CcHitTarget::BatteryPill) => layout
                    .battery_pill_rect
                    .map(|r| (self.lang.t("mod.battery"), r)),
                Some(CcHitTarget::PowerBtn) => {
                    Some((self.lang.t("power.title"), layout.power_btn_rect))
                }
                Some(CcHitTarget::SettingsGear) => {
                    Some((self.lang.t("settings.title"), layout.settings_btn_rect))
                }
                _ => None,
            };
            if let Some((tip_txt, anchor_r)) = footer_tip {
                let tw = self
                    .surface
                    .measure_text_width(tip_txt, &font_badge)
                    .clamp(38.0, 160.0)
                    + 16.0;
                let th = 22.0;
                let acx = (anchor_r.left + anchor_r.right) * 0.5;
                let t_left = (acx - tw * 0.5).clamp(8.0, (self.width - tw - 8.0).max(8.0));
                let t_bot = anchor_r.top - 6.0;
                let tr = D2D_RECT_F {
                    left: t_left,
                    top: (t_bot - th).max(4.0),
                    right: t_left + tw,
                    bottom: t_bot,
                };
                if let Ok(tbg) = self
                    .surface
                    .get_or_create_brush(color_with_alpha(t.popover_bg, 0.96 * a))
                {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: tr,
                            radiusX: 7.0,
                            radiusY: 7.0,
                        },
                        &tbg,
                    );
                }
                draw_specular_rim(&self.surface, tr, 7.0, t, 0.85 * a);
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

            // Subtle VisionOS top luminous Fresnel sheen inside outer glass frame
            if t.effects.blur_enabled && !t.effects.high_contrast {
                let sheen_bot = (self.height * 0.28).clamp(18.0, 110.0);
                if let Ok(sb) = self.surface.get_or_create_vertical_gradient(
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: (if t.dark { 0.06 } else { 0.15 }) * a,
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
                            radiusX: (t.radius_window - 1.0).max(0.0),
                            radiusY: (t.radius_window - 1.0).max(0.0),
                        },
                        &sb,
                    );
                }
            }

            // Outer 1.0 DIP vertical-gradient specular glass rim
            draw_specular_rim(
                &self.surface,
                D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: self.width,
                    bottom: self.height,
                },
                t.radius_window,
                t,
                0.80 * a,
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
    match msg {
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
                CC_STATE.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.snap = snap;
                            st.rebuild_media_bitmaps();
                            st.sync_layout_size();
                            st.mark_animating();
                            st.render();
                        }
                    }
                });
            }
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
                        match st.drag_target {
                            CcDragTarget::Brightness => st.set_brightness_from_x(x),
                            CcDragTarget::Volume => st.set_volume_from_x(x),
                            CcDragTarget::NightLightStrength => {
                                st.set_night_light_strength_from_x(x, false)
                            }
                            CcDragTarget::None => {
                                let next = st.hit_test(x, y);
                                if next != st.hovered_target || st.kb_mode {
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
                            let rad_px = (st.tokens.radius_window * new_dpi / 96.0).round() as i32;
                            if let Some(ref bd) = st.backdrop {
                                bd.sync_pair_rounded(
                                    hwnd,
                                    HWND_TOPMOST,
                                    st.x_px,
                                    st.target_y_px,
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
                                    st.x_px,
                                    st.target_y_px,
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
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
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
                        let dir = if delta > 0 { 1.0 } else { -1.0 };
                        if st.view == CcView::Customize
                            && rect_contains(layout.body_card_rect, x, y)
                        {
                            let max_scroll = layout
                                .customize_total_items
                                .saturating_sub(layout.customize_visible_items);
                            let next = if delta > 0 {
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
                                .a11y_rows
                                .iter()
                                .find(|(t, _)| *t == CcHitTarget::NlStrengthSlider)
                            {
                                if rect_contains(nl_r, x, y) {
                                    let next =
                                        (st.snap.night_light_strength + dir * 0.05).clamp(0.0, 1.0);
                                    st.apply_night_light_strength(next, true);
                                    return;
                                }
                            }
                        }
                        if rect_contains(layout.bright_slider_rect, x, y) {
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
                        } else if rect_contains(layout.vol_slider_rect, x, y) {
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
                                let p_count = page_count_for_cfg(&st.cc_cfg);
                                if p_count > 1 {
                                    let next_p = if delta > 0 {
                                        st.page.saturating_sub(1)
                                    } else {
                                        (st.page + 1).min(p_count - 1)
                                    };
                                    if st.page != next_p {
                                        st.page = next_p;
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
            let shift_held = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
            let mut need_pick_app = false;
            CC_STATE.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if vk == VK_ESCAPE.0 || (vk == VK_BACK.0 && st.view != CcView::Main) {
                            if matches!(
                                st.view,
                                CcView::Accessibility
                                    | CcView::StudioEffects
                                    | CcView::NightLight
                                    | CcView::Customize
                            ) {
                                st.view = CcView::Main;
                                st.hovered_target = None;
                                st.view_spring.set_target(0.0);
                                st.sync_layout_size();
                                st.mark_animating();
                                st.render();
                            } else if vk == VK_ESCAPE.0 {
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
    let picked = pick_executable_path(hwnd);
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

        let mut open_spring = Spring::new(0.0, tokens.motion.open_spring);
        if tokens.motion.enabled {
            open_spring.set_target(1.0);
        } else {
            open_spring.snap(1.0);
        }
        let motion_enabled = tokens.motion.enabled;
        let open_spring_cfg = tokens.motion.open_spring;

        let w_px = (width_dip * dpi / 96.0).round() as i32;
        let margin_px = (8.0 * dpi / 96.0).round() as i32;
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

        let backdrop = GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled);
        let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, 320, dpi) else {
            if let Some(ref bd) = backdrop {
                bd.hide();
            }
            let _ = DestroyWindow(hwnd);
            return ControlCenterOutcome::default();
        };

        let mut normalized_cc_cfg = cc_cfg.clone();
        normalized_cc_cfg.validate_and_clamp();
        let initial_cc_cfg = normalized_cc_cfg.clone();
        let init_page = initial_page.min(page_count_for_cfg(&normalized_cc_cfg).saturating_sub(1));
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
            backdrop,
            surface,
            cached_fonts: RefCell::new(None),
            lang,
            theme_cfg: theme.clone(),
            tokens,
            prev_tokens,
            theme_morph: 1.0,
            theme_icon_spin: 0.0,
            initial_dark_mode,
            on_theme_live,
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
            pressed_target: None,
            kb_focus_idx: None,
            kb_mode: false,
            drag_target: CcDragTarget::None,
            open_spring,
            page_spring: Spring::new(init_page as f32, open_spring_cfg),
            view_spring: Spring::new(0.0, open_spring_cfg),
            height_spring: Spring::new(320.0, open_spring_cfg),
            tile_active_anim: [0.0; 12],
            bright_disp: init_bright,
            vol_disp: init_vol,
            nl_strength_disp: init_nl_strength,
            last_nl_write: Instant::now() - Duration::from_secs(1),
            initial_awake,
            closing: false,
            animating: motion_enabled,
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
        let slide_y0 = if motion_enabled {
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
        st.render();
        let rad_px = (st.tokens.radius_window * dpi / 96.0).round() as i32;
        CC_STATE.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register_transient(hwnd);

        spawn_async_refresh(hwnd.0 as isize);

        let _ = SetWindowTextW(hwnd, w!("GlassShell Control Center"));
        CC_STATE.with(|c| {
            if let Some(ref st_ref) = *c.borrow() {
                if let Some(ref bd) = st_ref.backdrop {
                    bd.sync_pair_rounded(
                        hwnd,
                        HWND_TOPMOST,
                        init_x,
                        init_y + slide_y0,
                        init_w,
                        init_h,
                        rad_px,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        true,
                    );
                } else {
                    let _ = SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        init_x,
                        init_y + slide_y0,
                        init_w,
                        init_h,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
        });
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);
        CC_STATE.with(|c| {
            if let Some(st) = c.borrow_mut().as_mut() {
                st.last_frame = Instant::now();
            }
        });

        let mut msg = MSG::default();
        let mut quit_received = false;
        loop {
            let (closed, animating) = CC_STATE.with(|c| {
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
                    let closed_now = CC_STATE.with(|c| {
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
                let still_anim = CC_STATE.with(|c| {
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
                    let closed_now = CC_STATE.with(|c| {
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

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(page1.tiles.len(), 6);
        assert!(no_media.battery_pill_rect.is_some());
        assert!(page1.battery_pill_rect.is_none());
        assert!(no_media.apps_card_rect.is_none());
        assert!(no_media.add_app_rect.is_none());
        assert!(a11y.a11y_back_rect.is_some());
        assert_eq!(a11y.a11y_rows.len(), 7);
        assert!(studio.a11y_back_rect.is_some());
        assert_eq!(studio.a11y_rows.len(), 3);
        assert!(custom.a11y_back_rect.is_some());
        assert!(custom.customize_reset_rect.is_some());
        assert!(!custom.customize_rows.is_empty());
        assert_eq!(page_tile_defs(0).len(), 6);
        assert_eq!(all_tile_defs(0).len(), 6);
        assert_eq!(all_tile_defs(1).len(), 6);
        assert!(no_media.vol_slider_rect.right < no_media.vol_mixer_rect.left);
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
        assert!(layout.apps_card_rect.is_some());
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
