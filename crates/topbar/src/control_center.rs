mod apps;
mod footer;
mod input;
mod layout;
mod media;
mod ops;
mod sliders;
mod subview;
mod tiles;
mod window;

use glass_core::{
    concentric_radius, ControlCenterConfig, Spring, SurfaceRole, ThemeConfig, UiLang, R_HERO,
};
use glass_gfx::ControlLight;
use glass_gfx::{
    brush_ink, clamp_popup_rect_in_work_area, color_with_alpha, dpi_from_wm_dpichanged,
    draw_glass_warmth_slider, draw_specular_rim, draw_symbol_text, draw_vec_accessibility,
    draw_vec_airplane, draw_vec_battery_status, draw_vec_bluetooth, draw_vec_camera_sparkles,
    draw_vec_chevron_left, draw_vec_chevron_right, draw_vec_coffee, draw_vec_display,
    draw_vec_drag_grip, draw_vec_ethernet, draw_vec_gear, draw_vec_hotspot, draw_vec_leaf,
    draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play, draw_vec_media_prev,
    draw_vec_mixer_sliders, draw_vec_moon, draw_vec_music_note, draw_vec_pencil, draw_vec_power,
    draw_vec_projection_mode, draw_vec_speaker, draw_vec_sun, draw_vec_theme, draw_vec_wifi,
    force_foreground_window, monitor_from_point, os_backdrop_tier, ActiveModalGuard, ControlAnims,
    DesignTokens, FontWeight, GfxSurface, GlassBackdropWindow, IconBitmap, OsBackdropTier,
    PopupAlignX, PopupAlignY, RoundedBlurBackdrop, TextAlign, HAIRLINE_DARK, HAIRLINE_LIGHT,
    SPLIT_DARK, SPLIT_LIGHT,
};
use glass_powertools::{
    emit_system_status_with_tone, get_ddc_brightness_state, register_brightness_probe_listener,
    set_ddc_brightness, BrightnessState, SemanticBadgeTone, StatusEventKind, StatusNoticePayload,
};
use glass_win_shell::{
    color_filters_switchable, control_media_session_async, crossed_slider_detent,
    extract_icon_from_path, focus_media_source_window, get_battery_details, get_cached_bt_devices,
    get_cached_network_state, get_master_mic_volume, get_master_volume, get_mobile_hotspot_state,
    get_network_summary_no_location, get_night_light_strength, is_awake_enabled, is_camera_in_use,
    is_color_filters_enabled, is_energy_saver_effective, is_focus_dnd_active,
    is_high_contrast_enabled, is_live_captions_running, is_magnifier_running, is_narrator_running,
    is_night_light_enabled, is_night_light_supported, is_osk_running, launch_app,
    list_bluetooth_devices, night_light_strength_to_kelvin, open_accessibility_settings,
    open_airplane_mode_settings, open_battery_saver_settings, open_camera_app,
    open_camera_settings, open_captions_settings, open_color_filters_settings, open_focus_assist,
    open_high_contrast_settings, open_hotspot_settings, open_narrator_settings, open_night_light,
    pick_executable_path, query_airplane_mode_effective, query_all_media_sessions_with_artwork,
    query_bluetooth_radio_state, set_airplane_mode_enabled, set_awake_enabled,
    set_bluetooth_radio_enabled, set_master_volume, set_mobile_hotspot_enabled,
    set_night_light_enabled, set_night_light_strength_live, set_wifi_radio_enabled,
    toggle_color_filters, toggle_energy_saver_detailed, toggle_high_contrast, toggle_live_captions,
    toggle_magnifier, toggle_master_mic_mute, toggle_master_mute, toggle_narrator, toggle_osk,
    trigger_haptic, BtConnectionState, BtDeviceInfo, EnergySaverToggleOutcome, HapticCue,
    MediaControlCmd, MediaSessionItem,
};
use layout::{
    all_tile_defs, build_tiles_for_page, compute_layout_for_hw, customize_subview_layout,
    page_count_for_hw, subview_rows_for, CcCustomizeRowKind, CcLayout,
};
#[cfg(test)]
use layout::{
    compute_layout_for, page_count_for_cfg, page_tile_defs, page_tile_defs_for_hw,
    visible_tile_ids_for_hw,
};
use ops::{
    collect_cc_snapshot_fast, spawn_async_refresh, submit_cc_op, submit_night_light_strength, CcOp,
    CcOpKey, CC_CACHED_SNAP, CC_PENDING_ES_OUTCOME, CC_PENDING_SNAP,
};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
pub use window::{open_details, show_control_center_with_config};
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
    RegisterClassExW, SetCursor, SetTimer, SetWindowPos, SetWindowTextW, HMENU, HTCLIENT,
    HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, WA_INACTIVE,
    WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONUP, WM_SETCURSOR,
    WM_TIMER, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WM_APP_CC_ASYNC_READY: u32 = WM_APP + 88;
/// While the panel is open, looks whether Windows itself switched Night light.
const TIMER_NIGHT_LIGHT_ID: usize = 1;
const NIGHT_LIGHT_POLL_MS: u32 = 750;
/// Our own change of Night light wins over what is read back for this long.
const NIGHT_LIGHT_KEEP: Duration = Duration::from_millis(1800);
const WM_APP_CC_BRIGHTNESS_READY: u32 = WM_APP + 92;
const CC_WIDTH_DIP: f32 = 368.0;
/// How far a subpage slides in, as a share of the width of the panel.
const SUBPAGE_SLIDE_SHARE: f32 = 0.35;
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
    // Direct2D objects must go before COM does.
    crate::notch_island::clear_stroke_cache();
    if let Ok(mut g) = CC_CACHED_SNAP.lock() {
        *g = None;
    }
    if let Ok(mut g) = CC_PENDING_SNAP.lock() {
        *g = None;
    }
}

/// The first connected device on the Bluetooth tile, `+N` standing for the others.
fn bt_tile_label(devices: Vec<BtDeviceInfo>) -> Option<String> {
    let mut connected = devices
        .into_iter()
        .filter(|d| d.state == BtConnectionState::Connected);
    let first = connected.next()?;
    let name = first.display_name();
    let mut label = match first.battery_pct {
        Some(pct) => format!("{name} · {pct}%"),
        None => name,
    };
    let others = connected.count();
    if others > 0 {
        label.push_str(&format!(" +{others}"));
    }
    Some(label)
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
    if let Ok(b) = surface.get_or_create_brush(color_with_alpha(base, alpha)) {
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

/// Colours, brushes, fonts and helpers of one frame, shared by the parts of the panel.
#[derive(Clone, Copy)]
struct CcPaint<'a> {
    ctx: &'a windows::Win32::Graphics::Direct2D::ID2D1DeviceContext,
    t: &'a DesignTokens,
    a: f32,
    rtl: bool,
    txt_scale: f32,
    shell_rad: f32,
    tile_hover_c: D2D1_COLOR_F,
    text_c: D2D1_COLOR_F,
    muted_c: D2D1_COLOR_F,
    accent_c: D2D1_COLOR_F,
    on_accent_c: D2D1_COLOR_F,
    text_sec_c: D2D1_COLOR_F,
    pressed_c: D2D1_COLOR_F,
    inactive_tile_fill: D2D1_COLOR_F,
    inactive_tile_border: D2D1_COLOR_F,
    split_div_inactive: D2D1_COLOR_F,
    circle_btn_fill: D2D1_COLOR_F,
    circle_btn_border: D2D1_COLOR_F,
    tile_hover_b: &'a windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    pressed_b: &'a windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    text_b: &'a windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    text_sec_b: &'a windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
    font_title: &'a windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    font_sub: &'a windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    font_label: &'a windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    font_badge: &'a windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    lerp_c: &'a dyn Fn(D2D1_COLOR_F, D2D1_COLOR_F, f32) -> D2D1_COLOR_F,
    scale_rect: &'a dyn Fn(D2D_RECT_F, bool) -> D2D_RECT_F,
    draw_pill_switch: &'a dyn Fn(&str, D2D_RECT_F, bool, f32),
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
    last_nl_write: Option<Instant>,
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
            // A page inside the panel is read, so it is never clearer than the floor.
            let panel = |c: D2D1_COLOR_F| D2D1_COLOR_F {
                a: c.a.max(subview_floor) * a,
                ..c
            };
            let (top_c, bot_c) = (panel(t.surface_elevated), panel(t.surface_glass));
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
                ControlLight {
                    hover: 0.0,
                    pressed,
                }
                .rect(r, t)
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
                color_with_alpha(SPLIT_DARK, a)
            } else {
                color_with_alpha(SPLIT_LIGHT, a)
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

            let paint = CcPaint {
                ctx,
                t,
                a,
                rtl,
                txt_scale,
                shell_rad,
                tile_hover_c,
                text_c,
                muted_c,
                accent_c,
                on_accent_c,
                text_sec_c,
                pressed_c,
                inactive_tile_fill,
                inactive_tile_border,
                split_div_inactive,
                circle_btn_fill,
                circle_btn_border,
                tile_hover_b: &tile_hover_b,
                pressed_b: &pressed_b,
                text_b: &text_b,
                text_sec_b: &text_sec_b,
                font_title: &font_title,
                font_sub: &font_sub,
                font_label: &font_label,
                font_badge: &font_badge,
                lerp_c: &lerp_c,
                scale_rect: &scale_rect,
                draw_pill_switch: &draw_pill_switch,
            };

            self.render_media(layout, &paint);

            // 2. MIDDLE SECTION: Borderless 3x2 Tiles OR Variant 1 Focused Subpage directly on single shell!
            let clip_top = layout.panel_top;
            let clip_bot = layout.sliders_divider_y.unwrap_or(layout.footer_divider_y);
            let middle = D2D_RECT_F {
                left: 0.0,
                top: clip_top,
                right: self.width,
                bottom: clip_bot.max(clip_top + 1.0),
            };

            let view_t = self.view_spring.value.clamp(0.0, 1.0);
            let page_t = self.page_spring.value.clamp(-0.15, 1.15);
            let main_alpha = (1.0 - view_t * 1.15).clamp(0.0, 1.0);
            let sub_alpha = ((view_t - 0.1) * 1.12).clamp(0.0, 1.0);
            let hw = self.hw_flags();

            // The tiles stand still while a subpage slides, so each blurs by its own speed.
            self.render_tiles(layout, &paint, main_alpha, page_t, hw, &middle);

            let blur = self.surface.push_motion_blur(
                -self.view_spring.velocity * self.width * SUBPAGE_SLIDE_SHARE,
                0.0,
            );
            ctx.PushAxisAlignedClip(&middle, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            self.render_subview(layout, &paint, sub_alpha, hw, view_t);
            ctx.PopAxisAlignedClip();
            drop(blur);

            self.render_sliders(layout, &paint);

            self.render_apps(layout, &paint);

            self.render_footer(layout, &paint);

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
