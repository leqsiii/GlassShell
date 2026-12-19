use crate::control_center::{show_control_center_with_config, ControlCenterAction};
use crate::edit_tray_logic::{
    classify_tray_drop_promoted, compute_edit_zone_rects, compute_neighbor_shift_targets,
    compute_tray_expand_layout, exceeds_edit_drag_threshold, exceeds_tray_drag_threshold,
    resolve_edit_drop_target, rotate_point_deg, step_tray_expand_spring, EditDropTarget,
};
use crate::flyouts::{
    show_battery_flyout, show_battery_flyout_ex, show_bluetooth_flyout, show_bluetooth_flyout_ex,
    show_calendar_flyout, show_display_flyout, show_layout_flyout, show_media_flyout,
    show_microphone_flyout, show_projection_flyout_ex, show_sound_flyout, show_sound_flyout_ex,
    show_tray_flyout, show_wifi_flyout, show_wifi_flyout_ex, FlyoutOutcome,
};
use crate::media_banner::{
    destroy_media_banner, hide_media_banner, show_media_banner_themed, update_media_banner_state,
};
use crate::notch_island::{NotchActionResult, NotchIsland, NOTCH_MAX_EXT_DIP};
use crate::popover_manager::{PopoverId, PopoverManager, HOVER_INTENT_MS};
use crate::power_menu::show_power_menu;
use crate::tray_tooltip::{destroy_tray_tooltip, hide_tray_tooltip, show_tray_tooltip_themed};
use crate::weather_flyout::{draw_weather_glyph, show_weather_flyout};
use glass_core::{
    resolve_topbar_primary_index, topbar_uses_secondary_monitors, AppConfig, BatteryDisplayMode,
    ModuleVisibility, Spring, SpringConfig, ThemeConfig, TopBarConfig, TopBarModuleId,
    TopBarModulesConfig, TopBarZone, UiLang,
};
use glass_gfx::{
    active_modal_hwnd, apply_backdrop_ex, color_with_alpha, contrasting_text_on,
    defer_window_pos_pair, dismiss_active_modal, dpi_from_wm_dpichanged, draw_specular_rim,
    draw_vec_bluetooth_ex, draw_vec_bolt, draw_vec_coffee, draw_vec_control_center,
    draw_vec_display, draw_vec_ethernet, draw_vec_glass_emblem, draw_vec_media_next,
    draw_vec_media_pause, draw_vec_media_play, draw_vec_media_prev, draw_vec_mic,
    draw_vec_music_note, draw_vec_plug, draw_vec_search, draw_vec_speaker, draw_vec_wifi,
    paint_transparent_backdrop, show_glass_popover_themed_rtl, show_macos_confirm_dialog,
    was_recently_dismissed_outside, BackdropStyle, ConfirmDialogIcon, ConfirmDialogOptions,
    DesignTokens, FontWeight, GfxSurface, IconBitmap, PopoverAnchor, PopoverEntry, TextAlign,
};
use glass_powertools::{
    get_ddc_brightness, is_awake_enabled, set_ddc_brightness, show_hud_toast_themed,
};
use glass_win_shell::{
    audio_viz_levels, audio_viz_set_active, close_window, control_media_session_async,
    detect_os_lang, empty_recycle_bin, enumerate_monitors, extract_icon_from_path,
    focus_and_send_shortcut, force_toggle_show_desktop, get_battery_status_full,
    get_cached_bluetooth_on, get_cached_network_state, get_external_foreground_hwnd,
    get_foreground_app_name, get_foreground_exe_stem, get_keyboard_layout_code,
    get_master_mic_volume, get_master_volume, handle_end_session_window_msg,
    has_connected_bt_device_cached, hidden_tray_count, hide_window_to_tray,
    is_energy_saver_effective, is_light_color, is_monitor_fullscreen, list_audio_output_devices,
    list_recent_items, open_battery_settings, open_clipboard_history, open_emoji_picker,
    open_recent_item, open_snipping_tool, open_user_folder, parse_energy_saver_broadcast,
    restore_all_hidden_tray_windows, sample_window_top_color, set_bluetooth_radio_enabled,
    set_default_audio_output_device, set_master_mic_volume, set_master_volume,
    set_tray_maint_interval_ms, set_wifi_radio_enabled, snap_window_left, snap_window_right,
    toggle_master_mic_mute, toggle_master_mute, GlobalMenuItem, GlobalMenuService, LocalDateTime,
    MediaControlCmd, MediaSessionService, MediaTrackInfo, MicrophoneActivityService,
    MicrophoneUsageState, MonitorDescriptor, PowerSettingNotifyGuard, SystemTrayMirror,
    TopAppBarGuard, TrayAppIcon, TrayIconKey, TrayMouseEvent, WinXAction,
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_ROUNDED_RECT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_ESCAPE, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetWindowLongPtrW, IsZoomed,
    KillTimer, LoadCursorW, PostMessageW, RegisterClassExW, SetCursor, SetForegroundWindow,
    SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, ShowWindowAsync, CS_DBLCLKS,
    GWL_EXSTYLE, HMENU, HTCLIENT, HWND_TOPMOST, IDC_ARROW, IDC_HAND, MA_ACTIVATE, MA_NOACTIVATE,
    SWP_NOACTIVATE, SWP_NOREDRAW, SWP_SHOWWINDOW, SW_HIDE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE,
    WM_APP, WM_CAPTURECHANGED, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_ERASEBKGND,
    WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_PAINT, WM_POWERBROADCAST,
    WM_QUERYENDSESSION, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE, WM_TIMER,
    WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

const TIMER_TELEMETRY_ID: usize = 42;
const TIMER_ADAPTIVE_SETTLE_ID: usize = 43;
const TIMER_ADAPTIVE_SETTLE2_ID: usize = 44;
const TIMER_HOVER_SWITCH_ID: usize = 45;
const TIMER_NOTCH_REVERT_ID: usize = 46;
const TIMER_EQ_TICK_ID: usize = 47;
const EQ_TICK_INTERVAL_MS: u32 = 55;
const WM_APP_TOPBAR_ASYNC_UPDATE: u32 = WM_APP + 10;
const WM_APP_MEDIA_UPDATE: u32 = WM_APP + 11;
const WM_APP_DEFERRED_LCLICK: u32 = WM_APP + 12;
const WM_APP_DEFERRED_RCLICK: u32 = WM_APP + 13;
const WM_APP_MIC_UPDATE: u32 = WM_APP + 14;
const WM_APP_POPOVER_SWITCH: u32 = WM_APP + 15;
const WM_APP_SECONDARY_ACTION: u32 = WM_APP + 16;
const WM_APP_WEATHER_READY: u32 = WM_APP + 17;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
enum SecondaryZoneAction {
    Logo = 1,
    Clock = 2,
    ControlCenter = 3,
    Volume = 4,
    Wifi = 5,
    Battery = 6,
}

struct CachedSecondaryFonts {
    gfx_gen: u64,
    scale_q: u16,
    ts_q: u16,
    rtl: bool,
    bold: windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    reg: windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
}

struct CachedBarFonts {
    gfx_gen: u64,
    scale_q: u16,
    ts_q: u16,
    rtl: bool,
    bold: windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    reg: windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    menu_center: windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    clock_center: windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    badge: windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    media: windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
}

struct SecondaryTopBar {
    hmonitor: isize,
    monitor_rect: RECT,
    dpi: f32,
    width_px: i32,
    height_px: i32,
    bar_hwnd: HWND,
    backdrop_hwnd: HWND,
    surface: GfxSurface,
    cached_fonts: Option<CachedSecondaryFonts>,
    appbar_guard: Option<TopAppBarGuard>,
    is_fullscreen_hidden: bool,
    zones: Vec<(f32, f32, SecondaryZoneAction)>,
}

impl Drop for SecondaryTopBar {
    fn drop(&mut self) {
        self.appbar_guard = None;
        unsafe {
            if !self.bar_hwnd.0.is_null() {
                let _ = DestroyWindow(self.bar_hwnd);
            }
            if !self.backdrop_hwnd.0.is_null() {
                let _ = DestroyWindow(self.backdrop_hwnd);
            }
        }
    }
}

const SYS_ABOUT: usize = 3001;
const SYS_SETTINGS: usize = 3002;
const SYS_WIN_SETTINGS: usize = 3003;
const SYS_EXPORT: usize = 3004;
const SYS_IMPORT: usize = 3005;
const SYS_TASKMGR: usize = 3006;
const SYS_RESTART_APP: usize = 3011;
const SYS_QUIT: usize = 3012;
const SYS_RELOAD_UI: usize = 3013;
const SYS_RUN_DIALOG: usize = 3014;
const SYS_RECENT_ITEMS: usize = 3015;
const SYS_POWER_MENU: usize = 3018;
const SYS_SPOTLIGHT: usize = 3019;
const SYS_WIDGETS: usize = 3020;
const SYS_DISABLE_TOPBAR: usize = 3021;
const TOP_TOGGLE_CLOCK_POS: usize = 3101;
const TOP_TOGGLE_GLOBAL_MENU: usize = 3102;
const TOP_TOGGLE_TRAY: usize = 3103;
const TOP_TOGGLE_THEME: usize = 3104;
const TOP_TOGGLE_ADAPTIVE: usize = 3105;
const TOP_TOGGLE_ADAPTIVE_SOLID: usize = 3108;
const TOP_TOGGLE_MEDIA_BAR: usize = 3106;
const TOP_TOGGLE_DESKTOP_STRIP: usize = 3107;
const TOP_OPEN_TRAY_OVERFLOW: usize = 3109;
const TOP_EDIT_MODULES: usize = 3110;
const TOP_CUSTOMIZE_TOPBAR: usize = 3111;
const EDIT_SHELF_HEIGHT_DIP: f32 = 44.0;
const TRAY_EXPAND_SPRING_CFG: SpringConfig = SpringConfig {
    stiffness: 280.0,
    damping: 32.0,
    mass: 1.0,
    epsilon: 0.002,
};
const EDIT_SHIFT_SPRING_CFG: SpringConfig = SpringConfig {
    stiffness: 340.0,
    damping: 34.0,
    mass: 1.0,
    epsilon: 0.05,
};

/// RAII guard for Direct2D `PushAxisAlignedClip` / `PopAxisAlignedClip` so early returns
/// or unwinds can never leave a clip unbalanced.
struct ClipRectGuard<'a> {
    ctx: &'a ID2D1DeviceContext,
}

impl<'a> ClipRectGuard<'a> {
    unsafe fn push(ctx: &'a ID2D1DeviceContext, rect: D2D_RECT_F) -> Self {
        ctx.PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        Self { ctx }
    }
}

impl Drop for ClipRectGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            self.ctx.PopAxisAlignedClip();
        }
    }
}
const APP_MINIMIZE: usize = 3201;
const APP_MAXIMIZE: usize = 3202;
const APP_HIDE_TRAY: usize = 3203;
const APP_EMPTY_TRASH: usize = 3204;
const APP_CLOSE: usize = 3205;

#[derive(Debug, Clone)]
pub enum TopBarAction {
    OpenAbout,
    OpenSettings,
    OpenTopBarSettings,
    OpenBatterySettings,
    OpenSpotlight,
    OpenWidgetGallery,
    ToggleTheme,
    ExportBackup,
    ImportBackup,
    RestartApp,
    ConfigChanged(AppConfig),
    WindowsChanged,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetMenuCmd {
    // Browsers (Edge / Chrome / Brave / Firefox / Opera / Vivaldi / Arc)
    BrowserFile,
    BrowserEdit,
    BrowserView,
    BrowserHistory,
    BrowserBookmarks,
    BrowserDownloads,
    BrowserWindow,
    // IDEs (Antigravity / VS Code / Cursor / Zed)
    CodeFile,
    CodeEdit,
    CodeSelection,
    CodeView,
    CodeGo,
    CodeTerminal,
    CodeWindow,
    // Messengers (Telegram / Discord / Slack / Teams)
    ChatMain,
    ChatView,
    // Terminals (Windows Terminal / PowerShell / cmd)
    TermShell,
    TermEdit,
    TermView,
    // Explorer / Finder / Desktop
    ExplorerFile,
    ExplorerEdit,
    ExplorerView,
    ExplorerGo,
    ExplorerWindow,
    // Media players
    MediaPlayback,
    MediaPrev,
    MediaNext,
    // Useful system/workspace fallback for any unadapted app
    FallbackExplorer,
    FallbackTools,
    FallbackWindow,
    // Generic fallback
    GenericFile,
    GenericEdit,
    GenericWindow,
}

/// Returns `true` for apps that have dedicated, verified macOS-style TopBar menus (`app_preset_menus`),
/// avoiding flaky UIA `MenuBar` scraping on Electron/Chromium/Explorer windows.
pub fn has_curated_preset_menus(exe_stem: &str) -> bool {
    if glass_win_shell::is_dedicated_media_player_stem(exe_stem) {
        return true;
    }
    matches!(
        exe_stem,
        "msedge"
            | "chrome"
            | "chromium"
            | "brave"
            | "firefox"
            | "floorp"
            | "opera"
            | "opera_gx"
            | "vivaldi"
            | "arc"
            | "browser"
            | "yandex"
            | "zen"
            | "waterfox"
            | "librewolf"
            | "thorium"
            | "code"
            | "cursor"
            | "antigravity"
            | "windsurf"
            | "zed"
            | "idea64"
            | "pycharm64"
            | "webstorm64"
            | "clion64"
            | "rider64"
            | "rustrover64"
            | "sublime_text"
            | "notepad++"
            | "telegram"
            | "ayugram"
            | "unigram"
            | "discord"
            | "vesktop"
            | "slack"
            | "teams"
            | "ms-teams"
            | "viber"
            | "whatsapp"
            | "windowsterminal"
            | "wt"
            | "powershell"
            | "pwsh"
            | "cmd"
            | "wezterm-gui"
            | "alacritty"
            | "mintty"
            | "explorer"
            | "desktop"
            | ""
    )
}

/// Generates authentic macOS-style TopBar dropdown menus adapted to the foreground app
/// (Browsers with Downloads, IDEs, Messengers, Terminals, Explorer/Finder, Media players,
/// plus useful Explorer/Tools/Window fallback actions for any unadapted app).
pub fn app_preset_menus(exe_stem: &str, lang: UiLang) -> Vec<(&'static str, PresetMenuCmd)> {
    if glass_win_shell::is_dedicated_media_player_stem(exe_stem) {
        return vec![
            (lang.t("menu.controls"), PresetMenuCmd::MediaPlayback),
            (lang.t("menu.previous"), PresetMenuCmd::MediaPrev),
            (lang.t("menu.next"), PresetMenuCmd::MediaNext),
            (lang.t("menu.explorer"), PresetMenuCmd::FallbackExplorer),
            (lang.t("menu.window"), PresetMenuCmd::FallbackWindow),
        ];
    }
    match exe_stem {
        "msedge" | "chrome" | "chromium" | "brave" | "firefox" | "floorp" | "opera"
        | "opera_gx" | "vivaldi" | "arc" | "browser" | "yandex" | "zen" | "waterfox"
        | "librewolf" | "thorium" => vec![
            (lang.t("menu.file"), PresetMenuCmd::BrowserFile),
            (lang.t("menu.edit"), PresetMenuCmd::BrowserEdit),
            (lang.t("menu.view"), PresetMenuCmd::BrowserView),
            (lang.t("menu.history"), PresetMenuCmd::BrowserHistory),
            (lang.t("menu.bookmarks"), PresetMenuCmd::BrowserBookmarks),
            (lang.t("menu.downloads"), PresetMenuCmd::BrowserDownloads),
            (lang.t("menu.window"), PresetMenuCmd::BrowserWindow),
        ],
        "code" | "cursor" | "antigravity" | "windsurf" | "zed" | "idea64" | "pycharm64"
        | "webstorm64" | "clion64" | "rider64" | "rustrover64" | "sublime_text" | "notepad++" => {
            vec![
                (lang.t("menu.file"), PresetMenuCmd::CodeFile),
                (lang.t("menu.edit"), PresetMenuCmd::CodeEdit),
                (lang.t("menu.selection"), PresetMenuCmd::CodeSelection),
                (lang.t("menu.view"), PresetMenuCmd::CodeView),
                (lang.t("menu.go"), PresetMenuCmd::CodeGo),
                (lang.t("menu.terminal"), PresetMenuCmd::CodeTerminal),
                (lang.t("menu.window"), PresetMenuCmd::CodeWindow),
            ]
        }
        "telegram" | "ayugram" | "unigram" | "discord" | "vesktop" | "slack" | "teams"
        | "ms-teams" | "viber" | "whatsapp" => vec![
            (lang.t("menu.chat"), PresetMenuCmd::ChatMain),
            (lang.t("menu.edit"), PresetMenuCmd::GenericEdit),
            (lang.t("menu.view"), PresetMenuCmd::ChatView),
            (lang.t("menu.explorer"), PresetMenuCmd::FallbackExplorer),
            (lang.t("menu.window"), PresetMenuCmd::FallbackWindow),
        ],
        "windowsterminal" | "wt" | "powershell" | "pwsh" | "cmd" | "wezterm-gui" | "alacritty"
        | "mintty" => vec![
            (lang.t("menu.shell"), PresetMenuCmd::TermShell),
            (lang.t("menu.edit"), PresetMenuCmd::TermEdit),
            (lang.t("menu.view"), PresetMenuCmd::TermView),
            (lang.t("menu.explorer"), PresetMenuCmd::FallbackExplorer),
            (lang.t("menu.window"), PresetMenuCmd::FallbackWindow),
        ],
        "explorer" | "desktop" | "" => vec![
            (lang.t("menu.file"), PresetMenuCmd::ExplorerFile),
            (lang.t("menu.edit"), PresetMenuCmd::ExplorerEdit),
            (lang.t("menu.view"), PresetMenuCmd::ExplorerView),
            (lang.t("menu.go"), PresetMenuCmd::ExplorerGo),
            (lang.t("menu.window"), PresetMenuCmd::ExplorerWindow),
        ],
        _ => vec![
            (lang.t("menu.explorer"), PresetMenuCmd::FallbackExplorer),
            (lang.t("menu.tools"), PresetMenuCmd::FallbackTools),
            (lang.t("menu.window"), PresetMenuCmd::FallbackWindow),
        ],
    }
}

#[derive(Debug, Clone, PartialEq)]
struct TelemetrySnapshot {
    app_name: String,
    exe_stem: String,
    menu_hwnd: isize,
    menu_items: Vec<GlobalMenuItem>,
    tray_icons: Vec<TrayAppIcon>,
    hidden_tray_count: usize,
    clock_str: String,
    layout_code: String,
    battery: Option<(u8, bool, bool)>,
    volume_pct: i32,
    muted: bool,
    mic_muted: bool,
    bt_on: bool,
    bt_has_connected: bool,
    has_wifi_adapter: bool,
    wifi_on: bool,
    ethernet_connected: bool,
    mic_usage: MicrophoneUsageState,
    keep_awake: bool,
    adaptive_rgb: Option<(u8, u8, u8)>,
    media: Option<MediaTrackInfo>,
}

pub fn should_sample_adaptive_topbar(exe_stem: &str) -> bool {
    !matches!(exe_stem, "desktop" | "")
}

impl TelemetrySnapshot {
    fn capture(
        global_menu: &GlobalMenuService,
        tray_mirror: &SystemTrayMirror,
        media_svc: &MediaSessionService,
        mic_svc: &MicrophoneActivityService,
        awake_cfg: bool,
        tb_cfg: &TopBarConfig,
        lang: UiLang,
        adaptive_color: bool,
        height_px: i32,
        reuse_power_audio: Option<&TelemetrySnapshot>,
    ) -> Self {
        let now = LocalDateTime::now();
        let (
            volume_pct,
            muted,
            mic_muted,
            bt_on,
            bt_has_connected,
            has_wifi_adapter,
            wifi_on,
            ethernet_connected,
            battery,
        ) = if let Some(prev) = reuse_power_audio {
            (
                prev.volume_pct,
                prev.muted,
                prev.mic_muted,
                prev.bt_on,
                prev.bt_has_connected,
                prev.has_wifi_adapter,
                prev.wifi_on,
                prev.ethernet_connected,
                prev.battery,
            )
        } else {
            let (vol, m) = get_master_volume().unwrap_or((0.5, false));
            let mm = get_master_mic_volume()
                .map(|(_, muted)| muted)
                .unwrap_or(false);
            let bt = get_cached_bluetooth_on();
            let bt_conn = has_connected_bt_device_cached();
            let (has_wifi, won, _, eth_conn) = get_cached_network_state();
            (
                (vol * 100.0).round() as i32,
                m,
                mm,
                bt,
                bt_conn,
                has_wifi,
                won,
                eth_conn,
                get_battery_status_full(),
            )
        };
        let (menu_hwnd, menu_items) = global_menu.current_items();
        let tray_icons = tray_mirror.snapshot();
        let app_name = get_foreground_app_name();
        let exe_stem = get_foreground_exe_stem();
        let adaptive_rgb = if adaptive_color && should_sample_adaptive_topbar(&exe_stem) {
            sample_window_top_color(height_px)
        } else {
            None
        };
        Self {
            app_name,
            exe_stem,
            menu_hwnd,
            menu_items,
            tray_icons,
            hidden_tray_count: hidden_tray_count(),
            clock_str: now.format_topbar_configured(
                lang,
                tb_cfg.clock_24h,
                tb_cfg.clock_show_seconds,
                tb_cfg.clock_show_date,
            ),
            layout_code: get_keyboard_layout_code(),
            battery,
            volume_pct,
            muted,
            mic_muted,
            bt_on,
            bt_has_connected,
            has_wifi_adapter,
            wifi_on,
            ethernet_connected,
            mic_usage: mic_svc.current(),
            keep_awake: awake_cfg || is_awake_enabled(),
            adaptive_rgb,
            media: media_svc.current(),
        }
    }
}

struct HitZone {
    left: f32,
    right: f32,
    kind: HitZoneKind,
}

#[derive(Debug, Clone)]
enum HitZoneKind {
    SystemLogo,
    ActiveApp,
    GlobalMenu { hwnd: isize, index: usize },
    PresetMenu(PresetMenuCmd),
    MediaPopup,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    TrayOverflow,
    TrayIcon { key: TrayIconKey, tooltip: String },
    Microphone,
    KeepAwake,
    Bluetooth,
    Wifi,
    Display,
    Battery,
    Volume,
    KeyboardLayout,
    Search,
    ControlCenter,
    Clock,
    Weather,
    ShowDesktopCorner,
}

/// Exponential frame-rate-independent RGBA + text luminance smoother for buttery TopBar adaptation.
pub fn lerp_color_channel(cur: f32, target: f32, k: f32) -> (f32, bool) {
    let diff = target - cur;
    if diff.abs() <= 0.0025 {
        (target, false)
    } else {
        (cur + diff * k, true)
    }
}

fn blend_rgba(dark: [f32; 4], light: [f32; 4], t: f32) -> D2D1_COLOR_F {
    let t = t.clamp(0.0, 1.0);
    D2D1_COLOR_F {
        r: dark[0] + (light[0] - dark[0]) * t,
        g: dark[1] + (light[1] - dark[1]) * t,
        b: dark[2] + (light[2] - dark[2]) * t,
        a: dark[3] + (light[3] - dark[3]) * t,
    }
}

#[derive(Debug, Clone)]
struct TrayDragState {
    key: TrayIconKey,
    icon_revision: u64,
    start_x_px: i32,
    start_y_px: i32,
    cur_x_dip: f32,
    cur_y_dip: f32,
    active: bool,
    originally_promoted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EditHoverTarget {
    None,
    BarModule(TopBarModuleId),
    ShelfModule(TopBarModuleId),
    Done,
    Reset,
}

#[derive(Debug, Clone)]
struct EditModuleDrag {
    id: TopBarModuleId,
    from_shelf: bool,
    start_x_dip: f32,
    start_y_dip: f32,
    grab_offset_x: f32,
    capsule_w: f32,
    cur_x_dip: f32,
    cur_y_dip: f32,
    active: bool,
    drop_target: Option<EditDropTarget>,
}

struct TopBarState {
    bar_hwnd: HWND,
    backdrop_hwnd: HWND,
    surface: GfxSurface,
    cached_fonts: Option<CachedBarFonts>,
    secondary_bars: Vec<SecondaryTopBar>,
    config: AppConfig,
    modules_cfg: TopBarModulesConfig,
    lang: UiLang,
    appbar_guard: Option<TopAppBarGuard>,
    _power_notify: Option<PowerSettingNotifyGuard>,
    energy_saver_active: bool,
    global_menu: GlobalMenuService,
    tray_mirror: SystemTrayMirror,
    media_svc: MediaSessionService,
    mic_svc: MicrophoneActivityService,
    popover_mgr: PopoverManager,
    tray_icon_cache: HashMap<(TrayIconKey, u64), Option<IconBitmap>>,
    tray_drag: Option<TrayDragState>,
    tray_expanded: bool,
    tray_expand_spring: Spring,
    tray_arrow_center_x_dip: f32,
    // Interactive TopBar Visual Edit Mode
    edit_mode: bool,
    edit_zone_rects: [(TopBarZone, D2D_RECT_F); 3],
    edit_capsules: Vec<(TopBarModuleId, TopBarZone, D2D_RECT_F)>,
    edit_shelf_capsules: Vec<(TopBarModuleId, D2D_RECT_F)>,
    edit_done_rect: Option<D2D_RECT_F>,
    edit_reset_rect: Option<D2D_RECT_F>,
    edit_hover_target: EditHoverTarget,
    edit_drag: Option<EditModuleDrag>,
    edit_capsule_shifts: HashMap<TopBarModuleId, Spring>,
    callback: Box<dyn FnMut(TopBarAction)>,
    dpi: f32,
    monitor_hmonitor: isize,
    monitor_rect: RECT,
    screen_w_px: i32,
    width_dip: f32,
    height_dip: f32,
    pending_secondary_click: Option<(SecondaryZoneAction, i32, i32, i32)>,
    pending_deferred_lclick: Option<i32>,
    telemetry: TelemetrySnapshot,
    zones: Vec<HitZone>,
    tick_counter: u32,
    is_fullscreen_hidden: bool,
    bar_window_hidden: bool,
    backdrop_visible: bool,
    last_fg_hwnd: isize,
    tracking_mouse: bool,
    hover_desktop_corner: bool,
    hovered_zone_bounds: Option<(f32, f32)>,
    pressed_zone_bounds: Option<(f32, f32)>,
    pressed_origin_bounds: Option<(f32, f32)>,
    pressed_armed: bool,
    active_zone_rect: Option<(f32, f32)>,
    last_popup_zone_tag: Option<u8>,
    low_battery_warned: bool,
    // Smooth adaptive transition state (0% CPU when settled!)
    cur_bg: [f32; 4],
    target_bg: [f32; 4],
    cur_light_blend: f32,
    target_light_blend: f32,
    hover_left: Spring,
    hover_right: Spring,
    hover_alpha: Spring,
    slide_y: Spring,
    last_slide_px: i32,
    animating: bool,
    last_frame: Instant,
    // Seamless TopBar-integrated Glass Island (MacBook-style concave Notch)
    notch: NotchIsland,
    last_notch_win_h_px: i32,
    notch_consumed_down: bool,
    notch_inline_anchor_x_dip: f32,
    notch_center_left_dip: f32,
    notch_center_right_dip: f32,
    last_audio_viz_on: bool,
    last_drawn_eq: [f32; 4],
    eq_phase: f32,
}

/// Computes exact symmetric width for the expanded hidden-tray pill container so left and right
/// margins around the icons always match `pad`.
pub(crate) fn compute_tray_overflow_width_dip(
    count: usize,
    icon_sz: f32,
    gap: f32,
    pad: f32,
) -> f32 {
    if count == 0 {
        0.0
    } else {
        count as f32 * icon_sz + (count - 1) as f32 * gap + pad * 2.0
    }
}

/// Draws a crisp 4-bar equalizer strip (`bar_w = 2.0*s`, `gap = 1.6*s`, total width `~12.8*s`).
#[allow(clippy::too_many_arguments)]
fn draw_topbar_eq_bars(
    surface: &GfxSurface,
    left_x: f32,
    cy: f32,
    max_h: f32,
    s: f32,
    levels: [f32; 4],
    real_capture: bool,
    playing: bool,
    eq_phase: f32,
    color: D2D1_COLOR_F,
) {
    let Ok(brush) = surface.get_or_create_brush(color) else {
        return;
    };
    let bar_w = 2.0 * s;
    let gap = 1.6 * s;
    let min_h = (max_h * 0.22).max(2.2 * s);
    let freqs = [1.0_f32, 1.45, 0.85, 1.25];
    let phases = [0.0_f32, 1.1, 2.3, 3.4];
    unsafe {
        for i in 0..4 {
            let amp = if !playing {
                0.0
            } else if real_capture {
                levels[i].clamp(0.0, 1.0)
            } else {
                ((eq_phase * freqs[i] + phases[i]).sin() * 0.5 + 0.5).clamp(0.12, 0.92)
            };
            let bh = (min_h + (max_h - min_h) * amp).clamp(min_h, max_h);
            let x = left_x + i as f32 * (bar_w + gap);
            let r = D2D_RECT_F {
                left: x,
                top: cy - bh * 0.5,
                right: x + bar_w,
                bottom: cy + bh * 0.5,
            };
            surface.d2d_ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: bar_w * 0.5,
                    radiusY: bar_w * 0.5,
                },
                &brush,
            );
        }
    }
}

static PENDING_NOTCH_ART: std::sync::Mutex<Option<(String, Option<(u32, u32, Vec<u8>)>)>> =
    std::sync::Mutex::new(None);
static NOTCH_ART_IN_FLIGHT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

thread_local! {
    static TOPBAR: RefCell<Option<TopBarState>> = const { RefCell::new(None) };
}

fn resolve_main_topbar_monitor(cfg: &TopBarConfig) -> MonitorDescriptor {
    let monitors = enumerate_monitors();
    if monitors.is_empty() {
        return MonitorDescriptor {
            hmonitor: 0,
            rect: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            work_rect: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            dpi: 96,
            is_primary: true,
        };
    }
    let idx = resolve_topbar_primary_index(cfg.monitor_mode, cfg.monitor_index, monitors.len());
    if matches!(
        cfg.monitor_mode,
        glass_core::TopBarMonitorMode::Primary | glass_core::TopBarMonitorMode::All
    ) {
        return monitors
            .iter()
            .copied()
            .find(|m| m.is_primary)
            .unwrap_or(monitors[0]);
    }
    monitors[idx.min(monitors.len() - 1)]
}

fn dip_to_px(dip: f32, dpi: f32) -> i32 {
    (dip * dpi / 96.0).round() as i32
}

impl TopBarState {
    fn ensure_tray_icons_loaded(&mut self) {
        let live_keys: std::collections::HashSet<(TrayIconKey, u64)> = self
            .telemetry
            .tray_icons
            .iter()
            .filter(|it| !it.is_hidden)
            .map(|it| (it.key, it.icon_revision))
            .collect();
        self.tray_icon_cache.retain(|k, _| live_keys.contains(k));
        for item in self.telemetry.tray_icons.iter().filter(|it| !it.is_hidden) {
            let ck = (item.key, item.icon_revision);
            if !self.tray_icon_cache.contains_key(&ck) {
                let bmp = item
                    .icon_rgba
                    .as_ref()
                    .and_then(|px| self.surface.create_icon_bitmap(px.0, px.1, &px.2).ok())
                    .or_else(|| {
                        extract_icon_from_path(&item.exe_path, 32).and_then(|(w, h, data)| {
                            self.surface.create_icon_bitmap(w, h, &data).ok()
                        })
                    });
                self.tray_icon_cache.insert(ck, bmp);
            }
        }
    }

    fn effective_bar_window_height_dip(&self) -> f32 {
        if self.edit_mode {
            self.height_dip + EDIT_SHELF_HEIGHT_DIP
        } else {
            self.height_dip
        }
    }

    fn enter_edit_mode(&mut self) {
        if !self.config.topbar.enabled {
            return;
        }
        dismiss_active_modal();
        hide_tray_tooltip();
        if self.edit_mode {
            unsafe {
                let _ = SetForegroundWindow(self.bar_hwnd);
                let _ = SetFocus(self.bar_hwnd);
            }
            self.render();
            return;
        }
        self.edit_mode = true;
        self.edit_drag = None;
        self.edit_hover_target = EditHoverTarget::None;
        self.edit_capsule_shifts.clear();
        self.hovered_zone_bounds = None;
        self.pressed_zone_bounds = None;
        self.active_zone_rect = None;
        if self.notch.is_open_or_pending() || self.notch.last_applied_rgn.is_some() {
            let bar_h_px = dip_to_px(self.height_dip, self.dpi).max(20);
            self.notch.snap_collapsed();
            self.notch
                .sync_window_rgn(self.bar_hwnd, self.screen_w_px, bar_h_px, self.dpi, false);
        }
        self.last_notch_win_h_px = 0;
        self.sync_audio_viz();

        let win_h_px = dip_to_px(self.effective_bar_window_height_dip(), self.dpi).max(20);
        let screen_w = self.screen_w_px.max(320);
        let y_px = dip_to_px(self.slide_y.value, self.dpi);
        let _ = self
            .surface
            .resize(screen_w as u32, win_h_px as u32, self.dpi);
        unsafe {
            let ex = GetWindowLongPtrW(self.bar_hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                self.bar_hwnd,
                GWL_EXSTYLE,
                ex & !(WS_EX_NOACTIVATE.0 as isize),
            );
            let _ = SetWindowPos(
                self.bar_hwnd,
                HWND_TOPMOST,
                self.monitor_rect.left,
                self.monitor_rect.top + y_px,
                screen_w,
                win_h_px,
                SWP_SHOWWINDOW,
            );
            let _ = SetForegroundWindow(self.bar_hwnd);
            let _ = SetFocus(self.bar_hwnd);
        }
        if self.backdrop_visible {
            self.resync_backdrop_rect();
        }
        self.render();
    }

    fn exit_edit_mode(&mut self) {
        if !self.edit_mode {
            return;
        }
        self.edit_mode = false;
        self.edit_drag = None;
        self.edit_hover_target = EditHoverTarget::None;
        self.edit_capsule_shifts.clear();
        self.edit_capsules.clear();
        self.edit_shelf_capsules.clear();
        self.edit_done_rect = None;
        self.edit_reset_rect = None;

        let bar_h_px = dip_to_px(self.height_dip, self.dpi).max(20);
        let screen_w = self.screen_w_px.max(320);
        let y_px = dip_to_px(self.slide_y.value, self.dpi);
        let _ = self
            .surface
            .resize(screen_w as u32, bar_h_px as u32, self.dpi);
        unsafe {
            let ex = GetWindowLongPtrW(self.bar_hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(
                self.bar_hwnd,
                GWL_EXSTYLE,
                ex | (WS_EX_NOACTIVATE.0 as isize),
            );
            let _ = SetWindowPos(
                self.bar_hwnd,
                HWND_TOPMOST,
                self.monitor_rect.left,
                self.monitor_rect.top + y_px,
                screen_w,
                bar_h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        if self.backdrop_visible {
            self.resync_backdrop_rect();
        }
        self.commit_edit_modules_live();
        self.render();
    }

    fn commit_edit_modules_live(&mut self) {
        self.config.topbar.clock_centered = self.modules_cfg.is_clock_centered();
        self.config.topbar.show_system_tray =
            self.modules_cfg.mode_of(TopBarModuleId::SystemTray) != ModuleVisibility::Hidden;
        self.config.media.show_in_topbar =
            self.modules_cfg.mode_of(TopBarModuleId::MediaPlayer) != ModuleVisibility::Hidden;
        let _ = self.modules_cfg.save_atomic();
        let _ = self.config.save();
        let cfg = self.config.clone();
        (self.callback)(TopBarAction::ConfigChanged(cfg));
    }

    fn reset_edit_modules(&mut self) {
        self.modules_cfg = TopBarModulesConfig::default_minimal();
        self.config.topbar.clock_centered = false;
        self.edit_capsule_shifts.clear();
        self.commit_edit_modules_live();
        self.render();
    }

    fn update_edit_neighbor_shifts(&mut self) {
        let motion = glass_gfx::global_motion();
        let targets: HashMap<TopBarModuleId, f32> = if let Some(ref drag) = self.edit_drag {
            if drag.active {
                if let Some(dtgt) = drag.drop_target {
                    compute_neighbor_shift_targets(
                        &self.edit_capsules,
                        drag.id,
                        dtgt,
                        drag.capsule_w.clamp(22.0, 46.0),
                    )
                } else {
                    HashMap::new()
                }
            } else {
                HashMap::new()
            }
        } else {
            HashMap::new()
        };

        let mut any_moving = false;
        for (id, _, _) in &self.edit_capsules {
            let tgt = targets.get(id).copied().unwrap_or(0.0);
            let sp = self
                .edit_capsule_shifts
                .entry(*id)
                .or_insert_with(|| Spring::new(0.0, EDIT_SHIFT_SPRING_CFG));
            sp.set_target(tgt);
            if !motion.enabled {
                sp.snap(tgt);
            } else if (sp.value - tgt).abs() > 0.08 || sp.velocity.abs() > 0.08 {
                any_moving = true;
            }
        }
        if any_moving {
            self.mark_animating();
        }
    }

    fn toggle_tray_expanded(&mut self) {
        let overflow_count = self
            .telemetry
            .tray_icons
            .iter()
            .filter(|it| !it.is_promoted && !it.is_hidden)
            .count();
        if overflow_count == 0 {
            self.tray_expanded = false;
            self.tray_expand_spring.snap(0.0);
            self.render();
            return;
        }
        self.tray_expanded = !self.tray_expanded;
        let motion = glass_gfx::global_motion();
        let target = if self.tray_expanded { 1.0 } else { 0.0 };
        self.tray_expand_spring.set_target(target);
        if !motion.enabled {
            self.tray_expand_spring.snap(target);
            self.render();
        } else {
            self.mark_animating();
        }
    }

    fn effective_blur_enabled(&self) -> bool {
        self.config.effective_blur(self.energy_saver_active)
    }

    fn effective_theme(&self) -> ThemeConfig {
        let mut t = self.config.theme.clone();
        t.blur_enabled = self.effective_blur_enabled();
        t
    }

    fn sync_notch_deadline_timer(&self) {
        unsafe {
            if let Some(ms) = self.notch.next_deadline_ms() {
                let _ = SetTimer(self.bar_hwnd, TIMER_NOTCH_REVERT_ID, ms, None);
            } else {
                let _ = KillTimer(self.bar_hwnd, TIMER_NOTCH_REVERT_ID);
            }
        }
    }

    fn refresh_energy_saver_state(&mut self, override_state: Option<bool>) -> bool {
        let next = if !self.config.battery.reduce_effects_on_battery_saver {
            false
        } else {
            match override_state {
                Some(true) => true,
                Some(false) | None => is_energy_saver_effective(),
            }
        };
        let old_blur = self.effective_blur_enabled();
        let changed = next != self.energy_saver_active;
        self.energy_saver_active = next;
        let new_blur = self.effective_blur_enabled();
        if new_blur != old_blur {
            apply_backdrop_ex(
                self.backdrop_hwnd,
                if new_blur {
                    BackdropStyle::Acrylic
                } else {
                    BackdropStyle::None
                },
                self.config.theme.dark_mode,
                false,
            );
            self.sync_backdrop_visibility();
            self.sync_secondary_monitors(false);
            self.update_palette_targets(false);
            self.render();
        }
        changed
    }

    fn mark_animating(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
        }
        self.animating = true;
    }

    fn compute_target_palette(&self) -> ([f32; 4], f32) {
        let blur_on = self.effective_blur_enabled();
        let glass_alpha = if blur_on {
            (self.config.theme.glass_opacity * 0.44).clamp(0.08, 0.68)
        } else {
            self.config.theme.glass_opacity.clamp(0.18, 0.94)
        };
        if let Some((r, g, b)) = self.telemetry.adaptive_rgb {
            let adaptive_alpha = if self.config.topbar.adaptive_disable_glass {
                1.0
            } else if blur_on {
                (0.68 + self.config.theme.glass_opacity * 0.28).clamp(0.72, 0.94)
            } else {
                0.96
            };
            (
                [
                    r as f32 / 255.0,
                    g as f32 / 255.0,
                    b as f32 / 255.0,
                    adaptive_alpha,
                ],
                if is_light_color(r, g, b) { 1.0 } else { 0.0 },
            )
        } else if self.config.theme.dark_mode {
            ([0.06, 0.07, 0.10, glass_alpha], 0.0)
        } else {
            ([0.94, 0.95, 0.98, glass_alpha], 1.0)
        }
    }

    fn update_palette_targets(&mut self, snap: bool) {
        let (t_bg, t_light) = self.compute_target_palette();
        self.target_bg = t_bg;
        self.target_light_blend = t_light;
        let anim_off = !self.config.animations.enabled;
        if snap || anim_off {
            self.cur_bg = t_bg;
            self.cur_light_blend = t_light;
        } else {
            let color_diff = (0..4)
                .map(|i| (self.target_bg[i] - self.cur_bg[i]).abs())
                .fold(0.0f32, f32::max);
            if color_diff > 0.0025
                || (self.target_light_blend - self.cur_light_blend).abs() > 0.0025
            {
                self.mark_animating();
            }
        }
    }

    fn recompute_display_metrics(&mut self, force: bool) {
        let mon = resolve_main_topbar_monitor(&self.config.topbar);
        let screen_w = mon.width().max(320);
        let dpi = (mon.dpi as f32).max(96.0);
        let changed = force
            || mon.hmonitor != self.monitor_hmonitor
            || mon.rect != self.monitor_rect
            || screen_w != self.screen_w_px
            || (dpi - self.dpi).abs() > 0.5;
        if !changed {
            return;
        }
        self.monitor_hmonitor = mon.hmonitor;
        self.monitor_rect = mon.rect;
        self.screen_w_px = screen_w;
        self.dpi = dpi;
        self.width_dip = screen_w as f32 * 96.0 / dpi;
        let height_px = dip_to_px(self.height_dip, dpi).max(20);

        if let Some(ref mut guard) = self.appbar_guard {
            guard.update_rect(mon.rect, height_px);
        }

        self.sync_secondary_monitors(true);

        let y_px = dip_to_px(self.slide_y.value, dpi);
        self.last_slide_px = y_px;
        self.last_notch_win_h_px = 0;
        let bar_win_h_px = dip_to_px(self.effective_bar_window_height_dip(), dpi).max(20);
        let _ = self
            .surface
            .resize(screen_w as u32, bar_win_h_px as u32, dpi);

        if self.config.topbar.enabled && !self.bar_window_hidden {
            let flags = if self.edit_mode {
                SWP_SHOWWINDOW
            } else {
                SWP_NOACTIVATE | SWP_SHOWWINDOW
            };
            if self.backdrop_visible {
                unsafe {
                    defer_window_pos_pair(
                        (
                            self.bar_hwnd,
                            HWND_TOPMOST,
                            mon.rect.left,
                            mon.rect.top + y_px,
                            screen_w,
                            bar_win_h_px,
                            flags,
                        ),
                        (
                            self.backdrop_hwnd,
                            self.bar_hwnd,
                            mon.rect.left,
                            mon.rect.top + y_px,
                            screen_w,
                            height_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        ),
                    );
                }
            } else {
                unsafe {
                    let _ = SetWindowPos(
                        self.bar_hwnd,
                        HWND_TOPMOST,
                        mon.rect.left,
                        mon.rect.top + y_px,
                        screen_w,
                        bar_win_h_px,
                        flags,
                    );
                }
            }
            self.render();
        }
    }

    fn sync_window_slide_pos(&mut self) {
        if !self.config.topbar.enabled {
            return;
        }
        let y_px = dip_to_px(self.slide_y.value, self.dpi);
        if y_px == self.last_slide_px && !self.bar_window_hidden {
            return;
        }
        self.last_slide_px = y_px;
        let screen_w = self.screen_w_px.max(320);
        let height_px = dip_to_px(self.height_dip, self.dpi).max(20);
        let bar_win_h_px = dip_to_px(self.effective_bar_window_height_dip(), self.dpi).max(20);
        let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOREDRAW;
        if self.backdrop_visible {
            unsafe {
                defer_window_pos_pair(
                    (
                        self.bar_hwnd,
                        HWND_TOPMOST,
                        self.monitor_rect.left,
                        self.monitor_rect.top + y_px,
                        screen_w,
                        bar_win_h_px,
                        flags,
                    ),
                    (
                        self.backdrop_hwnd,
                        self.bar_hwnd,
                        self.monitor_rect.left,
                        self.monitor_rect.top + y_px,
                        screen_w,
                        height_px,
                        flags,
                    ),
                );
            }
        } else {
            unsafe {
                let _ = SetWindowPos(
                    self.bar_hwnd,
                    HWND_TOPMOST,
                    self.monitor_rect.left,
                    self.monitor_rect.top + y_px,
                    screen_w,
                    bar_win_h_px,
                    flags,
                );
            }
        }
    }

    fn sync_audio_viz(&mut self) {
        let playing = self
            .telemetry
            .media
            .as_ref()
            .map(|m| m.is_playing && m.has_track())
            .unwrap_or(false);
        let media_shown = self
            .modules_cfg
            .is_visible(TopBarModuleId::MediaPlayer, playing);
        let eq_shown = self
            .modules_cfg
            .is_visible(TopBarModuleId::AudioEqualizer, playing);
        let want = (self.config.topbar.glass_island_enabled || media_shown || eq_shown)
            && self.config.topbar.enabled
            && !self.edit_mode
            && !self.bar_window_hidden
            && !self.is_fullscreen_hidden
            && !glass_gfx::global_motion().reduced_motion
            && playing;
        if want != self.last_audio_viz_on {
            self.last_audio_viz_on = want;
            audio_viz_set_active(want);
            unsafe {
                if want {
                    let _ = SetTimer(self.bar_hwnd, TIMER_EQ_TICK_ID, EQ_TICK_INTERVAL_MS, None);
                } else {
                    let _ = KillTimer(self.bar_hwnd, TIMER_EQ_TICK_ID);
                    self.last_drawn_eq = [0.0; 4];
                    if !self.bar_window_hidden && !self.animating {
                        self.render();
                    }
                }
            }
        }
    }

    fn sync_notch_geometry(&mut self) {
        let bar_h_px = dip_to_px(self.height_dip, self.dpi).max(20);
        let enabled = self.config.topbar.enabled
            && self.config.topbar.glass_island_enabled
            && !self.edit_mode
            && !self.is_fullscreen_hidden;
        if !enabled {
            if self.notch.current_ext_h_dip() > 0.0 || self.notch.last_applied_rgn.is_some() {
                self.notch.snap_collapsed();
                self.notch.sync_window_rgn(
                    self.bar_hwnd,
                    self.screen_w_px,
                    bar_h_px,
                    self.dpi,
                    false,
                );
            }
            if !self.edit_mode
                && self.last_notch_win_h_px != 0
                && self.last_notch_win_h_px != bar_h_px
            {
                self.last_notch_win_h_px = bar_h_px;
                let _ =
                    self.surface
                        .resize(self.screen_w_px.max(1) as u32, bar_h_px as u32, self.dpi);
                unsafe {
                    let _ = SetWindowPos(
                        self.bar_hwnd,
                        HWND_TOPMOST,
                        self.monitor_rect.left,
                        self.monitor_rect.top + self.last_slide_px,
                        self.screen_w_px,
                        bar_h_px,
                        SWP_NOACTIVATE | SWP_NOREDRAW,
                    );
                }
            }
            return;
        }
        let expanded = self.notch.is_open_or_pending();
        let want_win_h_px = if expanded {
            dip_to_px(self.height_dip + NOTCH_MAX_EXT_DIP + 10.0, self.dpi).max(bar_h_px)
        } else {
            bar_h_px
        };
        if want_win_h_px != self.last_notch_win_h_px {
            self.last_notch_win_h_px = want_win_h_px;
            let _ = self.surface.resize(
                self.screen_w_px.max(1) as u32,
                want_win_h_px as u32,
                self.dpi,
            );
            unsafe {
                let _ = SetWindowPos(
                    self.bar_hwnd,
                    HWND_TOPMOST,
                    self.monitor_rect.left,
                    self.monitor_rect.top + self.last_slide_px,
                    self.screen_w_px,
                    want_win_h_px,
                    SWP_NOACTIVATE | SWP_NOREDRAW,
                );
            }
            // Immediately apply Frame-0 bar-only HRGN when growing window so apps below never
            // see a full-width invisible click shield.
            self.notch.sync_window_rgn(
                self.bar_hwnd,
                self.screen_w_px,
                bar_h_px,
                self.dpi,
                expanded,
            );
        }
    }

    fn trigger_notch_artwork_fetch(&self) {
        if !self.config.topbar.glass_island_enabled {
            return;
        }
        let Some(ref m) = self.telemetry.media else {
            return;
        };
        if !m.has_track() {
            return;
        }
        let key = format!("{}|{}", m.title, m.artist);
        if !self.notch.can_fetch_artwork(&key)
            || NOTCH_ART_IN_FLIGHT.swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            return;
        }
        let hwnd_raw = self.bar_hwnd.0 as isize;
        std::thread::spawn(move || {
            struct Guard;
            impl Drop for Guard {
                fn drop(&mut self) {
                    NOTCH_ART_IN_FLIGHT.store(false, std::sync::atomic::Ordering::Release);
                }
            }
            let _g = Guard;
            let thumb =
                glass_win_shell::query_primary_media_with_artwork().and_then(|item| item.thumbnail);
            if let Ok(mut slot) = PENDING_NOTCH_ART.lock() {
                *slot = Some((key, thumb));
            }
            unsafe {
                let hw = HWND(hwnd_raw as *mut _);
                if windows::Win32::UI::WindowsAndMessaging::IsWindow(hw).as_bool() {
                    let _ = PostMessageW(
                        hw,
                        glass_powertools::WM_APP_ISLAND_EVENT,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        });
    }

    fn step_animation_frame(&mut self) {
        if !self.config.topbar.enabled {
            self.animating = false;
            return;
        }
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0002, 0.045);
        self.last_frame = now;

        let motion = glass_gfx::global_motion();
        let mut still = false;
        for i in 0..4 {
            let (next, moved) =
                motion.approach(self.cur_bg[i], self.target_bg[i], dt, motion.fast_ms);
            self.cur_bg[i] = next;
            if moved {
                still = true;
            }
        }
        let (next_l, moved_l) = motion.approach(
            self.cur_light_blend,
            self.target_light_blend,
            dt,
            motion.fast_ms,
        );
        self.cur_light_blend = next_l;
        if moved_l {
            still = true;
        }

        if motion.step_spring(&mut self.hover_left, dt) {
            still = true;
        }
        if motion.step_spring(&mut self.hover_right, dt) {
            still = true;
        }
        if motion.step_spring(&mut self.hover_alpha, dt) {
            still = true;
        }
        if step_tray_expand_spring(
            &mut self.tray_expand_spring,
            self.tray_expanded,
            dt,
            &motion,
        ) {
            still = true;
        }
        if self.edit_mode {
            for sp in self.edit_capsule_shifts.values_mut() {
                if motion.step_spring(sp, dt) {
                    still = true;
                }
            }
        }
        let prev_slide = self.slide_y.value;
        if motion.step_spring(&mut self.slide_y, dt) {
            still = true;
        }
        if (self.slide_y.value - prev_slide).abs() > 0.01 {
            self.sync_window_slide_pos();
        }
        self.sync_audio_viz();
        if self.last_audio_viz_on {
            self.eq_phase = (self.eq_phase + dt * 8.5) % std::f32::consts::TAU;
        }
        if self.config.topbar.glass_island_enabled
            && !self.edit_mode
            && !self.is_fullscreen_hidden
            && !self.bar_window_hidden
        {
            let media_playing = self
                .telemetry
                .media
                .as_ref()
                .map(|m| m.is_playing && m.has_track())
                .unwrap_or(false);
            if self.notch.step(dt, motion.reduced_motion, media_playing) {
                still = true;
            }
            self.sync_notch_deadline_timer();
        }

        // Complete fullscreen slide-out hide cleanly once off-screen
        if self.is_fullscreen_hidden && !still && self.slide_y.value <= -self.height_dip + 1.0 {
            self.bar_window_hidden = true;
            self.backdrop_visible = false;
            unsafe {
                let _ = ShowWindow(self.bar_hwnd, SW_HIDE);
                let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
            }
            self.animating = false;
            return;
        }

        if !self.bar_window_hidden {
            self.render();
        }
        self.animating = still;
    }

    fn compute_backdrop_rect_px(&self) -> (i32, i32, i32, i32) {
        compute_topbar_backdrop_rect_px(
            self.monitor_rect.left,
            self.monitor_rect.top,
            self.screen_w_px,
            self.height_dip,
            self.slide_y.value,
            self.dpi,
        )
    }

    fn resync_backdrop_rect(&self) {
        let (bx, by, bw, bh) = self.compute_backdrop_rect_px();
        unsafe {
            let _ = SetWindowPos(
                self.backdrop_hwnd,
                self.bar_hwnd,
                bx,
                by,
                bw,
                bh,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    fn sync_backdrop_visibility(&mut self) {
        let solid_adapted = self.config.topbar.adaptive_color
            && self.config.topbar.adaptive_disable_glass
            && self.telemetry.adaptive_rgb.is_some()
            && self.cur_bg[3] >= 0.96;
        let should_show = self.config.topbar.enabled
            && !self.bar_window_hidden
            && !solid_adapted
            && self.effective_blur_enabled();
        if should_show != self.backdrop_visible {
            self.backdrop_visible = should_show;
            unsafe {
                if should_show {
                    let (bx, by, bw, bh) = self.compute_backdrop_rect_px();
                    let _ = SetWindowPos(
                        self.backdrop_hwnd,
                        self.bar_hwnd,
                        bx,
                        by,
                        bw,
                        bh,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                } else {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
        }
    }

    fn module_edit_label(&self, id: TopBarModuleId) -> String {
        match id {
            TopBarModuleId::Logo => "GlassShell".to_string(),
            TopBarModuleId::ActiveApp => self.lang.t("mod.active_app").to_string(),
            TopBarModuleId::Clock => self.telemetry.clock_str.clone(),
            TopBarModuleId::KeyboardLayout => self.telemetry.layout_code.clone(),
            _ => self.lang.t(id.i18n_key()).to_string(),
        }
    }

    fn draw_edit_module_glyph(
        &self,
        id: TopBarModuleId,
        cx: f32,
        cy: f32,
        sz: f32,
        color: D2D1_COLOR_F,
    ) {
        match id {
            TopBarModuleId::Logo => {
                let _ = draw_vec_glass_emblem(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::Wifi => {
                let _ = draw_vec_wifi(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::Bluetooth => {
                let _ = draw_vec_bluetooth_ex(&self.surface, cx, cy, sz, color, true);
            }
            TopBarModuleId::Volume => {
                let _ = draw_vec_speaker(&self.surface, cx, cy, sz, color, false);
            }
            TopBarModuleId::ControlCenter => {
                let _ = draw_vec_control_center(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::Search => {
                let _ = draw_vec_search(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::Display => {
                let _ = draw_vec_display(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::Microphone => {
                let _ = draw_vec_mic(&self.surface, cx, cy, sz, color, false);
            }
            TopBarModuleId::KeepAwake => {
                let _ = draw_vec_coffee(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::MediaPlayer => {
                let _ = draw_vec_music_note(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::AudioEqualizer => {
                draw_topbar_eq_bars(
                    &self.surface,
                    cx - 6.4,
                    cy,
                    sz.min(12.0),
                    1.0,
                    [0.45, 0.92, 0.62, 0.80],
                    true,
                    true,
                    0.0,
                    color,
                );
            }
            TopBarModuleId::Weather => {
                draw_weather_glyph(
                    &self.surface,
                    glass_win_shell::WeatherIconKind::PartlyCloudy,
                    cx,
                    cy,
                    sz,
                    color,
                    color,
                );
            }
            _ => {}
        }
    }

    fn resolve_weather_pill_display(&self) -> (glass_win_shell::WeatherIconKind, String) {
        let wcfg = &self.config.topbar.weather;
        let cached_w = if wcfg.has_coords {
            glass_win_shell::get_cached_weather(wcfg.latitude, wcfg.longitude, wcfg.use_fahrenheit)
        } else {
            None
        };
        if wcfg.has_coords && cached_w.is_none() {
            trigger_topbar_weather_refresh(
                self.bar_hwnd.0 as isize,
                wcfg.latitude,
                wcfg.longitude,
                wcfg.use_fahrenheit,
            );
        }
        if let Some(ref snap) = cached_w {
            (snap.icon_kind(), glass_core::format_temperature(snap.temp))
        } else if !wcfg.has_coords {
            (
                glass_win_shell::WeatherIconKind::PartlyCloudy,
                self.lang.t("weather.city_short").to_string(),
            )
        } else if is_weather_recently_failed(wcfg.latitude, wcfg.longitude, wcfg.use_fahrenheit) {
            (glass_win_shell::WeatherIconKind::PartlyCloudy, "—".into())
        } else {
            (glass_win_shell::WeatherIconKind::PartlyCloudy, "…".into())
        }
    }

    fn weather_module_visible(&self) -> bool {
        self.modules_cfg
            .is_visible(TopBarModuleId::Weather, self.config.topbar.weather.enabled)
    }

    fn render_edit_mode(&mut self) {
        if self.bar_window_hidden || !self.config.topbar.enabled {
            return;
        }
        self.sync_backdrop_visibility();

        let h = self.height_dip;
        let total_h = self.effective_bar_window_height_dip();
        let w = self.width_dip;
        let s = (h / 28.0).clamp(0.84, 1.75);
        let rtl = self.lang.is_rtl();
        let tokens = DesignTokens::from_theme(&self.config.theme);
        let hc = tokens.effects.high_contrast;
        let edit_dark = tokens.dark;
        let accent_c = color_with_alpha(tokens.accent, 0.96);
        let (
            bg_c,
            shelf_bg_c,
            bar_bottom_line_c,
            text_c,
            muted_c,
            zone_bg_c,
            zone_div_c,
            cap_bg_c,
            cap_hover_c,
            cap_border_c,
            ghost_bg_c,
        ) = if hc {
            (
                tokens.bg_primary,
                tokens.bg_primary,
                tokens.border,
                tokens.text,
                tokens.muted,
                tokens.surface_elevated,
                tokens.border,
                tokens.surface_elevated,
                tokens.surface_hover,
                tokens.border,
                tokens.bg_primary,
            )
        } else if edit_dark {
            (
                D2D1_COLOR_F {
                    r: 0.065,
                    g: 0.075,
                    b: 0.105,
                    a: 0.94,
                },
                D2D1_COLOR_F {
                    r: 0.08,
                    g: 0.092,
                    b: 0.128,
                    a: 0.95,
                },
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.16,
                },
                D2D1_COLOR_F {
                    r: 0.97,
                    g: 0.98,
                    b: 1.0,
                    a: 0.99,
                },
                D2D1_COLOR_F {
                    r: 0.76,
                    g: 0.80,
                    b: 0.89,
                    a: 0.88,
                },
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.07,
                },
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.24,
                },
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.15,
                },
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.26,
                },
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.30,
                },
                D2D1_COLOR_F {
                    r: 0.14,
                    g: 0.17,
                    b: 0.24,
                    a: 0.96,
                },
            )
        } else {
            (
                D2D1_COLOR_F {
                    r: 0.955,
                    g: 0.962,
                    b: 0.980,
                    a: 0.96,
                },
                D2D1_COLOR_F {
                    r: 0.965,
                    g: 0.972,
                    b: 0.988,
                    a: 0.965,
                },
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.14,
                },
                D2D1_COLOR_F {
                    r: 0.07,
                    g: 0.08,
                    b: 0.12,
                    a: 0.99,
                },
                D2D1_COLOR_F {
                    r: 0.28,
                    g: 0.31,
                    b: 0.40,
                    a: 0.92,
                },
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.045,
                },
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.18,
                },
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.86,
                },
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.98,
                },
                D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.18,
                },
                D2D1_COLOR_F {
                    r: 0.98,
                    g: 0.99,
                    b: 1.0,
                    a: 0.98,
                },
            )
        };
        let ts = tokens.text_scale.clamp(0.88, 1.20);
        let scale_q = (s * 100.0).round() as u16;
        let ts_q = (ts * 100.0).round() as u16;
        let gfx_gen = self.surface.generation();

        let need_fonts = self
            .cached_fonts
            .as_ref()
            .map(|f| f.gfx_gen != gfx_gen || f.scale_q != scale_q || f.ts_q != ts_q || f.rtl != rtl)
            .unwrap_or(true);
        if need_fonts {
            if let (Ok(bold), Ok(reg), Ok(menu_center), Ok(clock_center), Ok(badge), Ok(media)) = (
                self.surface.create_font_ex(
                    13.5 * s * ts,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    rtl,
                ),
                self.surface.create_font_ex(
                    13.0 * s * ts,
                    FontWeight::Medium,
                    TextAlign::Leading,
                    rtl,
                ),
                self.surface.create_font_ex(
                    13.0 * s * ts,
                    FontWeight::Medium,
                    TextAlign::Center,
                    rtl,
                ),
                self.surface.create_font_ex(
                    13.2 * s * ts,
                    FontWeight::Medium,
                    TextAlign::Center,
                    rtl,
                ),
                self.surface.create_font_ex(
                    10.3 * s * ts,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    rtl,
                ),
                self.surface.create_font_ex(
                    12.2 * s * ts,
                    FontWeight::Medium,
                    TextAlign::Leading,
                    rtl,
                ),
            ) {
                self.cached_fonts = Some(CachedBarFonts {
                    gfx_gen,
                    scale_q,
                    ts_q,
                    rtl,
                    bold,
                    reg,
                    menu_center,
                    clock_center,
                    badge,
                    media,
                });
            }
        }
        let Some(ref cf) = self.cached_fonts else {
            return;
        };
        let font_badge = cf.badge.clone();
        let font_media = cf.media.clone();

        self.zones.clear();
        self.edit_capsules.clear();
        self.edit_shelf_capsules.clear();

        let zone_rects =
            compute_edit_zone_rects(8.0 * s, w - 8.0 * s, 2.5 * s, h - 2.5 * s, 10.0 * s, rtl);
        self.edit_zone_rects = zone_rects;

        let active_drag = self.edit_drag.as_ref().filter(|d| d.active).cloned();

        let frame = self.surface.begin_frame_guard();
        unsafe {
            let ctx = &self.surface.d2d_ctx;
            let Ok(bg_b) = self.surface.get_or_create_brush(bg_c) else {
                return;
            };
            let Ok(text_b) = self.surface.get_or_create_brush(text_c) else {
                return;
            };
            let Ok(muted_b) = self.surface.get_or_create_brush(muted_c) else {
                return;
            };
            let Ok(accent_b) = self.surface.get_or_create_brush(accent_c) else {
                return;
            };
            let Ok(zone_bg_b) = self.surface.get_or_create_brush(zone_bg_c) else {
                return;
            };
            let Ok(zone_active_b) = self
                .surface
                .get_or_create_brush(color_with_alpha(tokens.accent, 0.18))
            else {
                return;
            };
            let Ok(zone_div_b) = self.surface.get_or_create_brush(zone_div_c) else {
                return;
            };
            let Ok(cap_bg_b) = self.surface.get_or_create_brush(cap_bg_c) else {
                return;
            };
            let Ok(cap_hover_b) = self.surface.get_or_create_brush(cap_hover_c) else {
                return;
            };
            let Ok(cap_border_b) = self.surface.get_or_create_brush(cap_border_c) else {
                return;
            };
            let Ok(bar_bottom_line_b) = self.surface.get_or_create_brush(bar_bottom_line_c) else {
                return;
            };

            // 1. TopBar high-contrast frosted edit scrim `[0..h]` (ignores bright adaptive app hues)
            let bar_rect = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: w,
                bottom: h,
            };
            ctx.FillRectangle(&bar_rect, &bg_b);
            if !hc && edit_dark {
                if let Ok(sheen_b) = self.surface.get_or_create_vertical_gradient(
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.06,
                    },
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.0,
                    },
                    0.0,
                    h * 0.65,
                ) {
                    ctx.FillRectangle(&bar_rect, &sheen_b);
                }
            }
            ctx.DrawLine(
                D2D_POINT_2F { x: 0.0, y: h - 0.5 },
                D2D_POINT_2F { x: w, y: h - 0.5 },
                &bar_bottom_line_b,
                1.0,
                None,
            );

            // 2. Three zone regions (Left | Center | Right) + glass vertical dividers + labels
            for (zi, (zone, zr)) in zone_rects.iter().enumerate() {
                let is_drop_zone = active_drag
                    .as_ref()
                    .and_then(|d| d.drop_target)
                    .map(|dt| dt.zone == *zone)
                    .unwrap_or(false);
                let zrr = D2D1_ROUNDED_RECT {
                    rect: *zr,
                    radiusX: 6.5 * s,
                    radiusY: 6.5 * s,
                };
                ctx.FillRoundedRectangle(
                    &zrr,
                    if is_drop_zone {
                        &zone_active_b
                    } else {
                        &zone_bg_b
                    },
                );
                ctx.DrawRoundedRectangle(
                    &zrr,
                    if is_drop_zone { &accent_b } else { &zone_div_b },
                    if is_drop_zone { 1.1 } else { 0.65 },
                    None,
                );
                if zi < 2 {
                    let div_x = (zr.right + zone_rects[zi + 1].1.left) * 0.5;
                    ctx.DrawLine(
                        D2D_POINT_2F {
                            x: div_x,
                            y: 4.0 * s,
                        },
                        D2D_POINT_2F {
                            x: div_x,
                            y: h - 4.0 * s,
                        },
                        &zone_div_b,
                        1.0,
                        None,
                    );
                }

                // Layout visible/contextual modules in this zone as draggable glass capsules
                let zone_mods: Vec<TopBarModuleId> = self
                    .modules_cfg
                    .zone_ordered(*zone)
                    .into_iter()
                    .filter(|id| self.modules_cfg.mode_of(*id) != ModuleVisibility::Hidden)
                    .collect();

                if zone_mods.is_empty() {
                    let zlbl: Vec<u16> = self.lang.t(zone.i18n_key()).encode_utf16().collect();
                    ctx.DrawText(
                        &zlbl,
                        &font_badge,
                        zr,
                        &muted_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                } else {
                    let cap_gap = 5.0 * s;
                    let pad_x = 6.0 * s;
                    let widths: Vec<f32> = zone_mods
                        .iter()
                        .map(|id| {
                            let lbl = self.module_edit_label(*id);
                            let tw = self.surface.measure_text_width(&lbl, &font_badge);
                            (tw + 18.0 * s).clamp(32.0 * s, 118.0 * s)
                        })
                        .collect();
                    let total_caps_w: f32 = widths.iter().sum::<f32>()
                        + cap_gap * widths.len().saturating_sub(1) as f32;
                    let avail_w = (zr.right - zr.left - pad_x * 2.0).max(20.0);
                    let scale_fit = if total_caps_w > avail_w {
                        (avail_w / total_caps_w).clamp(0.58, 1.0)
                    } else {
                        1.0
                    };
                    let fitted_total = total_caps_w * scale_fit;
                    let mut cx = match *zone {
                        TopBarZone::Left => zr.left + pad_x,
                        TopBarZone::Center => (zr.left + zr.right - fitted_total) * 0.5,
                        TopBarZone::Right => (zr.right - pad_x - fitted_total).max(zr.left + pad_x),
                    };

                    // Subtle zone micro-tag in open margin of zone
                    let zlbl: Vec<u16> = self.lang.t(zone.i18n_key()).encode_utf16().collect();
                    let tag_rect = match *zone {
                        TopBarZone::Left if cx + fitted_total + 44.0 * s < zr.right => {
                            Some(D2D_RECT_F {
                                left: zr.right - 46.0 * s,
                                top: zr.top,
                                right: zr.right - 4.0 * s,
                                bottom: zr.bottom,
                            })
                        }
                        TopBarZone::Right if cx - 44.0 * s > zr.left => Some(D2D_RECT_F {
                            left: zr.left + 4.0 * s,
                            top: zr.top,
                            right: zr.left + 48.0 * s,
                            bottom: zr.bottom,
                        }),
                        _ => None,
                    };
                    if let Some(tr) = tag_rect {
                        ctx.DrawText(
                            &zlbl,
                            &font_badge,
                            &tr,
                            &muted_b,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }

                    for (id, raw_w) in zone_mods.iter().zip(widths.iter()) {
                        let cw = raw_w * scale_fit;
                        let base_rect = D2D_RECT_F {
                            left: cx,
                            top: zr.top + 1.8 * s,
                            right: cx + cw,
                            bottom: zr.bottom - 1.8 * s,
                        };
                        self.edit_capsules.push((*id, *zone, base_rect));
                        cx += cw + cap_gap * scale_fit;

                        let is_dragged = active_drag.as_ref().map(|d| d.id == *id).unwrap_or(false);
                        if is_dragged {
                            // Subtle dashed-style ghost slot left behind at origin
                            let slot_rr = D2D1_ROUNDED_RECT {
                                rect: base_rect,
                                radiusX: 5.5 * s,
                                radiusY: 5.5 * s,
                            };
                            ctx.DrawRoundedRectangle(&slot_rr, &zone_div_b, 0.8, None);
                            continue;
                        }

                        let shift_x = self
                            .edit_capsule_shifts
                            .get(id)
                            .map(|sp| sp.value)
                            .unwrap_or(0.0);
                        let draw_r = D2D_RECT_F {
                            left: (base_rect.left + shift_x)
                                .clamp(zr.left + 2.0, (zr.right - cw - 2.0).max(zr.left + 2.0)),
                            top: base_rect.top,
                            right: (base_rect.right + shift_x).clamp(
                                zr.left + cw + 2.0,
                                (zr.right - 2.0).max(zr.left + cw + 2.0),
                            ),
                            bottom: base_rect.bottom,
                        };
                        let hovered = self.edit_hover_target == EditHoverTarget::BarModule(*id);
                        let rr = D2D1_ROUNDED_RECT {
                            rect: draw_r,
                            radiusX: 5.5 * s,
                            radiusY: 5.5 * s,
                        };
                        ctx.FillRoundedRectangle(
                            &rr,
                            if hovered { &cap_hover_b } else { &cap_bg_b },
                        );
                        ctx.DrawRoundedRectangle(
                            &rr,
                            if hovered { &accent_b } else { &cap_border_b },
                            if hovered { 1.0 } else { 0.7 },
                            None,
                        );
                        draw_specular_rim(&self.surface, draw_r, 5.5 * s, &tokens, 0.75);

                        // Contextual dot indicator (subtle accent dot)
                        let is_ctx = self.modules_cfg.mode_of(*id) == ModuleVisibility::Contextual;
                        if is_ctx {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: draw_r.left + 5.5 * s,
                                        y: (draw_r.top + draw_r.bottom) * 0.5,
                                    },
                                    radiusX: 2.0 * s,
                                    radiusY: 2.0 * s,
                                },
                                &accent_b,
                            );
                        }
                        let lbl = self.module_edit_label(*id);
                        let lw: Vec<u16> = lbl.encode_utf16().collect();
                        let text_r = D2D_RECT_F {
                            left: draw_r.left + if is_ctx { 9.0 * s } else { 4.0 * s },
                            top: draw_r.top,
                            right: draw_r.right - 4.0 * s,
                            bottom: draw_r.bottom,
                        };
                        ctx.DrawText(
                            &lw,
                            &font_badge,
                            &text_r,
                            &text_b,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
            }

            // 3. Crisp glowing insertion indicator bar while dragging
            if let Some(ref drag) = active_drag {
                if let Some(dtgt) = drag.drop_target {
                    let ix = dtgt.indicator_x_dip.clamp(6.0, w - 6.0);
                    let ins_r = D2D_RECT_F {
                        left: ix - 1.4 * s,
                        top: 3.5 * s,
                        right: ix + 1.4 * s,
                        bottom: h - 3.5 * s,
                    };
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: ins_r,
                            radiusX: 1.4 * s,
                            radiusY: 1.4 * s,
                        },
                        &accent_b,
                    );
                }
            }

            // 4. Floating Liquid-Glass Edit Shelf right below the TopBar (`[h + 4 .. total_h - 4]`)
            let shelf_w = (w - 28.0).clamp(360.0, 1020.0);
            let shelf_l = (w - shelf_w) * 0.5;
            let shelf_r = D2D_RECT_F {
                left: shelf_l,
                top: h + 4.0,
                right: shelf_l + shelf_w,
                bottom: total_h - 4.0,
            };
            let shelf_rr = D2D1_ROUNDED_RECT {
                rect: shelf_r,
                radiusX: 12.0,
                radiusY: 12.0,
            };
            if !hc {
                if let Ok(sh_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.34,
                }) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: shelf_r.left,
                                top: shelf_r.top + 2.5,
                                right: shelf_r.right,
                                bottom: shelf_r.bottom + 2.5,
                            },
                            radiusX: 12.0,
                            radiusY: 12.0,
                        },
                        &sh_b,
                    );
                }
            }
            if let Ok(shelf_b) = self.surface.get_or_create_brush(shelf_bg_c) {
                ctx.FillRoundedRectangle(&shelf_rr, &shelf_b);
            }
            ctx.DrawRoundedRectangle(&shelf_rr, &cap_border_b, 1.0, None);
            if !hc {
                draw_specular_rim(&self.surface, shelf_r, 12.0, &tokens, 0.90);
            }

            // Done & Reset buttons inside the shelf corner (mirrored for RTL)
            let done_lbl = self.lang.t("topbar.edit_done");
            let reset_lbl = self.lang.t("topbar.edit_reset");
            let done_w =
                (self.surface.measure_text_width(done_lbl, &font_badge) + 26.0).clamp(62.0, 110.0);
            let reset_w =
                (self.surface.measure_text_width(reset_lbl, &font_badge) + 22.0).clamp(58.0, 106.0);
            let btn_h = 24.0;
            let btn_top = (shelf_r.top + shelf_r.bottom - btn_h) * 0.5;
            let (done_rect, reset_rect, content_left, content_right) = if rtl {
                let dr = D2D_RECT_F {
                    left: shelf_r.left + 8.0,
                    top: btn_top,
                    right: shelf_r.left + 8.0 + done_w,
                    bottom: btn_top + btn_h,
                };
                let rr = D2D_RECT_F {
                    left: dr.right + 6.0,
                    top: btn_top,
                    right: dr.right + 6.0 + reset_w,
                    bottom: btn_top + btn_h,
                };
                (dr, rr, rr.right + 12.0, shelf_r.right - 12.0)
            } else {
                let dr = D2D_RECT_F {
                    left: shelf_r.right - 8.0 - done_w,
                    top: btn_top,
                    right: shelf_r.right - 8.0,
                    bottom: btn_top + btn_h,
                };
                let rr = D2D_RECT_F {
                    left: dr.left - 6.0 - reset_w,
                    top: btn_top,
                    right: dr.left - 6.0,
                    bottom: btn_top + btn_h,
                };
                (dr, rr, shelf_r.left + 12.0, rr.left - 12.0)
            };
            self.edit_done_rect = Some(done_rect);
            self.edit_reset_rect = Some(reset_rect);

            // Draw Reset button
            let reset_hov = self.edit_hover_target == EditHoverTarget::Reset;
            let reset_rr = D2D1_ROUNDED_RECT {
                rect: reset_rect,
                radiusX: 7.0,
                radiusY: 7.0,
            };
            ctx.FillRoundedRectangle(&reset_rr, if reset_hov { &cap_hover_b } else { &cap_bg_b });
            ctx.DrawRoundedRectangle(&reset_rr, &cap_border_b, 0.75, None);
            let rw: Vec<u16> = reset_lbl.encode_utf16().collect();
            ctx.DrawText(
                &rw,
                &font_badge,
                &reset_rect,
                &text_b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );

            // Draw Done button (accent pill with WCAG AA contrasting label)
            let done_hov = self.edit_hover_target == EditHoverTarget::Done;
            let done_bg = if done_hov {
                color_with_alpha(tokens.accent_hover, 0.98)
            } else {
                accent_c
            };
            let done_fg = contrasting_text_on(done_bg);
            if let (Ok(db), Ok(df)) = (
                self.surface.get_or_create_brush(done_bg),
                self.surface.get_or_create_brush(done_fg),
            ) {
                let done_rr = D2D1_ROUNDED_RECT {
                    rect: done_rect,
                    radiusX: 7.0,
                    radiusY: 7.0,
                };
                ctx.FillRoundedRectangle(&done_rr, &db);
                draw_specular_rim(&self.surface, done_rect, 7.0, &tokens, 0.85);
                let dw: Vec<u16> = done_lbl.encode_utf16().collect();
                ctx.DrawText(
                    &dw,
                    &font_badge,
                    &done_rect,
                    &df,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }

            // Hidden modules shelf chips (or edit hint when none hidden)
            let hidden_mods: Vec<TopBarModuleId> = self
                .modules_cfg
                .modules
                .iter()
                .filter_map(|m| {
                    let id = TopBarModuleId::from_str(&m.id)?;
                    if m.mode == ModuleVisibility::Hidden {
                        Some(id)
                    } else {
                        None
                    }
                })
                .collect();

            if hidden_mods.is_empty() {
                let hint_w: Vec<u16> = self.lang.t("topbar.edit_hint").encode_utf16().collect();
                ctx.DrawText(
                    &hint_w,
                    &font_media,
                    &D2D_RECT_F {
                        left: content_left,
                        top: shelf_r.top,
                        right: content_right,
                        bottom: shelf_r.bottom,
                    },
                    &muted_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            } else {
                let hdr = format!("{}:", self.lang.t("topbar.hidden_modules"));
                let hdr_w =
                    (self.surface.measure_text_width(&hdr, &font_badge) + 8.0).clamp(70.0, 180.0);
                let mut sx = content_left;
                let hdr_u16: Vec<u16> = hdr.encode_utf16().collect();
                ctx.DrawText(
                    &hdr_u16,
                    &font_badge,
                    &D2D_RECT_F {
                        left: sx,
                        top: shelf_r.top,
                        right: (sx + hdr_w).min(content_right),
                        bottom: shelf_r.bottom,
                    },
                    &muted_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
                sx += hdr_w + 6.0;

                for id in hidden_mods {
                    let lbl = format!("+ {}", self.module_edit_label(id));
                    let cw = (self.surface.measure_text_width(&lbl, &font_badge) + 18.0)
                        .clamp(48.0, 128.0);
                    if sx + cw > content_right {
                        break;
                    }
                    let cr = D2D_RECT_F {
                        left: sx,
                        top: btn_top,
                        right: sx + cw,
                        bottom: btn_top + btn_h,
                    };
                    self.edit_shelf_capsules.push((id, cr));
                    let hov = self.edit_hover_target == EditHoverTarget::ShelfModule(id);
                    let rr = D2D1_ROUNDED_RECT {
                        rect: cr,
                        radiusX: 6.5,
                        radiusY: 6.5,
                    };
                    ctx.FillRoundedRectangle(&rr, if hov { &cap_hover_b } else { &cap_bg_b });
                    ctx.DrawRoundedRectangle(
                        &rr,
                        if hov { &accent_b } else { &cap_border_b },
                        if hov { 1.0 } else { 0.7 },
                        None,
                    );
                    let lw: Vec<u16> = lbl.encode_utf16().collect();
                    ctx.DrawText(
                        &lw,
                        &font_badge,
                        &cr,
                        &text_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                    sx += cw + 6.0;
                }
            }

            // 5. Floating lifted "ghost" capsule under cursor while dragging
            if let Some(ref drag) = active_drag {
                let gw = drag.capsule_w.clamp(44.0, 140.0);
                let gh = (h - 6.0 * s).clamp(18.0, 28.0);
                let gl = (drag.cur_x_dip - drag.grab_offset_x).clamp(4.0, w - gw - 4.0);
                let gt = (drag.cur_y_dip - gh * 0.5).clamp(2.0, total_h - gh - 2.0);
                let ghost_r = D2D_RECT_F {
                    left: gl,
                    top: gt,
                    right: gl + gw,
                    bottom: gt + gh,
                };
                if let Ok(sh_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.28,
                }) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: ghost_r.left,
                                top: ghost_r.top + 3.0,
                                right: ghost_r.right,
                                bottom: ghost_r.bottom + 3.0,
                            },
                            radiusX: 7.0,
                            radiusY: 7.0,
                        },
                        &sh_b,
                    );
                }
                let ghost_bg = ghost_bg_c;
                if let Ok(gb) = self.surface.get_or_create_brush(ghost_bg) {
                    let grr = D2D1_ROUNDED_RECT {
                        rect: ghost_r,
                        radiusX: 6.5,
                        radiusY: 6.5,
                    };
                    ctx.FillRoundedRectangle(&grr, &gb);
                    ctx.DrawRoundedRectangle(&grr, &accent_b, 1.35, None);
                    draw_specular_rim(&self.surface, ghost_r, 6.5, &tokens, 0.9);
                    let lbl = self.module_edit_label(drag.id);
                    let lw: Vec<u16> = lbl.encode_utf16().collect();
                    self.draw_edit_module_glyph(
                        drag.id,
                        ghost_r.left + 11.0,
                        (ghost_r.top + ghost_r.bottom) * 0.5,
                        11.5 * s,
                        text_c,
                    );
                    ctx.DrawText(
                        &lw,
                        &font_badge,
                        &ghost_r,
                        &text_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }
        }

        if let Err(e) = frame.finish_immediate(&self.surface) {
            if self
                .surface
                .recover_after_error(self.bar_hwnd, e.code().0)
                .unwrap_or(false)
            {
                self.tray_icon_cache.clear();
                self.cached_fonts = None;
            }
        }
    }

    fn render(&mut self) {
        if self.edit_mode {
            self.render_edit_mode();
            return;
        }
        if self.bar_window_hidden || !self.config.topbar.enabled {
            return;
        }
        self.ensure_tray_icons_loaded();
        self.sync_backdrop_visibility();
        self.sync_notch_geometry();
        if self.config.topbar.glass_island_enabled {
            self.notch.refresh_camera_async_if_stale();
        }

        let ctx = &self.surface.d2d_ctx;
        let h = self.height_dip;
        let w = self.width_dip;
        // Proportional scale factor: changing TopBar height smoothly scales all typography,
        // icons, clock, badges, and paddings harmoniously in macOS style.
        let s = (h / 28.0).clamp(0.84, 1.75);

        let bg_c = D2D1_COLOR_F {
            r: self.cur_bg[0],
            g: self.cur_bg[1],
            b: self.cur_bg[2],
            a: self.cur_bg[3],
        };
        let lb = self.cur_light_blend;
        let light_surface = lb > 0.5;
        let solid_adapted = self.config.topbar.adaptive_color
            && self.config.topbar.adaptive_disable_glass
            && self.telemetry.adaptive_rgb.is_some();

        self.zones.clear();
        let frame = self.surface.begin_frame_guard();

        unsafe {
            let text_c = blend_rgba([0.98, 0.99, 1.0, 0.99], [0.04, 0.05, 0.08, 0.98], lb);
            let muted_c = blend_rgba([0.92, 0.94, 0.98, 0.93], [0.08, 0.09, 0.14, 0.92], lb);
            let dark_tok = DesignTokens::from_theme(&ThemeConfig {
                dark_mode: true,
                mode: Some(glass_core::ThemeMode::Dark),
                ..self.config.theme.clone()
            });
            let light_tok = DesignTokens::from_theme(&ThemeConfig {
                dark_mode: false,
                mode: Some(glass_core::ThemeMode::Light),
                ..self.config.theme.clone()
            });
            let tok_rgba = |c: D2D1_COLOR_F| [c.r, c.g, c.b, c.a];
            let pill_c = blend_rgba(
                tok_rgba(dark_tok.pill_glass_bg),
                tok_rgba(light_tok.pill_glass_bg),
                lb,
            );
            let mut pill_border_c = blend_rgba(
                tok_rgba(dark_tok.pill_glass_border),
                tok_rgba(light_tok.pill_glass_border),
                lb,
            );
            pill_border_c.a *= 0.60;
            let tokens = DesignTokens::from_theme(&self.config.theme);
            let accent_c = color_with_alpha(tokens.accent, 0.96);
            let white_c = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.98,
            };
            let rtl = self.lang.is_rtl();
            let ts = tokens.text_scale.clamp(0.88, 1.25);

            let Ok(bg_b) = self.surface.get_or_create_brush(bg_c) else {
                return;
            };
            let Ok(text_b) = self.surface.get_or_create_brush(text_c) else {
                return;
            };
            let Ok(muted_b) = self.surface.get_or_create_brush(muted_c) else {
                return;
            };
            let Ok(pill_b) = self.surface.get_or_create_brush(pill_c) else {
                return;
            };
            let Ok(pill_border_b) = self.surface.get_or_create_brush(pill_border_c) else {
                return;
            };
            let Ok(accent_b) = self.surface.get_or_create_brush(accent_c) else {
                return;
            };
            let Ok(white_b) = self.surface.get_or_create_brush(white_c) else {
                return;
            };

            let scale_q = (s * 100.0).round() as u16;
            let ts_q = (ts * 100.0).round() as u16;
            let gfx_gen = self.surface.generation();
            let need_fonts = self
                .cached_fonts
                .as_ref()
                .map(|f| {
                    f.gfx_gen != gfx_gen || f.scale_q != scale_q || f.ts_q != ts_q || f.rtl != rtl
                })
                .unwrap_or(true);
            if need_fonts {
                let (Ok(bold), Ok(reg), Ok(menu_center), Ok(clock_center), Ok(badge), Ok(media)) = (
                    self.surface.create_font_ex(
                        13.5 * s * ts,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        13.0 * s * ts,
                        FontWeight::Medium,
                        TextAlign::Leading,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        13.0 * s * ts,
                        FontWeight::Medium,
                        TextAlign::Center,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        13.2 * s * ts,
                        FontWeight::Medium,
                        TextAlign::Center,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        10.3 * s * ts,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        12.2 * s * ts,
                        FontWeight::Medium,
                        TextAlign::Leading,
                        rtl,
                    ),
                ) else {
                    return;
                };
                self.cached_fonts = Some(CachedBarFonts {
                    gfx_gen,
                    scale_q,
                    ts_q,
                    rtl,
                    bold,
                    reg,
                    menu_center,
                    clock_center,
                    badge,
                    media,
                });
            }
            let Some(ref cf) = self.cached_fonts else {
                return;
            };
            let font_bold = cf.bold.clone();
            let font_reg = cf.reg.clone();
            let font_menu_center = cf.menu_center.clone();
            let font_clock_center = cf.clock_center.clone();
            let font_badge = cf.badge.clone();
            let font_media = cf.media.clone();

            let bar_rect = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: w,
                bottom: h,
            };
            let mut drew_glass_grad = false;
            if !solid_adapted {
                let top_bg = D2D1_COLOR_F {
                    r: (bg_c.r + (1.0 - bg_c.r) * 0.04).min(1.0),
                    g: (bg_c.g + (1.0 - bg_c.g) * 0.04).min(1.0),
                    b: (bg_c.b + (1.0 - bg_c.b) * 0.04).min(1.0),
                    a: (bg_c.a * 1.05).min(0.95),
                };
                if let Ok(gb) = self
                    .surface
                    .get_or_create_vertical_gradient(top_bg, bg_c, 0.0, h)
                {
                    ctx.FillRectangle(&bar_rect, &gb);
                    drew_glass_grad = true;
                }
            }
            if !drew_glass_grad {
                ctx.FillRectangle(&bar_rect, &bg_b);
            }

            // Active pressed pill behind currently open popover or flyout (macOS 27 Liquid Glass capsule)
            if let Some((al, ar)) = self.active_zone_rect {
                let active_c = color_with_alpha(tokens.accent_soft, 0.78);
                if let Ok(active_b) = self.surface.get_or_create_brush(active_c) {
                    let inset_y = (3.0 * s).clamp(2.0, 5.5);
                    let r_pill = ((h - inset_y * 2.0) * 0.5).max(4.0);
                    let pill_rect = D2D_RECT_F {
                        left: if al <= 1.0 { 0.0 } else { al.max(2.0) },
                        top: inset_y,
                        right: ar.min(w - 2.0),
                        bottom: h - inset_y,
                    };
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: pill_rect,
                            radiusX: r_pill,
                            radiusY: r_pill,
                        },
                        &active_b,
                    );
                    draw_specular_rim(&self.surface, pill_rect, r_pill, &tokens, 0.58);
                }
            }

            // Tactile pointer-down press feedback on clicked TopBar item
            if let Some((pl, pr)) = self.pressed_zone_bounds {
                let pressed_c = blend_rgba([1.0, 1.0, 1.0, 0.24], [0.0, 0.0, 0.0, 0.14], lb);
                if let Ok(pressed_b) = self.surface.get_or_create_brush(pressed_c) {
                    let inset_y = (3.5 * s).clamp(2.4, 6.2);
                    let inset_x = 0.8 * s;
                    let r_pill = ((h - inset_y * 2.0) * 0.5).max(4.0);
                    let pill_rect = D2D_RECT_F {
                        left: if pl <= 1.0 {
                            0.0
                        } else {
                            (pl + inset_x).max(2.0)
                        },
                        top: inset_y,
                        right: (pr - inset_x).min(w - 2.0),
                        bottom: h - inset_y,
                    };
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: pill_rect,
                            radiusX: r_pill,
                            radiusY: r_pill,
                        },
                        &pressed_b,
                    );
                    draw_specular_rim(&self.surface, pill_rect, r_pill, &tokens, 0.50);
                }
            }

            // Smooth spring-gliding macOS 27 Liquid Glass hover capsule behind hovered menu or status item.
            // Suppressed whenever a menu/flyout is open (`active_zone_rect` / `popover_mgr.is_open()`)
            // so a mid-flight hover pill never freezes alongside the active tab pill during modal loops.
            let ha = self.hover_alpha.value.clamp(0.0, 1.0);
            if self.active_zone_rect.is_none()
                && !self.popover_mgr.is_open()
                && self.pressed_zone_bounds.is_none()
                && ha > 0.01
                && self.hover_right.value > self.hover_left.value + 2.0
            {
                let mut hover_c = blend_rgba([1.0, 1.0, 1.0, 0.16], [0.0, 0.0, 0.0, 0.09], lb);
                hover_c.a *= ha;
                if let Ok(hover_b) = self.surface.get_or_create_brush(hover_c) {
                    let inset_y = (3.0 * s).clamp(2.0, 5.5);
                    let r_pill = ((h - inset_y * 2.0) * 0.5).max(4.0);
                    let pill_rect = D2D_RECT_F {
                        left: if self.hover_left.value <= 1.0 {
                            0.0
                        } else {
                            self.hover_left.value.max(2.0)
                        },
                        top: inset_y,
                        right: self.hover_right.value.min(w - 2.0),
                        bottom: h - inset_y,
                    };
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: pill_rect,
                            radiusX: r_pill,
                            radiusY: r_pill,
                        },
                        &hover_b,
                    );
                    if ha > 0.25 {
                        draw_specular_rim(&self.surface, pill_rect, r_pill, &tokens, 0.42 * ha);
                    }
                }
            }

            // --- LEFT ZONE: ordered modules in TopBarZone::Left + Adaptive/Global Menu ---
            let mut left_x = 14.0 * s;
            let left_zone_mods = self.modules_cfg.zone_ordered(TopBarZone::Left);
            let center_zone_mods = self.modules_cfg.zone_ordered(TopBarZone::Center);
            let right_zone_mods = self.modules_cfg.zone_ordered(TopBarZone::Right);

            let clock_measured = self
                .surface
                .measure_text_width(&self.telemetry.clock_str, &font_clock_center);
            let clock_w = (clock_measured + 14.0 * s).clamp(88.0 * s, 240.0 * s);
            let show_clock = self.modules_cfg.is_visible(TopBarModuleId::Clock, true);
            let clock_zone = self.modules_cfg.zone_of(TopBarModuleId::Clock);
            let center_clock = show_clock && clock_zone == TopBarZone::Center;

            // Render any modules assigned to Left zone (Logo, ActiveApp, or user-dragged modules)
            for mod_id in &left_zone_mods {
                match *mod_id {
                    TopBarModuleId::Logo => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Logo, true) {
                            let is_first_left = self.zones.is_empty();
                            let logo_cx = left_x + 7.0 * s;
                            let logo_cy = h * 0.5;
                            let _ = draw_vec_glass_emblem(
                                &self.surface,
                                logo_cx,
                                logo_cy,
                                15.0 * s,
                                text_c,
                            );
                            // Fitts's Law: when the Start / GlassShell button is the leftmost
                            // TopBar item, extend its hit-zone flush to x = 0.0 so throwing the
                            // cursor into the top-left screen corner always activates it.
                            self.zones.push(HitZone {
                                left: if is_first_left {
                                    0.0
                                } else {
                                    (left_x - 7.0 * s).max(2.0)
                                },
                                right: left_x + 21.0 * s,
                                kind: HitZoneKind::SystemLogo,
                            });
                            left_x += 30.0 * s;
                        }
                    }
                    TopBarModuleId::ActiveApp => {
                        if self.modules_cfg.is_visible(TopBarModuleId::ActiveApp, true) {
                            let app_measured = self
                                .surface
                                .measure_text_width(&self.telemetry.app_name, &font_bold)
                                .clamp(34.0 * s, 210.0 * s);
                            let app_w: Vec<u16> = self.telemetry.app_name.encode_utf16().collect();
                            ctx.DrawText(
                                &app_w,
                                &font_bold,
                                &D2D_RECT_F {
                                    left: left_x,
                                    top: 0.0,
                                    right: left_x + app_measured + 4.0 * s,
                                    bottom: h,
                                },
                                &text_b,
                                D2D1_DRAW_TEXT_OPTIONS_NONE,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                            self.zones.push(HitZone {
                                left: (left_x - 6.0 * s).max(4.0 * s),
                                right: left_x + app_measured + 6.0 * s,
                                kind: HitZoneKind::ActiveApp,
                            });
                            left_x += app_measured + 13.0 * s;
                        }
                    }
                    TopBarModuleId::Clock => {
                        if show_clock && !center_clock {
                            let cw: Vec<u16> = self.telemetry.clock_str.encode_utf16().collect();
                            ctx.DrawText(
                                &cw,
                                &font_clock_center,
                                &D2D_RECT_F { left: left_x, top: 0.0, right: left_x + clock_w, bottom: h },
                                &text_b,
                                D2D1_DRAW_TEXT_OPTIONS_NONE,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 3.0 * s,
                                right: left_x + clock_w + 3.0 * s,
                                kind: HitZoneKind::Clock,
                            });
                            left_x += clock_w + 10.0 * s;
                        }
                    }
                    TopBarModuleId::Search => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Search, true) {
                            let iw = 16.0 * s;
                            let _ = draw_vec_search(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                14.5 * s,
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::Search,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::ControlCenter => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::ControlCenter, true)
                        {
                            let iw = 18.0 * s;
                            let _ = draw_vec_control_center(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                16.0 * s,
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::ControlCenter,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::Volume => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Volume, true) {
                            let iw = 18.0 * s;
                            let _ = draw_vec_speaker(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                15.5 * s,
                                text_c,
                                self.telemetry.muted,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::Volume,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::Wifi => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Wifi, true) {
                            let iw = 16.0 * s;
                            let wc = if self.telemetry.wifi_on {
                                text_c
                            } else {
                                muted_c
                            };
                            let _ = draw_vec_wifi(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                15.5 * s,
                                wc,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::Wifi,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::Bluetooth => {
                        if self.modules_cfg.is_visible(
                            TopBarModuleId::Bluetooth,
                            self.telemetry.bt_on || self.telemetry.bt_has_connected,
                        ) {
                            let iw = 15.0 * s;
                            let bc = if self.telemetry.bt_on {
                                text_c
                            } else {
                                muted_c
                            };
                            let _ = draw_vec_bluetooth_ex(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                14.5 * s,
                                bc,
                                self.telemetry.bt_on,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::Bluetooth,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::Display => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Display, true) {
                            let iw = 16.0 * s;
                            let _ = draw_vec_display(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                15.5 * s,
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::Display,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::KeepAwake => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::KeepAwake, self.telemetry.keep_awake)
                        {
                            let iw = 15.0 * s;
                            let kc = if self.telemetry.keep_awake {
                                accent_c
                            } else {
                                muted_c
                            };
                            let _ = draw_vec_coffee(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                14.0 * s,
                                kc,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::KeepAwake,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::Microphone => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::Microphone, self.telemetry.mic_usage.active)
                        {
                            let iw = 15.0 * s;
                            let mc = if self.telemetry.mic_muted {
                                muted_c
                            } else {
                                text_c
                            };
                            let _ = draw_vec_mic(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                14.5 * s,
                                mc,
                                self.telemetry.mic_muted,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::Microphone,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::KeyboardLayout => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::KeyboardLayout, true)
                        {
                            let bw = 25.5 * s;
                            let bh = 16.5 * s;
                            let top = (h - bh) * 0.5;
                            let br = D2D_RECT_F {
                                left: left_x,
                                top,
                                right: left_x + bw,
                                bottom: top + bh,
                            };
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: br,
                                    radiusX: 4.5 * s,
                                    radiusY: 4.5 * s,
                                },
                                &pill_b,
                            );
                            let lw: Vec<u16> = self.telemetry.layout_code.encode_utf16().collect();
                            ctx.DrawText(&lw, &font_badge, &br, &text_b, D2D1_DRAW_TEXT_OPTIONS_NONE, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + bw + 4.0 * s,
                                kind: HitZoneKind::KeyboardLayout,
                            });
                            left_x += bw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::Battery => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::Battery, self.telemetry.battery.is_some())
                        {
                            if let Some((pct, charging, saver)) = self.telemetry.battery {
                                let mode = self.config.battery.effective_display_mode();
                                let show_icon = mode != BatteryDisplayMode::PercentOnly;
                                let show_pct = mode != BatteryDisplayMode::IconOnly;
                                let start_x = left_x;
                                let bat_col = if self.config.battery.colorize_icon {
                                    if charging {
                                        Some(D2D1_COLOR_F {
                                            r: 0.20,
                                            g: 0.84,
                                            b: 0.46,
                                            a: 0.96,
                                        })
                                    } else if pct <= 20 {
                                        Some(D2D1_COLOR_F {
                                            r: 0.96,
                                            g: 0.30,
                                            b: 0.26,
                                            a: 0.96,
                                        })
                                    } else if saver {
                                        Some(D2D1_COLOR_F {
                                            r: 0.98,
                                            g: 0.72,
                                            b: 0.18,
                                            a: 0.96,
                                        })
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                };
                                if show_pct {
                                    let lbl = format!("{pct}%");
                                    let pw =
                                        self.surface.measure_text_width(&lbl, &font_reg) + 3.0 * s;
                                    let lw: Vec<u16> = lbl.encode_utf16().collect();
                                    let pct_br = if !show_icon {
                                        bat_col
                                            .and_then(|c| self.surface.get_or_create_brush(c).ok())
                                    } else {
                                        None
                                    };
                                    ctx.DrawText(
                                        &lw,
                                        &font_reg,
                                        &D2D_RECT_F { left: left_x, top: 0.0, right: left_x + pw, bottom: h },
                                        pct_br.as_ref().unwrap_or(&text_b),
                                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                    );
                                    left_x += pw + if show_icon { 3.0 * s } else { 0.0 };
                                }
                                if show_icon {
                                    let bat_w = 24.0 * s;
                                    let bat_h = 11.0 * s;
                                    let bat_top = (h - bat_h) * 0.5;
                                    ctx.DrawRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: left_x,
                                                top: bat_top,
                                                right: left_x + bat_w - 3.0 * s,
                                                bottom: bat_top + bat_h,
                                            },
                                            radiusX: 2.5 * s,
                                            radiusY: 2.5 * s,
                                        },
                                        &text_b,
                                        (1.1 * s).clamp(1.0, 2.0),
                                        None,
                                    );
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: left_x + bat_w - 2.0 * s,
                                                top: bat_top + 3.0 * s,
                                                right: left_x + bat_w,
                                                bottom: bat_top + bat_h - 3.0 * s,
                                            },
                                            radiusX: 0.8 * s,
                                            radiusY: 0.8 * s,
                                        },
                                        &text_b,
                                    );
                                    let fill_brush_opt = bat_col
                                        .and_then(|c| self.surface.get_or_create_brush(c).ok());
                                    let fill_w =
                                        ((bat_w - 7.0 * s) * (pct as f32 / 100.0)).max(2.0 * s);
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: left_x + 2.0 * s,
                                                top: bat_top + 2.0 * s,
                                                right: left_x + 2.0 * s + fill_w,
                                                bottom: bat_top + bat_h - 2.0 * s,
                                            },
                                            radiusX: 1.0 * s,
                                            radiusY: 1.0 * s,
                                        },
                                        fill_brush_opt.as_ref().unwrap_or(&text_b),
                                    );
                                    left_x += bat_w;
                                }
                                self.zones.push(HitZone {
                                    left: start_x - 4.0 * s,
                                    right: left_x + 4.0 * s,
                                    kind: HitZoneKind::Battery,
                                });
                                left_x += 10.0 * s;
                            }
                        }
                    }
                    TopBarModuleId::Weather => {
                        if self.weather_module_visible() {
                            let (w_icon, w_txt) = self.resolve_weather_pill_display();
                            let txt_w = self.surface.measure_text_width(&w_txt, &font_reg);
                            let icon_sp = 16.0 * s;
                            let pill_w = (icon_sp + txt_w + 10.0 * s).clamp(38.0 * s, 96.0 * s);
                            draw_weather_glyph(
                                &self.surface,
                                w_icon,
                                left_x + 9.0 * s,
                                h * 0.5,
                                13.5 * s,
                                text_c,
                                tokens.accent,
                            );
                            let ww: Vec<u16> = w_txt.encode_utf16().collect();
                            ctx.DrawText(
                                &ww,
                                &font_reg,
                                &D2D_RECT_F {
                                    left: left_x + icon_sp + 2.0 * s,
                                    top: 0.0,
                                    right: left_x + pill_w,
                                    bottom: h,
                                },
                                &text_b,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 3.5 * s,
                                right: left_x + pill_w + 3.5 * s,
                                kind: HitZoneKind::Weather,
                            });
                            left_x += pill_w + 10.5 * s;
                        }
                    }
                    TopBarModuleId::AudioEqualizer => {
                        let media_playing = self
                            .telemetry
                            .media
                            .as_ref()
                            .map(|m| m.is_playing && m.has_track())
                            .unwrap_or(false);
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::AudioEqualizer, media_playing)
                        {
                            let pill_w = 26.0 * s;
                            let pill_r = D2D_RECT_F {
                                left: left_x,
                                top: 3.5 * s,
                                right: left_x + pill_w,
                                bottom: h - 3.5 * s,
                            };
                            let pill_rr = D2D1_ROUNDED_RECT {
                                rect: pill_r,
                                radiusX: (h - 7.0 * s) * 0.5,
                                radiusY: (h - 7.0 * s) * 0.5,
                            };
                            ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                            ctx.DrawRoundedRectangle(&pill_rr, &pill_border_b, 0.65, None);
                            let (levels, real_cap) = audio_viz_levels();
                            let eq_col = if media_playing {
                                color_with_alpha(tokens.accent, 0.95)
                            } else {
                                muted_c
                            };
                            draw_topbar_eq_bars(
                                &self.surface,
                                left_x + (pill_w - 12.8 * s) * 0.5,
                                h * 0.5,
                                (h - 11.0 * s).max(8.0 * s),
                                s,
                                levels,
                                real_cap,
                                media_playing,
                                self.eq_phase,
                                eq_col,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 2.5 * s,
                                right: left_x + pill_w + 2.5 * s,
                                kind: HitZoneKind::MediaPopup,
                            });
                            left_x += pill_w + 10.5 * s;
                        }
                    }
                    TopBarModuleId::MediaPlayer | TopBarModuleId::SystemTray => {}
                }
            }

            // Compute Center zone items (any module placed in Center + centered clock)
            let mut center_items: Vec<(TopBarModuleId, f32)> = Vec::new();
            for mod_id in &center_zone_mods {
                let mw = match *mod_id {
                    TopBarModuleId::Clock if show_clock => Some(clock_w),
                    TopBarModuleId::Logo
                        if self.modules_cfg.is_visible(TopBarModuleId::Logo, true) =>
                    {
                        Some(20.0 * s)
                    }
                    TopBarModuleId::ActiveApp
                        if self.modules_cfg.is_visible(TopBarModuleId::ActiveApp, true) =>
                    {
                        Some(
                            self.surface
                                .measure_text_width(&self.telemetry.app_name, &font_bold)
                                .clamp(34.0 * s, 180.0 * s),
                        )
                    }
                    TopBarModuleId::Search
                        if self.modules_cfg.is_visible(TopBarModuleId::Search, true) =>
                    {
                        Some(18.0 * s)
                    }
                    TopBarModuleId::ControlCenter
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::ControlCenter, true) =>
                    {
                        Some(20.0 * s)
                    }
                    TopBarModuleId::Volume
                        if self.modules_cfg.is_visible(TopBarModuleId::Volume, true) =>
                    {
                        Some(18.0 * s)
                    }
                    TopBarModuleId::Wifi
                        if self.modules_cfg.is_visible(TopBarModuleId::Wifi, true) =>
                    {
                        Some(18.0 * s)
                    }
                    TopBarModuleId::Bluetooth
                        if self.modules_cfg.is_visible(
                            TopBarModuleId::Bluetooth,
                            self.telemetry.bt_on || self.telemetry.bt_has_connected,
                        ) =>
                    {
                        Some(16.0 * s)
                    }
                    TopBarModuleId::Display
                        if self.modules_cfg.is_visible(TopBarModuleId::Display, true) =>
                    {
                        Some(18.0 * s)
                    }
                    TopBarModuleId::KeepAwake
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::KeepAwake, self.telemetry.keep_awake) =>
                    {
                        Some(16.0 * s)
                    }
                    TopBarModuleId::Microphone
                        if self.modules_cfg.is_visible(
                            TopBarModuleId::Microphone,
                            self.telemetry.mic_usage.active,
                        ) =>
                    {
                        Some(16.0 * s)
                    }
                    TopBarModuleId::KeyboardLayout
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::KeyboardLayout, true) =>
                    {
                        Some(26.0 * s)
                    }
                    TopBarModuleId::Battery
                        if self.modules_cfg.is_visible(
                            TopBarModuleId::Battery,
                            self.telemetry.battery.is_some(),
                        ) && self.telemetry.battery.is_some() =>
                    {
                        let pct = self.telemetry.battery.map(|b| b.0).unwrap_or(100);
                        let lbl = format!("{pct}%");
                        let pw = self.surface.measure_text_width(&lbl, &font_reg) + 3.0 * s;
                        let w = match self.config.battery.effective_display_mode() {
                            BatteryDisplayMode::IconAndPercent => pw + 3.0 * s + 24.0 * s,
                            BatteryDisplayMode::IconOnly => 24.0 * s,
                            BatteryDisplayMode::PercentOnly => pw,
                        };
                        Some(w)
                    }
                    TopBarModuleId::Weather if self.weather_module_visible() => {
                        let (_, w_txt) = self.resolve_weather_pill_display();
                        let txt_w = self.surface.measure_text_width(&w_txt, &font_reg);
                        Some((16.0 * s + txt_w + 10.0 * s).clamp(38.0 * s, 96.0 * s))
                    }
                    TopBarModuleId::AudioEqualizer => {
                        let media_playing = self
                            .telemetry
                            .media
                            .as_ref()
                            .map(|m| m.is_playing && m.has_track())
                            .unwrap_or(false);
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::AudioEqualizer, media_playing)
                        {
                            Some(26.0 * s)
                        } else {
                            None
                        }
                    }
                    TopBarModuleId::MediaPlayer => {
                        let media_active = self
                            .telemetry
                            .media
                            .as_ref()
                            .map(|m| m.has_track())
                            .unwrap_or(false);
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::MediaPlayer, media_active)
                            && media_active
                        {
                            Some(170.0 * s)
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                if let Some(item_w) = mw {
                    center_items.push((*mod_id, item_w));
                }
            }
            if center_clock
                && !center_items
                    .iter()
                    .any(|(id, _)| *id == TopBarModuleId::Clock)
            {
                center_items.push((TopBarModuleId::Clock, clock_w));
            }
            let center_gap = 10.0 * s;
            let total_center_w: f32 = center_items.iter().map(|(_, cw)| *cw).sum::<f32>()
                + center_gap * center_items.len().saturating_sub(1) as f32;
            let has_center = !center_items.is_empty();
            let center_group_left = (w - total_center_w) * 0.5;
            let center_group_right = center_group_left + total_center_w;

            if self.config.topbar.show_global_menu {
                let max_left_x = if has_center {
                    center_group_left - 14.0 * s
                } else {
                    w * 0.54
                };
                let item_pad = 10.0 * s;
                let item_gap = 3.0 * s;

                let use_uia_global = !has_curated_preset_menus(&self.telemetry.exe_stem)
                    && self.telemetry.menu_hwnd != 0
                    && (self.last_fg_hwnd == 0 || self.telemetry.menu_hwnd == self.last_fg_hwnd)
                    && !self.telemetry.menu_items.is_empty();

                if use_uia_global {
                    for item in &self.telemetry.menu_items {
                        let tw = self
                            .surface
                            .measure_text_width(&item.title, &font_menu_center);
                        let iw = (tw + item_pad * 2.0).clamp(28.0 * s, 140.0 * s);
                        if left_x + iw > max_left_x {
                            break;
                        }
                        let mw: Vec<u16> = item.title.encode_utf16().collect();
                        ctx.DrawText(
                            &mw,
                            &font_menu_center,
                            &D2D_RECT_F {
                                left: left_x,
                                top: 0.0,
                                right: left_x + iw,
                                bottom: h,
                            },
                            &muted_b,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                        self.zones.push(HitZone {
                            left: left_x,
                            right: left_x + iw,
                            kind: HitZoneKind::GlobalMenu {
                                hwnd: self.telemetry.menu_hwnd,
                                index: item.index,
                            },
                        });
                        left_x += iw + item_gap;
                    }
                } else {
                    // Authentic macOS-style app menus with pixel-exact symmetric hover pills
                    let presets = app_preset_menus(&self.telemetry.exe_stem, self.lang);
                    for (label, cmd) in presets {
                        let tw = self.surface.measure_text_width(label, &font_menu_center);
                        let iw = (tw + item_pad * 2.0).clamp(30.0 * s, 140.0 * s);
                        if left_x + iw > max_left_x {
                            break;
                        }
                        let mw: Vec<u16> = label.encode_utf16().collect();
                        ctx.DrawText(
                            &mw,
                            &font_menu_center,
                            &D2D_RECT_F {
                                left: left_x,
                                top: 0.0,
                                right: left_x + iw,
                                bottom: h,
                            },
                            &muted_b,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                        self.zones.push(HitZone {
                            left: left_x,
                            right: left_x + iw,
                            kind: HitZoneKind::PresetMenu(cmd),
                        });
                        left_x += iw + item_gap;
                    }
                }
            }

            // --- CENTER ZONE ---
            self.notch_center_left_dip = w * 0.5 - 64.0 * s;
            self.notch_center_right_dip = w * 0.5 + 64.0 * s;
            self.notch_inline_anchor_x_dip = w * 0.5 + 72.0 * s;
            if has_center {
                let mut cx = center_group_left;
                let mut group_end = center_group_left;
                for (mod_id, item_w) in &center_items {
                    match *mod_id {
                        TopBarModuleId::Clock => {
                            let cw: Vec<u16> = self.telemetry.clock_str.encode_utf16().collect();
                            ctx.DrawText(
                                &cw,
                                &font_clock_center,
                                &D2D_RECT_F { left: cx, top: 0.0, right: cx + *item_w, bottom: h },
                                &text_b,
                                D2D1_DRAW_TEXT_OPTIONS_NONE,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                            self.zones.push(HitZone {
                                left: cx - 2.0 * s,
                                right: cx + *item_w + 2.0 * s,
                                kind: HitZoneKind::Clock,
                            });
                        }
                        TopBarModuleId::Logo => {
                            let _ = draw_vec_glass_emblem(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                15.0 * s,
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::SystemLogo,
                            });
                        }
                        TopBarModuleId::ActiveApp => {
                            let app_w: Vec<u16> = self.telemetry.app_name.encode_utf16().collect();
                            ctx.DrawText(&app_w, &font_bold, &D2D_RECT_F { left: cx, top: 0.0, right: cx + *item_w, bottom: h }, &text_b, D2D1_DRAW_TEXT_OPTIONS_CLIP, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::ActiveApp,
                            });
                        }
                        TopBarModuleId::Search => {
                            let _ = draw_vec_search(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                14.5 * s,
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::Search,
                            });
                        }
                        TopBarModuleId::ControlCenter => {
                            let _ = draw_vec_control_center(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                16.0 * s,
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::ControlCenter,
                            });
                        }
                        TopBarModuleId::Volume => {
                            let _ = draw_vec_speaker(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                15.5 * s,
                                text_c,
                                self.telemetry.muted,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::Volume,
                            });
                        }
                        TopBarModuleId::Wifi => {
                            let wc = if self.telemetry.wifi_on {
                                text_c
                            } else {
                                muted_c
                            };
                            let _ = draw_vec_wifi(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                15.5 * s,
                                wc,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::Wifi,
                            });
                        }
                        TopBarModuleId::Bluetooth => {
                            let bc = if self.telemetry.bt_on {
                                text_c
                            } else {
                                muted_c
                            };
                            let _ = draw_vec_bluetooth_ex(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                14.5 * s,
                                bc,
                                self.telemetry.bt_on,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::Bluetooth,
                            });
                        }
                        TopBarModuleId::Display => {
                            let _ = draw_vec_display(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                15.5 * s,
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::Display,
                            });
                        }
                        TopBarModuleId::KeepAwake => {
                            let kc = if self.telemetry.keep_awake {
                                accent_c
                            } else {
                                muted_c
                            };
                            let _ = draw_vec_coffee(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                14.0 * s,
                                kc,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::KeepAwake,
                            });
                        }
                        TopBarModuleId::Microphone => {
                            let mc = if self.telemetry.mic_muted {
                                muted_c
                            } else {
                                text_c
                            };
                            let _ = draw_vec_mic(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                14.5 * s,
                                mc,
                                self.telemetry.mic_muted,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::Microphone,
                            });
                        }
                        TopBarModuleId::KeyboardLayout => {
                            let bh = 16.5 * s;
                            let top = (h - bh) * 0.5;
                            let br = D2D_RECT_F {
                                left: cx,
                                top,
                                right: cx + *item_w,
                                bottom: top + bh,
                            };
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: br,
                                    radiusX: 4.5 * s,
                                    radiusY: 4.5 * s,
                                },
                                &pill_b,
                            );
                            let lw: Vec<u16> = self.telemetry.layout_code.encode_utf16().collect();
                            ctx.DrawText(&lw, &font_badge, &br, &text_b, D2D1_DRAW_TEXT_OPTIONS_NONE, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::KeyboardLayout,
                            });
                        }
                        TopBarModuleId::Battery => {
                            if let Some((pct, charging, saver)) = self.telemetry.battery {
                                let mode = self.config.battery.effective_display_mode();
                                let show_icon = mode != BatteryDisplayMode::PercentOnly;
                                let show_pct = mode != BatteryDisplayMode::IconOnly;
                                let bat_col = if self.config.battery.colorize_icon {
                                    if charging {
                                        Some(D2D1_COLOR_F {
                                            r: 0.20,
                                            g: 0.84,
                                            b: 0.46,
                                            a: 0.96,
                                        })
                                    } else if pct <= 20 {
                                        Some(D2D1_COLOR_F {
                                            r: 0.96,
                                            g: 0.30,
                                            b: 0.26,
                                            a: 0.96,
                                        })
                                    } else if saver {
                                        Some(D2D1_COLOR_F {
                                            r: 0.98,
                                            g: 0.72,
                                            b: 0.18,
                                            a: 0.96,
                                        })
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                };
                                let mut draw_x = cx;
                                if show_pct {
                                    let lbl = format!("{pct}%");
                                    let pw =
                                        self.surface.measure_text_width(&lbl, &font_reg) + 3.0 * s;
                                    let lw: Vec<u16> = lbl.encode_utf16().collect();
                                    let pct_br = if !show_icon {
                                        bat_col
                                            .and_then(|c| self.surface.get_or_create_brush(c).ok())
                                    } else {
                                        None
                                    };
                                    ctx.DrawText(
                                        &lw,
                                        &font_reg,
                                        &D2D_RECT_F { left: draw_x, top: 0.0, right: draw_x + pw, bottom: h },
                                        pct_br.as_ref().unwrap_or(&text_b),
                                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                    );
                                    draw_x += pw + 3.0 * s;
                                }
                                if show_icon {
                                    let bat_w = 24.0 * s;
                                    let bat_h = 11.0 * s;
                                    let bat_top = (h - bat_h) * 0.5;
                                    ctx.DrawRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: draw_x,
                                                top: bat_top,
                                                right: draw_x + bat_w - 3.0 * s,
                                                bottom: bat_top + bat_h,
                                            },
                                            radiusX: 2.5 * s,
                                            radiusY: 2.5 * s,
                                        },
                                        &text_b,
                                        (1.1 * s).clamp(1.0, 2.0),
                                        None,
                                    );
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: draw_x + bat_w - 2.0 * s,
                                                top: bat_top + 3.0 * s,
                                                right: draw_x + bat_w,
                                                bottom: bat_top + bat_h - 3.0 * s,
                                            },
                                            radiusX: 0.8 * s,
                                            radiusY: 0.8 * s,
                                        },
                                        &text_b,
                                    );
                                    let fill_brush_opt = bat_col
                                        .and_then(|c| self.surface.get_or_create_brush(c).ok());
                                    let fill_w =
                                        ((bat_w - 7.0 * s) * (pct as f32 / 100.0)).max(2.0 * s);
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: draw_x + 2.0 * s,
                                                top: bat_top + 2.0 * s,
                                                right: draw_x + 2.0 * s + fill_w,
                                                bottom: bat_top + bat_h - 2.0 * s,
                                            },
                                            radiusX: 1.0 * s,
                                            radiusY: 1.0 * s,
                                        },
                                        fill_brush_opt.as_ref().unwrap_or(&text_b),
                                    );
                                }
                                self.zones.push(HitZone {
                                    left: cx - 4.0 * s,
                                    right: cx + *item_w + 4.0 * s,
                                    kind: HitZoneKind::Battery,
                                });
                            }
                        }
                        TopBarModuleId::AudioEqualizer => {
                            let media_playing = self
                                .telemetry
                                .media
                                .as_ref()
                                .map(|m| m.is_playing && m.has_track())
                                .unwrap_or(false);
                            if self
                                .modules_cfg
                                .is_visible(TopBarModuleId::AudioEqualizer, media_playing)
                            {
                                let pill_r = D2D_RECT_F {
                                    left: cx,
                                    top: 3.5 * s,
                                    right: cx + *item_w,
                                    bottom: h - 3.5 * s,
                                };
                                let pill_rr = D2D1_ROUNDED_RECT {
                                    rect: pill_r,
                                    radiusX: (h - 7.0 * s) * 0.5,
                                    radiusY: (h - 7.0 * s) * 0.5,
                                };
                                ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                ctx.DrawRoundedRectangle(&pill_rr, &pill_border_b, 0.65, None);
                                let (levels, real_cap) = audio_viz_levels();
                                let eq_col = if media_playing {
                                    color_with_alpha(tokens.accent, 0.95)
                                } else {
                                    muted_c
                                };
                                draw_topbar_eq_bars(
                                    &self.surface,
                                    cx + (*item_w - 12.8 * s) * 0.5,
                                    h * 0.5,
                                    (h - 11.0 * s).max(8.0 * s),
                                    s,
                                    levels,
                                    real_cap,
                                    media_playing,
                                    self.eq_phase,
                                    eq_col,
                                );
                                self.zones.push(HitZone {
                                    left: cx,
                                    right: cx + *item_w,
                                    kind: HitZoneKind::MediaPopup,
                                });
                            }
                        }
                        TopBarModuleId::MediaPlayer => {
                            if let Some(ref track) = self.telemetry.media {
                                if track.has_track() {
                                    let pill_r = D2D_RECT_F {
                                        left: cx,
                                        top: 3.5 * s,
                                        right: cx + *item_w,
                                        bottom: h - 3.5 * s,
                                    };
                                    let pill_rr = D2D1_ROUNDED_RECT {
                                        rect: pill_r,
                                        radiusX: 9.0 * s,
                                        radiusY: 9.0 * s,
                                    };
                                    ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                    ctx.DrawRoundedRectangle(&pill_rr, &pill_border_b, 0.65, None);
                                    let _ = draw_vec_music_note(
                                        &self.surface,
                                        cx + 12.0 * s,
                                        h * 0.5,
                                        11.5 * s,
                                        text_c,
                                    );
                                    let eq_reserve = if track.is_playing { 20.0 * s } else { 0.0 };
                                    let line = track.display_line(22);
                                    let lw: Vec<u16> = line.encode_utf16().collect();
                                    ctx.DrawText(&lw, &font_media, &D2D_RECT_F { left: cx + 22.0 * s, top: 0.0, right: cx + *item_w - 8.0 * s - eq_reserve, bottom: h }, &text_b, D2D1_DRAW_TEXT_OPTIONS_CLIP, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);
                                    if track.is_playing {
                                        let (levels, real_cap) = audio_viz_levels();
                                        draw_topbar_eq_bars(
                                            &self.surface,
                                            cx + *item_w - 19.0 * s,
                                            h * 0.5,
                                            (h - 12.0 * s).max(8.0 * s),
                                            s,
                                            levels,
                                            real_cap,
                                            true,
                                            self.eq_phase,
                                            color_with_alpha(tokens.accent, 0.92),
                                        );
                                    }
                                    self.zones.push(HitZone {
                                        left: cx,
                                        right: cx + *item_w,
                                        kind: HitZoneKind::MediaPopup,
                                    });
                                }
                            }
                        }
                        TopBarModuleId::Weather => {
                            if self.weather_module_visible() {
                                let (w_icon, w_txt) = self.resolve_weather_pill_display();
                                let icon_sp = 16.0 * s;
                                draw_weather_glyph(
                                    &self.surface,
                                    w_icon,
                                    cx + 9.0 * s,
                                    h * 0.5,
                                    13.5 * s,
                                    text_c,
                                    tokens.accent,
                                );
                                let ww: Vec<u16> = w_txt.encode_utf16().collect();
                                ctx.DrawText(
                                    &ww,
                                    &font_reg,
                                    &D2D_RECT_F {
                                        left: cx + icon_sp + 2.0 * s,
                                        top: 0.0,
                                        right: cx + *item_w,
                                        bottom: h,
                                    },
                                    &text_b,
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                );
                                self.zones.push(HitZone {
                                    left: cx - 3.5 * s,
                                    right: cx + *item_w + 3.5 * s,
                                    kind: HitZoneKind::Weather,
                                });
                            }
                        }
                        TopBarModuleId::SystemTray => {}
                    }
                    group_end = cx + *item_w;
                    cx += *item_w + center_gap;
                }
                self.notch_center_left_dip = center_group_left - 4.0 * s;
                self.notch_center_right_dip = group_end + 4.0 * s;
                self.notch_inline_anchor_x_dip = group_end + 8.0 * s;
            }

            // --- RIGHT SIDE (right-to-left, airy macOS 27 optical spacing scaled by `s`) ---
            let mut cursor_x = w - 14.0 * s;

            // 0. Corner "Show Desktop" hot-sliver: invisible at rest (zero right-edge artifact line),
            // revealing a subtle frosted glass capsule only while hovered.
            if self.config.topbar.show_desktop_strip {
                let strip_w = (7.0 * s).clamp(6.0, 11.0);
                let strip_left = w - strip_w;
                if self.hover_desktop_corner {
                    let hi_c = blend_rgba([1.0, 1.0, 1.0, 0.18], [0.0, 0.0, 0.0, 0.11], lb);
                    let sliver_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: strip_left + 1.0,
                            top: 3.5 * s,
                            right: w - 1.5,
                            bottom: h - 3.5 * s,
                        },
                        radiusX: 2.5 * s,
                        radiusY: 2.5 * s,
                    };
                    if let Ok(hi_b) = self.surface.get_or_create_brush(hi_c) {
                        ctx.FillRoundedRectangle(&sliver_rr, &hi_b);
                    }
                }
                self.zones.push(HitZone {
                    left: strip_left,
                    right: w,
                    kind: HitZoneKind::ShowDesktopCorner,
                });
                cursor_x = strip_left - 8.0 * s;
            }

            let min_right_x = if has_center {
                center_group_right + 16.0 * s
            } else {
                left_x + 18.0 * s
            };
            let mod_gap = 14.0 * s;
            let pill_gap = 15.5 * s;
            let hit_pad = 5.5 * s;
            let mut drew_tray_this_frame = false;

            for module_id in right_zone_mods.into_iter().rev() {
                if cursor_x <= min_right_x + 12.0 * s {
                    break;
                }
                match module_id {
                    TopBarModuleId::Clock => {
                        if show_clock && !center_clock {
                            let left = cursor_x - clock_w;
                            if left >= min_right_x {
                                let cw: Vec<u16> =
                                    self.telemetry.clock_str.encode_utf16().collect();
                                ctx.DrawText(
                                    &cw,
                                    &font_clock_center,
                                    &D2D_RECT_F { left, top: 0.0, right: cursor_x, bottom: h },
                                    &text_b,
                                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                );
                                self.zones.push(HitZone {
                                    left: left - 3.5 * s,
                                    right: cursor_x + 3.5 * s,
                                    kind: HitZoneKind::Clock,
                                });
                                cursor_x = left - pill_gap;
                            }
                        }
                    }
                    TopBarModuleId::Weather => {
                        if self.weather_module_visible() {
                            let (w_icon, w_txt) = self.resolve_weather_pill_display();
                            let txt_w = self.surface.measure_text_width(&w_txt, &font_reg);
                            let icon_sp = 16.0 * s;
                            let pill_w = (icon_sp + txt_w + 10.0 * s).clamp(38.0 * s, 96.0 * s);
                            let left = cursor_x - pill_w;
                            if left >= min_right_x {
                                draw_weather_glyph(
                                    &self.surface,
                                    w_icon,
                                    left + 9.0 * s,
                                    h * 0.5,
                                    13.5 * s,
                                    text_c,
                                    tokens.accent,
                                );
                                let ww: Vec<u16> = w_txt.encode_utf16().collect();
                                ctx.DrawText(
                                    &ww,
                                    &font_reg,
                                    &D2D_RECT_F {
                                        left: left + icon_sp + 2.0 * s,
                                        top: 0.0,
                                        right: cursor_x,
                                        bottom: h,
                                    },
                                    &text_b,
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                );
                                self.zones.push(HitZone {
                                    left: left - 3.5 * s,
                                    right: cursor_x + 3.5 * s,
                                    kind: HitZoneKind::Weather,
                                });
                                cursor_x = left - pill_gap;
                            }
                        }
                    }
                    TopBarModuleId::ControlCenter => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::ControlCenter, true)
                        {
                            let icon_w = 18.0 * s;
                            let left = cursor_x - icon_w;
                            if left >= min_right_x {
                                let _ = draw_vec_control_center(
                                    &self.surface,
                                    left + icon_w * 0.5,
                                    h * 0.5,
                                    16.0 * s,
                                    text_c,
                                );
                                self.zones.push(HitZone {
                                    left: left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::ControlCenter,
                                });
                                cursor_x = left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::Search => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Search, true) {
                            let icon_w = 16.0 * s;
                            let left = cursor_x - icon_w;
                            if left >= min_right_x {
                                let _ = draw_vec_search(
                                    &self.surface,
                                    left + icon_w * 0.5,
                                    h * 0.5,
                                    14.5 * s,
                                    text_c,
                                );
                                self.zones.push(HitZone {
                                    left: left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::Search,
                                });
                                cursor_x = left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::KeyboardLayout => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::KeyboardLayout, true)
                        {
                            let badge_w = 25.5 * s;
                            let badge_h = 16.5 * s;
                            let left = cursor_x - badge_w;
                            if left >= min_right_x {
                                let top = (h - badge_h) * 0.5;
                                let badge_rect = D2D_RECT_F {
                                    left,
                                    top,
                                    right: left + badge_w,
                                    bottom: top + badge_h,
                                };
                                let badge_r = 5.5 * s;
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: badge_rect,
                                        radiusX: badge_r,
                                        radiusY: badge_r,
                                    },
                                    &pill_b,
                                );
                                ctx.DrawRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: D2D_RECT_F {
                                            left: badge_rect.left + 0.4,
                                            top: badge_rect.top + 0.4,
                                            right: badge_rect.right - 0.4,
                                            bottom: badge_rect.bottom - 0.4,
                                        },
                                        radiusX: (badge_r - 0.35).max(1.5),
                                        radiusY: (badge_r - 0.35).max(1.5),
                                    },
                                    &pill_border_b,
                                    (0.7 * s).clamp(0.65, 1.0),
                                    None,
                                );
                                let lw: Vec<u16> =
                                    self.telemetry.layout_code.encode_utf16().collect();
                                ctx.DrawText(
                                    &lw,
                                    &font_badge,
                                    &badge_rect,
                                    &text_b,
                                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                );
                                self.zones.push(HitZone {
                                    left: left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::KeyboardLayout,
                                });
                                cursor_x = left - pill_gap;
                            }
                        }
                    }
                    TopBarModuleId::Volume => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Volume, true) {
                            let icon_w = 18.0 * s;
                            let left = cursor_x - icon_w;
                            if left >= min_right_x {
                                let _ = draw_vec_speaker(
                                    &self.surface,
                                    left + icon_w * 0.5,
                                    h * 0.5,
                                    15.5 * s,
                                    text_c,
                                    self.telemetry.muted,
                                );
                                self.zones.push(HitZone {
                                    left: left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::Volume,
                                });
                                cursor_x = left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::Battery => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::Battery, self.telemetry.battery.is_some())
                        {
                            if let Some((pct, charging, saver)) = self.telemetry.battery {
                                let mode = self.config.battery.effective_display_mode();
                                let show_icon = mode != BatteryDisplayMode::PercentOnly;
                                let show_pct = mode != BatteryDisplayMode::IconOnly;
                                let fill_color = if self.config.battery.colorize_icon {
                                    if charging {
                                        Some(D2D1_COLOR_F {
                                            r: 0.20,
                                            g: 0.84,
                                            b: 0.46,
                                            a: 0.96,
                                        })
                                    } else if pct <= 20 {
                                        Some(D2D1_COLOR_F {
                                            r: 0.96,
                                            g: 0.30,
                                            b: 0.26,
                                            a: 0.96,
                                        })
                                    } else if saver {
                                        Some(D2D1_COLOR_F {
                                            r: 0.98,
                                            g: 0.72,
                                            b: 0.18,
                                            a: 0.96,
                                        })
                                    } else {
                                        None
                                    }
                                } else {
                                    None
                                };
                                let pct_str = format!("{pct}%");
                                let pct_w = if show_pct {
                                    self.surface.measure_text_width(&pct_str, &font_reg) + 3.0 * s
                                } else {
                                    0.0
                                };
                                let bat_w = if show_icon { 24.0 * s } else { 0.0 };
                                let gap_w = if show_icon && show_pct { 3.0 * s } else { 0.0 };
                                let total_w = pct_w + gap_w + bat_w;
                                let left_edge = cursor_x - total_w;
                                if left_edge >= min_right_x {
                                    if show_icon {
                                        let bat_h = 11.0 * s;
                                        let bat_left = cursor_x - bat_w;
                                        let bat_top = (h - bat_h) * 0.5;
                                        ctx.DrawRoundedRectangle(
                                            &D2D1_ROUNDED_RECT {
                                                rect: D2D_RECT_F {
                                                    left: bat_left,
                                                    top: bat_top,
                                                    right: bat_left + bat_w - 3.0 * s,
                                                    bottom: bat_top + bat_h,
                                                },
                                                radiusX: 2.5 * s,
                                                radiusY: 2.5 * s,
                                            },
                                            &text_b,
                                            (1.1 * s).clamp(1.0, 2.0),
                                            None,
                                        );
                                        ctx.FillRoundedRectangle(
                                            &D2D1_ROUNDED_RECT {
                                                rect: D2D_RECT_F {
                                                    left: bat_left + bat_w - 2.0 * s,
                                                    top: bat_top + 3.0 * s,
                                                    right: bat_left + bat_w,
                                                    bottom: bat_top + bat_h - 3.0 * s,
                                                },
                                                radiusX: 0.8 * s,
                                                radiusY: 0.8 * s,
                                            },
                                            &text_b,
                                        );
                                        let fill_brush_opt = fill_color
                                            .and_then(|c| self.surface.get_or_create_brush(c).ok());
                                        let fill_w =
                                            ((bat_w - 7.0 * s) * (pct as f32 / 100.0)).max(2.0 * s);
                                        ctx.FillRoundedRectangle(
                                            &D2D1_ROUNDED_RECT {
                                                rect: D2D_RECT_F {
                                                    left: bat_left + 2.0 * s,
                                                    top: bat_top + 2.0 * s,
                                                    right: bat_left + 2.0 * s + fill_w,
                                                    bottom: bat_top + bat_h - 2.0 * s,
                                                },
                                                radiusX: 1.0 * s,
                                                radiusY: 1.0 * s,
                                            },
                                            fill_brush_opt.as_ref().unwrap_or(&text_b),
                                        );
                                        if charging {
                                            let sym_c = if self.config.battery.colorize_icon
                                                || light_surface
                                            {
                                                white_c
                                            } else {
                                                D2D1_COLOR_F {
                                                    r: 0.08,
                                                    g: 0.10,
                                                    b: 0.14,
                                                    a: 0.96,
                                                }
                                            };
                                            let bcx = bat_left + (bat_w - 3.0 * s) * 0.5;
                                            let bcy = bat_top + bat_h * 0.5;
                                            if pct >= 80 {
                                                let _ = draw_vec_plug(
                                                    &self.surface,
                                                    bcx,
                                                    bcy,
                                                    bat_h * 0.92,
                                                    sym_c,
                                                );
                                            } else {
                                                let _ = draw_vec_bolt(
                                                    &self.surface,
                                                    bcx,
                                                    bcy,
                                                    bat_h * 0.92,
                                                    sym_c,
                                                );
                                            }
                                        }
                                    }
                                    if show_pct {
                                        let pct_right = if show_icon {
                                            cursor_x - bat_w - 2.0 * s
                                        } else {
                                            cursor_x
                                        };
                                        let pct_br = if !show_icon {
                                            fill_color.and_then(|c| {
                                                self.surface.get_or_create_brush(c).ok()
                                            })
                                        } else {
                                            None
                                        };
                                        let pw: Vec<u16> = pct_str.encode_utf16().collect();
                                        ctx.DrawText(
                                            &pw,
                                            &font_reg,
                                            &D2D_RECT_F {
                                                left: left_edge,
                                                top: 0.0,
                                                right: pct_right,
                                                bottom: h,
                                            },
                                            pct_br.as_ref().unwrap_or(&text_b),
                                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                        );
                                    }
                                    self.zones.push(HitZone {
                                        left: left_edge - hit_pad,
                                        right: cursor_x + hit_pad,
                                        kind: HitZoneKind::Battery,
                                    });
                                    cursor_x = left_edge - pill_gap;
                                }
                            }
                        }
                    }
                    TopBarModuleId::Display => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Display, true) {
                            let d_w = 16.0 * s;
                            let d_left = cursor_x - d_w;
                            if d_left >= min_right_x {
                                let _ = draw_vec_display(
                                    &self.surface,
                                    d_left + d_w * 0.5,
                                    h * 0.5,
                                    15.5 * s,
                                    text_c,
                                );
                                self.zones.push(HitZone {
                                    left: d_left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::Display,
                                });
                                cursor_x = d_left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::Wifi => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Wifi, true) {
                            let wifi_w = 16.0 * s;
                            let wifi_left = cursor_x - wifi_w;
                            if wifi_left >= min_right_x {
                                if !self.telemetry.has_wifi_adapter
                                    && self.telemetry.ethernet_connected
                                {
                                    let _ = draw_vec_ethernet(
                                        &self.surface,
                                        wifi_left + wifi_w * 0.5,
                                        h * 0.5,
                                        15.0 * s,
                                        text_c,
                                    );
                                } else {
                                    let wifi_c = if self.telemetry.wifi_on {
                                        text_c
                                    } else {
                                        muted_c
                                    };
                                    let _ = draw_vec_wifi(
                                        &self.surface,
                                        wifi_left + wifi_w * 0.5,
                                        h * 0.5,
                                        15.5 * s,
                                        wifi_c,
                                    );
                                }
                                self.zones.push(HitZone {
                                    left: wifi_left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::Wifi,
                                });
                                cursor_x = wifi_left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::Bluetooth => {
                        if self.modules_cfg.is_visible(
                            TopBarModuleId::Bluetooth,
                            self.telemetry.bt_on || self.telemetry.bt_has_connected,
                        ) {
                            let bt_w = 15.0 * s;
                            let bt_left = cursor_x - bt_w;
                            if bt_left >= min_right_x {
                                let bt_c = if self.telemetry.bt_on {
                                    text_c
                                } else {
                                    muted_c
                                };
                                let _ = draw_vec_bluetooth_ex(
                                    &self.surface,
                                    bt_left + bt_w * 0.5,
                                    h * 0.5,
                                    14.5 * s,
                                    bt_c,
                                    self.telemetry.bt_on,
                                );
                                self.zones.push(HitZone {
                                    left: bt_left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::Bluetooth,
                                });
                                cursor_x = bt_left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::KeepAwake => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::KeepAwake, self.telemetry.keep_awake)
                        {
                            let ka_w = 15.0 * s;
                            let ka_left = cursor_x - ka_w;
                            if ka_left >= min_right_x {
                                let ka_c = if self.telemetry.keep_awake {
                                    accent_c
                                } else {
                                    muted_c
                                };
                                let _ = draw_vec_coffee(
                                    &self.surface,
                                    ka_left + ka_w * 0.5,
                                    h * 0.5,
                                    14.0 * s,
                                    ka_c,
                                );
                                self.zones.push(HitZone {
                                    left: ka_left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::KeepAwake,
                                });
                                cursor_x = ka_left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::Microphone => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::Microphone, self.telemetry.mic_usage.active)
                        {
                            let mic_w = 15.0 * s;
                            let mic_left = cursor_x - mic_w;
                            if mic_left >= min_right_x {
                                let mic_c = if self.telemetry.mic_muted {
                                    muted_c
                                } else {
                                    text_c
                                };
                                let _ = draw_vec_mic(
                                    &self.surface,
                                    mic_left + mic_w * 0.5,
                                    h * 0.5,
                                    14.5 * s,
                                    mic_c,
                                    self.telemetry.mic_muted,
                                );
                                if self.telemetry.mic_usage.active {
                                    let dot_c = color_with_alpha(tokens.warning, 0.98);
                                    if let Ok(dot_b) = self.surface.get_or_create_brush(dot_c) {
                                        ctx.FillEllipse(
                                            &D2D1_ELLIPSE {
                                                point: D2D_POINT_2F {
                                                    x: mic_left + mic_w - 1.5 * s,
                                                    y: h * 0.5 - 5.0 * s,
                                                },
                                                radiusX: 2.4 * s,
                                                radiusY: 2.4 * s,
                                            },
                                            &dot_b,
                                        );
                                    }
                                }
                                self.zones.push(HitZone {
                                    left: mic_left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::Microphone,
                                });
                                cursor_x = mic_left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::SystemTray => {
                        let tray_ctx_active = !self.telemetry.tray_icons.is_empty()
                            || self.telemetry.hidden_tray_count > 0;
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::SystemTray, tray_ctx_active)
                        {
                            drew_tray_this_frame = true;
                            let icon_sz = 16.0 * s;
                            let top_y = (h - icon_sz) * 0.5;
                            let hidden_n = self.telemetry.hidden_tray_count;
                            let overflow_items: Vec<&TrayAppIcon> = self
                                .telemetry
                                .tray_icons
                                .iter()
                                .filter(|it| !it.is_promoted && !it.is_hidden)
                                .collect();
                            let drag_active =
                                self.tray_drag.as_ref().map(|d| d.active).unwrap_or(false);
                            let mut chev_needed =
                                !overflow_items.is_empty() || hidden_n > 0 || drag_active;
                            let chev_w = if hidden_n > 0 {
                                32.0 * s
                            } else if chev_needed {
                                18.0 * s
                            } else {
                                0.0
                            };
                            let bar_y_px = self.last_slide_px;
                            let mut drawn_rects: Vec<(TrayIconKey, [i32; 4])> = Vec::new();
                            let mut chevron_rect = [0i32; 4];

                            let min_icon_x =
                                min_right_x + chev_w + if chev_w > 0.0 { 8.0 * s } else { 2.0 * s };
                            for item in self
                                .telemetry
                                .tray_icons
                                .iter()
                                .filter(|it| it.is_promoted && !it.is_hidden)
                                .rev()
                            {
                                if cursor_x - icon_sz < min_icon_x {
                                    chev_needed = true;
                                    break;
                                }
                                let left = cursor_x - icon_sz;
                                let is_dragged_item = self
                                    .tray_drag
                                    .as_ref()
                                    .map(|d| d.active && d.key == item.key)
                                    .unwrap_or(false);
                                let dest = D2D_RECT_F {
                                    left,
                                    top: top_y,
                                    right: left + icon_sz,
                                    bottom: top_y + icon_sz,
                                };
                                let draw_opacity = if is_dragged_item { 0.32 } else { 1.0 };
                                if let Some(Some(bmp)) =
                                    self.tray_icon_cache.get(&(item.key, item.icon_revision))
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
                                        draw_opacity,
                                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                        Some(&src),
                                        None,
                                    );
                                } else {
                                    ctx.FillEllipse(
                                        &D2D1_ELLIPSE {
                                            point: D2D_POINT_2F {
                                                x: left + icon_sz * 0.5,
                                                y: top_y + icon_sz * 0.5,
                                            },
                                            radiusX: 5.5 * s,
                                            radiusY: 5.5 * s,
                                        },
                                        &accent_b,
                                    );
                                }
                                let tip = if !item.tooltip.trim().is_empty() {
                                    item.tooltip.clone()
                                } else {
                                    item.name.clone()
                                };
                                let hit_l = left - 4.4 * s;
                                let hit_r = cursor_x + 4.4 * s;
                                drawn_rects.push((
                                    item.key,
                                    [
                                        dip_to_px(hit_l, self.dpi),
                                        bar_y_px,
                                        dip_to_px(hit_r, self.dpi),
                                        bar_y_px + dip_to_px(h, self.dpi),
                                    ],
                                ));
                                self.zones.push(HitZone {
                                    left: hit_l,
                                    right: hit_r,
                                    kind: HitZoneKind::TrayIcon {
                                        key: item.key,
                                        tooltip: tip,
                                    },
                                });
                                cursor_x = left - 10.5 * s;
                            }

                            let eff_chev_w = if hidden_n > 0 { 32.0 * s } else { 18.0 * s };
                            let chev_left = cursor_x - eff_chev_w;
                            if chev_needed && chev_left > min_right_x {
                                let cy = h * 0.5;
                                let cx = chev_left + 9.0 * s;
                                self.tray_arrow_center_x_dip = cx;

                                let ov_gap = 8.5 * s;
                                let ov_pad = 7.0 * s;
                                let overflow_full_w = compute_tray_overflow_width_dip(
                                    overflow_items.len(),
                                    icon_sz,
                                    ov_gap,
                                    ov_pad,
                                );
                                let expand = compute_tray_expand_layout(
                                    overflow_full_w,
                                    self.tray_expand_spring.value,
                                );

                                // Highlight divider pill while dragging a tray icon across the arrow
                                if drag_active {
                                    let div_r = D2D_RECT_F {
                                        left: chev_left - 2.0 * s,
                                        top: 3.0 * s,
                                        right: cursor_x + 2.0 * s,
                                        bottom: h - 3.0 * s,
                                    };
                                    if let Ok(div_bg) = self
                                        .surface
                                        .get_or_create_brush(color_with_alpha(tokens.accent, 0.22))
                                    {
                                        ctx.FillRoundedRectangle(
                                            &D2D1_ROUNDED_RECT {
                                                rect: div_r,
                                                radiusX: 5.5 * s,
                                                radiusY: 5.5 * s,
                                            },
                                            &div_bg,
                                        );
                                    }
                                    ctx.DrawLine(
                                        D2D_POINT_2F { x: cx, y: 3.5 * s },
                                        D2D_POINT_2F {
                                            x: cx,
                                            y: h - 3.5 * s,
                                        },
                                        &accent_b,
                                        1.5,
                                        None,
                                    );
                                }

                                // Smooth 180°-rotating chevron (`<` collapsed -> `>` expanded)
                                let p_top = rotate_point_deg(
                                    cx + 2.0 * s,
                                    cy - 3.6 * s,
                                    cx,
                                    cy,
                                    expand.arrow_rotation_deg,
                                );
                                let p_tip = rotate_point_deg(
                                    cx - 2.2 * s,
                                    cy,
                                    cx,
                                    cy,
                                    expand.arrow_rotation_deg,
                                );
                                let p_bot = rotate_point_deg(
                                    cx + 2.0 * s,
                                    cy + 3.6 * s,
                                    cx,
                                    cy,
                                    expand.arrow_rotation_deg,
                                );
                                let chev_brush = if self.tray_expanded || drag_active {
                                    &text_b
                                } else {
                                    &muted_b
                                };
                                let stroke_w = (1.5 * s).clamp(1.2, 2.3);
                                ctx.DrawLine(
                                    D2D_POINT_2F {
                                        x: p_top.0,
                                        y: p_top.1,
                                    },
                                    D2D_POINT_2F {
                                        x: p_tip.0,
                                        y: p_tip.1,
                                    },
                                    chev_brush,
                                    stroke_w,
                                    None,
                                );
                                ctx.DrawLine(
                                    D2D_POINT_2F {
                                        x: p_tip.0,
                                        y: p_tip.1,
                                    },
                                    D2D_POINT_2F {
                                        x: p_bot.0,
                                        y: p_bot.1,
                                    },
                                    chev_brush,
                                    stroke_w,
                                    None,
                                );

                                if hidden_n > 0 {
                                    let b_sz = 14.5 * s;
                                    let bx = cx + 6.5 * s;
                                    let by = (h - b_sz) * 0.5;
                                    let br = D2D_RECT_F {
                                        left: bx,
                                        top: by,
                                        right: bx + b_sz,
                                        bottom: by + b_sz,
                                    };
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: br,
                                            radiusX: b_sz * 0.5,
                                            radiusY: b_sz * 0.5,
                                        },
                                        &accent_b,
                                    );
                                    let lbl = if hidden_n > 9 {
                                        "9+".to_string()
                                    } else {
                                        hidden_n.to_string()
                                    };
                                    let lw: Vec<u16> = lbl.encode_utf16().collect();
                                    ctx.DrawText(
                                        &lw,
                                        &font_badge,
                                        &br,
                                        &white_b,
                                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                    );
                                }
                                let hit_l = chev_left - 3.2 * s;
                                let hit_r = cursor_x + 3.2 * s;
                                chevron_rect = [
                                    dip_to_px(hit_l, self.dpi),
                                    bar_y_px,
                                    dip_to_px(hit_r, self.dpi),
                                    bar_y_px + dip_to_px(h, self.dpi),
                                ];
                                self.zones.push(HitZone {
                                    left: hit_l,
                                    right: hit_r,
                                    kind: HitZoneKind::TrayOverflow,
                                });
                                cursor_x = chev_left - 9.0 * s;

                                // Smooth expandable inline hidden tray container
                                // using RAII ClipRectGuard + OpacityLayerGuard (zero brush-cache churn)
                                if expand.visible_width_dip > 1.5 && !overflow_items.is_empty() {
                                    let container_right = cursor_x;
                                    let max_avail =
                                        (container_right - min_right_x - 6.0 * s).max(0.0);
                                    let draw_w = expand.visible_width_dip.min(max_avail);
                                    if draw_w > 2.0 {
                                        let container_left = container_right - draw_w;
                                        let container_rect = D2D_RECT_F {
                                            left: container_left,
                                            top: 2.8 * s,
                                            right: container_right,
                                            bottom: h - 2.8 * s,
                                        };
                                        {
                                            let _clip = ClipRectGuard::push(ctx, container_rect);
                                            let _layer = self
                                                .surface
                                                .push_opacity_layer(expand.opacity, container_rect);
                                            let rr = D2D1_ROUNDED_RECT {
                                                rect: container_rect,
                                                radiusX: 7.0 * s,
                                                radiusY: 7.0 * s,
                                            };
                                            ctx.FillRoundedRectangle(&rr, &pill_b);
                                            ctx.DrawRoundedRectangle(
                                                &rr,
                                                &pill_border_b,
                                                0.65,
                                                None,
                                            );

                                            let mut ov_cursor =
                                                container_right - ov_pad + expand.slide_offset_dip;
                                            for item in overflow_items.iter().rev() {
                                                let left = ov_cursor - icon_sz;
                                                if left + icon_sz < container_left {
                                                    break;
                                                }
                                                let is_dragged_ov = self
                                                    .tray_drag
                                                    .as_ref()
                                                    .map(|d| d.active && d.key == item.key)
                                                    .unwrap_or(false);
                                                let dest = D2D_RECT_F {
                                                    left,
                                                    top: top_y,
                                                    right: left + icon_sz,
                                                    bottom: top_y + icon_sz,
                                                };
                                                let op = if is_dragged_ov { 0.32 } else { 1.0 };
                                                if let Some(Some(bmp)) = self
                                                    .tray_icon_cache
                                                    .get(&(item.key, item.icon_revision))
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
                                                        op,
                                                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                                        Some(&src),
                                                        None,
                                                    );
                                                } else {
                                                    ctx.FillEllipse(
                                                        &D2D1_ELLIPSE {
                                                            point: D2D_POINT_2F {
                                                                x: left + icon_sz * 0.5,
                                                                y: top_y + icon_sz * 0.5,
                                                            },
                                                            radiusX: 5.0 * s,
                                                            radiusY: 5.0 * s,
                                                        },
                                                        &accent_b,
                                                    );
                                                }
                                                if expand.progress > 0.35
                                                    && left >= container_left - 2.0
                                                {
                                                    let tip = if !item.tooltip.trim().is_empty() {
                                                        item.tooltip.clone()
                                                    } else {
                                                        item.name.clone()
                                                    };
                                                    let hl = (left - 3.2 * s).max(container_left);
                                                    let hr = (left + icon_sz + 3.2 * s)
                                                        .min(container_right);
                                                    drawn_rects.push((
                                                        item.key,
                                                        [
                                                            dip_to_px(hl, self.dpi),
                                                            bar_y_px,
                                                            dip_to_px(hr, self.dpi),
                                                            bar_y_px + dip_to_px(h, self.dpi),
                                                        ],
                                                    ));
                                                    self.zones.push(HitZone {
                                                        left: hl,
                                                        right: hr,
                                                        kind: HitZoneKind::TrayIcon {
                                                            key: item.key,
                                                            tooltip: tip,
                                                        },
                                                    });
                                                }
                                                ov_cursor = left - ov_gap;
                                            }
                                        }
                                        cursor_x = container_left - 8.5 * s;
                                    }
                                } else {
                                    cursor_x = chev_left - 9.5 * s;
                                }
                            }

                            self.tray_mirror
                                .update_icon_rects(&drawn_rects, chevron_rect);
                        }
                    }
                    TopBarModuleId::AudioEqualizer => {
                        let media_playing = self
                            .telemetry
                            .media
                            .as_ref()
                            .map(|m| m.is_playing && m.has_track())
                            .unwrap_or(false);
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::AudioEqualizer, media_playing)
                        {
                            let pill_w = 26.0 * s;
                            let pill_left = cursor_x - pill_w;
                            if pill_left > min_right_x + 6.0 * s {
                                let pill_r = D2D_RECT_F {
                                    left: pill_left,
                                    top: 3.5 * s,
                                    right: cursor_x,
                                    bottom: h - 3.5 * s,
                                };
                                let pill_rr = D2D1_ROUNDED_RECT {
                                    rect: pill_r,
                                    radiusX: (h - 7.0 * s) * 0.5,
                                    radiusY: (h - 7.0 * s) * 0.5,
                                };
                                ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                ctx.DrawRoundedRectangle(&pill_rr, &pill_border_b, 0.65, None);
                                let (levels, real_cap) = audio_viz_levels();
                                let eq_col = if media_playing {
                                    color_with_alpha(tokens.accent, 0.95)
                                } else {
                                    muted_c
                                };
                                draw_topbar_eq_bars(
                                    &self.surface,
                                    pill_left + (pill_w - 12.8 * s) * 0.5,
                                    h * 0.5,
                                    (h - 11.0 * s).max(8.0 * s),
                                    s,
                                    levels,
                                    real_cap,
                                    media_playing,
                                    self.eq_phase,
                                    eq_col,
                                );
                                self.zones.push(HitZone {
                                    left: pill_left - 2.5 * s,
                                    right: cursor_x + 2.5 * s,
                                    kind: HitZoneKind::MediaPopup,
                                });
                                cursor_x = pill_left - pill_gap;
                            }
                        }
                    }
                    TopBarModuleId::MediaPlayer => {
                        let media_active = self
                            .telemetry
                            .media
                            .as_ref()
                            .map(|m| m.has_track())
                            .unwrap_or(false);
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::MediaPlayer, media_active)
                        {
                            if let Some(ref track) = self.telemetry.media {
                                if track.has_track() {
                                    let line = track.display_line(26);
                                    let measured =
                                        self.surface.measure_text_width(&line, &font_media);
                                    let text_w = (measured + 30.0 * s).clamp(84.0 * s, 195.0 * s);
                                    let bw = 18.0 * s;
                                    let pw_btn = 20.0 * s;
                                    let eq_slot_w = if track.is_playing { 18.0 * s } else { 0.0 };
                                    let btn_pad_r = 4.0 * s;
                                    let btn_group_w = bw * 2.0 + pw_btn + eq_slot_w + btn_pad_r;
                                    let pill_w = text_w + btn_group_w;
                                    let pill_left = cursor_x - pill_w;
                                    if pill_left > min_right_x + 8.0 * s {
                                        let pill_r = D2D_RECT_F {
                                            left: pill_left,
                                            top: 3.5 * s,
                                            right: cursor_x,
                                            bottom: h - 3.5 * s,
                                        };
                                        let pill_rr = D2D1_ROUNDED_RECT {
                                            rect: pill_r,
                                            radiusX: (h - 7.0 * s) * 0.5,
                                            radiusY: (h - 7.0 * s) * 0.5,
                                        };
                                        ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                        ctx.DrawRoundedRectangle(
                                            &pill_rr,
                                            &pill_border_b,
                                            0.65,
                                            None,
                                        );
                                        let _ = draw_vec_music_note(
                                            &self.surface,
                                            pill_left + 12.5 * s,
                                            h * 0.5,
                                            11.0 * s,
                                            text_c,
                                        );
                                        let lw: Vec<u16> = line.encode_utf16().collect();
                                        ctx.DrawText(
                                            &lw,
                                            &font_media,
                                            &D2D_RECT_F {
                                                left: pill_left + 21.5 * s,
                                                top: 0.0,
                                                right: pill_left + text_w - 5.0 * s,
                                                bottom: h,
                                            },
                                            &text_b,
                                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                        );

                                        // Subtle hairline separator between title and transport controls
                                        let div_x = pill_left + text_w - 1.0 * s;
                                        ctx.DrawLine(
                                            D2D_POINT_2F {
                                                x: div_x,
                                                y: h * 0.28,
                                            },
                                            D2D_POINT_2F {
                                                x: div_x,
                                                y: h * 0.72,
                                            },
                                            &pill_border_b,
                                            0.8,
                                            None,
                                        );

                                        let bx = pill_left + text_w + 1.0 * s;
                                        let skip_sz = 10.5 * s;
                                        let play_sz = 12.0 * s;
                                        let _ = draw_vec_media_prev(
                                            &self.surface,
                                            bx + bw * 0.5,
                                            h * 0.5,
                                            skip_sz,
                                            muted_c,
                                        );
                                        if track.is_playing {
                                            let _ = draw_vec_media_pause(
                                                &self.surface,
                                                bx + bw + pw_btn * 0.5,
                                                h * 0.5,
                                                play_sz,
                                                text_c,
                                            );
                                        } else {
                                            let _ = draw_vec_media_play(
                                                &self.surface,
                                                bx + bw + pw_btn * 0.5,
                                                h * 0.5,
                                                play_sz,
                                                text_c,
                                            );
                                        }
                                        let _ = draw_vec_media_next(
                                            &self.surface,
                                            bx + bw + pw_btn + bw * 0.5,
                                            h * 0.5,
                                            skip_sz,
                                            muted_c,
                                        );
                                        if track.is_playing {
                                            let (levels, real_cap) = audio_viz_levels();
                                            draw_topbar_eq_bars(
                                                &self.surface,
                                                bx + bw + pw_btn + bw + 2.0 * s,
                                                h * 0.5,
                                                (h - 12.0 * s).max(8.0 * s),
                                                s,
                                                levels,
                                                real_cap,
                                                true,
                                                self.eq_phase,
                                                color_with_alpha(tokens.accent, 0.92),
                                            );
                                        }

                                        self.zones.push(HitZone {
                                            left: pill_left,
                                            right: bx - 1.0,
                                            kind: HitZoneKind::MediaPopup,
                                        });
                                        self.zones.push(HitZone {
                                            left: bx,
                                            right: bx + bw,
                                            kind: HitZoneKind::MediaPrev,
                                        });
                                        self.zones.push(HitZone {
                                            left: bx + bw,
                                            right: bx + bw + pw_btn,
                                            kind: HitZoneKind::MediaPlayPause,
                                        });
                                        self.zones.push(HitZone {
                                            left: bx + bw + pw_btn,
                                            right: bx + bw + pw_btn + bw,
                                            kind: HitZoneKind::MediaNext,
                                        });
                                        if track.is_playing {
                                            self.zones.push(HitZone {
                                                left: bx + bw + pw_btn + bw,
                                                right: cursor_x,
                                                kind: HitZoneKind::MediaPopup,
                                            });
                                        }
                                        cursor_x = pill_left - pill_gap;
                                    }
                                }
                            }
                        }
                    }
                    TopBarModuleId::Logo => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Logo, true) {
                            let lw = 18.0 * s;
                            let left = cursor_x - lw;
                            if left >= min_right_x {
                                let _ = draw_vec_glass_emblem(
                                    &self.surface,
                                    left + lw * 0.5,
                                    h * 0.5,
                                    15.0 * s,
                                    text_c,
                                );
                                self.zones.push(HitZone {
                                    left: left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::SystemLogo,
                                });
                                cursor_x = left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::ActiveApp => {
                        if self.modules_cfg.is_visible(TopBarModuleId::ActiveApp, true) {
                            let app_m = self
                                .surface
                                .measure_text_width(&self.telemetry.app_name, &font_bold)
                                .clamp(34.0 * s, 160.0 * s);
                            let left = cursor_x - app_m;
                            if left >= min_right_x {
                                let app_w: Vec<u16> =
                                    self.telemetry.app_name.encode_utf16().collect();
                                ctx.DrawText(&app_w, &font_bold, &D2D_RECT_F { left, top: 0.0, right: cursor_x, bottom: h }, &text_b, D2D1_DRAW_TEXT_OPTIONS_CLIP, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);
                                self.zones.push(HitZone {
                                    left: left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::ActiveApp,
                                });
                                cursor_x = left - pill_gap;
                            }
                        }
                    }
                }
            }
            if !drew_tray_this_frame {
                self.tray_mirror.update_icon_rects(&[], [0; 4]);
            }

            // Floating ghost capsule while dragging a tray icon across the arrow divider
            if let Some(ref drag) = self.tray_drag {
                if drag.active {
                    let g_sz = 20.0 * s;
                    let gx = (drag.cur_x_dip - g_sz * 0.5).clamp(4.0, w - g_sz - 4.0);
                    let gy = (h - g_sz) * 0.5;
                    let gr = D2D_RECT_F {
                        left: gx,
                        top: gy,
                        right: gx + g_sz,
                        bottom: gy + g_sz,
                    };
                    let target_promoted = classify_tray_drop_promoted(
                        drag.cur_x_dip,
                        drag.cur_y_dip,
                        h,
                        self.tray_arrow_center_x_dip,
                        rtl,
                    );
                    let ring_c = if target_promoted {
                        accent_c
                    } else {
                        blend_rgba([0.78, 0.82, 0.92, 0.90], [0.28, 0.32, 0.44, 0.90], lb)
                    };
                    let ghost_fill =
                        blend_rgba([0.14, 0.17, 0.24, 0.92], [0.98, 0.99, 1.0, 0.94], lb);
                    if let (Ok(gf), Ok(rb)) = (
                        self.surface.get_or_create_brush(ghost_fill),
                        self.surface.get_or_create_brush(ring_c),
                    ) {
                        let grr = D2D1_ROUNDED_RECT {
                            rect: gr,
                            radiusX: 6.0 * s,
                            radiusY: 6.0 * s,
                        };
                        ctx.FillRoundedRectangle(&grr, &gf);
                        ctx.DrawRoundedRectangle(&grr, &rb, 1.35, None);
                    }
                    if let Some(Some(bmp)) =
                        self.tray_icon_cache.get(&(drag.key, drag.icon_revision))
                    {
                        let ic_pad = 2.0 * s;
                        let dest = D2D_RECT_F {
                            left: gx + ic_pad,
                            top: gy + ic_pad,
                            right: gx + g_sz - ic_pad,
                            bottom: gy + g_sz - ic_pad,
                        };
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
                    }
                }
            }
        }

        // Integrated seamless Glass Island (concave Notch attached directly below TopBar)
        if self.config.topbar.glass_island_enabled && !self.edit_mode && !self.is_fullscreen_hidden
        {
            let timer_snap = glass_powertools::get_glass_island_timer_snapshot();
            let media_ref = self.telemetry.media.as_ref();
            let eff_theme = self.effective_theme();
            let mut ind_tok = DesignTokens::from_theme(&eff_theme);
            ind_tok.dark = !light_surface;
            let eq_bar_accent = {
                let dr = (self.cur_bg[0] - ind_tok.accent.r).abs();
                let dg = (self.cur_bg[1] - ind_tok.accent.g).abs();
                let db = (self.cur_bg[2] - ind_tok.accent.b).abs();
                if self.cur_bg[3] > 0.45 && (dr + dg + db) < 0.70 {
                    let lum =
                        0.2126 * self.cur_bg[0] + 0.7152 * self.cur_bg[1] + 0.0722 * self.cur_bg[2];
                    if lum > 0.52 {
                        D2D1_COLOR_F {
                            r: 0.08,
                            g: 0.09,
                            b: 0.12,
                            a: 0.96,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: 0.98,
                            g: 0.99,
                            b: 1.0,
                            a: 0.96,
                        }
                    }
                } else {
                    color_with_alpha(ind_tok.accent, 0.96)
                }
            };
            let right_bound = self
                .zones
                .iter()
                .filter(|z| z.left > self.notch_inline_anchor_x_dip + 4.0)
                .map(|z| z.left)
                .fold(w - 16.0 * s, f32::min)
                - 6.0 * s;
            self.notch.draw_inline_indicators(
                &self.surface,
                self.notch_inline_anchor_x_dip,
                right_bound,
                h,
                media_ref,
                &self.telemetry.mic_usage,
                timer_snap.as_ref(),
                &ind_tok,
                eq_bar_accent,
            );
            self.notch.render_notch_dropdown(
                &self.surface,
                w,
                h,
                self.cur_bg,
                media_ref,
                &self.telemetry.mic_usage,
                timer_snap.as_ref(),
                &ind_tok,
                self.lang,
            );
            let bar_h_px = dip_to_px(h, self.dpi).max(20);
            self.notch.sync_window_rgn(
                self.bar_hwnd,
                self.screen_w_px,
                bar_h_px,
                self.dpi,
                self.last_notch_win_h_px > bar_h_px,
            );
        }

        if let Err(e) = frame.finish_immediate(&self.surface) {
            if self
                .surface
                .recover_after_error(self.bar_hwnd, e.code().0)
                .unwrap_or(false)
            {
                self.tray_icon_cache.clear();
                self.cached_fonts = None;
                self.notch.clear_gpu_caches();
            }
        }
        self.render_secondary_bars();
    }

    fn sync_secondary_monitors(&mut self, force_reposition: bool) {
        let enabled = self.config.topbar.enabled;
        let reserve = self.config.topbar.reserve_work_area;
        let blur = self.effective_blur_enabled();
        let dark = self.config.theme.dark_mode;

        if !enabled || !topbar_uses_secondary_monitors(self.config.topbar.monitor_mode) {
            self.secondary_bars.clear();
            return;
        }

        let main_hmon = self.monitor_hmonitor;
        let secondary_monitors: Vec<MonitorDescriptor> = enumerate_monitors()
            .into_iter()
            .filter(|m| m.hmonitor != main_hmon)
            .collect();

        if secondary_monitors.is_empty() {
            self.secondary_bars.clear();
            return;
        }

        let desired_handles: std::collections::HashSet<isize> =
            secondary_monitors.iter().map(|m| m.hmonitor).collect();
        self.secondary_bars
            .retain(|sb| desired_handles.contains(&sb.hmonitor));

        for mon in secondary_monitors {
            let dpi = (mon.dpi as f32).max(96.0);
            let width_px = mon.width().max(320);
            let height_px = dip_to_px(self.height_dip, dpi).max(20);

            if let Some(existing) = self
                .secondary_bars
                .iter_mut()
                .find(|sb| sb.hmonitor == mon.hmonitor)
            {
                let geom_changed = force_reposition
                    || existing.monitor_rect != mon.rect
                    || (existing.dpi - dpi).abs() > 0.5
                    || existing.width_px != width_px
                    || existing.height_px != height_px;
                existing.monitor_rect = mon.rect;
                existing.dpi = dpi;
                existing.width_px = width_px;
                existing.height_px = height_px;

                if reserve {
                    if let Some(ref mut g) = existing.appbar_guard {
                        if geom_changed {
                            g.update_rect(mon.rect, height_px);
                        }
                    } else {
                        existing.appbar_guard = Some(TopAppBarGuard::register_on_rect(
                            existing.bar_hwnd,
                            mon.rect,
                            height_px,
                        ));
                    }
                } else {
                    existing.appbar_guard = None;
                }

                if geom_changed {
                    let _ = existing
                        .surface
                        .resize(width_px as u32, height_px as u32, dpi);
                    unsafe {
                        let _ = SetWindowPos(
                            existing.bar_hwnd,
                            HWND_TOPMOST,
                            mon.rect.left,
                            mon.rect.top,
                            width_px,
                            height_px,
                            SWP_NOACTIVATE
                                | if existing.is_fullscreen_hidden {
                                    SWP_NOREDRAW
                                } else {
                                    SWP_SHOWWINDOW
                                },
                        );
                        if blur && !existing.is_fullscreen_hidden {
                            let _ = SetWindowPos(
                                existing.backdrop_hwnd,
                                existing.bar_hwnd,
                                mon.rect.left,
                                mon.rect.top,
                                width_px,
                                height_px,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            );
                        } else {
                            let _ = ShowWindow(existing.backdrop_hwnd, SW_HIDE);
                        }
                    }
                }
                apply_backdrop_ex(
                    existing.backdrop_hwnd,
                    if blur {
                        BackdropStyle::Acrylic
                    } else {
                        BackdropStyle::None
                    },
                    dark,
                    false,
                );
                if !blur || existing.is_fullscreen_hidden {
                    unsafe {
                        let _ = ShowWindow(existing.backdrop_hwnd, SW_HIDE);
                    }
                }
            } else if let Ok(sb) =
                create_secondary_topbar(mon, self.height_dip, reserve, blur, dark)
            {
                self.secondary_bars.push(sb);
            }
        }
    }

    /// Syncs fullscreen visibility on secondary monitors without redrawing them at idle.
    /// Returns `true` if any secondary bar became visible and needs a repaint.
    fn sync_secondary_bars_fullscreen(&mut self) -> bool {
        if self.secondary_bars.is_empty() || !self.config.topbar.enabled {
            return false;
        }
        let blur_on = self.effective_blur_enabled();
        let mut any_shown = false;
        for sb in &mut self.secondary_bars {
            let fs =
                self.config.general.auto_hide_fullscreen && is_monitor_fullscreen(sb.monitor_rect);
            if fs != sb.is_fullscreen_hidden {
                sb.is_fullscreen_hidden = fs;
                unsafe {
                    if fs {
                        let _ = ShowWindow(sb.bar_hwnd, SW_HIDE);
                        let _ = ShowWindow(sb.backdrop_hwnd, SW_HIDE);
                    } else {
                        any_shown = true;
                        let _ = SetWindowPos(
                            sb.bar_hwnd,
                            HWND_TOPMOST,
                            sb.monitor_rect.left,
                            sb.monitor_rect.top,
                            sb.width_px,
                            sb.height_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                        if blur_on {
                            let _ = SetWindowPos(
                                sb.backdrop_hwnd,
                                sb.bar_hwnd,
                                sb.monitor_rect.left,
                                sb.monitor_rect.top,
                                sb.width_px,
                                sb.height_px,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            );
                        } else {
                            let _ = ShowWindow(sb.backdrop_hwnd, SW_HIDE);
                        }
                    }
                }
            }
        }
        any_shown
    }

    fn render_secondary_bars(&mut self) {
        self.render_secondary_bars_filtered(None);
    }

    fn render_secondary_bar_for_hwnd(&mut self, only_hwnd: HWND) {
        self.render_secondary_bars_filtered(Some(only_hwnd));
    }

    fn render_secondary_bars_filtered(&mut self, only_hwnd: Option<HWND>) {
        if self.secondary_bars.is_empty() || !self.config.topbar.enabled {
            return;
        }
        let _ = self.sync_secondary_bars_fullscreen();
        let tokens = DesignTokens::from_theme(&self.config.theme);
        let bg_c = D2D1_COLOR_F {
            r: self.cur_bg[0],
            g: self.cur_bg[1],
            b: self.cur_bg[2],
            a: self.cur_bg[3],
        };
        let lb = self.cur_light_blend;
        let text_c = blend_rgba([0.98, 0.99, 1.0, 0.99], [0.04, 0.05, 0.08, 0.98], lb);
        let muted_c = blend_rgba([0.92, 0.94, 0.98, 0.93], [0.08, 0.09, 0.14, 0.92], lb);
        let accent_c = color_with_alpha(tokens.accent, 0.96);

        for sb in &mut self.secondary_bars {
            if let Some(target) = only_hwnd {
                if sb.bar_hwnd != target {
                    continue;
                }
            }
            if sb.is_fullscreen_hidden {
                continue;
            }

            let w = sb.width_px as f32 * 96.0 / sb.dpi;
            let h = self.height_dip;
            let s = (h / 28.0).clamp(0.84, 1.75);
            sb.zones.clear();
            let sb_rtl = self.lang.is_rtl();
            let sb_ts = tokens.text_scale.clamp(0.88, 1.25);
            let scale_q = (s * 100.0).round() as u16;
            let ts_q = (sb_ts * 100.0).round() as u16;
            let gfx_gen = sb.surface.generation();
            let need_sb_fonts = sb
                .cached_fonts
                .as_ref()
                .map(|f| {
                    f.gfx_gen != gfx_gen
                        || f.scale_q != scale_q
                        || f.ts_q != ts_q
                        || f.rtl != sb_rtl
                })
                .unwrap_or(true);
            if need_sb_fonts {
                let (Ok(bold), Ok(reg)) = (
                    sb.surface.create_font_ex(
                        13.4 * s * sb_ts,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        sb_rtl,
                    ),
                    sb.surface.create_font_ex(
                        13.0 * s * sb_ts,
                        FontWeight::Medium,
                        TextAlign::Leading,
                        sb_rtl,
                    ),
                ) else {
                    continue;
                };
                sb.cached_fonts = Some(CachedSecondaryFonts {
                    gfx_gen,
                    scale_q,
                    ts_q,
                    rtl: sb_rtl,
                    bold,
                    reg,
                });
            }
            let Some(ref cf) = sb.cached_fonts else {
                continue;
            };
            let font_bold = cf.bold.clone();
            let font_reg = cf.reg.clone();

            let frame = sb.surface.begin_frame_guard();
            unsafe {
                let ctx = &sb.surface.d2d_ctx;
                let (Ok(bg_b), Ok(text_b), Ok(muted_b)) = (
                    sb.surface.get_or_create_brush(bg_c),
                    sb.surface.get_or_create_brush(text_c),
                    sb.surface.get_or_create_brush(muted_c),
                ) else {
                    let _ = frame.finish_immediate(&sb.surface);
                    continue;
                };

                ctx.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: w,
                        bottom: h,
                    },
                    &bg_b,
                );

                // Left side: Logo + Active App
                let mut left_x = 12.0 * s;
                if self.modules_cfg.is_visible(TopBarModuleId::Logo, true) {
                    let _ = draw_vec_glass_emblem(&sb.surface, 19.0 * s, h * 0.5, 15.0 * s, text_c);
                    sb.zones.push((0.0, 34.0 * s, SecondaryZoneAction::Logo));
                    left_x = 42.0 * s;
                }
                if self.modules_cfg.is_visible(TopBarModuleId::ActiveApp, true) {
                    let app_w: Vec<u16> = self.telemetry.app_name.encode_utf16().collect();
                    let measured = sb
                        .surface
                        .measure_text_width(&self.telemetry.app_name, &font_bold)
                        .clamp(34.0 * s, 210.0 * s);
                    ctx.DrawText(
                        &app_w,
                        &font_bold,
                        &D2D_RECT_F {
                            left: left_x,
                            top: 0.0,
                            right: left_x + measured + 4.0 * s,
                            bottom: h,
                        },
                        &text_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }

                // Right side: Clock (or Center when centered) + Control Center + Volume + Wi-Fi + Battery
                let mut cursor_x = w - 12.0 * s;
                if self.modules_cfg.is_visible(TopBarModuleId::Clock, true) {
                    let clk_w = sb
                        .surface
                        .measure_text_width(&self.telemetry.clock_str, &font_reg)
                        .clamp(38.0 * s, 180.0 * s);
                    let cw: Vec<u16> = self.telemetry.clock_str.encode_utf16().collect();
                    if self.modules_cfg.is_clock_centered() {
                        let left = ((w - clk_w) * 0.5).max(160.0 * s);
                        let right = left + clk_w;
                        ctx.DrawText(
                            &cw,
                            &font_reg,
                            &D2D_RECT_F {
                                left,
                                top: 0.0,
                                right: right + 2.0 * s,
                                bottom: h,
                            },
                            &text_b,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                        sb.zones.push((
                            left - 4.0 * s,
                            right + 4.0 * s,
                            SecondaryZoneAction::Clock,
                        ));
                    } else {
                        let left = (cursor_x - clk_w).max(200.0 * s);
                        ctx.DrawText(
                            &cw,
                            &font_reg,
                            &D2D_RECT_F {
                                left,
                                top: 0.0,
                                right: cursor_x + 2.0 * s,
                                bottom: h,
                            },
                            &text_b,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                        sb.zones.push((
                            left - 4.0 * s,
                            cursor_x + 4.0 * s,
                            SecondaryZoneAction::Clock,
                        ));
                        cursor_x = left - 12.0 * s;
                    }
                }

                if self
                    .modules_cfg
                    .is_visible(TopBarModuleId::ControlCenter, true)
                {
                    let cc_w = 18.0 * s;
                    let left = cursor_x - cc_w;
                    let _ = draw_vec_control_center(
                        &sb.surface,
                        left + cc_w * 0.5,
                        h * 0.5,
                        14.0 * s,
                        text_c,
                    );
                    sb.zones.push((
                        left - 4.0 * s,
                        cursor_x + 4.0 * s,
                        SecondaryZoneAction::ControlCenter,
                    ));
                    cursor_x = left - 12.0 * s;
                }

                if self.modules_cfg.is_visible(TopBarModuleId::Volume, true) {
                    let ic_w = 16.0 * s;
                    let left = cursor_x - ic_w;
                    let col = if self.telemetry.muted {
                        muted_c
                    } else {
                        text_c
                    };
                    let _ = draw_vec_speaker(
                        &sb.surface,
                        left + ic_w * 0.5,
                        h * 0.5,
                        14.0 * s,
                        col,
                        self.telemetry.muted,
                    );
                    sb.zones.push((
                        left - 4.0 * s,
                        cursor_x + 4.0 * s,
                        SecondaryZoneAction::Volume,
                    ));
                    cursor_x = left - 12.0 * s;
                }

                if self.modules_cfg.is_visible(TopBarModuleId::Wifi, true) {
                    let ic_w = 16.0 * s;
                    let left = cursor_x - ic_w;
                    if !self.telemetry.has_wifi_adapter && self.telemetry.ethernet_connected {
                        let _ = draw_vec_ethernet(
                            &sb.surface,
                            left + ic_w * 0.5,
                            h * 0.5,
                            14.0 * s,
                            text_c,
                        );
                    } else {
                        let col = if self.telemetry.wifi_on {
                            text_c
                        } else {
                            muted_c
                        };
                        let _ =
                            draw_vec_wifi(&sb.surface, left + ic_w * 0.5, h * 0.5, 14.0 * s, col);
                    }
                    sb.zones.push((
                        left - 4.0 * s,
                        cursor_x + 4.0 * s,
                        SecondaryZoneAction::Wifi,
                    ));
                    cursor_x = left - 12.0 * s;
                }

                if self
                    .modules_cfg
                    .is_visible(TopBarModuleId::Battery, self.telemetry.battery.is_some())
                {
                    if let Some((pct, charging, saver)) = self.telemetry.battery {
                        let mode = self.config.battery.effective_display_mode();
                        let show_icon = mode != BatteryDisplayMode::PercentOnly;
                        let show_pct = mode != BatteryDisplayMode::IconOnly;
                        let fill_color = if self.config.battery.colorize_icon {
                            if charging {
                                Some(D2D1_COLOR_F {
                                    r: 0.20,
                                    g: 0.84,
                                    b: 0.46,
                                    a: 0.96,
                                })
                            } else if pct <= 20 {
                                Some(D2D1_COLOR_F {
                                    r: 0.96,
                                    g: 0.30,
                                    b: 0.26,
                                    a: 0.96,
                                })
                            } else if saver {
                                Some(D2D1_COLOR_F {
                                    r: 0.98,
                                    g: 0.72,
                                    b: 0.18,
                                    a: 0.96,
                                })
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        let label = format!("{pct}%");
                        let pct_w = if show_pct {
                            sb.surface
                                .measure_text_width(&label, &font_reg)
                                .clamp(22.0 * s, 52.0 * s)
                        } else {
                            0.0
                        };
                        let bat_w = if show_icon { 22.0 * s } else { 0.0 };
                        let gap_w = if show_icon && show_pct { 3.0 * s } else { 0.0 };
                        let total_w = pct_w + gap_w + bat_w;
                        let left = cursor_x - total_w;
                        if show_icon {
                            let bat_h = 10.5 * s;
                            let bat_left = cursor_x - bat_w;
                            let bat_top = (h - bat_h) * 0.5;
                            ctx.DrawRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: bat_left,
                                        top: bat_top,
                                        right: bat_left + bat_w - 3.0 * s,
                                        bottom: bat_top + bat_h,
                                    },
                                    radiusX: 2.3 * s,
                                    radiusY: 2.3 * s,
                                },
                                &text_b,
                                (1.1 * s).clamp(1.0, 2.0),
                                None,
                            );
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: bat_left + bat_w - 2.0 * s,
                                        top: bat_top + 2.8 * s,
                                        right: bat_left + bat_w,
                                        bottom: bat_top + bat_h - 2.8 * s,
                                    },
                                    radiusX: 0.8 * s,
                                    radiusY: 0.8 * s,
                                },
                                &text_b,
                            );
                            let fill_br =
                                fill_color.and_then(|c| sb.surface.get_or_create_brush(c).ok());
                            let fill_w = ((bat_w - 7.0 * s) * (pct as f32 / 100.0)).max(2.0 * s);
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: bat_left + 2.0 * s,
                                        top: bat_top + 2.0 * s,
                                        right: bat_left + 2.0 * s + fill_w,
                                        bottom: bat_top + bat_h - 2.0 * s,
                                    },
                                    radiusX: 1.0 * s,
                                    radiusY: 1.0 * s,
                                },
                                fill_br.as_ref().unwrap_or(&text_b),
                            );
                        }
                        if show_pct {
                            let lw: Vec<u16> = label.encode_utf16().collect();
                            let col = if !show_icon {
                                fill_color.unwrap_or(if charging { accent_c } else { text_c })
                            } else {
                                text_c
                            };
                            let pct_right = if show_icon {
                                cursor_x - bat_w - 2.0 * s
                            } else {
                                cursor_x + 2.0 * s
                            };
                            if let Ok(b_br) = sb.surface.get_or_create_brush(col) {
                                ctx.DrawText(
                                    &lw,
                                    &font_reg,
                                    &D2D_RECT_F {
                                        left,
                                        top: 0.0,
                                        right: pct_right,
                                        bottom: h,
                                    },
                                    &b_br,
                                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                );
                            }
                        }
                        sb.zones.push((
                            left - 4.0 * s,
                            cursor_x + 4.0 * s,
                            SecondaryZoneAction::Battery,
                        ));
                    }
                }
                let _ = muted_b;
            }
            if let Err(e) = frame.finish_immediate(&sb.surface) {
                if sb
                    .surface
                    .recover_after_error(sb.bar_hwnd, e.code().0)
                    .unwrap_or(false)
                {
                    sb.cached_fonts = None;
                }
            }
        }
    }

    fn refresh_telemetry(&mut self, force: bool, query_global_menu: bool) {
        let ext_fg = get_external_foreground_hwnd();
        let fg_changed = ext_fg != 0 && ext_fg != self.last_fg_hwnd;
        if fg_changed {
            self.last_fg_hwnd = ext_fg;
            if self.config.topbar.adaptive_color {
                unsafe {
                    let _ = SetTimer(self.bar_hwnd, TIMER_ADAPTIVE_SETTLE_ID, 35, None);
                    let _ = SetTimer(self.bar_hwnd, TIMER_ADAPTIVE_SETTLE2_ID, 140, None);
                }
            }
        }
        let fullscreen =
            self.config.general.auto_hide_fullscreen && is_monitor_fullscreen(self.monitor_rect);
        if fullscreen != self.is_fullscreen_hidden {
            self.is_fullscreen_hidden = fullscreen;
            if fullscreen || !self.config.topbar.enabled {
                if self.notch.is_open_or_pending() || self.notch.last_applied_rgn.is_some() {
                    self.notch.snap_collapsed();
                    self.sync_notch_geometry();
                }
                self.sync_audio_viz();
                self.slide_y.set_target(-self.height_dip - 4.0);
                self.mark_animating();
            } else {
                if self.bar_window_hidden {
                    self.bar_window_hidden = false;
                    self.slide_y.snap(-self.height_dip);
                }
                self.slide_y.set_target(0.0);
                self.sync_window_slide_pos();
                self.sync_backdrop_visibility();
                self.mark_animating();
            }
        }
        if !self.config.topbar.enabled || self.bar_window_hidden {
            return;
        }
        if fg_changed || query_global_menu {
            let stem = get_foreground_exe_stem();
            if glass_win_shell::is_supported_media_exe_stem(&stem) {
                self.media_svc.poke();
            }
            if query_global_menu
                && self.config.topbar.show_global_menu
                && !has_curated_preset_menus(&stem)
            {
                self.global_menu.request_for_foreground();
            }
        }
        let height_px = dip_to_px(self.height_dip, self.dpi).max(20);
        let reuse_pa = if !force && self.tick_counter % 2 == 1 {
            Some(&self.telemetry)
        } else {
            None
        };
        let next = TelemetrySnapshot::capture(
            &self.global_menu,
            &self.tray_mirror,
            &self.media_svc,
            &self.mic_svc,
            self.config.powertools.awake,
            &self.config.topbar,
            self.lang,
            self.config.topbar.adaptive_color,
            height_px,
            reuse_pa,
        );
        // Low battery HUD warning (fires once per discharge below configured threshold)
        if let Some((pct, charging, _)) = next.battery {
            let thr = self.config.battery.low_battery_alert_pct;
            if charging || pct > thr.saturating_add(3) {
                self.low_battery_warned = false;
            } else if thr > 0
                && !charging
                && pct <= thr
                && !self.low_battery_warned
                && self.config.notifications.enabled
                && self.config.notifications.battery_alerts
            {
                self.low_battery_warned = true;
                let msg = format!("{}: {pct}%", self.lang.t("tb.low_battery"));
                show_hud_toast_themed(&msg, &self.config.theme);
            }
        }
        if force || next != self.telemetry {
            let battery_changed = next.battery != self.telemetry.battery;
            self.telemetry = next;
            self.sync_audio_viz();
            if self.config.topbar.glass_island_enabled
                && self
                    .telemetry
                    .media
                    .as_ref()
                    .map(|m| m.has_track())
                    .unwrap_or(false)
            {
                self.trigger_notch_artwork_fetch();
            }
            if battery_changed && self.config.battery.reduce_effects_on_battery_saver {
                let _ = self.refresh_energy_saver_state(None);
            }
            self.update_palette_targets(false);
            self.render();
        } else if self.sync_secondary_bars_fullscreen() {
            self.render_secondary_bars();
        }
        let visible_ids: Vec<PopoverId> = self
            .zones
            .iter()
            .filter_map(|z| zone_to_popover_id(&z.kind))
            .collect();
        if self
            .popover_mgr
            .should_dismiss_for_state(self.is_fullscreen_hidden, &visible_ids)
        {
            dismiss_active_modal();
        }
    }

    fn apply_config(&mut self, cfg: AppConfig) {
        self.modules_cfg = TopBarModulesConfig::load_or_create();
        let mut modules_dirty = false;
        if cfg.topbar.clock_centered != self.modules_cfg.is_clock_centered() {
            self.modules_cfg
                .sync_clock_centered(cfg.topbar.clock_centered);
            modules_dirty = true;
        }
        if cfg.topbar.weather.enabled != self.modules_cfg.is_weather_enabled() {
            self.modules_cfg
                .sync_weather_enabled(cfg.topbar.weather.enabled);
            modules_dirty = true;
        }
        if modules_dirty {
            let _ = self.modules_cfg.save_atomic();
        }
        let old_enabled = self.config.topbar.enabled;
        let old_reserve = self.config.topbar.reserve_work_area;
        let old_height_px = dip_to_px(self.config.topbar.height, self.dpi).max(20);
        let old_screen_w = self.screen_w_px;
        let old_mon_rect = self.monitor_rect;
        let old_mon_hmon = self.monitor_hmonitor;
        let old_blur = self.effective_blur_enabled();
        let old_dark = self.config.theme.dark_mode;
        let old_base_telem_ms = self.config.performance.profile.telemetry_interval_ms();
        let old_telem_ms = if self.config.topbar.clock_show_seconds {
            old_base_telem_ms.min(1000)
        } else {
            old_base_telem_ms
        };

        let dark = cfg.theme.dark_mode;
        let enabled = cfg.topbar.enabled;
        let reserve = cfg.topbar.reserve_work_area;
        let base_telem_ms = cfg.performance.profile.telemetry_interval_ms();
        let telem_ms = if cfg.topbar.clock_show_seconds {
            base_telem_ms.min(1000)
        } else {
            base_telem_ms
        };
        set_tray_maint_interval_ms(cfg.performance.profile.tray_maint_interval_ms());
        let mon = resolve_main_topbar_monitor(&cfg.topbar);
        let screen_w = mon.width().max(320);
        let dpi = (mon.dpi as f32).max(96.0);
        self.monitor_hmonitor = mon.hmonitor;
        self.monitor_rect = mon.rect;
        self.screen_w_px = screen_w;
        self.dpi = dpi;
        self.width_dip = screen_w as f32 * 96.0 / dpi;
        let height_px = dip_to_px(cfg.topbar.height, dpi).max(20);
        self.height_dip = cfg.topbar.height;
        self.lang = detect_os_lang(&cfg.general.language);
        self.tray_mirror
            .set_pin_overrides(cfg.topbar.tray_pin_overrides.clone());
        self.config = cfg;
        self.energy_saver_active = if self.config.battery.reduce_effects_on_battery_saver {
            is_energy_saver_effective()
        } else {
            false
        };
        let blur = self.effective_blur_enabled();
        if telem_ms != old_telem_ms {
            unsafe {
                let _ = SetTimer(self.bar_hwnd, TIMER_TELEMETRY_ID, telem_ms, None);
            }
        }

        let monitor_changed = mon.hmonitor != old_mon_hmon || mon.rect != old_mon_rect;
        if enabled != old_enabled
            || reserve != old_reserve
            || height_px != old_height_px
            || monitor_changed
        {
            if enabled && reserve {
                if let Some(ref mut guard) = self.appbar_guard {
                    guard.update_rect(mon.rect, height_px);
                } else {
                    self.appbar_guard = Some(TopAppBarGuard::register_on_rect(
                        self.bar_hwnd,
                        mon.rect,
                        height_px,
                    ));
                }
            } else {
                self.appbar_guard = None;
            }
        }

        if enabled != old_enabled
            || height_px != old_height_px
            || screen_w != old_screen_w
            || monitor_changed
        {
            unsafe {
                if !enabled {
                    let _ = KillTimer(self.bar_hwnd, TIMER_TELEMETRY_ID);
                    let _ = KillTimer(self.bar_hwnd, TIMER_NOTCH_REVERT_ID);
                    let _ = KillTimer(self.bar_hwnd, TIMER_EQ_TICK_ID);
                    self.last_drawn_eq = [0.0; 4];
                    self.notch.snap_collapsed();
                    self.notch.sync_window_rgn(
                        self.bar_hwnd,
                        self.screen_w_px,
                        height_px,
                        self.dpi,
                        false,
                    );
                    self.last_notch_win_h_px = 0;
                    self.last_audio_viz_on = false;
                    audio_viz_set_active(false);
                    let _ = ShowWindow(self.bar_hwnd, SW_HIDE);
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                    self.bar_window_hidden = true;
                    self.backdrop_visible = false;
                    glass_gfx::trim_gpu_memory();
                } else if !self.is_fullscreen_hidden {
                    self.bar_window_hidden = false;
                    self.slide_y.snap(0.0);
                    self.last_slide_px = 0;
                    self.last_notch_win_h_px = 0;
                    if blur {
                        defer_window_pos_pair(
                            (
                                self.bar_hwnd,
                                HWND_TOPMOST,
                                mon.rect.left,
                                mon.rect.top,
                                screen_w,
                                height_px,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            ),
                            (
                                self.backdrop_hwnd,
                                self.bar_hwnd,
                                mon.rect.left,
                                mon.rect.top,
                                screen_w,
                                height_px,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            ),
                        );
                        self.backdrop_visible = true;
                    } else {
                        let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                        let _ = SetWindowPos(
                            self.bar_hwnd,
                            HWND_TOPMOST,
                            mon.rect.left,
                            mon.rect.top,
                            screen_w,
                            height_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                        self.backdrop_visible = false;
                    }
                    let _ = self
                        .surface
                        .resize(screen_w as u32, height_px as u32, self.dpi);
                    let base_telem_ms = self.config.performance.profile.telemetry_interval_ms();
                    let telem_ms = if self.config.topbar.clock_show_seconds {
                        base_telem_ms.min(1000)
                    } else {
                        base_telem_ms
                    };
                    let _ = SetTimer(self.bar_hwnd, TIMER_TELEMETRY_ID, telem_ms, None);
                }
            }
        }

        if blur != old_blur || dark != old_dark || enabled != old_enabled {
            apply_backdrop_ex(
                self.backdrop_hwnd,
                if blur {
                    BackdropStyle::Acrylic
                } else {
                    BackdropStyle::None
                },
                dark,
                false,
            );
            self.sync_backdrop_visibility();
            if self.backdrop_visible {
                self.resync_backdrop_rect();
            }
            self.update_palette_targets(false);
        }
        if self.backdrop_visible {
            self.resync_backdrop_rect();
        }
        self.sync_secondary_monitors(true);
        self.refresh_telemetry(true, true);
        self.render_secondary_bars();
    }
}

fn compute_topbar_backdrop_rect_px(
    monitor_left: i32,
    monitor_top: i32,
    screen_w_px: i32,
    height_dip: f32,
    slide_y_dip: f32,
    dpi: f32,
) -> (i32, i32, i32, i32) {
    (
        monitor_left,
        monitor_top + dip_to_px(slide_y_dip, dpi),
        screen_w_px.max(320),
        dip_to_px(height_dip, dpi).max(20),
    )
}

fn toggle_window_maximize_state(hwnd_val: isize) {
    if hwnd_val == 0 {
        return;
    }
    unsafe {
        let h = HWND(hwnd_val as *mut _);
        if IsZoomed(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        } else {
            let _ = ShowWindowAsync(h, SW_MAXIMIZE);
        }
    }
}

fn minimize_target_window(hwnd_val: isize) {
    if hwnd_val == 0 {
        return;
    }
    unsafe {
        let _ = ShowWindowAsync(HWND(hwnd_val as *mut _), SW_MINIMIZE);
    }
}

/// Executes an authentic macOS dropdown menu for the active application.
/// Returns `true` if window visibility changed (e.g. window hidden to TopBar Tray).
fn execute_preset_menu(
    cmd: PresetMenuCmd,
    exe_stem: &str,
    anchor_x_px: i32,
    anchor_y_px: i32,
    fg_hwnd: isize,
    lang: UiLang,
    theme: &ThemeConfig,
) -> bool {
    let item = |id: usize, key: &'static str| PopoverEntry::Item {
        id,
        label: lang.t(key).into(),
        danger: false,
    };

    match cmd {
        PresetMenuCmd::BrowserFile => {
            let is_gecko = matches!(exe_stem, "firefox" | "zen" | "waterfox" | "librewolf");
            let entries = vec![
                item(1, "menu.new_tab"),
                item(2, "menu.new_window"),
                item(
                    3,
                    if is_gecko {
                        "menu.new_private_gecko"
                    } else {
                        "menu.new_private"
                    },
                ),
                PopoverEntry::Separator,
                item(4, "menu.reopen_tab"),
                item(5, "menu.save_page"),
                item(6, "menu.print"),
                PopoverEntry::Separator,
                item(7, "menu.close_tab"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'T' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'N' as u16),
                    3 => focus_and_send_shortcut(
                        fg_hwnd,
                        true,
                        true,
                        false,
                        if is_gecko { b'P' as u16 } else { b'N' as u16 },
                    ),
                    4 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'T' as u16),
                    5 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'S' as u16),
                    6 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'P' as u16),
                    7 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'W' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::BrowserEdit | PresetMenuCmd::GenericEdit => {
            let entries = vec![
                item(1, "menu.undo"),
                item(2, "menu.redo"),
                PopoverEntry::Separator,
                item(3, "menu.cut"),
                item(4, "menu.copy"),
                item(5, "menu.paste"),
                item(6, "menu.select_all"),
                PopoverEntry::Separator,
                item(7, "menu.find_dots"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'Z' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'Y' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'X' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'C' as u16),
                    5 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'V' as u16),
                    6 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'A' as u16),
                    7 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'F' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::BrowserView => {
            let entries = vec![
                item(1, "menu.reload"),
                item(2, "menu.hard_reload"),
                PopoverEntry::Separator,
                item(3, "menu.zoom_in"),
                item(4, "menu.zoom_out"),
                item(5, "menu.actual_size"),
                PopoverEntry::Separator,
                item(6, "menu.devtools"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'R' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'R' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBB),
                    4 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBD),
                    5 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'0' as u16),
                    6 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'I' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::BrowserHistory => {
            let entries = vec![
                item(1, "menu.back"),
                item(2, "menu.forward"),
                PopoverEntry::Separator,
                item(3, "menu.show_history"),
                item(4, "menu.reopen_tab"),
                PopoverEntry::Separator,
                item(5, "menu.clear_browsing"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, false, false, true, 0x25),
                    2 => focus_and_send_shortcut(fg_hwnd, false, false, true, 0x27),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'H' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'T' as u16),
                    5 => focus_and_send_shortcut(fg_hwnd, true, true, false, 0x2E),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::BrowserDownloads => {
            let entries = vec![
                item(1, "menu.browser_downloads"),
                item(2, "menu.open_downloads"),
                PopoverEntry::Separator,
                item(3, "menu.open_explorer"),
                item(4, "menu.reopen_tab"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'J' as u16),
                    2 => open_user_folder("Downloads"),
                    3 => WinXAction::FileExplorer.execute(),
                    4 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'T' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::BrowserBookmarks => {
            let entries = vec![
                item(1, "menu.bookmark_tab"),
                item(2, "menu.bookmark_mgr"),
                item(3, "menu.bookmarks_bar"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'D' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'O' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'B' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::CodeFile => {
            let entries = vec![
                item(1, "menu.new_file"),
                item(2, "menu.new_win_shift"),
                PopoverEntry::Separator,
                item(3, "menu.open_file"),
                item(4, "menu.save"),
                item(5, "menu.save_as"),
                PopoverEntry::Separator,
                item(6, "menu.close_editor"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'N' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'N' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'O' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'S' as u16),
                    5 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'S' as u16),
                    6 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'W' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::CodeEdit => {
            let entries = vec![
                item(1, "menu.undo"),
                item(2, "menu.redo"),
                PopoverEntry::Separator,
                item(3, "menu.cut"),
                item(4, "menu.copy"),
                item(5, "menu.paste"),
                PopoverEntry::Separator,
                item(6, "menu.find"),
                item(7, "menu.replace"),
                item(8, "menu.find_workspace"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'Z' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'Y' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'X' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'C' as u16),
                    5 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'V' as u16),
                    6 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'F' as u16),
                    7 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'H' as u16),
                    8 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'F' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::CodeSelection => {
            let entries = vec![
                item(1, "menu.select_all"),
                item(2, "menu.add_next_occ"),
                item(3, "menu.select_all_occ"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'A' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'D' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'L' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::CodeView => {
            let entries = vec![
                item(1, "menu.cmd_palette"),
                PopoverEntry::Separator,
                item(2, "menu.code_explorer"),
                item(3, "menu.code_search"),
                item(4, "menu.source_control"),
                item(5, "menu.toggle_sidebar"),
                PopoverEntry::Separator,
                item(6, "menu.zoom_in"),
                item(7, "menu.zoom_out"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'P' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'E' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'F' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'G' as u16),
                    5 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'B' as u16),
                    6 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBB),
                    7 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBD),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::CodeGo => {
            let entries = vec![
                item(1, "menu.go_to_file"),
                item(2, "menu.go_to_symbol"),
                item(3, "menu.go_to_line"),
                item(4, "menu.problems_panel"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'P' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'O' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'G' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'M' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::CodeTerminal => {
            let entries = vec![
                item(1, "menu.toggle_terminal"),
                item(2, "menu.new_terminal"),
                PopoverEntry::Separator,
                item(3, "menu.win_terminal"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xC0),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, 0xC0),
                    3 => WinXAction::PowerShell.execute(),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::ExplorerFile => {
            let entries = vec![
                item(1, "menu.new_finder_win"),
                item(2, "menu.new_folder"),
                PopoverEntry::Separator,
                item(3, "menu.open_terminal"),
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: 4,
                    label: lang.t("tb.empty_trash").into(),
                    danger: true,
                },
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => WinXAction::FileExplorer.execute(),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'N' as u16),
                    3 => WinXAction::PowerShell.execute(),
                    4 => {
                        let _ = empty_recycle_bin();
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::ExplorerEdit => {
            let entries = vec![
                item(1, "menu.undo"),
                PopoverEntry::Separator,
                item(2, "menu.cut"),
                item(3, "menu.copy"),
                item(4, "menu.paste"),
                item(5, "menu.select_all"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'Z' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'X' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'C' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'V' as u16),
                    5 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'A' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::ExplorerView => {
            let entries = vec![
                item(1, "dock.control_panel"),
                item(2, "menu.win_settings_plain"),
                item(3, "display.settings"),
                PopoverEntry::Separator,
                item(4, "menu.refresh_f5"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => WinXAction::ControlPanel.execute(),
                    2 => WinXAction::WindowsSettings.execute(),
                    3 => WinXAction::DisplaySettings.execute(),
                    4 => focus_and_send_shortcut(fg_hwnd, false, false, false, 0x74),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::ExplorerGo => {
            let entries = vec![
                item(1, "menu.this_pc"),
                item(2, "dock.desktop"),
                item(3, "menu.downloads"),
                item(4, "menu.documents"),
                item(5, "menu.pictures"),
                PopoverEntry::Separator,
                item(6, "dock.task_manager"),
                item(7, "menu.run_cmd"),
                item(8, "menu.system_info"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => WinXAction::FileExplorer.execute(),
                    2 => open_user_folder("Desktop"),
                    3 => open_user_folder("Downloads"),
                    4 => open_user_folder("Documents"),
                    5 => open_user_folder("Pictures"),
                    6 => WinXAction::TaskManager.execute(),
                    7 => WinXAction::RunDialog.execute(),
                    8 => WinXAction::System.execute(),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::ExplorerWindow => {
            let entries = vec![
                item(1, "menu.min_all_win"),
                item(2, "menu.restore_hidden_tray"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => {
                        let _ = force_toggle_show_desktop();
                        return true;
                    }
                    2 => {
                        restore_all_hidden_tray_windows();
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::BrowserWindow => {
            let entries = vec![
                item(1, "menu.next_tab"),
                item(2, "menu.prev_tab"),
                PopoverEntry::Separator,
                item(3, "menu.snap_left"),
                item(4, "menu.snap_right"),
                item(5, "menu.min_win"),
                item(6, "tb.zoom_max"),
                PopoverEntry::Separator,
                item(7, "dock.hide_to_tray"),
                item(8, "menu.restore_hidden_tray"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0x09),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, 0x09),
                    3 => snap_window_left(fg_hwnd),
                    4 => snap_window_right(fg_hwnd),
                    5 => {
                        minimize_target_window(fg_hwnd);
                        return true;
                    }
                    6 => {
                        toggle_window_maximize_state(fg_hwnd);
                        return true;
                    }
                    7 => {
                        if hide_window_to_tray(fg_hwnd).is_some() {
                            return true;
                        }
                    }
                    8 => {
                        restore_all_hidden_tray_windows();
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::CodeWindow | PresetMenuCmd::GenericWindow => {
            let entries = vec![
                item(1, "menu.min_win"),
                item(2, "tb.zoom_max"),
                PopoverEntry::Separator,
                item(3, "dock.hide_to_tray"),
                item(4, "menu.restore_hidden_tray"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => {
                        minimize_target_window(fg_hwnd);
                        return true;
                    }
                    2 => {
                        toggle_window_maximize_state(fg_hwnd);
                        return true;
                    }
                    3 => {
                        if hide_window_to_tray(fg_hwnd).is_some() {
                            return true;
                        }
                    }
                    4 => {
                        restore_all_hidden_tray_windows();
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::ChatMain => {
            let entries = vec![
                item(1, "menu.search_chats"),
                item(2, "menu.find_in_chat"),
                PopoverEntry::Separator,
                item(3, "menu.settings_ctrl_comma"),
                item(4, "menu.emoji_picker"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'K' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'F' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBC),
                    4 => open_emoji_picker(),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::ChatView => {
            let entries = vec![
                item(1, "menu.zoom_in"),
                item(2, "menu.zoom_out"),
                item(3, "menu.actual_size"),
                PopoverEntry::Separator,
                item(4, "menu.open_downloads"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBB),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBD),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'0' as u16),
                    4 => open_user_folder("Downloads"),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::TermShell => {
            let entries = vec![
                item(1, "menu.new_tab_shift_t"),
                item(2, "menu.new_win_shift"),
                item(3, "menu.close_pane"),
                PopoverEntry::Separator,
                item(4, "menu.open_pwsh"),
                item(5, "dock.task_manager"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'T' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'N' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'W' as u16),
                    4 => WinXAction::PowerShell.execute(),
                    5 => WinXAction::TaskManager.execute(),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::TermEdit => {
            let entries = vec![
                item(1, "menu.copy_shift"),
                item(2, "menu.paste_shift"),
                item(3, "menu.find_shift"),
                PopoverEntry::Separator,
                item(4, "menu.clipboard_win_v"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'C' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'V' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'F' as u16),
                    4 => open_clipboard_history(),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::TermView => {
            let entries = vec![
                item(1, "menu.cmd_palette"),
                PopoverEntry::Separator,
                item(2, "menu.zoom_in"),
                item(3, "menu.zoom_out"),
                item(4, "menu.default_size"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, true, false, b'P' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBB),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, 0xBD),
                    4 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'0' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::FallbackExplorer => {
            let entries = vec![
                item(1, "menu.open_explorer"),
                PopoverEntry::Separator,
                item(2, "dock.desktop"),
                item(3, "menu.downloads"),
                item(4, "menu.documents"),
                item(5, "menu.pictures"),
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: 6,
                    label: lang.t("tb.empty_trash").into(),
                    danger: true,
                },
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => WinXAction::FileExplorer.execute(),
                    2 => open_user_folder("Desktop"),
                    3 => open_user_folder("Downloads"),
                    4 => open_user_folder("Documents"),
                    5 => open_user_folder("Pictures"),
                    6 => {
                        let _ = empty_recycle_bin();
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::FallbackTools => {
            let entries = vec![
                item(1, "menu.screenshot"),
                item(2, "menu.clipboard_win_v"),
                PopoverEntry::Separator,
                item(3, "menu.open_terminal"),
                item(4, "dock.task_manager"),
                item(5, "menu.run_cmd"),
                PopoverEntry::Separator,
                item(6, "menu.win_settings_plain"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => open_snipping_tool(),
                    2 => open_clipboard_history(),
                    3 => WinXAction::PowerShell.execute(),
                    4 => WinXAction::TaskManager.execute(),
                    5 => WinXAction::RunDialog.execute(),
                    6 => WinXAction::WindowsSettings.execute(),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::FallbackWindow => {
            let entries = vec![
                item(1, "menu.snap_left"),
                item(2, "menu.snap_right"),
                PopoverEntry::Separator,
                item(3, "menu.min_win"),
                item(4, "tb.zoom_max"),
                PopoverEntry::Separator,
                item(5, "dock.hide_to_tray"),
                item(6, "menu.restore_hidden_tray"),
                item(7, "menu.show_desktop"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => snap_window_left(fg_hwnd),
                    2 => snap_window_right(fg_hwnd),
                    3 => {
                        minimize_target_window(fg_hwnd);
                        return true;
                    }
                    4 => {
                        toggle_window_maximize_state(fg_hwnd);
                        return true;
                    }
                    5 => {
                        if hide_window_to_tray(fg_hwnd).is_some() {
                            return true;
                        }
                    }
                    6 => {
                        restore_all_hidden_tray_windows();
                        return true;
                    }
                    7 => {
                        let _ = force_toggle_show_desktop();
                        return true;
                    }
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::GenericFile => {
            let entries = vec![
                item(1, "menu.new_ctrl_n"),
                item(2, "menu.open_ctrl_o"),
                item(3, "menu.save"),
                PopoverEntry::Separator,
                item(4, "menu.close_ctrl_w"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'N' as u16),
                    2 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'O' as u16),
                    3 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'S' as u16),
                    4 => focus_and_send_shortcut(fg_hwnd, true, false, false, b'W' as u16),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::MediaPlayback => {
            let entries = vec![
                item(1, "ctx.play_pause"),
                item(2, "ctx.prev_track"),
                item(3, "ctx.next_track"),
            ];
            if let Some(id) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                theme,
                lang.is_rtl(),
                entries,
            ) {
                match id {
                    1 => control_media_session_async("", MediaControlCmd::TogglePlayPause),
                    2 => control_media_session_async("", MediaControlCmd::Previous),
                    3 => control_media_session_async("", MediaControlCmd::Next),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::MediaPrev => {
            control_media_session_async("", MediaControlCmd::Previous);
            false
        }
        PresetMenuCmd::MediaNext => {
            control_media_session_async("", MediaControlCmd::Next);
            false
        }
    }
}

fn zone_to_popover_id(kind: &HitZoneKind) -> Option<PopoverId> {
    match kind {
        HitZoneKind::SystemLogo => Some(PopoverId::LogoMenu),
        HitZoneKind::ActiveApp => Some(PopoverId::ActiveApp),
        HitZoneKind::PresetMenu(cmd) => Some(PopoverId::PresetMenu(*cmd as u8)),
        HitZoneKind::MediaPopup => Some(PopoverId::Media),
        HitZoneKind::TrayOverflow => Some(PopoverId::TrayOverflow),
        HitZoneKind::Microphone => Some(PopoverId::Microphone),
        HitZoneKind::KeepAwake => Some(PopoverId::KeepAwake),
        HitZoneKind::Bluetooth => Some(PopoverId::Bluetooth),
        HitZoneKind::Wifi => Some(PopoverId::Wifi),
        HitZoneKind::Display => Some(PopoverId::Display),
        HitZoneKind::Battery => Some(PopoverId::Battery),
        HitZoneKind::Volume => Some(PopoverId::Volume),
        HitZoneKind::KeyboardLayout => Some(PopoverId::KeyboardLayout),
        HitZoneKind::ControlCenter => Some(PopoverId::ControlCenter),
        HitZoneKind::Clock => Some(PopoverId::Clock),
        HitZoneKind::Weather => Some(PopoverId::Weather),
        _ => None,
    }
}

fn popup_zone_tag(kind: &HitZoneKind) -> Option<u8> {
    match kind {
        HitZoneKind::SystemLogo => Some(1),
        HitZoneKind::MediaPopup => Some(2),
        HitZoneKind::TrayOverflow => Some(3),
        HitZoneKind::Wifi => Some(4),
        HitZoneKind::Display => Some(5),
        HitZoneKind::Battery => Some(6),
        HitZoneKind::Volume => Some(7),
        HitZoneKind::KeyboardLayout => Some(8),
        HitZoneKind::ControlCenter => Some(9),
        HitZoneKind::Clock => Some(10),
        HitZoneKind::ActiveApp => Some(11),
        HitZoneKind::Bluetooth => Some(12),
        HitZoneKind::Microphone => Some(13),
        HitZoneKind::KeepAwake => Some(14),
        HitZoneKind::Weather => Some(15),
        _ => None,
    }
}

struct ActiveZoneGuard {
    clear_rect: bool,
    popover_id: Option<PopoverId>,
}

impl Drop for ActiveZoneGuard {
    fn drop(&mut self) {
        TOPBAR.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    if let Some(pid) = self.popover_id {
                        st.popover_mgr.end_open(pid);
                    }
                    if self.clear_rect {
                        st.active_zone_rect = None;
                        st.hovered_zone_bounds = None;
                        st.pressed_zone_bounds = None;
                        st.pressed_origin_bounds = None;
                        st.pressed_armed = false;
                        st.hover_alpha.snap(0.0);
                        st.last_frame = Instant::now();
                        st.render();
                    }
                }
            }
        });
    }
}

struct ClickTarget {
    kind: HitZoneKind,
    opens_popup: bool,
    popover_id: Option<PopoverId>,
    anchor_x_px: i32,
    anchor_y_px: i32,
    right_px: i32,
    theme: ThemeConfig,
    lang: UiLang,
    media: Option<MediaTrackInfo>,
    mic_usage: MicrophoneUsageState,
    tray_icons: Vec<TrayAppIcon>,
    last_fg_hwnd: isize,
    awake_now: bool,
    app_name: String,
    exe_stem: String,
}

fn handle_topbar_click_safe(x_px: i32) {
    handle_topbar_click_safe_ex(x_px, false);
}

fn handle_topbar_click_safe_ex(x_px: i32, from_hover_switch: bool) {
    let target = TOPBAR.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return None;
        };
        let st = guard.as_mut()?;
        let x_dip = x_px as f32 * 96.0 / st.dpi;
        let idx = st
            .zones
            .iter()
            .position(|z| x_dip >= z.left && x_dip <= z.right)?;
        let zone_bounds = (st.zones[idx].left, st.zones[idx].right);
        let zone_kind = st.zones[idx].kind.clone();
        // Smooth inline expand/collapse when clicking the tray arrow
        if matches!(zone_kind, HitZoneKind::TrayOverflow) {
            let overflow_count = st
                .telemetry
                .tray_icons
                .iter()
                .filter(|it| !it.is_promoted && !it.is_hidden)
                .count();
            if overflow_count > 0 {
                hide_tray_tooltip();
                st.toggle_tray_expanded();
                return None;
            }
        }
        let anchor_x_px =
            st.monitor_rect.left + dip_to_px((zone_bounds.0 + zone_bounds.1) * 0.5, st.dpi);
        let anchor_y_px = st.monitor_rect.top + dip_to_px(st.height_dip + 4.0, st.dpi);
        let right_px = st.monitor_rect.right - dip_to_px(12.0, st.dpi);
        let tag = popup_zone_tag(&zone_kind);
        // If clicking the exact same TopBar button that just closed via outside-click hook, treat as toggle-close!
        // Never suppress an explicit hover-switch so rapid left/right menu sweeping stays responsive.
        if !from_hover_switch
            && tag.is_some()
            && tag == st.last_popup_zone_tag
            && was_recently_dismissed_outside(360)
        {
            st.last_popup_zone_tag = None;
            return None;
        }
        st.last_popup_zone_tag = tag;
        let popover_id = zone_to_popover_id(&zone_kind);
        let opens_popup = popover_id.is_some();
        if opens_popup {
            // Always tuck Glass Island away before opening any TopBar flyout so popups never
            // overlap an open notch.
            if st.notch.is_open_or_pending() {
                st.notch.collapse_to_resting();
                st.notch.ext_h.snap(0.0);
                st.notch.width.snap(220.0);
                st.notch.content_alpha.snap(0.0);
                st.sync_notch_geometry();
            }
            if let Some(pid) = popover_id {
                st.popover_mgr.begin_open(pid);
            }
            st.active_zone_rect = Some(zone_bounds);
            st.hovered_zone_bounds = None;
            st.pressed_zone_bounds = None;
            st.pressed_origin_bounds = None;
            st.pressed_armed = false;
            st.hover_left.snap(zone_bounds.0);
            st.hover_right.snap(zone_bounds.1);
            st.hover_alpha.snap(0.0);
            st.render();
        }
        Some(ClickTarget {
            kind: zone_kind,
            opens_popup,
            popover_id,
            anchor_x_px,
            anchor_y_px,
            right_px,
            theme: st.effective_theme(),
            lang: st.lang,
            media: st.telemetry.media.clone(),
            mic_usage: st.telemetry.mic_usage.clone(),
            tray_icons: st.telemetry.tray_icons.clone(),
            last_fg_hwnd: st.last_fg_hwnd,
            awake_now: st.config.powertools.awake,
            app_name: st.telemetry.app_name.clone(),
            exe_stem: st.telemetry.exe_stem.clone(),
        })
    });

    if let Some(ct) = target {
        if ct.opens_popup {
            hide_tray_tooltip();
        }
        dispatch_topbar_click_target(ct);
    }
}

fn handle_secondary_topbar_click_safe(
    act: SecondaryZoneAction,
    anchor_x_px: i32,
    anchor_y_px: i32,
    right_px: i32,
) {
    let zone_kind = match act {
        SecondaryZoneAction::Logo => HitZoneKind::SystemLogo,
        SecondaryZoneAction::Clock => HitZoneKind::Clock,
        SecondaryZoneAction::ControlCenter => HitZoneKind::ControlCenter,
        SecondaryZoneAction::Volume => HitZoneKind::Volume,
        SecondaryZoneAction::Wifi => HitZoneKind::Wifi,
        SecondaryZoneAction::Battery => HitZoneKind::Battery,
    };
    let target = TOPBAR.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return None;
        };
        let st = guard.as_mut()?;
        let tag = popup_zone_tag(&zone_kind);
        if tag.is_some() && tag == st.last_popup_zone_tag && was_recently_dismissed_outside(360) {
            st.last_popup_zone_tag = None;
            return None;
        }
        st.last_popup_zone_tag = tag;
        let popover_id = zone_to_popover_id(&zone_kind);
        let opens_popup = popover_id.is_some();
        if opens_popup {
            // Always tuck Glass Island away before opening any TopBar flyout so popups never
            // overlap an open notch.
            if st.notch.is_open_or_pending() {
                st.notch.collapse_to_resting();
                st.notch.ext_h.snap(0.0);
                st.notch.width.snap(220.0);
                st.notch.content_alpha.snap(0.0);
                st.sync_notch_geometry();
            }
            if let Some(pid) = popover_id {
                st.popover_mgr.begin_open(pid);
            }
        }
        Some(ClickTarget {
            kind: zone_kind,
            opens_popup,
            popover_id,
            anchor_x_px,
            anchor_y_px,
            right_px,
            theme: st.effective_theme(),
            lang: st.lang,
            media: st.telemetry.media.clone(),
            mic_usage: st.telemetry.mic_usage.clone(),
            tray_icons: st.telemetry.tray_icons.clone(),
            last_fg_hwnd: st.last_fg_hwnd,
            awake_now: st.config.powertools.awake,
            app_name: st.telemetry.app_name.clone(),
            exe_stem: st.telemetry.exe_stem.clone(),
        })
    });

    if let Some(ct) = target {
        dispatch_topbar_click_target(ct);
    }
}

fn dispatch_topbar_click_target(target: ClickTarget) {
    let ClickTarget {
        kind,
        opens_popup,
        popover_id,
        anchor_x_px,
        anchor_y_px,
        right_px,
        theme,
        lang,
        media,
        mic_usage,
        tray_icons,
        last_fg_hwnd,
        awake_now,
        app_name,
        exe_stem,
    } = target;
    let _active_guard = ActiveZoneGuard {
        clear_rect: opens_popup,
        popover_id,
    };
    if opens_popup {
        hide_tray_tooltip();
    }

    match kind {
        HitZoneKind::SystemLogo => {
            let tr = |en: &'static str, uk: &'static str, ru: &'static str| -> &'static str {
                match lang {
                    UiLang::Uk => uk,
                    UiLang::Ru => ru,
                    _ => en,
                }
            };
            let entries = vec![
                PopoverEntry::Item {
                    id: SYS_ABOUT,
                    label: lang.t("tb.about_pc").into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: SYS_SETTINGS,
                    label: lang.t("dock.settings_menu").into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: SYS_DISABLE_TOPBAR,
                    label: lang.t("tb_cfg.disable_topbar").into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: SYS_WIDGETS,
                    label: lang.t("widgets.menu_open").into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: SYS_WIN_SETTINGS,
                    label: lang.t("tb.win_settings_dots").into(),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: SYS_SPOTLIGHT,
                    label: format!("{} (Alt+Space)", lang.t("common.search")),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: SYS_RUN_DIALOG,
                    label: lang.t("logo.run").into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: SYS_TASKMGR,
                    label: lang.t("dock.task_manager").into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: SYS_RECENT_ITEMS,
                    label: lang.t("logo.recent_items").into(),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: SYS_POWER_MENU,
                    label: format!("{}…", lang.t("power.title")),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: SYS_RESTART_APP,
                    label: lang.t("dock.restart_app").into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: SYS_QUIT,
                    label: lang.t("dock.quit_app").into(),
                    danger: true,
                },
            ];
            if let Some(cmd) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                &theme,
                lang.is_rtl(),
                entries,
            ) {
                let cancel_lbl = lang.t("common.cancel");
                let confirm_action = |icon: ConfirmDialogIcon,
                                      title: &str,
                                      message: &str,
                                      confirm_label: &str,
                                      danger: bool|
                 -> bool {
                    show_macos_confirm_dialog(&ConfirmDialogOptions {
                        icon,
                        title,
                        message,
                        confirm_label,
                        cancel_label: cancel_lbl,
                        danger,
                        rtl: lang.is_rtl(),
                        theme: &theme,
                    })
                };
                match cmd {
                    SYS_WIN_SETTINGS => WinXAction::WindowsSettings.execute(),
                    SYS_RUN_DIALOG => WinXAction::RunDialog.execute(),
                    SYS_TASKMGR => WinXAction::TaskManager.execute(),
                    SYS_POWER_MENU => {
                        show_power_menu(Some(anchor_x_px), Some(anchor_y_px + 4), lang, &theme);
                    }
                    SYS_RECENT_ITEMS => {
                        let recent = list_recent_items(8);
                        let sub_entries = if recent.is_empty() {
                            vec![PopoverEntry::Item {
                                id: 0,
                                label: lang.t("logo.no_recent").into(),
                                danger: false,
                            }]
                        } else {
                            recent
                                .iter()
                                .enumerate()
                                .map(|(i, item)| PopoverEntry::Item {
                                    id: i + 1,
                                    label: item.name.clone(),
                                    danger: false,
                                })
                                .collect()
                        };
                        if let Some(pick) = show_glass_popover_themed_rtl(
                            anchor_x_px,
                            anchor_y_px,
                            PopoverAnchor::BelowTopBar,
                            &theme,
                            lang.is_rtl(),
                            sub_entries,
                        ) {
                            if let Some(item) = pick.checked_sub(1).and_then(|idx| recent.get(idx))
                            {
                                open_recent_item(&item.path);
                            }
                        }
                    }
                    SYS_RESTART_APP => {
                        if confirm_action(
                            ConfirmDialogIcon::AppRestart,
                            tr("Restart GlassShell?", "Перезапустити GlassShell?", "Перезапустить GlassShell?"),
                            tr(
                                "GlassShell will briefly reload its taskbar, dock, and top bar.",
                                "GlassShell швидко перезапустить панель завдань, док і верхню панель.",
                                "GlassShell быстро перезапустит панель задач, док и верхнюю панель.",
                            ),
                            tr("Restart", "Перезапустити", "Перезапустить"),
                            false,
                        ) {
                            TOPBAR.with(|c| {
                                if let Ok(mut guard) = c.try_borrow_mut() {
                                    if let Some(st) = guard.as_mut() {
                                        (st.callback)(TopBarAction::RestartApp);
                                    }
                                }
                            });
                        }
                    }
                    SYS_QUIT => {
                        if confirm_action(
                            ConfirmDialogIcon::AppQuit,
                            tr(
                                "Quit GlassShell?",
                                "Закрити GlassShell?",
                                "Закрыть GlassShell?",
                            ),
                            tr(
                                "Your original Windows taskbar will be restored immediately.",
                                "Стандартну панель завдань Windows буде негайно відновлено.",
                                "Стандартная панель задач Windows будет немедленно восстановлена.",
                            ),
                            tr("Quit", "Вийти", "Выйти"),
                            true,
                        ) {
                            TOPBAR.with(|c| {
                                if let Ok(mut guard) = c.try_borrow_mut() {
                                    if let Some(st) = guard.as_mut() {
                                        (st.callback)(TopBarAction::Quit);
                                    }
                                }
                            });
                        }
                    }
                    _ => TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                match cmd {
                                    SYS_ABOUT => (st.callback)(TopBarAction::OpenAbout),
                                    SYS_SETTINGS => (st.callback)(TopBarAction::OpenSettings),
                                    SYS_DISABLE_TOPBAR => {
                                        st.config.topbar.enabled = false;
                                        let _ = st.config.save();
                                        let cfg = st.config.clone();
                                        st.apply_config(cfg.clone());
                                        (st.callback)(TopBarAction::ConfigChanged(cfg));
                                    }
                                    SYS_WIDGETS => (st.callback)(TopBarAction::OpenWidgetGallery),
                                    SYS_SPOTLIGHT => (st.callback)(TopBarAction::OpenSpotlight),
                                    SYS_RELOAD_UI => {
                                        let fresh = AppConfig::load_or_create();
                                        st.apply_config(fresh.clone());
                                        (st.callback)(TopBarAction::ConfigChanged(fresh));
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }),
                }
            }
        }
        HitZoneKind::ActiveApp => {
            let effective_fg = if last_fg_hwnd != 0 {
                last_fg_hwnd
            } else {
                get_external_foreground_hwnd()
            };
            let mut entries = vec![
                PopoverEntry::Item {
                    id: APP_MINIMIZE,
                    label: format!("{} {app_name}", lang.t("tb.minimize_verb")),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: APP_MAXIMIZE,
                    label: lang.t("tb.zoom_max").into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: APP_HIDE_TRAY,
                    label: lang.t("dock.hide_to_tray").into(),
                    danger: false,
                },
            ];
            if matches!(exe_stem.as_str(), "explorer" | "desktop" | "") {
                entries.push(PopoverEntry::Separator);
                entries.push(PopoverEntry::Item {
                    id: APP_EMPTY_TRASH,
                    label: lang.t("tb.empty_trash").into(),
                    danger: true,
                });
            }
            if effective_fg != 0 && !matches!(exe_stem.as_str(), "explorer" | "desktop" | "") {
                entries.push(PopoverEntry::Separator);
                entries.push(PopoverEntry::Item {
                    id: APP_CLOSE,
                    label: format!("{} {app_name}", lang.t("tb.quit_verb")),
                    danger: true,
                });
            }
            if let Some(cmd) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                &theme,
                lang.is_rtl(),
                entries,
            ) {
                match cmd {
                    APP_MINIMIZE => minimize_target_window(effective_fg),
                    APP_MAXIMIZE => toggle_window_maximize_state(effective_fg),
                    APP_HIDE_TRAY => {
                        let _ = hide_window_to_tray(effective_fg);
                    }
                    APP_EMPTY_TRASH => {
                        let _ = empty_recycle_bin();
                    }
                    APP_CLOSE => close_window(effective_fg),
                    _ => {}
                }
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.refresh_telemetry(true, false);
                            (st.callback)(TopBarAction::WindowsChanged);
                        }
                    }
                });
            }
        }
        HitZoneKind::GlobalMenu { hwnd, index } => {
            TOPBAR.with(|c| {
                if let Ok(guard) = c.try_borrow() {
                    if let Some(st) = guard.as_ref() {
                        st.global_menu.invoke_item(hwnd, index);
                    }
                }
            });
        }
        HitZoneKind::PresetMenu(cmd) => {
            let effective_fg = if last_fg_hwnd != 0 {
                last_fg_hwnd
            } else {
                get_external_foreground_hwnd()
            };
            if execute_preset_menu(
                cmd,
                &exe_stem,
                anchor_x_px,
                anchor_y_px,
                effective_fg,
                lang,
                &theme,
            ) {
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.refresh_telemetry(true, false);
                            (st.callback)(TopBarAction::WindowsChanged);
                        }
                    }
                });
            }
        }
        HitZoneKind::MediaPopup => {
            hide_media_banner();
            let _ = show_media_flyout(anchor_x_px, anchor_y_px, media, lang, &theme);
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::MediaPrev => {
            let src = media.as_ref().map(|m| m.source_app.as_str()).unwrap_or("");
            control_media_session_async(src, MediaControlCmd::Previous);
        }
        HitZoneKind::MediaPlayPause => {
            let src = media.as_ref().map(|m| m.source_app.as_str()).unwrap_or("");
            control_media_session_async(src, MediaControlCmd::TogglePlayPause);
        }
        HitZoneKind::MediaNext => {
            let src = media.as_ref().map(|m| m.source_app.as_str()).unwrap_or("");
            control_media_session_async(src, MediaControlCmd::Next);
        }
        HitZoneKind::TrayOverflow => {
            hide_tray_tooltip();
            let overflow_icons: Vec<TrayAppIcon> = tray_icons
                .into_iter()
                .filter(|it| !it.is_promoted && !it.is_hidden)
                .collect();
            let dispatcher = Box::new(
                |key: TrayIconKey, ev: TrayMouseEvent, sx: i32, sy: i32, rect: [i32; 4]| {
                    TOPBAR.with(|c| {
                        if let Ok(guard) = c.try_borrow() {
                            if let Some(st) = guard.as_ref() {
                                if rect != [0, 0, 0, 0] {
                                    st.tray_mirror.set_single_icon_rect(key, rect);
                                }
                                st.tray_mirror.dispatch_mouse_event(key, ev, sx, sy);
                            }
                        }
                    });
                },
            );
            let outcome = show_tray_flyout(
                anchor_x_px,
                anchor_y_px,
                overflow_icons,
                lang,
                &theme,
                dispatcher,
            );
            match outcome {
                FlyoutOutcome::TrayRightClick {
                    key,
                    screen_x,
                    screen_y,
                    icon_rect,
                } => {
                    TOPBAR.with(|c| {
                        if let Ok(guard) = c.try_borrow() {
                            if let Some(st) = guard.as_ref() {
                                st.tray_mirror.dispatch_right_click_sequence(
                                    key, screen_x, screen_y, icon_rect,
                                );
                            }
                        }
                    });
                }
                FlyoutOutcome::PinTrayIcon { key } => {
                    set_topbar_tray_pin_state(key, true);
                }
                FlyoutOutcome::HiddenShelfChanged => {
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.refresh_telemetry(true, false);
                                (st.callback)(TopBarAction::WindowsChanged);
                            }
                        }
                    });
                }
                _ => {}
            }
        }
        HitZoneKind::TrayIcon { key, .. } => {
            hide_tray_tooltip();
            let (sx, sy) = current_cursor_screen_pos(anchor_x_px, anchor_y_px);
            TOPBAR.with(|c| {
                if let Ok(guard) = c.try_borrow() {
                    if let Some(st) = guard.as_ref() {
                        st.tray_mirror
                            .dispatch_mouse_event(key, TrayMouseEvent::LeftUp, sx, sy);
                    }
                }
            });
        }
        HitZoneKind::Microphone => {
            let _ = show_microphone_flyout(anchor_x_px, anchor_y_px, mic_usage, lang, &theme);
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::KeepAwake => {
            let status_lbl = if awake_now {
                format!("●  {}", lang.t("awake.active"))
            } else {
                lang.t("mod.keep_awake").to_string()
            };
            let entries = vec![
                PopoverEntry::Item {
                    id: 0,
                    label: status_lbl,
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: 1,
                    label: if awake_now {
                        lang.t("awake.disable").into()
                    } else {
                        lang.t("awake.enable").into()
                    },
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("topbar.edit_modules").into(),
                    danger: false,
                },
            ];
            if let Some(cmd) = show_glass_popover_themed_rtl(
                anchor_x_px,
                anchor_y_px,
                PopoverAnchor::BelowTopBar,
                &theme,
                lang.is_rtl(),
                entries,
            ) {
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            match cmd {
                                1 => {
                                    st.config.powertools.awake = !st.config.powertools.awake;
                                    let _ = st.config.save();
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, false);
                                    (st.callback)(TopBarAction::ConfigChanged(cfg));
                                }
                                2 => (st.callback)(TopBarAction::OpenTopBarSettings),
                                _ => {}
                            }
                        }
                    }
                });
            }
        }
        HitZoneKind::Bluetooth => {
            let _ = show_bluetooth_flyout(anchor_x_px, anchor_y_px, lang, &theme);
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::Wifi => {
            let _ = show_wifi_flyout(anchor_x_px, anchor_y_px, lang, &theme);
        }
        HitZoneKind::Display => {
            let outcome = show_display_flyout(anchor_x_px, anchor_y_px, lang, &theme);
            if outcome == FlyoutOutcome::ToggleTheme {
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            (st.callback)(TopBarAction::ToggleTheme);
                        }
                    }
                });
            }
        }
        HitZoneKind::Battery => {
            let outcome = show_battery_flyout(anchor_x_px, anchor_y_px, awake_now, lang, &theme);
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        match outcome {
                            FlyoutOutcome::ToggleAwake => {
                                st.config.powertools.awake = !st.config.powertools.awake;
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                            FlyoutOutcome::OpenBatterySettings => {
                                (st.callback)(TopBarAction::OpenBatterySettings);
                            }
                            _ => {}
                        }
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::Volume => {
            let _ = show_sound_flyout(anchor_x_px, anchor_y_px, lang, &theme);
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::KeyboardLayout => {
            let _ = show_layout_flyout(anchor_x_px, anchor_y_px, last_fg_hwnd, lang, &theme);
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::Search => {
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        (st.callback)(TopBarAction::OpenSpotlight);
                    }
                }
            });
        }
        HitZoneKind::ControlCenter => {
            let mut cc_page = 0usize;
            let mut awake_cur = awake_now || is_awake_enabled();
            let mut theme_cur = theme.clone();
            loop {
                let on_theme_live: Box<dyn FnMut(bool)> = Box::new(|next_dark: bool| {
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.config.theme.dark_mode = next_dark;
                                st.config.theme.mode = Some(if next_dark {
                                    glass_core::ThemeMode::Dark
                                } else {
                                    glass_core::ThemeMode::Light
                                });
                                let _ = st.config.save();
                                let next_cfg = st.config.clone();
                                st.apply_config(next_cfg.clone());
                                (st.callback)(TopBarAction::ConfigChanged(next_cfg));
                            }
                        }
                    });
                });
                let mut cc_cfg_cur = TOPBAR
                    .with(|c| {
                        c.try_borrow()
                            .ok()
                            .and_then(|g| g.as_ref().map(|s| s.config.control_center.clone()))
                    })
                    .unwrap_or_default();
                let outcome = show_control_center_with_config(
                    right_px,
                    anchor_y_px,
                    cc_page,
                    lang,
                    &theme_cur,
                    &cc_cfg_cur,
                    Some(on_theme_live),
                );
                cc_page = outcome.last_page;
                if let Some(updated_cc) = outcome.control_center_changed {
                    cc_cfg_cur = updated_cc.clone();
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.config.control_center = updated_cc;
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                        }
                    });
                }
                let _ = &cc_cfg_cur;
                if let Some(next_dark) = outcome.theme_changed {
                    theme_cur.dark_mode = next_dark;
                    theme_cur.mode = Some(if next_dark {
                        glass_core::ThemeMode::Dark
                    } else {
                        glass_core::ThemeMode::Light
                    });
                }
                if let Some(next_awake) = outcome.awake_changed {
                    awake_cur = next_awake;
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.config.powertools.awake = next_awake;
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                        }
                    });
                }
                match outcome.action {
                    ControlCenterAction::OpenWifi => {
                        if matches!(
                            show_wifi_flyout_ex(anchor_x_px, anchor_y_px, lang, &theme_cur, true),
                            FlyoutOutcome::BackToControlCenter
                        ) {
                            continue;
                        }
                    }
                    ControlCenterAction::OpenBluetooth => {
                        if matches!(
                            show_bluetooth_flyout_ex(
                                anchor_x_px,
                                anchor_y_px,
                                lang,
                                &theme_cur,
                                true
                            ),
                            FlyoutOutcome::BackToControlCenter
                        ) {
                            continue;
                        }
                    }
                    ControlCenterAction::OpenSound => {
                        if matches!(
                            show_sound_flyout_ex(anchor_x_px, anchor_y_px, lang, &theme_cur, true),
                            FlyoutOutcome::BackToControlCenter
                        ) {
                            continue;
                        }
                    }
                    ControlCenterAction::OpenBattery => {
                        match show_battery_flyout_ex(
                            anchor_x_px,
                            anchor_y_px,
                            awake_cur,
                            lang,
                            &theme_cur,
                            true,
                        ) {
                            FlyoutOutcome::BackToControlCenter => continue,
                            FlyoutOutcome::ToggleAwake => {
                                let next = !awake_cur;
                                TOPBAR.with(|c| {
                                    if let Ok(mut guard) = c.try_borrow_mut() {
                                        if let Some(st) = guard.as_mut() {
                                            st.config.powertools.awake = next;
                                            let _ = st.config.save();
                                            let cfg = st.config.clone();
                                            (st.callback)(TopBarAction::ConfigChanged(cfg));
                                        }
                                    }
                                });
                            }
                            FlyoutOutcome::OpenBatterySettings => {
                                TOPBAR.with(|c| {
                                    if let Ok(mut guard) = c.try_borrow_mut() {
                                        if let Some(st) = guard.as_mut() {
                                            (st.callback)(TopBarAction::OpenBatterySettings);
                                        }
                                    }
                                });
                            }
                            _ => {}
                        }
                    }
                    ControlCenterAction::OpenProjection => {
                        if matches!(
                            show_projection_flyout_ex(
                                anchor_x_px,
                                anchor_y_px,
                                lang,
                                &theme_cur,
                                true
                            ),
                            FlyoutOutcome::BackToControlCenter
                        ) {
                            continue;
                        }
                    }
                    ControlCenterAction::ToggleTheme => {
                        TOPBAR.with(|c| {
                            if let Ok(mut guard) = c.try_borrow_mut() {
                                if let Some(st) = guard.as_mut() {
                                    (st.callback)(TopBarAction::ToggleTheme);
                                }
                            }
                        });
                    }
                    ControlCenterAction::OpenSettings => {
                        TOPBAR.with(|c| {
                            if let Ok(mut guard) = c.try_borrow_mut() {
                                if let Some(st) = guard.as_mut() {
                                    (st.callback)(TopBarAction::OpenSettings);
                                }
                            }
                        });
                    }
                    ControlCenterAction::OpenPowerMenu => {
                        show_power_menu(None, None, lang, &theme_cur);
                    }
                    ControlCenterAction::OpenWidgetGallery => {
                        TOPBAR.with(|c| {
                            if let Ok(mut guard) = c.try_borrow_mut() {
                                if let Some(st) = guard.as_mut() {
                                    (st.callback)(TopBarAction::OpenWidgetGallery);
                                }
                            }
                        });
                    }
                    ControlCenterAction::None => {}
                }
                break;
            }
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::Clock => {
            let _ = show_calendar_flyout(anchor_x_px, anchor_y_px, lang, &theme);
        }
        HitZoneKind::Weather => {
            let cur_weather = TOPBAR.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| s.config.topbar.weather.clone()))
            });
            if let Some(wcfg) = cur_weather {
                if let Some(updated_w) =
                    show_weather_flyout(anchor_x_px, anchor_y_px, &wcfg, lang, &theme)
                {
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.config.topbar.weather = updated_w;
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                st.render();
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                        }
                    });
                } else {
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.render();
                            }
                        }
                    });
                }
            }
        }
        HitZoneKind::ShowDesktopCorner => {
            let _ = force_toggle_show_desktop();
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(true, false);
                        (st.callback)(TopBarAction::WindowsChanged);
                    }
                }
            });
        }
    }
}

struct WeatherFetchTracker {
    in_flight: bool,
    last_failed: Option<(String, Instant)>,
}

static WEATHER_FETCH_TRACKER: std::sync::Mutex<WeatherFetchTracker> =
    std::sync::Mutex::new(WeatherFetchTracker {
        in_flight: false,
        last_failed: None,
    });

fn weather_cache_key(lat: f64, lon: f64, use_fahrenheit: bool) -> String {
    format!("{:.3},{:.3}:{}", lat, lon, u8::from(use_fahrenheit))
}

fn is_weather_recently_failed(lat: f64, lon: f64, use_fahrenheit: bool) -> bool {
    let key = weather_cache_key(lat, lon, use_fahrenheit);
    WEATHER_FETCH_TRACKER
        .lock()
        .ok()
        .and_then(|g| {
            g.last_failed
                .as_ref()
                .map(|(k, at)| *k == key && at.elapsed() < std::time::Duration::from_secs(15))
        })
        .unwrap_or(false)
}

fn trigger_topbar_weather_refresh(bar_hwnd_raw: isize, lat: f64, lon: f64, use_fahrenheit: bool) {
    let key = weather_cache_key(lat, lon, use_fahrenheit);
    {
        let Ok(mut tracker) = WEATHER_FETCH_TRACKER.lock() else {
            return;
        };
        if tracker.in_flight {
            return;
        }
        if let Some((ref failed_key, failed_at)) = tracker.last_failed {
            if *failed_key == key && failed_at.elapsed() < std::time::Duration::from_secs(15) {
                return;
            }
        }
        tracker.in_flight = true;
    }
    std::thread::spawn(move || {
        struct WeatherFetchGuard {
            key: Option<String>,
            ok: bool,
        }
        impl Drop for WeatherFetchGuard {
            fn drop(&mut self) {
                if let Ok(mut tracker) = WEATHER_FETCH_TRACKER.lock() {
                    tracker.in_flight = false;
                    if self.ok {
                        tracker.last_failed = None;
                    } else if let Some(k) = self.key.take() {
                        tracker.last_failed = Some((k, Instant::now()));
                    }
                }
            }
        }
        let mut guard = WeatherFetchGuard {
            key: Some(key),
            ok: false,
        };
        if let Ok(snap) = glass_win_shell::fetch_weather_forecast(lat, lon, use_fahrenheit) {
            glass_win_shell::store_cached_weather(lat, lon, snap);
            guard.ok = true;
        }
        drop(guard);
        if bar_hwnd_raw != 0 {
            unsafe {
                let h = HWND(bar_hwnd_raw as *mut _);
                if windows::Win32::UI::WindowsAndMessaging::IsWindow(h).as_bool() {
                    let _ = PostMessageW(h, WM_APP_WEATHER_READY, WPARAM(0), LPARAM(0));
                }
            }
        }
    });
}

fn current_cursor_screen_pos(fallback_x: i32, fallback_y: i32) -> (i32, i32) {
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
        (pt.x, pt.y)
    } else {
        (fallback_x, fallback_y)
    }
}

fn set_topbar_tray_pin_state(key: TrayIconKey, promoted: bool) {
    TOPBAR.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                if let Some((stable_id, new_val)) = st.tray_mirror.set_icon_promoted(key, promoted)
                {
                    st.config
                        .topbar
                        .tray_pin_overrides
                        .insert(stable_id, new_val);
                    let _ = st.config.save();
                    let cfg = st.config.clone();
                    st.refresh_telemetry(true, false);
                    (st.callback)(TopBarAction::ConfigChanged(cfg));
                }
            }
        }
    });
}

fn hit_topbar_tray_icon(x_px: i32) -> Option<(TrayIconKey, i32, UiLang, ThemeConfig)> {
    TOPBAR.with(|c| {
        let Ok(guard) = c.try_borrow() else {
            return None;
        };
        let st = guard.as_ref()?;
        let x_dip = x_px as f32 * 96.0 / st.dpi;
        let zone = st
            .zones
            .iter()
            .find(|z| x_dip >= z.left && x_dip <= z.right)?;
        if let HitZoneKind::TrayIcon { key, .. } = zone.kind {
            Some((
                key,
                dip_to_px(st.height_dip + 4.0, st.dpi),
                st.lang,
                st.config.theme.clone(),
            ))
        } else {
            None
        }
    })
}

fn run_context_menu(
    anchor_x_px: i32,
    anchor_y_px: i32,
    theme: &ThemeConfig,
    entries: Vec<PopoverEntry>,
) -> Option<usize> {
    let _guard = ActiveZoneGuard {
        clear_rect: false,
        popover_id: Some(PopoverId::ContextMenu),
    };
    let rtl = TOPBAR.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.popover_mgr.begin_open(PopoverId::ContextMenu);
                return st.lang.is_rtl();
            }
        }
        false
    });
    show_glass_popover_themed_rtl(
        anchor_x_px,
        anchor_y_px,
        PopoverAnchor::BelowTopBar,
        theme,
        rtl,
        entries,
    )
}

fn handle_topbar_rclick_safe(x_px: i32) {
    hide_tray_tooltip();
    // Collapse any open Notch on right-click so TopBar context menus never overlap it.
    let mut collapsed_notch = false;
    TOPBAR.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                if st.notch.is_open_or_pending() {
                    st.notch.snap_collapsed();
                    st.sync_notch_geometry();
                    st.render();
                    collapsed_notch = true;
                }
            }
        }
    });
    let _ = collapsed_notch;
    // Right-clicking a System Tray icon dispatches the app's REAL native Windows tray context menu!
    // (Hold Shift + Right-Click to toggle "Hide under Arrow" / "Always Show in TopBar".)
    if let Some((key, ay, lang, theme)) = hit_topbar_tray_icon(x_px) {
        let shift_held = unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };
        if shift_held {
            let is_promoted = TOPBAR.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| {
                        g.as_ref().and_then(|s| {
                            s.telemetry
                                .tray_icons
                                .iter()
                                .find(|it| it.key == key)
                                .map(|it| it.is_promoted)
                        })
                    })
                    .unwrap_or(true)
            });
            let toggle_label = if is_promoted {
                lang.t("tray.hide_under_arrow")
            } else {
                lang.t("tray.always_show")
            };
            let entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: toggle_label.into(),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("tray.manage_icons").into(),
                    danger: false,
                },
            ];
            match run_context_menu(x_px, ay, &theme, entries) {
                Some(1) => {
                    set_topbar_tray_pin_state(key, !is_promoted);
                }
                Some(2) => {
                    let all_icons = TOPBAR.with(|c| {
                        c.try_borrow()
                            .ok()
                            .and_then(|g| {
                                g.as_ref().map(|s| {
                                    s.telemetry
                                        .tray_icons
                                        .iter()
                                        .filter(|it| !it.is_hidden)
                                        .cloned()
                                        .collect::<Vec<_>>()
                                })
                            })
                            .unwrap_or_default()
                    });
                    let dispatcher = Box::new(
                        |k: TrayIconKey, ev: TrayMouseEvent, sx: i32, sy: i32, rect: [i32; 4]| {
                            TOPBAR.with(|c2| {
                                if let Ok(g2) = c2.try_borrow() {
                                    if let Some(s2) = g2.as_ref() {
                                        if rect != [0, 0, 0, 0] {
                                            s2.tray_mirror.set_single_icon_rect(k, rect);
                                        }
                                        s2.tray_mirror.dispatch_mouse_event(k, ev, sx, sy);
                                    }
                                }
                            });
                        },
                    );
                    if let FlyoutOutcome::PinTrayIcon { key: pk } =
                        show_tray_flyout(x_px, ay, all_icons, lang, &theme, dispatcher)
                    {
                        set_topbar_tray_pin_state(pk, true);
                    }
                }
                _ => {}
            }
        } else {
            let (sx, sy) = current_cursor_screen_pos(x_px, ay);
            TOPBAR.with(|c| {
                if let Ok(guard) = c.try_borrow() {
                    if let Some(st) = guard.as_ref() {
                        st.tray_mirror
                            .dispatch_mouse_event(key, TrayMouseEvent::RightUp, sx, sy);
                    }
                }
            });
        }
        return;
    }

    let info = TOPBAR.with(|c| {
        let Ok(guard) = c.try_borrow() else {
            return None;
        };
        let st = guard.as_ref()?;
        let x_dip = x_px as f32 * 96.0 / st.dpi;
        let hit_kind = st
            .zones
            .iter()
            .find(|z| x_dip >= z.left && x_dip <= z.right)
            .map(|z| z.kind.clone());
        Some((
            hit_kind,
            st.monitor_rect.left + x_px,
            st.monitor_rect.top + dip_to_px(st.height_dip + 4.0, st.dpi),
            st.config.theme.clone(),
            st.lang,
            st.telemetry.wifi_on,
            st.telemetry.bt_on,
            st.telemetry.muted,
            st.telemetry.mic_muted,
            st.config.powertools.awake,
            st.modules_cfg.is_clock_centered(),
            st.config.topbar.show_global_menu,
            st.config.topbar.show_system_tray,
            st.config.topbar.adaptive_color,
            st.config.topbar.adaptive_disable_glass,
            st.config.media.show_in_topbar,
            st.config.topbar.show_desktop_strip,
        ))
    });

    let Some((
        hit_kind,
        screen_x_px,
        anchor_y_px,
        theme,
        lang,
        wifi_on,
        bt_on,
        muted,
        mic_muted,
        awake_now,
        clock_centered,
        global_menu,
        show_tray,
        adaptive,
        adaptive_solid,
        media_bar,
        desktop_strip,
    )) = info
    else {
        return;
    };
    let x_px = screen_x_px;

    // Contextual quick right-click menus for TopBar system/status widgets
    match hit_kind {
        Some(HitZoneKind::SystemLogo) => {
            show_power_menu(Some(x_px), Some(anchor_y_px + 4), lang, &theme);
            return;
        }
        Some(HitZoneKind::Volume) => {
            let devices = list_audio_output_devices();
            let mut entries = Vec::new();
            for (idx, dev) in devices.iter().take(6).enumerate() {
                let prefix = if dev.is_default { "✓  " } else { "    " };
                entries.push(PopoverEntry::Item {
                    id: 100 + idx,
                    label: format!("{prefix}{}", dev.name),
                    danger: false,
                });
            }
            if !entries.is_empty() {
                entries.push(PopoverEntry::Separator);
            }
            let mute_lbl = if muted {
                format!("✓  {}", lang.t("ctx.toggle_mute"))
            } else {
                lang.t("ctx.toggle_mute").to_string()
            };
            entries.push(PopoverEntry::Item {
                id: 1,
                label: mute_lbl,
                danger: false,
            });
            entries.push(PopoverEntry::Item {
                id: 2,
                label: lang.t("ctx.sound_settings").into(),
                danger: false,
            });
            entries.push(PopoverEntry::Separator);
            entries.push(PopoverEntry::Item {
                id: TOP_EDIT_MODULES,
                label: lang.t("topbar.edit_modules").into(),
                danger: false,
            });
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                match cmd {
                    1 => {
                        toggle_master_mute();
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(s) = g.as_mut() {
                                    s.refresh_telemetry(true, false);
                                }
                            }
                        });
                    }
                    2 => WinXAction::SoundSettings.execute(),
                    TOP_EDIT_MODULES => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                (s.callback)(TopBarAction::OpenTopBarSettings);
                            }
                        }
                    }),
                    idx_id if idx_id >= 100 => {
                        if let Some(dev) = devices.get(idx_id - 100) {
                            let _ = set_default_audio_output_device(&dev.id);
                            TOPBAR.with(|c| {
                                if let Ok(mut g) = c.try_borrow_mut() {
                                    if let Some(s) = g.as_mut() {
                                        s.refresh_telemetry(true, false);
                                    }
                                }
                            });
                        }
                    }
                    _ => {}
                }
            }
            return;
        }
        Some(HitZoneKind::Wifi) => {
            let entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: format!(
                        "{} ({})",
                        lang.t("ctx.toggle_wifi"),
                        if wifi_on {
                            lang.t("common.on")
                        } else {
                            lang.t("common.off")
                        }
                    ),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("ctx.network_settings").into(),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: TOP_EDIT_MODULES,
                    label: lang.t("topbar.edit_modules").into(),
                    danger: false,
                },
            ];
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                match cmd {
                    1 => {
                        let _ = set_wifi_radio_enabled(!wifi_on);
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(s) = g.as_mut() {
                                    s.refresh_telemetry(true, false);
                                }
                            }
                        });
                    }
                    2 => WinXAction::WifiSettings.execute(),
                    TOP_EDIT_MODULES => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                (s.callback)(TopBarAction::OpenTopBarSettings);
                            }
                        }
                    }),
                    _ => {}
                }
            }
            return;
        }
        Some(HitZoneKind::Bluetooth) => {
            let entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: format!(
                        "{} ({})",
                        lang.t("ctx.toggle_bt"),
                        if bt_on {
                            lang.t("common.on")
                        } else {
                            lang.t("common.off")
                        }
                    ),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("ctx.bluetooth_settings").into(),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: TOP_EDIT_MODULES,
                    label: lang.t("topbar.edit_modules").into(),
                    danger: false,
                },
            ];
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                match cmd {
                    1 => {
                        let _ = set_bluetooth_radio_enabled(!bt_on);
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(s) = g.as_mut() {
                                    s.refresh_telemetry(true, false);
                                }
                            }
                        });
                    }
                    2 => WinXAction::BluetoothSettings.execute(),
                    TOP_EDIT_MODULES => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                (s.callback)(TopBarAction::OpenTopBarSettings);
                            }
                        }
                    }),
                    _ => {}
                }
            }
            return;
        }
        Some(HitZoneKind::Microphone) => {
            let entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: if mic_muted {
                        format!("✓  {}", lang.t("ctx.toggle_mic_mute"))
                    } else {
                        lang.t("ctx.toggle_mic_mute").to_string()
                    },
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("ctx.sound_settings").into(),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: TOP_EDIT_MODULES,
                    label: lang.t("topbar.edit_modules").into(),
                    danger: false,
                },
            ];
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                match cmd {
                    1 => {
                        toggle_master_mic_mute();
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(s) = g.as_mut() {
                                    s.refresh_telemetry(true, false);
                                }
                            }
                        });
                    }
                    2 => WinXAction::SoundSettings.execute(),
                    TOP_EDIT_MODULES => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                (s.callback)(TopBarAction::OpenTopBarSettings);
                            }
                        }
                    }),
                    _ => {}
                }
            }
            return;
        }
        Some(HitZoneKind::Battery) => {
            let entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: if awake_now {
                        lang.t("awake.disable").into()
                    } else {
                        lang.t("awake.enable").into()
                    },
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("ctx.battery_settings").into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 3,
                    label: lang.t("ctx.power_settings").into(),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: TOP_EDIT_MODULES,
                    label: lang.t("topbar.edit_modules").into(),
                    danger: false,
                },
            ];
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                match cmd {
                    1 => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                s.config.powertools.awake = !s.config.powertools.awake;
                                let _ = s.config.save();
                                let cfg = s.config.clone();
                                s.refresh_telemetry(true, false);
                                (s.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                        }
                    }),
                    2 => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                (s.callback)(TopBarAction::OpenBatterySettings);
                            }
                        }
                    }),
                    3 => open_battery_settings(),
                    TOP_EDIT_MODULES => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                (s.callback)(TopBarAction::OpenTopBarSettings);
                            }
                        }
                    }),
                    _ => {}
                }
            }
            return;
        }
        Some(HitZoneKind::KeepAwake) => {
            let entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: if awake_now {
                        lang.t("awake.disable").into()
                    } else {
                        lang.t("awake.enable").into()
                    },
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: TOP_EDIT_MODULES,
                    label: lang.t("topbar.edit_modules").into(),
                    danger: false,
                },
            ];
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                TOPBAR.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(s) = g.as_mut() {
                            match cmd {
                                1 => {
                                    s.config.powertools.awake = !s.config.powertools.awake;
                                    let _ = s.config.save();
                                    let cfg = s.config.clone();
                                    s.refresh_telemetry(true, false);
                                    (s.callback)(TopBarAction::ConfigChanged(cfg));
                                }
                                TOP_EDIT_MODULES => (s.callback)(TopBarAction::OpenTopBarSettings),
                                _ => {}
                            }
                        }
                    }
                });
            }
            return;
        }
        Some(HitZoneKind::TrayOverflow) => {
            let (tray_expanded, all_tray): (bool, Vec<TrayAppIcon>) = TOPBAR.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| {
                        g.as_ref().map(|s| {
                            (
                                s.tray_expanded,
                                s.telemetry
                                    .tray_icons
                                    .iter()
                                    .filter(|it| !it.is_hidden)
                                    .cloned()
                                    .collect(),
                            )
                        })
                    })
                    .unwrap_or((false, Vec::new()))
            });
            let mut entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: if tray_expanded {
                        lang.t("tray.collapse_hidden")
                    } else {
                        lang.t("tray.expand_hidden")
                    }
                    .into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("tray.manage_icons").into(),
                    danger: false,
                },
            ];
            if !all_tray.is_empty() {
                entries.push(PopoverEntry::Separator);
                for (i, item) in all_tray.iter().take(12).enumerate() {
                    let prefix = if item.is_promoted { "✓  " } else { "    " };
                    let title = if !item.name.trim().is_empty() {
                        item.name.trim()
                    } else if !item.tooltip.trim().is_empty() {
                        item.tooltip.trim()
                    } else {
                        "App"
                    };
                    let state_tag = if item.is_promoted {
                        lang.t("tray.section_always_visible")
                    } else {
                        lang.t("tray.section_under_arrow")
                    };
                    entries.push(PopoverEntry::Item {
                        id: 100 + i,
                        label: format!("{prefix}{title}  ·  {state_tag}"),
                        danger: false,
                    });
                }
            }
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                match cmd {
                    1 => {
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(s) = g.as_mut() {
                                    s.toggle_tray_expanded();
                                }
                            }
                        });
                    }
                    2 => {
                        let overflow_icons: Vec<TrayAppIcon> =
                            all_tray.into_iter().filter(|it| !it.is_promoted).collect();
                        let dispatcher = Box::new(
                            |key: TrayIconKey,
                             ev: TrayMouseEvent,
                             sx: i32,
                             sy: i32,
                             rect: [i32; 4]| {
                                TOPBAR.with(|c2| {
                                    if let Ok(g2) = c2.try_borrow() {
                                        if let Some(s2) = g2.as_ref() {
                                            if rect != [0, 0, 0, 0] {
                                                s2.tray_mirror.set_single_icon_rect(key, rect);
                                            }
                                            s2.tray_mirror.dispatch_mouse_event(key, ev, sx, sy);
                                        }
                                    }
                                });
                            },
                        );
                        match show_tray_flyout(
                            x_px,
                            anchor_y_px,
                            overflow_icons,
                            lang,
                            &theme,
                            dispatcher,
                        ) {
                            FlyoutOutcome::TrayRightClick {
                                key,
                                screen_x,
                                screen_y,
                                icon_rect,
                            } => {
                                TOPBAR.with(|c2| {
                                    if let Ok(g2) = c2.try_borrow() {
                                        if let Some(s2) = g2.as_ref() {
                                            s2.tray_mirror.dispatch_right_click_sequence(
                                                key, screen_x, screen_y, icon_rect,
                                            );
                                        }
                                    }
                                });
                            }
                            FlyoutOutcome::PinTrayIcon { key } => {
                                set_topbar_tray_pin_state(key, true);
                            }
                            FlyoutOutcome::HiddenShelfChanged => {
                                TOPBAR.with(|c2| {
                                    if let Ok(mut g2) = c2.try_borrow_mut() {
                                        if let Some(s2) = g2.as_mut() {
                                            s2.refresh_telemetry(true, false);
                                            (s2.callback)(TopBarAction::WindowsChanged);
                                        }
                                    }
                                });
                            }
                            _ => {}
                        }
                    }
                    idx_id if idx_id >= 100 => {
                        if let Some(item) = all_tray.get(idx_id - 100) {
                            let next_promoted = !item.is_promoted;
                            set_topbar_tray_pin_state(item.key, next_promoted);
                            let toast_msg = if next_promoted {
                                lang.t("tray.always_show")
                            } else {
                                lang.t("tray.hide_under_arrow")
                            };
                            show_hud_toast_themed(toast_msg, &theme);
                        }
                    }
                    _ => {}
                }
            }
            return;
        }
        Some(
            HitZoneKind::MediaPopup
            | HitZoneKind::MediaPrev
            | HitZoneKind::MediaPlayPause
            | HitZoneKind::MediaNext,
        ) => {
            let entries = vec![
                PopoverEntry::Item {
                    id: 1,
                    label: lang.t("ctx.play_pause").into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 2,
                    label: lang.t("ctx.prev_track").into(),
                    danger: false,
                },
                PopoverEntry::Item {
                    id: 3,
                    label: lang.t("ctx.next_track").into(),
                    danger: false,
                },
                PopoverEntry::Separator,
                PopoverEntry::Item {
                    id: TOP_EDIT_MODULES,
                    label: lang.t("topbar.edit_modules").into(),
                    danger: false,
                },
            ];
            if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
                match cmd {
                    1 => control_media_session_async("", MediaControlCmd::TogglePlayPause),
                    2 => control_media_session_async("", MediaControlCmd::Previous),
                    3 => control_media_session_async("", MediaControlCmd::Next),
                    TOP_EDIT_MODULES => TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(s) = g.as_mut() {
                                (s.callback)(TopBarAction::OpenTopBarSettings);
                            }
                        }
                    }),
                    _ => {}
                }
            }
            return;
        }
        _ => {}
    }

    let dark_mode = theme.dark_mode;
    let _ = (
        global_menu,
        adaptive,
        adaptive_solid,
        media_bar,
        desktop_strip,
    );

    // Empty TopBar background menu: logical groups (Top Bar -> Desktop & Appearance -> Quick Access -> GlassShell)
    let mut entries = vec![
        PopoverEntry::Item {
            id: TOP_CUSTOMIZE_TOPBAR,
            label: lang.t("topbar.arrange_icons").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: TOP_TOGGLE_CLOCK_POS,
            label: if clock_centered {
                lang.t("tb.clock_right")
            } else {
                lang.t("tb_cfg.center_clock")
            }
            .into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: TOP_EDIT_MODULES,
            label: lang.t("topbar.topbar_settings").into(),
            danger: false,
        },
        PopoverEntry::Separator,
        PopoverEntry::Item {
            id: SYS_WIDGETS,
            label: lang.t("widgets.menu_open").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: TOP_TOGGLE_THEME,
            label: if dark_mode {
                lang.t("tb.switch_light")
            } else {
                lang.t("tb.switch_dark")
            }
            .into(),
            danger: false,
        },
    ];
    if show_tray {
        entries.push(PopoverEntry::Item {
            id: TOP_OPEN_TRAY_OVERFLOW,
            label: lang.t("tb.hidden_tray_title").into(),
            danger: false,
        });
    }
    entries.extend([
        PopoverEntry::Separator,
        PopoverEntry::Item {
            id: SYS_SPOTLIGHT,
            label: lang.t("dock.spotlight_menu").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: SYS_TASKMGR,
            label: lang.t("dock.task_manager").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: SYS_POWER_MENU,
            label: format!("{}…", lang.t("power.title")),
            danger: false,
        },
        PopoverEntry::Separator,
        PopoverEntry::Item {
            id: SYS_SETTINGS,
            label: lang.t("dock.settings_menu").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: SYS_DISABLE_TOPBAR,
            label: lang.t("tb_cfg.disable_topbar").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: SYS_RESTART_APP,
            label: lang.t("dock.restart_app").into(),
            danger: false,
        },
        PopoverEntry::Item {
            id: SYS_QUIT,
            label: lang.t("dock.quit_app").into(),
            danger: true,
        },
    ]);

    if let Some(cmd) = run_context_menu(x_px, anchor_y_px, &theme, entries) {
        match cmd {
            SYS_TASKMGR => WinXAction::TaskManager.execute(),
            SYS_POWER_MENU => {
                show_power_menu(Some(x_px), Some(anchor_y_px + 4), lang, &theme);
            }
            _ => TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        match cmd {
                            TOP_CUSTOMIZE_TOPBAR => st.enter_edit_mode(),
                            TOP_EDIT_MODULES => (st.callback)(TopBarAction::OpenTopBarSettings),
                            SYS_SETTINGS => (st.callback)(TopBarAction::OpenSettings),
                            SYS_DISABLE_TOPBAR => {
                                st.config.topbar.enabled = false;
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                st.apply_config(cfg.clone());
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                            SYS_SPOTLIGHT => (st.callback)(TopBarAction::OpenSpotlight),
                            SYS_WIDGETS => (st.callback)(TopBarAction::OpenWidgetGallery),
                            SYS_EXPORT => (st.callback)(TopBarAction::ExportBackup),
                            SYS_IMPORT => (st.callback)(TopBarAction::ImportBackup),
                            SYS_RESTART_APP => (st.callback)(TopBarAction::RestartApp),
                            SYS_QUIT => (st.callback)(TopBarAction::Quit),
                            TOP_TOGGLE_THEME => (st.callback)(TopBarAction::ToggleTheme),
                            TOP_TOGGLE_CLOCK_POS => {
                                st.config.topbar.clock_centered = !st.config.topbar.clock_centered;
                                st.modules_cfg
                                    .sync_clock_centered(st.config.topbar.clock_centered);
                                let _ = st.modules_cfg.save_atomic();
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                st.refresh_telemetry(true, false);
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                            TOP_TOGGLE_DESKTOP_STRIP => {
                                st.config.topbar.show_desktop_strip =
                                    !st.config.topbar.show_desktop_strip;
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                st.refresh_telemetry(true, false);
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                            TOP_TOGGLE_ADAPTIVE => {
                                st.config.topbar.adaptive_color = !st.config.topbar.adaptive_color;
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                st.refresh_telemetry(true, false);
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                            TOP_TOGGLE_ADAPTIVE_SOLID => {
                                st.config.topbar.adaptive_disable_glass =
                                    !st.config.topbar.adaptive_disable_glass;
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                st.refresh_telemetry(true, false);
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                            TOP_TOGGLE_MEDIA_BAR => {
                                st.config.media.show_in_topbar = !st.config.media.show_in_topbar;
                                let next_mode = if st.config.media.show_in_topbar {
                                    ModuleVisibility::Contextual
                                } else {
                                    ModuleVisibility::Hidden
                                };
                                st.modules_cfg
                                    .set_mode(TopBarModuleId::MediaPlayer.as_str(), next_mode);
                                let _ = st.modules_cfg.save_atomic();
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                st.refresh_telemetry(true, false);
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                            TOP_TOGGLE_GLOBAL_MENU => {
                                st.config.topbar.show_global_menu =
                                    !st.config.topbar.show_global_menu;
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                st.refresh_telemetry(true, true);
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                            TOP_TOGGLE_TRAY => {
                                st.config.topbar.show_system_tray =
                                    !st.config.topbar.show_system_tray;
                                let next_mode = if st.config.topbar.show_system_tray {
                                    ModuleVisibility::Contextual
                                } else {
                                    ModuleVisibility::Hidden
                                };
                                st.modules_cfg
                                    .set_mode(TopBarModuleId::SystemTray.as_str(), next_mode);
                                let _ = st.modules_cfg.save_atomic();
                                let _ = st.config.save();
                                let cfg = st.config.clone();
                                st.refresh_telemetry(true, false);
                                (st.callback)(TopBarAction::ConfigChanged(cfg));
                            }
                            TOP_OPEN_TRAY_OVERFLOW => {
                                let overflow_icons: Vec<TrayAppIcon> = st
                                    .telemetry
                                    .tray_icons
                                    .iter()
                                    .filter(|it| !it.is_promoted && !it.is_hidden)
                                    .cloned()
                                    .collect();
                                drop(guard);
                                let dispatcher = Box::new(
                                    |key: TrayIconKey,
                                     ev: TrayMouseEvent,
                                     sx: i32,
                                     sy: i32,
                                     rect: [i32; 4]| {
                                        TOPBAR.with(|c2| {
                                            if let Ok(guard2) = c2.try_borrow() {
                                                if let Some(st2) = guard2.as_ref() {
                                                    if rect != [0, 0, 0, 0] {
                                                        st2.tray_mirror
                                                            .set_single_icon_rect(key, rect);
                                                    }
                                                    st2.tray_mirror
                                                        .dispatch_mouse_event(key, ev, sx, sy);
                                                }
                                            }
                                        });
                                    },
                                );
                                match show_tray_flyout(
                                    x_px,
                                    anchor_y_px,
                                    overflow_icons,
                                    lang,
                                    &theme,
                                    dispatcher,
                                ) {
                                    FlyoutOutcome::TrayRightClick {
                                        key,
                                        screen_x,
                                        screen_y,
                                        icon_rect,
                                    } => {
                                        TOPBAR.with(|c2| {
                                            if let Ok(g2) = c2.try_borrow() {
                                                if let Some(s2) = g2.as_ref() {
                                                    s2.tray_mirror.dispatch_right_click_sequence(
                                                        key, screen_x, screen_y, icon_rect,
                                                    );
                                                }
                                            }
                                        });
                                    }
                                    FlyoutOutcome::PinTrayIcon { key } => {
                                        set_topbar_tray_pin_state(key, true);
                                    }
                                    FlyoutOutcome::HiddenShelfChanged => {
                                        TOPBAR.with(|c2| {
                                            if let Ok(mut g2) = c2.try_borrow_mut() {
                                                if let Some(s2) = g2.as_mut() {
                                                    s2.refresh_telemetry(true, false);
                                                    (s2.callback)(TopBarAction::WindowsChanged);
                                                }
                                            }
                                        });
                                    }
                                    _ => {}
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }),
        }
    }
}

unsafe extern "system" fn topbar_backdrop_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                paint_transparent_backdrop(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe extern "system" fn topbar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        topbar_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn topbar_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_MOUSEACTIVATE => {
            let is_edit = TOPBAR.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| s.edit_mode))
                    .unwrap_or(false)
            });
            LRESULT(if is_edit { MA_ACTIVATE } else { MA_NOACTIVATE } as isize)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let use_hand = TOPBAR.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| {
                            g.as_ref().map(|s| {
                                s.edit_mode && s.edit_hover_target != EditHoverTarget::None
                            })
                        })
                        .unwrap_or(false)
                });
                let cursor_id = if use_hand { IDC_HAND } else { IDC_ARROW };
                let _ = SetCursor(LoadCursorW(None, cursor_id).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 {
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.edit_mode {
                                st.exit_edit_mode();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut tip_update: Option<Option<(i32, i32, String, bool)>> = None;
            let mut hide_tip_now = false;
            TOPBAR.with(|c| {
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
                        let x_dip = x_px as f32 * 96.0 / st.dpi;
                        let y_dip = y_px as f32 * 96.0 / st.dpi;

                        // 1b. Integrated Glass Island hover peek & button highlight
                        if st.config.topbar.glass_island_enabled && !st.edit_mode {
                            let in_notch = st.notch.point_in_notch(x_dip, y_dip, st.height_dip);
                            let in_inline =
                                st.notch
                                    .point_in_inline_indicators(x_dip, y_dip, st.height_dip);
                            let over_weather = st.zones.iter().any(|z| {
                                x_dip >= z.left
                                    && x_dip <= z.right
                                    && matches!(z.kind, HitZoneKind::Weather)
                            });
                            let in_center = y_dip <= st.height_dip
                                && !over_weather
                                && x_dip >= st.notch_center_left_dip
                                && x_dip <= st.notch_center_right_dip;
                            let toggled = st.notch.set_hovered(in_notch || in_inline || in_center);
                            let next_act = if in_notch {
                                st.notch.hit_test(x_dip, y_dip)
                            } else {
                                None
                            };
                            let act_changed = next_act != st.notch.hover_action;
                            st.notch.hover_action = next_act;
                            if toggled && st.notch.hovered {
                                st.trigger_notch_artwork_fetch();
                            }
                            if in_notch {
                                st.hovered_zone_bounds = None;
                                st.hover_alpha.set_target(0.0);
                            }
                            if toggled || act_changed {
                                st.mark_animating();
                                st.render();
                            }
                            if in_notch || in_inline {
                                return;
                            }
                        }

                        // 1. Visual TopBar Edit Mode hover & drag-and-drop
                        if st.edit_mode {
                            if let Some(ref mut drag) = st.edit_drag {
                                drag.cur_x_dip = x_dip;
                                drag.cur_y_dip = y_dip;
                                if !drag.active
                                    && exceeds_edit_drag_threshold(
                                        x_dip - drag.start_x_dip,
                                        y_dip - drag.start_y_dip,
                                    )
                                {
                                    drag.active = true;
                                }
                                if drag.active {
                                    let dtgt = if y_dip <= st.height_dip + 10.0 || drag.from_shelf {
                                        Some(resolve_edit_drop_target(
                                            x_dip,
                                            &st.edit_zone_rects,
                                            &st.edit_capsules,
                                            drag.id,
                                        ))
                                    } else {
                                        None
                                    };
                                    drag.drop_target = dtgt;
                                    st.update_edit_neighbor_shifts();
                                    st.render();
                                }
                                return;
                            }
                            let hit_rect = |r: D2D_RECT_F| {
                                x_dip >= r.left
                                    && x_dip <= r.right
                                    && y_dip >= r.top
                                    && y_dip <= r.bottom
                            };
                            let next_hov = if st.edit_done_rect.map(hit_rect).unwrap_or(false) {
                                EditHoverTarget::Done
                            } else if st.edit_reset_rect.map(hit_rect).unwrap_or(false) {
                                EditHoverTarget::Reset
                            } else if let Some((id, _, _)) =
                                st.edit_capsules.iter().find(|(_, _, r)| hit_rect(*r))
                            {
                                EditHoverTarget::BarModule(*id)
                            } else if let Some((id, _)) =
                                st.edit_shelf_capsules.iter().find(|(_, r)| hit_rect(*r))
                            {
                                EditHoverTarget::ShelfModule(*id)
                            } else {
                                EditHoverTarget::None
                            };
                            if next_hov != st.edit_hover_target {
                                st.edit_hover_target = next_hov;
                                st.render();
                            }
                            return;
                        }

                        // 2. Smooth Tray Icon Drag (5.5 DIP movement threshold)
                        if let Some(ref mut drag) = st.tray_drag {
                            let dx_dip = (x_px - drag.start_x_px) as f32 * 96.0 / st.dpi;
                            let dy_dip = (y_px - drag.start_y_px) as f32 * 96.0 / st.dpi;
                            drag.cur_x_dip = x_dip;
                            drag.cur_y_dip = y_dip;
                            let just_activated =
                                !drag.active && exceeds_tray_drag_threshold(dx_dip, dy_dip);
                            if just_activated {
                                drag.active = true;
                                hide_tip_now = true;
                            }
                            if drag.active {
                                if just_activated && !st.tray_expanded {
                                    let has_overflow = st
                                        .telemetry
                                        .tray_icons
                                        .iter()
                                        .any(|it| !it.is_promoted && !it.is_hidden);
                                    if has_overflow {
                                        st.tray_expanded = true;
                                        st.tray_expand_spring.set_target(1.0);
                                        if !glass_gfx::global_motion().enabled {
                                            st.tray_expand_spring.snap(1.0);
                                        } else {
                                            st.mark_animating();
                                        }
                                    }
                                }
                                st.render();
                                return;
                            }
                        }

                        let s = (st.height_dip / 28.0).clamp(0.76, 1.75);
                        let strip_w = (7.0 * s).clamp(6.0, 11.0);
                        let over_corner =
                            st.config.topbar.show_desktop_strip && x_dip >= st.width_dip - strip_w;
                        let hovered_zone = if over_corner {
                            None
                        } else {
                            st.zones.iter().find(|z| {
                                x_dip >= z.left
                                    && x_dip <= z.right
                                    && !matches!(z.kind, HitZoneKind::ShowDesktopCorner)
                            })
                        };
                        let next_zone = hovered_zone.map(|z| (z.left, z.right));
                        let next_pressed = if st.pressed_armed && st.pressed_origin_bounds.is_some()
                        {
                            if next_zone == st.pressed_origin_bounds {
                                st.pressed_origin_bounds
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        let modal_active = st.popover_mgr.is_open()
                            || st.active_zone_rect.is_some()
                            || active_modal_hwnd() != 0;
                        let tip_y = st.monitor_rect.top
                            + st.last_slide_px
                            + dip_to_px(st.height_dip + 5.0, st.dpi);
                        let dark = st.config.theme.dark_mode;
                        let lang = st.lang;
                        let mut arm_hover_timer = false;
                        if let Some(z) = hovered_zone {
                            let cx_px = dip_to_px((z.left + z.right) * 0.5, st.dpi);
                            let screen_cx_px = st.monitor_rect.left + cx_px;
                            if st.popover_mgr.is_open() {
                                let target = zone_to_popover_id(&z.kind).map(|pid| (pid, cx_px));
                                if st.popover_mgr.on_topbar_hover(target, Instant::now()) {
                                    arm_hover_timer = true;
                                }
                            }
                            if modal_active {
                                hide_tip_now = true;
                            } else {
                                match &z.kind {
                                    HitZoneKind::TrayIcon { tooltip, .. } => {
                                        tip_update = Some(Some((
                                            screen_cx_px,
                                            tip_y,
                                            tooltip.clone(),
                                            dark,
                                        )));
                                    }
                                    HitZoneKind::TrayOverflow => {
                                        let lbl = if st.tray_expanded {
                                            lang.t("tray.collapse_hidden")
                                        } else {
                                            lang.t("tray.expand_hidden")
                                        }
                                        .to_string();
                                        tip_update = Some(Some((screen_cx_px, tip_y, lbl, dark)));
                                    }
                                    _ => {
                                        tip_update = Some(None);
                                    }
                                }
                            }
                        } else {
                            if st.popover_mgr.is_open() {
                                let _ = st.popover_mgr.on_topbar_hover(None, Instant::now());
                            }
                            if modal_active {
                                hide_tip_now = true;
                            } else {
                                tip_update = Some(None);
                            }
                        }
                        if arm_hover_timer {
                            let _ = SetTimer(
                                hwnd,
                                TIMER_HOVER_SWITCH_ID,
                                (HOVER_INTENT_MS + 5) as u32,
                                None,
                            );
                        }
                        if modal_active {
                            // While a modal popover/flyout owns the message loop, the main
                            // animation loop is paused — keep the gliding hover pill hidden so
                            // it never freezes mid-flight alongside the active menu pill.
                            let needs_clear = st.hover_desktop_corner
                                || st.hovered_zone_bounds.is_some()
                                || st.hover_alpha.value > 0.01
                                || next_pressed != st.pressed_zone_bounds;
                            st.hover_desktop_corner = false;
                            st.hovered_zone_bounds = None;
                            st.pressed_zone_bounds = next_pressed;
                            st.hover_alpha.snap(0.0);
                            if needs_clear {
                                st.render();
                            }
                        } else if over_corner != st.hover_desktop_corner
                            || next_zone != st.hovered_zone_bounds
                            || next_pressed != st.pressed_zone_bounds
                        {
                            st.hover_desktop_corner = over_corner;
                            st.hovered_zone_bounds = next_zone;
                            st.pressed_zone_bounds = next_pressed;
                            let motion_on = glass_gfx::global_motion().enabled;
                            if let Some((nl, nr)) = next_zone {
                                let long_jump = (nl - st.hover_left.value).abs() > 220.0;
                                if !motion_on || st.hover_alpha.value < 0.05 || long_jump {
                                    st.hover_left.snap(nl);
                                    st.hover_right.snap(nr);
                                } else {
                                    st.hover_left.set_target(nl);
                                    st.hover_right.set_target(nr);
                                }
                                if motion_on {
                                    st.hover_alpha.set_target(1.0);
                                } else {
                                    st.hover_alpha.snap(1.0);
                                }
                            } else if motion_on {
                                st.hover_alpha.set_target(0.0);
                            } else {
                                st.hover_alpha.snap(0.0);
                            }
                            if motion_on {
                                st.mark_animating();
                            }
                            st.render();
                        }
                    }
                }
            });
            if hide_tip_now {
                hide_tray_tooltip();
            } else if let Some(upd) = tip_update {
                if let Some((cx, ty, txt, _dark)) = upd {
                    let theme = TOPBAR
                        .with(|c| {
                            c.try_borrow()
                                .ok()
                                .and_then(|g| g.as_ref().map(|s| s.config.theme.clone()))
                        })
                        .unwrap_or_default();
                    show_tray_tooltip_themed(cx, ty, &txt, &theme);
                } else {
                    hide_tray_tooltip();
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            hide_tray_tooltip();
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking_mouse = false;
                        if st.config.topbar.glass_island_enabled
                            && !st.edit_mode
                            && st.notch.set_hovered(false)
                        {
                            st.mark_animating();
                            st.render();
                        }
                        let _ = st.popover_mgr.on_topbar_hover(None, Instant::now());
                        if st.hover_desktop_corner
                            || st.hovered_zone_bounds.is_some()
                            || st.pressed_zone_bounds.is_some()
                            || st.pressed_armed
                        {
                            st.hover_desktop_corner = false;
                            st.hovered_zone_bounds = None;
                            st.pressed_zone_bounds = None;
                            st.pressed_origin_bounds = None;
                            st.pressed_armed = false;
                            st.hover_alpha.set_target(0.0);
                            st.mark_animating();
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let had_drag =
                            st.tray_drag.take().is_some() || st.edit_drag.take().is_some();
                        let had_notch_press =
                            st.notch_consumed_down || st.notch.pressed_action.take().is_some();
                        st.notch_consumed_down = false;
                        if had_drag {
                            st.update_edit_neighbor_shifts();
                        }
                        if st.pressed_zone_bounds.take().is_some() || had_drag || had_notch_press {
                            st.pressed_origin_bounds = None;
                            st.pressed_armed = false;
                            st.render();
                        } else {
                            st.pressed_origin_bounds = None;
                            st.pressed_armed = false;
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut need_capture = false;
            let mut handled_edit = false;
            let mut open_cal_from_notch: Option<(i32, i32, UiLang, ThemeConfig)> = None;
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x_dip = x_px as f32 * 96.0 / st.dpi;
                        let y_dip = y_px as f32 * 96.0 / st.dpi;
                        st.notch_consumed_down = false;
                        if st.config.topbar.glass_island_enabled && !st.edit_mode {
                            let in_notch = st.notch.point_in_notch(x_dip, y_dip, st.height_dip);
                            let in_inline =
                                st.notch
                                    .point_in_inline_indicators(x_dip, y_dip, st.height_dip);
                            let over_weather = st.zones.iter().any(|z| {
                                x_dip >= z.left
                                    && x_dip <= z.right
                                    && matches!(z.kind, HitZoneKind::Weather)
                            });
                            let over_clock = st.modules_cfg.is_clock_centered()
                                && st.zones.iter().any(|z| {
                                    x_dip >= z.left
                                        && x_dip <= z.right
                                        && matches!(z.kind, HitZoneKind::Clock)
                                });
                            if in_notch {
                                st.pressed_armed = false;
                                st.pressed_zone_bounds = None;
                                st.pressed_origin_bounds = None;
                                st.notch_consumed_down = true;
                                need_capture = true;
                                if let Some(act) = st.notch.hit_test(x_dip, y_dip) {
                                    st.notch.pressed_action = Some(act);
                                    let media_clone = st.telemetry.media.clone();
                                    match st.notch.execute_action(act, media_clone.as_ref()) {
                                        NotchActionResult::OpenCalendar => {
                                            st.sync_notch_geometry();
                                            let ax = st.monitor_rect.left
                                                + dip_to_px(st.width_dip * 0.5, st.dpi);
                                            let ay = st.monitor_rect.top
                                                + dip_to_px(st.height_dip + 4.0, st.dpi);
                                            open_cal_from_notch =
                                                Some((ax, ay, st.lang, st.effective_theme()));
                                        }
                                        NotchActionResult::Redraw | NotchActionResult::None => {
                                            st.trigger_notch_artwork_fetch();
                                            st.sync_notch_deadline_timer();
                                            st.mark_animating();
                                            st.render();
                                        }
                                    }
                                    handled_edit = true;
                                    return;
                                }
                                st.render();
                                handled_edit = true;
                                return;
                            } else if (in_inline || over_clock)
                                && !over_weather
                                && y_dip <= st.height_dip
                            {
                                st.pressed_armed = false;
                                st.pressed_zone_bounds = None;
                                st.pressed_origin_bounds = None;
                                st.notch_consumed_down = true;
                                need_capture = true;
                                st.notch.toggle_expand();
                                st.trigger_notch_artwork_fetch();
                                st.sync_notch_deadline_timer();
                                st.mark_animating();
                                st.render();
                                handled_edit = true;
                                return;
                            }
                        }
                        if st.edit_mode {
                            handled_edit = true;
                            let hit_rect = |r: D2D_RECT_F| {
                                x_dip >= r.left
                                    && x_dip <= r.right
                                    && y_dip >= r.top
                                    && y_dip <= r.bottom
                            };
                            if st.edit_done_rect.map(hit_rect).unwrap_or(false) {
                                st.exit_edit_mode();
                                return;
                            }
                            if st.edit_reset_rect.map(hit_rect).unwrap_or(false) {
                                st.reset_edit_modules();
                                return;
                            }
                            if let Some((id, _, r)) = st
                                .edit_capsules
                                .iter()
                                .find(|(_, _, r)| hit_rect(*r))
                                .copied()
                            {
                                st.edit_drag = Some(EditModuleDrag {
                                    id,
                                    from_shelf: false,
                                    start_x_dip: x_dip,
                                    start_y_dip: y_dip,
                                    grab_offset_x: (x_dip - r.left)
                                        .clamp(8.0, (r.right - r.left - 8.0).max(8.0)),
                                    capsule_w: r.right - r.left,
                                    cur_x_dip: x_dip,
                                    cur_y_dip: y_dip,
                                    active: false,
                                    drop_target: None,
                                });
                                need_capture = true;
                                return;
                            }
                            if let Some((id, r)) = st
                                .edit_shelf_capsules
                                .iter()
                                .find(|(_, r)| hit_rect(*r))
                                .copied()
                            {
                                st.edit_drag = Some(EditModuleDrag {
                                    id,
                                    from_shelf: true,
                                    start_x_dip: x_dip,
                                    start_y_dip: y_dip,
                                    grab_offset_x: (x_dip - r.left)
                                        .clamp(8.0, (r.right - r.left - 8.0).max(8.0)),
                                    capsule_w: r.right - r.left,
                                    cur_x_dip: x_dip,
                                    cur_y_dip: y_dip,
                                    active: false,
                                    drop_target: None,
                                });
                                need_capture = true;
                                return;
                            }
                            return;
                        }

                        let _ = KillTimer(hwnd, TIMER_HOVER_SWITCH_ID);
                        st.popover_mgr.clear_pending_switch();
                        let hit = st
                            .zones
                            .iter()
                            .find(|z| x_dip >= z.left && x_dip <= z.right);
                        let z_bounds = hit.and_then(|z| {
                            if matches!(z.kind, HitZoneKind::ShowDesktopCorner) {
                                None
                            } else {
                                Some((z.left, z.right))
                            }
                        });
                        st.pressed_origin_bounds = hit.map(|z| (z.left, z.right));
                        st.pressed_zone_bounds = z_bounds;
                        st.pressed_armed = hit.is_some();
                        if z_bounds.is_some() {
                            st.render();
                        }
                    }
                }
            });
            if let Some((ax, ay, lang, theme)) = open_cal_from_notch {
                let _ = dismiss_active_modal();
                let _ = show_calendar_flyout(ax, ay, lang, &theme);
                return LRESULT(0);
            }
            if handled_edit {
                if need_capture {
                    let _ = SetCapture(hwnd);
                }
                return LRESULT(0);
            }
            hide_tray_tooltip();
            if let Some((key, _, _, _)) = hit_topbar_tray_icon(x_px) {
                hide_tray_tooltip();
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let x_dip = x_px as f32 * 96.0 / st.dpi;
                            let y_dip = y_px as f32 * 96.0 / st.dpi;
                            let (originally_promoted, icon_revision) = st
                                .telemetry
                                .tray_icons
                                .iter()
                                .find(|it| it.key == key)
                                .map(|it| (it.is_promoted, it.icon_revision))
                                .unwrap_or((true, 0));
                            // Buffer tray press until either >= 5.5 DIP drag or native click on LBUTTONUP!
                            st.tray_drag = Some(TrayDragState {
                                key,
                                icon_revision,
                                start_x_px: x_px,
                                start_y_px: y_px,
                                cur_x_dip: x_dip,
                                cur_y_dip: y_dip,
                                active: false,
                                originally_promoted,
                            });
                        }
                    }
                });
                let _ = SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            if let Some((key, ay, _, _)) = hit_topbar_tray_icon(x_px) {
                hide_tray_tooltip();
                let (sx, sy) = current_cursor_screen_pos(x_px, ay);
                TOPBAR.with(|c| {
                    if let Ok(guard) = c.try_borrow() {
                        if let Some(st) = guard.as_ref() {
                            st.tray_mirror.dispatch_mouse_event(
                                key,
                                TrayMouseEvent::LeftDoubleClick,
                                sx,
                                sy,
                            );
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let shift_held = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
            if !shift_held {
                if let Some((key, ay, _, _)) = hit_topbar_tray_icon(x_px) {
                    hide_tray_tooltip();
                    let (sx, sy) = current_cursor_screen_pos(x_px, ay);
                    TOPBAR.with(|c| {
                        if let Ok(guard) = c.try_borrow() {
                            if let Some(st) = guard.as_ref() {
                                st.tray_mirror.dispatch_mouse_event(
                                    key,
                                    TrayMouseEvent::RightDown,
                                    sx,
                                    sy,
                                );
                            }
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_MBUTTONDOWN | WM_MBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            if let Some((key, ay, _, _)) = hit_topbar_tray_icon(x_px) {
                hide_tray_tooltip();
                let (sx, sy) = current_cursor_screen_pos(x_px, ay);
                let ev = if msg == WM_MBUTTONDOWN {
                    TrayMouseEvent::MiddleDown
                } else {
                    TrayMouseEvent::MiddleUp
                };
                TOPBAR.with(|c| {
                    if let Ok(guard) = c.try_borrow() {
                        if let Some(st) = guard.as_ref() {
                            st.tray_mirror.dispatch_mouse_event(key, ev, sx, sy);
                        }
                    }
                });
            } else if msg == WM_MBUTTONUP {
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let x_dip = x_px as f32 * 96.0 / st.dpi;
                            let kind = st
                                .zones
                                .iter()
                                .find(|z| x_dip >= z.left && x_dip <= z.right)
                                .map(|z| z.kind.clone());
                            match kind {
                                Some(HitZoneKind::Volume) => {
                                    toggle_master_mute();
                                    st.refresh_telemetry(true, false);
                                }
                                Some(
                                    HitZoneKind::MediaPopup
                                    | HitZoneKind::MediaPrev
                                    | HitZoneKind::MediaPlayPause
                                    | HitZoneKind::MediaNext,
                                ) => {
                                    let src = st
                                        .telemetry
                                        .media
                                        .as_ref()
                                        .map(|m| m.source_app.as_str())
                                        .unwrap_or("");
                                    control_media_session_async(
                                        src,
                                        MediaControlCmd::TogglePlayPause,
                                    );
                                    st.refresh_telemetry(true, false);
                                }
                                _ => {}
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let mut pt = POINT::default();
                        let hovered_kind = if unsafe { GetCursorPos(&mut pt).is_ok() } {
                            let x_dip = (pt.x - st.monitor_rect.left) as f32 * 96.0 / st.dpi;
                            st.zones
                                .iter()
                                .find(|z| x_dip >= z.left && x_dip <= z.right)
                                .map(|z| z.kind.clone())
                        } else {
                            None
                        };
                        match hovered_kind {
                            Some(HitZoneKind::Display) => {
                                let cur = get_ddc_brightness().unwrap_or(0.65);
                                let step = if delta > 0 { 0.05 } else { -0.05 };
                                let next = (cur + step).clamp(0.05, 1.0);
                                set_ddc_brightness(next);
                                let pct = (next * 100.0).round() as i32;
                                let label = format!("{} {pct}%", st.lang.t("tb.brightness_label"));
                                show_hud_toast_themed(&label, &st.config.theme);
                            }
                            Some(HitZoneKind::Microphone) => {
                                let (cur_vol, _muted) =
                                    get_master_mic_volume().unwrap_or((0.8, false));
                                let step = if delta > 0 { 0.05 } else { -0.05 };
                                let next_vol = (cur_vol + step).clamp(0.0, 1.0);
                                set_master_mic_volume(next_vol);
                                let pct = (next_vol * 100.0).round() as i32;
                                let label = format!("{} {pct}%", st.lang.t("tb.microphone_label"));
                                show_hud_toast_themed(&label, &st.config.theme);
                                st.refresh_telemetry(true, false);
                            }
                            _ => {
                                let (cur_vol, _muted) = get_master_volume().unwrap_or((0.5, false));
                                let step = if delta > 0 { 0.04 } else { -0.04 };
                                let next_vol = (cur_vol + step).clamp(0.0, 1.0);
                                set_master_volume(next_vol);
                                st.refresh_telemetry(true, false);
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
            let mut release_cap = false;
            let mut handled_edit = false;
            let mut finished_tray_drag: Option<(
                TrayDragState,
                f32,
                f32,
                f32,
                bool,
                UiLang,
                ThemeConfig,
            )> = None;
            let mut canceled_press = false;
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.notch_consumed_down {
                            st.notch_consumed_down = false;
                            release_cap = true;
                            if st.notch.pressed_action.take().is_some() {
                                st.render();
                            }
                            handled_edit = true;
                            return;
                        }
                        if st.edit_mode {
                            handled_edit = true;
                            if let Some(drag) = st.edit_drag.take() {
                                release_cap = true;
                                let y_dip = y_px as f32 * 96.0 / st.dpi;
                                if drag.active {
                                    if !drag.from_shelf && y_dip > st.height_dip + 8.0 {
                                        st.modules_cfg
                                            .set_mode(drag.id.as_str(), ModuleVisibility::Hidden);
                                        st.commit_edit_modules_live();
                                    } else if let Some(dtgt) = drag.drop_target {
                                        if drag.from_shelf {
                                            st.modules_cfg
                                                .set_mode(drag.id.as_str(), ModuleVisibility::Show);
                                        }
                                        st.modules_cfg.move_module_before_or_end(
                                            drag.id.as_str(),
                                            dtgt.zone,
                                            dtgt.before_id.map(|m| m.as_str()),
                                        );
                                        st.commit_edit_modules_live();
                                    }
                                    st.update_edit_neighbor_shifts();
                                    st.render();
                                } else {
                                    // Crisp click without drag toggles/cycles module visibility
                                    let next_mode = if drag.from_shelf {
                                        ModuleVisibility::Show
                                    } else {
                                        st.modules_cfg.mode_of(drag.id).cycle()
                                    };
                                    st.modules_cfg.set_mode(drag.id.as_str(), next_mode);
                                    st.commit_edit_modules_live();
                                    st.render();
                                }
                            }
                            return;
                        }

                        if let Some(drag) = st.tray_drag.take() {
                            release_cap = true;
                            finished_tray_drag = Some((
                                drag,
                                st.height_dip,
                                st.tray_arrow_center_x_dip,
                                st.dpi,
                                st.lang.is_rtl(),
                                st.lang,
                                st.config.theme.clone(),
                            ));
                        }
                        let had_visual_press = st.pressed_zone_bounds.take().is_some();
                        let origin = st.pressed_origin_bounds.take();
                        if st.pressed_armed {
                            st.pressed_armed = false;
                            let x_dip = x_px as f32 * 96.0 / st.dpi;
                            if let Some((ol, or)) = origin {
                                if x_dip < ol || x_dip > or {
                                    canceled_press = true;
                                }
                            }
                        }
                        if had_visual_press {
                            st.render();
                        }
                    }
                }
            });
            if release_cap {
                let _ = ReleaseCapture();
            }
            if handled_edit {
                return LRESULT(0);
            }
            if let Some((drag, bar_h_dip, arrow_cx_dip, dpi, rtl, lang, theme)) = finished_tray_drag
            {
                if drag.active {
                    let drop_x = x_px as f32 * 96.0 / dpi;
                    let drop_y = y_px as f32 * 96.0 / dpi;
                    let next_promoted =
                        classify_tray_drop_promoted(drop_x, drop_y, bar_h_dip, arrow_cx_dip, rtl);
                    if next_promoted != drag.originally_promoted {
                        set_topbar_tray_pin_state(drag.key, next_promoted);
                        let msg = if next_promoted {
                            lang.t("tray.always_show")
                        } else {
                            lang.t("tray.hide_under_arrow")
                        };
                        show_hud_toast_themed(msg, &theme);
                    } else {
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(s) = g.as_mut() {
                                    s.render();
                                }
                            }
                        });
                    }
                } else {
                    // Below 5.5 DIP movement -> 100% native Windows tray left-click!
                    hide_tray_tooltip();
                    let (sx, sy) = current_cursor_screen_pos(x_px, dip_to_px(bar_h_dip + 4.0, dpi));
                    TOPBAR.with(|c| {
                        if let Ok(guard) = c.try_borrow() {
                            if let Some(st) = guard.as_ref() {
                                st.tray_mirror.dispatch_mouse_event(
                                    drag.key,
                                    TrayMouseEvent::LeftDown,
                                    sx,
                                    sy,
                                );
                                st.tray_mirror.dispatch_mouse_event(
                                    drag.key,
                                    TrayMouseEvent::LeftUp,
                                    sx,
                                    sy,
                                );
                            }
                        }
                    });
                }
                return LRESULT(0);
            }
            if canceled_press {
                return LRESULT(0);
            }
            // If an ephemeral popup/flyout is already open, close it first and process click on flat stack!
            if dismiss_active_modal() {
                TOPBAR.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.pending_deferred_lclick = Some(x_px);
                        }
                    }
                });
                let _ = PostMessageW(
                    hwnd,
                    WM_APP_DEFERRED_LCLICK,
                    WPARAM(x_px as usize),
                    LPARAM(0),
                );
            } else {
                handle_topbar_click_safe(x_px);
            }
            LRESULT(0)
        }
        WM_APP_DEFERRED_LCLICK => {
            if dismiss_active_modal() {
                let _ = PostMessageW(hwnd, WM_APP_DEFERRED_LCLICK, wparam, LPARAM(0));
            } else {
                let latest_x = TOPBAR.with(|c| {
                    c.try_borrow_mut()
                        .ok()
                        .and_then(|mut g| g.as_mut().and_then(|s| s.pending_deferred_lclick.take()))
                });
                if let Some(x_px) = latest_x {
                    handle_topbar_click_safe(x_px);
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let handled_edit = TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.edit_mode {
                            let x_dip = x_px as f32 * 96.0 / st.dpi;
                            let y_dip = y_px as f32 * 96.0 / st.dpi;
                            let hit_rect = |r: D2D_RECT_F| {
                                x_dip >= r.left
                                    && x_dip <= r.right
                                    && y_dip >= r.top
                                    && y_dip <= r.bottom
                            };
                            if let Some((id, _, _)) = st
                                .edit_capsules
                                .iter()
                                .find(|(_, _, r)| hit_rect(*r))
                                .copied()
                            {
                                let next = st.modules_cfg.mode_of(id).cycle();
                                st.modules_cfg.set_mode(id.as_str(), next);
                                st.commit_edit_modules_live();
                                st.render();
                            } else if let Some((id, _)) = st
                                .edit_shelf_capsules
                                .iter()
                                .find(|(_, r)| hit_rect(*r))
                                .copied()
                            {
                                st.modules_cfg.set_mode(id.as_str(), ModuleVisibility::Show);
                                st.commit_edit_modules_live();
                                st.render();
                            }
                            return true;
                        }
                    }
                }
                false
            });
            if handled_edit {
                return LRESULT(0);
            }
            if dismiss_active_modal() {
                let _ = PostMessageW(
                    hwnd,
                    WM_APP_DEFERRED_RCLICK,
                    WPARAM(x_px as usize),
                    LPARAM(0),
                );
            } else {
                handle_topbar_rclick_safe(x_px);
            }
            LRESULT(0)
        }
        WM_APP_DEFERRED_RCLICK => {
            if dismiss_active_modal() {
                let _ = PostMessageW(hwnd, WM_APP_DEFERRED_RCLICK, wparam, LPARAM(0));
            } else {
                handle_topbar_rclick_safe(wparam.0 as i32);
            }
            LRESULT(0)
        }
        WM_APP_MIC_UPDATE => {
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(false, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_POPOVER_SWITCH => {
            if dismiss_active_modal() {
                // Previous modal is still unwinding — re-post without consuming pending_switch.
                let _ = PostMessageW(hwnd, WM_APP_POPOVER_SWITCH, wparam, LPARAM(0));
            } else {
                let next_ax = TOPBAR.with(|c| {
                    c.try_borrow_mut()
                        .ok()
                        .and_then(|mut g| {
                            g.as_mut().and_then(|s| s.popover_mgr.take_pending_switch())
                        })
                        .map(|(_, ax)| ax)
                });
                let ax = next_ax.unwrap_or(wparam.0 as i32);
                handle_topbar_click_safe_ex(ax, true);
            }
            LRESULT(0)
        }
        WM_APP_SECONDARY_ACTION => {
            let pending = TOPBAR.with(|c| {
                c.try_borrow_mut()
                    .ok()
                    .and_then(|mut g| g.as_mut().and_then(|st| st.pending_secondary_click.take()))
            });
            if let Some((act, ax, ay, right_px)) = pending {
                if dismiss_active_modal() {
                    TOPBAR.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                st.pending_secondary_click = Some((act, ax, ay, right_px));
                            }
                        }
                    });
                    let _ = PostMessageW(
                        hwnd,
                        WM_APP_SECONDARY_ACTION,
                        WPARAM(act as usize),
                        LPARAM(0),
                    );
                } else {
                    handle_secondary_topbar_click_safe(act, ax, ay, right_px);
                }
            }
            LRESULT(0)
        }
        m if m == glass_powertools::WM_APP_ISLAND_EVENT => {
            let events = glass_powertools::drain_glass_island_events();
            let pending_art = PENDING_NOTCH_ART.lock().ok().and_then(|mut g| g.take());
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let mut changed = false;
                        if let Some((k, thumb_opt)) = pending_art {
                            match thumb_opt {
                                Some((w, h, bgra)) => {
                                    st.notch.update_artwork(&st.surface, k, w, h, &bgra);
                                }
                                None => {
                                    st.notch.note_artwork_miss(k);
                                }
                            }
                            changed = true;
                        }
                        if st.config.topbar.enabled
                            && st.config.topbar.glass_island_enabled
                            && !st.is_fullscreen_hidden
                        {
                            let media_clone = st.telemetry.media.clone();
                            for ev in events {
                                if st.notch.handle_event(ev, media_clone.as_ref()) {
                                    changed = true;
                                }
                            }
                            if media_clone.as_ref().map(|m| m.has_track()).unwrap_or(false) {
                                st.trigger_notch_artwork_fetch();
                            } else {
                                st.notch.clear_artwork();
                            }
                        }
                        if changed {
                            st.sync_notch_deadline_timer();
                            st.mark_animating();
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_WEATHER_READY => {
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.render();
                        st.render_secondary_bars();
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_TOPBAR_ASYNC_UPDATE => {
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(false, false);
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_MEDIA_UPDATE => {
            let track_changed = wparam.0 == 1;
            enum MediaBannerAction {
                Show(MediaTrackInfo, i32, ThemeConfig),
                Sync(MediaTrackInfo),
                ClearIsland,
                None,
            }
            let action = TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(false, false);
                        let island_on = st.config.topbar.enabled
                            && st.config.topbar.glass_island_enabled
                            && !st.is_fullscreen_hidden;
                        match st.telemetry.media {
                            Some(ref track) if track.has_track() => {
                                if island_on {
                                    glass_powertools::glass_island_update_media(
                                        Some(track.title.clone()),
                                        track.artist.clone(),
                                        track.source_app.clone(),
                                        track.is_playing,
                                        track_changed,
                                    );
                                }
                                if !st.is_fullscreen_hidden {
                                    if !island_on
                                        && track_changed
                                        && st.config.notifications.enabled
                                        && st.config.notifications.media_toast
                                        && st.config.media.show_track_toast
                                        && track.is_playing
                                    {
                                        return MediaBannerAction::Show(
                                            track.clone(),
                                            dip_to_px(st.height_dip + 8.0, st.dpi),
                                            st.effective_theme(),
                                        );
                                    } else {
                                        return MediaBannerAction::Sync(track.clone());
                                    }
                                }
                            }
                            _ => {
                                if island_on {
                                    return MediaBannerAction::ClearIsland;
                                }
                            }
                        }
                    }
                }
                MediaBannerAction::None
            });
            match action {
                MediaBannerAction::Show(track, top_y_px, theme) => {
                    show_media_banner_themed(track, top_y_px, &theme);
                }
                MediaBannerAction::Sync(track) => {
                    update_media_banner_state(&track);
                }
                MediaBannerAction::ClearIsland => {
                    glass_powertools::glass_island_update_media(
                        None,
                        String::new(),
                        String::new(),
                        false,
                        false,
                    );
                }
                MediaBannerAction::None => {}
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, suggested)) = dpi_from_wm_dpichanged(wparam, lparam) {
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.dpi = new_dpi;
                            st.cached_fonts = None;
                            let mon = resolve_main_topbar_monitor(&st.config.topbar);
                            st.monitor_hmonitor = mon.hmonitor;
                            st.monitor_rect = mon.rect;
                            let screen_w =
                                mon.width().max((suggested.right - suggested.left).max(320));
                            let height_px = dip_to_px(st.height_dip, new_dpi).max(20);
                            let bar_win_h_px =
                                dip_to_px(st.effective_bar_window_height_dip(), new_dpi).max(20);
                            st.screen_w_px = screen_w;
                            st.width_dip = screen_w as f32 * 96.0 / new_dpi;
                            if let Some(ref mut g) = st.appbar_guard {
                                g.update_rect(mon.rect, height_px);
                            }
                            let _ =
                                st.surface
                                    .resize(screen_w as u32, bar_win_h_px as u32, new_dpi);
                            if st.config.topbar.enabled && !st.bar_window_hidden {
                                let y_px = dip_to_px(st.slide_y.value, new_dpi);
                                st.last_slide_px = y_px;
                                let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
                                if st.backdrop_visible {
                                    defer_window_pos_pair(
                                        (
                                            st.bar_hwnd,
                                            HWND_TOPMOST,
                                            mon.rect.left,
                                            mon.rect.top + y_px,
                                            screen_w,
                                            bar_win_h_px,
                                            flags,
                                        ),
                                        (
                                            st.backdrop_hwnd,
                                            st.bar_hwnd,
                                            mon.rect.left,
                                            mon.rect.top + y_px,
                                            screen_w,
                                            height_px,
                                            flags,
                                        ),
                                    );
                                } else {
                                    let _ = SetWindowPos(
                                        st.bar_hwnd,
                                        HWND_TOPMOST,
                                        mon.rect.left,
                                        mon.rect.top + y_px,
                                        screen_w,
                                        bar_win_h_px,
                                        flags,
                                    );
                                }
                                st.render();
                            }
                            st.sync_secondary_monitors(true);
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.recompute_display_metrics(true);
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_TELEMETRY_ID {
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.recompute_display_metrics(false);
                            st.tick_counter = st.tick_counter.wrapping_add(1);
                            if st.tick_counter % 2 == 0 && st.config.topbar.show_system_tray {
                                st.tray_mirror.request_refresh();
                            }
                            st.refresh_telemetry(false, false);
                        }
                    }
                });
            } else if wparam.0 == TIMER_ADAPTIVE_SETTLE_ID || wparam.0 == TIMER_ADAPTIVE_SETTLE2_ID
            {
                let _ = KillTimer(hwnd, wparam.0);
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.refresh_telemetry(false, false);
                        }
                    }
                });
            } else if wparam.0 == TIMER_NOTCH_REVERT_ID {
                let _ = KillTimer(hwnd, TIMER_NOTCH_REVERT_ID);
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.notch.check_deadlines() {
                                st.mark_animating();
                                st.render();
                            }
                            st.sync_notch_deadline_timer();
                        }
                    }
                });
            } else if wparam.0 == TIMER_EQ_TICK_ID {
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if !st.last_audio_viz_on
                                || st.bar_window_hidden
                                || st.is_fullscreen_hidden
                                || st.edit_mode
                            {
                                let _ = KillTimer(hwnd, TIMER_EQ_TICK_ID);
                                return;
                            }
                            if st.animating {
                                return;
                            }
                            let (levels, real_cap) = audio_viz_levels();
                            st.eq_phase = (st.eq_phase
                                + (EQ_TICK_INTERVAL_MS as f32 / 1000.0) * 8.5)
                                % std::f32::consts::TAU;
                            let notch_changed = if st.config.topbar.glass_island_enabled {
                                let motion = glass_gfx::global_motion();
                                st.notch.step_eq(
                                    EQ_TICK_INTERVAL_MS as f32 / 1000.0,
                                    motion.reduced_motion,
                                    true,
                                )
                            } else {
                                false
                            };
                            let bars_changed = !real_cap
                                || (0..4).any(|i| (levels[i] - st.last_drawn_eq[i]).abs() >= 0.015);
                            if bars_changed || notch_changed {
                                st.last_drawn_eq = levels;
                                st.render();
                            }
                        }
                    }
                });
            } else if wparam.0 == TIMER_HOVER_SWITCH_ID {
                let _ = KillTimer(hwnd, TIMER_HOVER_SWITCH_ID);
                let switch_ax = TOPBAR.with(|c| {
                    c.try_borrow_mut()
                        .ok()
                        .and_then(|mut g| {
                            g.as_mut()
                                .and_then(|s| s.popover_mgr.poll_hover_intent(Instant::now()))
                        })
                        .map(|(_, ax)| ax)
                });
                if let Some(ax) = switch_ax {
                    if dismiss_active_modal() {
                        let _ = PostMessageW(
                            hwnd,
                            WM_APP_POPOVER_SWITCH,
                            WPARAM(ax as usize),
                            LPARAM(0),
                        );
                    } else {
                        handle_topbar_click_safe(ax);
                    }
                }
            }
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            let parsed = parse_energy_saver_broadcast(wparam.0, lparam.0);
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let _ = st.refresh_energy_saver_state(parsed);
                    }
                }
            });
            LRESULT(1)
        }
        WM_QUERYENDSESSION | WM_ENDSESSION => {
            LRESULT(handle_end_session_window_msg(msg, wparam.0).unwrap_or(0))
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn secondary_topbar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        secondary_topbar_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn secondary_topbar_wnd_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_NCHITTEST => LRESULT(HTCLIENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let _ = SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_PAINT => {
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.render_secondary_bar_for_hwnd(hwnd);
                    }
                }
            });
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DPICHANGED => {
            let dpi_info = dpi_from_wm_dpichanged(wparam, lparam);
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if let Some((new_dpi, _)) = dpi_info {
                            if let Some(sb) =
                                st.secondary_bars.iter_mut().find(|b| b.bar_hwnd == hwnd)
                            {
                                sb.dpi = new_dpi;
                                let height_px = dip_to_px(st.height_dip, new_dpi).max(20);
                                sb.height_px = height_px;
                                let _ = sb.surface.resize(
                                    sb.width_px.max(1) as u32,
                                    height_px as u32,
                                    new_dpi,
                                );
                                if let Some(ref mut g) = sb.appbar_guard {
                                    g.update_rect(sb.monitor_rect, height_px);
                                }
                                let sb_flags = SWP_NOACTIVATE
                                    | if sb.is_fullscreen_hidden {
                                        SWP_NOREDRAW
                                    } else {
                                        SWP_SHOWWINDOW
                                    };
                                defer_window_pos_pair(
                                    (
                                        sb.bar_hwnd,
                                        HWND_TOPMOST,
                                        sb.monitor_rect.left,
                                        sb.monitor_rect.top,
                                        sb.width_px,
                                        height_px,
                                        sb_flags,
                                    ),
                                    (
                                        sb.backdrop_hwnd,
                                        sb.bar_hwnd,
                                        sb.monitor_rect.left,
                                        sb.monitor_rect.top,
                                        sb.width_px,
                                        height_px,
                                        sb_flags,
                                    ),
                                );
                            }
                        }
                        st.sync_secondary_monitors(true);
                        st.render_secondary_bars();
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let forward = TOPBAR.with(|c| {
                c.try_borrow_mut().ok().and_then(|mut g| {
                    let st = g.as_mut()?;
                    let (act, anchor_x_px, anchor_y_px, right_px) = {
                        let sb = st.secondary_bars.iter().find(|b| b.bar_hwnd == hwnd)?;
                        let x_dip = x_px as f32 * 96.0 / sb.dpi;
                        let hit = sb
                            .zones
                            .iter()
                            .find(|(l, r, _)| x_dip >= *l && x_dip <= *r)
                            .copied();
                        let (act, zone_mid_px) = match hit {
                            Some((l, r, a)) => (a, dip_to_px((l + r) * 0.5, sb.dpi)),
                            None => (SecondaryZoneAction::ControlCenter, x_px),
                        };
                        let ax = sb.monitor_rect.left + zone_mid_px;
                        let ay = sb.monitor_rect.top + dip_to_px(st.height_dip + 4.0, sb.dpi);
                        let rx = sb.monitor_rect.right - dip_to_px(12.0, sb.dpi);
                        (act, ax, ay, rx)
                    };
                    st.pending_secondary_click = Some((act, anchor_x_px, anchor_y_px, right_px));
                    Some((st.bar_hwnd, act as usize))
                })
            });
            if let Some((primary_hwnd, tag)) = forward {
                let _ = PostMessageW(
                    primary_hwnd,
                    WM_APP_SECONDARY_ACTION,
                    WPARAM(tag),
                    LPARAM(0),
                );
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn create_secondary_topbar(
    mon: MonitorDescriptor,
    height_dip: f32,
    reserve_work_area: bool,
    blur: bool,
    dark_mode: bool,
) -> windows::core::Result<SecondaryTopBar> {
    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let dpi = (mon.dpi as f32).max(96.0);
        let width_px = mon.width().max(320);
        let height_px = dip_to_px(height_dip, dpi).max(20);

        struct HwndGuard(HWND);
        impl HwndGuard {
            fn hwnd(&self) -> HWND {
                self.0
            }
            fn take(mut self) -> HWND {
                let h = self.0;
                self.0 = HWND::default();
                h
            }
        }
        impl Drop for HwndGuard {
            fn drop(&mut self) {
                if !self.0 .0.is_null() {
                    unsafe {
                        let _ = DestroyWindow(self.0);
                    }
                }
            }
        }

        let backdrop_guard = HwndGuard(CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
            w!("GlassShellTopBarBackdrop"),
            w!(""),
            WS_POPUP,
            mon.rect.left,
            mon.rect.top,
            width_px,
            height_px,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        )?);

        let bar_guard = HwndGuard(CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            w!("GlassShellTopBarSecondary"),
            w!("GlassShell TopBar"),
            WS_POPUP,
            mon.rect.left,
            mon.rect.top,
            width_px,
            height_px,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        )?);

        let backdrop_hwnd = backdrop_guard.hwnd();
        let bar_hwnd = bar_guard.hwnd();

        apply_backdrop_ex(
            backdrop_hwnd,
            if blur {
                BackdropStyle::Acrylic
            } else {
                BackdropStyle::None
            },
            dark_mode,
            false,
        );

        let _ = SetWindowPos(
            bar_hwnd,
            HWND_TOPMOST,
            mon.rect.left,
            mon.rect.top,
            width_px,
            height_px,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        if blur {
            let _ = SetWindowPos(
                backdrop_hwnd,
                bar_hwnd,
                mon.rect.left,
                mon.rect.top,
                width_px,
                height_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        } else {
            let _ = ShowWindow(backdrop_hwnd, SW_HIDE);
        }

        let appbar_guard = if reserve_work_area {
            Some(TopAppBarGuard::register_on_rect(
                bar_hwnd, mon.rect, height_px,
            ))
        } else {
            None
        };

        let surface = GfxSurface::new(bar_hwnd, width_px as u32, height_px as u32, dpi)?;
        let bar_hwnd = bar_guard.take();
        let backdrop_hwnd = backdrop_guard.take();
        Ok(SecondaryTopBar {
            hmonitor: mon.hmonitor,
            monitor_rect: mon.rect,
            dpi,
            width_px,
            height_px,
            bar_hwnd,
            backdrop_hwnd,
            surface,
            cached_fonts: None,
            appbar_guard,
            is_fullscreen_hidden: false,
            zones: Vec::new(),
        })
    }
}

pub struct TopBarController {
    pub hwnd: HWND,
    backdrop_hwnd: HWND,
}

impl TopBarController {
    pub fn create(
        config: AppConfig,
        callback: Box<dyn FnMut(TopBarAction)>,
    ) -> windows::core::Result<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None)?;

            let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();

            let bc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(topbar_backdrop_proc),
                hInstance: hinstance.into(),
                hCursor: arrow,
                lpszClassName: w!("GlassShellTopBarBackdrop"),
                ..Default::default()
            };
            RegisterClassExW(&bc);

            let app_icon = windows::Win32::UI::WindowsAndMessaging::LoadIconW(
                hinstance,
                glass_gfx::APP_ICON_RES_ID,
            )
            .unwrap_or_default();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(topbar_wnd_proc),
                hInstance: hinstance.into(),
                hIcon: app_icon,
                hIconSm: app_icon,
                hCursor: arrow,
                lpszClassName: w!("GlassShellTopBar"),
                ..Default::default()
            };
            RegisterClassExW(&wc);

            let sc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_DBLCLKS,
                lpfnWndProc: Some(secondary_topbar_wnd_proc),
                hInstance: hinstance.into(),
                hCursor: arrow,
                lpszClassName: w!("GlassShellTopBarSecondary"),
                ..Default::default()
            };
            RegisterClassExW(&sc);

            let main_mon = resolve_main_topbar_monitor(&config.topbar);
            let screen_w_px = main_mon.width().max(320);

            struct HwndGuard(HWND);
            impl HwndGuard {
                fn hwnd(&self) -> HWND {
                    self.0
                }
                fn take(mut self) -> HWND {
                    let h = self.0;
                    self.0 = HWND::default();
                    h
                }
            }
            impl Drop for HwndGuard {
                fn drop(&mut self) {
                    if !self.0 .0.is_null() {
                        unsafe {
                            let _ = DestroyWindow(self.0);
                        }
                    }
                }
            }

            let backdrop_guard = HwndGuard(CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
                w!("GlassShellTopBarBackdrop"),
                w!(""),
                WS_POPUP,
                main_mon.rect.left,
                main_mon.rect.top,
                screen_w_px,
                28,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )?);

            let bar_guard = HwndGuard(CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("GlassShellTopBar"),
                w!("GlassShell TopBar"),
                WS_POPUP,
                main_mon.rect.left,
                main_mon.rect.top,
                screen_w_px,
                28,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )?);

            let backdrop_hwnd = backdrop_guard.hwnd();
            let bar_hwnd = bar_guard.hwnd();

            let dpi = (main_mon.dpi as f32).max(96.0);
            let height_dip = config.topbar.height;
            let height_px = dip_to_px(height_dip, dpi).max(20);
            let width_dip = screen_w_px as f32 * 96.0 / dpi;

            let initial_saver = if config.battery.reduce_effects_on_battery_saver {
                is_energy_saver_effective()
            } else {
                false
            };
            let initial_blur = config.effective_blur(initial_saver);
            apply_backdrop_ex(
                backdrop_hwnd,
                if initial_blur {
                    BackdropStyle::Acrylic
                } else {
                    BackdropStyle::None
                },
                config.theme.dark_mode,
                false,
            );

            if config.topbar.enabled {
                if initial_blur {
                    defer_window_pos_pair(
                        (
                            bar_hwnd,
                            HWND_TOPMOST,
                            main_mon.rect.left,
                            main_mon.rect.top,
                            screen_w_px,
                            height_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        ),
                        (
                            backdrop_hwnd,
                            bar_hwnd,
                            main_mon.rect.left,
                            main_mon.rect.top,
                            screen_w_px,
                            height_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        ),
                    );
                } else {
                    let _ = ShowWindow(backdrop_hwnd, SW_HIDE);
                    let _ = SetWindowPos(
                        bar_hwnd,
                        HWND_TOPMOST,
                        main_mon.rect.left,
                        main_mon.rect.top,
                        screen_w_px,
                        height_px,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }

            let appbar_guard = if config.topbar.enabled && config.topbar.reserve_work_area {
                Some(TopAppBarGuard::register_on_rect(
                    bar_hwnd,
                    main_mon.rect,
                    height_px,
                ))
            } else {
                None
            };

            let surface = GfxSurface::new(bar_hwnd, screen_w_px as u32, height_px as u32, dpi)?;
            let bar_hwnd = bar_guard.take();
            let backdrop_hwnd = backdrop_guard.take();
            let power_notify = PowerSettingNotifyGuard::register_energy_saver(bar_hwnd);
            let global_menu =
                GlobalMenuService::start(bar_hwnd.0 as isize, WM_APP_TOPBAR_ASYNC_UPDATE);
            let tray_mirror = SystemTrayMirror::start(
                bar_hwnd.0 as isize,
                WM_APP_TOPBAR_ASYNC_UPDATE,
                config.topbar.tray_pin_overrides.clone(),
            );
            let media_svc = MediaSessionService::start(bar_hwnd.0 as isize, WM_APP_MEDIA_UPDATE);
            let mic_svc = MicrophoneActivityService::start(bar_hwnd.0 as isize, WM_APP_MIC_UPDATE);
            let mut modules_cfg = TopBarModulesConfig::load_or_create();
            let mut config = config;
            let mut modules_changed = false;
            if config.topbar.clock_centered != modules_cfg.is_clock_centered() {
                if modules_cfg.is_clock_centered() {
                    config.topbar.clock_centered = true;
                    let _ = config.save();
                } else {
                    modules_cfg.sync_clock_centered(true);
                    modules_changed = true;
                }
            }
            if config.topbar.weather.enabled != modules_cfg.is_weather_enabled() {
                if config.topbar.weather.enabled {
                    modules_cfg.sync_weather_enabled(true);
                    modules_changed = true;
                } else {
                    config.topbar.weather.enabled = true;
                    let _ = config.save();
                }
            }
            if modules_changed {
                let _ = modules_cfg.save_atomic();
            }
            let lang = detect_os_lang(&config.general.language);
            let telemetry = TelemetrySnapshot::capture(
                &global_menu,
                &tray_mirror,
                &media_svc,
                &mic_svc,
                config.powertools.awake,
                &config.topbar,
                lang,
                config.topbar.adaptive_color,
                height_px,
                None,
            );

            let init_edit_zones = compute_edit_zone_rects(
                8.0,
                width_dip - 8.0,
                2.5,
                height_dip - 2.5,
                10.0,
                lang.is_rtl(),
            );

            let mut state = TopBarState {
                bar_hwnd,
                backdrop_hwnd,
                surface,
                cached_fonts: None,
                secondary_bars: Vec::new(),
                config,
                modules_cfg,
                lang,
                appbar_guard,
                _power_notify: power_notify,
                energy_saver_active: initial_saver,
                global_menu,
                tray_mirror,
                media_svc,
                mic_svc,
                popover_mgr: PopoverManager::new(),
                tray_icon_cache: HashMap::new(),
                tray_drag: None,
                tray_expanded: false,
                tray_expand_spring: Spring::new(0.0, TRAY_EXPAND_SPRING_CFG),
                tray_arrow_center_x_dip: width_dip - 160.0,
                edit_mode: false,
                edit_zone_rects: init_edit_zones,
                edit_capsules: Vec::new(),
                edit_shelf_capsules: Vec::new(),
                edit_done_rect: None,
                edit_reset_rect: None,
                edit_hover_target: EditHoverTarget::None,
                edit_drag: None,
                edit_capsule_shifts: HashMap::new(),
                callback,
                dpi,
                monitor_hmonitor: main_mon.hmonitor,
                monitor_rect: main_mon.rect,
                screen_w_px,
                width_dip,
                height_dip,
                pending_secondary_click: None,
                pending_deferred_lclick: None,
                telemetry,
                zones: Vec::new(),
                tick_counter: 0,
                is_fullscreen_hidden: false,
                bar_window_hidden: false,
                backdrop_visible: true,
                last_fg_hwnd: 0,
                tracking_mouse: false,
                hover_desktop_corner: false,
                hovered_zone_bounds: None,
                pressed_zone_bounds: None,
                pressed_origin_bounds: None,
                pressed_armed: false,
                active_zone_rect: None,
                last_popup_zone_tag: None,
                low_battery_warned: false,
                cur_bg: [0.06, 0.07, 0.10, 0.3],
                target_bg: [0.06, 0.07, 0.10, 0.3],
                cur_light_blend: 0.0,
                target_light_blend: 0.0,
                hover_left: Spring::new(0.0, SpringConfig::MACOS_MAGNIFY),
                hover_right: Spring::new(0.0, SpringConfig::MACOS_MAGNIFY),
                hover_alpha: Spring::new(0.0, SpringConfig::MACOS_FADE),
                slide_y: Spring::new(0.0, SpringConfig::MACOS_SLIDE),
                last_slide_px: 0,
                animating: false,
                last_frame: Instant::now(),
                notch: NotchIsland::new(),
                last_notch_win_h_px: 0,
                notch_consumed_down: false,
                notch_inline_anchor_x_dip: 0.0,
                notch_center_left_dip: 0.0,
                notch_center_right_dip: 0.0,
                last_audio_viz_on: false,
                last_drawn_eq: [0.0; 4],
                eq_phase: 0.0,
            };
            state.update_palette_targets(true);
            state.sync_secondary_monitors(true);
            state.refresh_telemetry(true, true);

            if !state.config.topbar.enabled || state.is_fullscreen_hidden {
                let _ = ShowWindow(bar_hwnd, SW_HIDE);
                let _ = ShowWindow(backdrop_hwnd, SW_HIDE);
                state.bar_window_hidden = true;
                state.backdrop_visible = false;
            }

            let base_telem_ms = state.config.performance.profile.telemetry_interval_ms();
            let telem_ms = if state.config.topbar.clock_show_seconds {
                base_telem_ms.min(1000)
            } else {
                base_telem_ms
            };
            set_tray_maint_interval_ms(state.config.performance.profile.tray_maint_interval_ms());
            let _ = SetTimer(bar_hwnd, TIMER_TELEMETRY_ID, telem_ms, None);
            glass_powertools::register_glass_island_topbar_hwnd(bar_hwnd.0 as isize);
            TOPBAR.with(|c| *c.borrow_mut() = Some(state));

            Ok(Self {
                hwnd: bar_hwnd,
                backdrop_hwnd,
            })
        }
    }

    pub fn is_animating(&self) -> bool {
        TOPBAR.with(|c| {
            c.try_borrow()
                .ok()
                .and_then(|g| g.as_ref().map(|st| st.animating))
                .unwrap_or(false)
        })
    }

    pub fn step_frame(&self) {
        TOPBAR.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.step_animation_frame();
                }
            }
        });
    }

    pub fn refresh_foreground(&self) {
        TOPBAR.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.refresh_telemetry(false, true);
                }
            }
        });
    }

    pub fn apply_config(&self, cfg: AppConfig) {
        TOPBAR.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.apply_config(cfg);
                }
            }
        });
    }

    pub fn enter_edit_mode(&self) {
        TOPBAR.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.enter_edit_mode();
                }
            }
        });
    }
}

impl Drop for TopBarController {
    fn drop(&mut self) {
        audio_viz_set_active(false);
        glass_powertools::register_glass_island_topbar_hwnd(0);
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TELEMETRY_ID);
            let _ = KillTimer(self.hwnd, TIMER_ADAPTIVE_SETTLE_ID);
            let _ = KillTimer(self.hwnd, TIMER_ADAPTIVE_SETTLE2_ID);
            let _ = KillTimer(self.hwnd, TIMER_HOVER_SWITCH_ID);
            let _ = KillTimer(self.hwnd, TIMER_NOTCH_REVERT_ID);
            let _ = KillTimer(self.hwnd, TIMER_EQ_TICK_ID);
        }
        TOPBAR.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = None;
            }
        });
        destroy_tray_tooltip();
        destroy_media_banner();
        unsafe {
            if !self.hwnd.0.is_null() {
                let _ = DestroyWindow(self.hwnd);
            }
            if !self.backdrop_hwnd.0.is_null() {
                let _ = DestroyWindow(self.backdrop_hwnd);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_menus_adapt_to_browser_and_language() {
        let edge_en = app_preset_menus("msedge", UiLang::En);
        assert_eq!(edge_en.len(), 7);
        assert_eq!(edge_en[0].0, "File");
        assert_eq!(edge_en[4].0, "Bookmarks");
        assert_eq!(edge_en[5].0, "Downloads");
        assert_eq!(edge_en[6].0, "Window");

        let edge_ru = app_preset_menus("chrome", UiLang::Ru);
        assert_eq!(edge_ru[2].0, "Вид");
        assert_eq!(edge_ru[5].0, "Загрузки");

        let edge_uk = app_preset_menus("firefox", UiLang::Uk);
        assert_eq!(edge_uk[5].0, "Завантаження");

        let code_uk = app_preset_menus("antigravity", UiLang::Uk);
        assert_eq!(code_uk.len(), 7);
        assert_eq!(code_uk[3].0, "Вигляд");
        assert_eq!(code_uk[6].0, "Вікно");

        let chat_ru = app_preset_menus("telegram", UiLang::Ru);
        assert_eq!(chat_ru[0].0, "Чат");
        assert_eq!(chat_ru[3].0, "Проводник");

        let term_en = app_preset_menus("windowsterminal", UiLang::En);
        assert_eq!(term_en[0].0, "Shell");

        let fallback_ru = app_preset_menus("some_random_game", UiLang::Ru);
        assert_eq!(fallback_ru.len(), 3);
        assert_eq!(fallback_ru[0].0, "Проводник");
        assert_eq!(fallback_ru[1].0, "Инструменты");
        assert_eq!(fallback_ru[2].0, "Окно");
    }

    #[test]
    fn smooth_color_channel_converges_without_overshoot() {
        let mut cur = 0.0f32;
        let target = 1.0f32;
        let k = 1.0 - (-(1.0f32 / 60.0) * 11.5).exp();
        let mut steps = 0;
        while steps < 200 {
            let (next, moved) = lerp_color_channel(cur, target, k);
            assert!(next >= cur && next <= target);
            cur = next;
            steps += 1;
            if !moved {
                break;
            }
        }
        assert_eq!(cur, target);
        assert!(
            steps < 60,
            "expected smooth settle under 1 second, got {steps} frames"
        );
    }

    #[test]
    fn desktop_never_samples_adaptive_app_color() {
        assert!(!should_sample_adaptive_topbar("desktop"));
        assert!(!should_sample_adaptive_topbar(""));
        assert!(should_sample_adaptive_topbar("msedge"));
        assert!(should_sample_adaptive_topbar("explorer"));
    }

    #[test]
    fn topbar_backdrop_rect_matches_full_bounds_after_slide_or_height_change() {
        assert_eq!(
            compute_topbar_backdrop_rect_px(-1920, 0, 1920, 28.0, 0.0, 96.0),
            (-1920, 0, 1920, 28)
        );
        assert_eq!(
            compute_topbar_backdrop_rect_px(0, 100, 2560, 32.0, -10.0, 144.0),
            (0, 85, 2560, 48)
        );
        assert_eq!(
            compute_topbar_backdrop_rect_px(0, 0, 100, 10.0, 0.0, 96.0),
            (0, 0, 320, 20)
        );
    }

    #[test]
    fn tray_overflow_pill_padding_is_symmetric() {
        let icon_sz = 16.0_f32;
        let gap = 8.5_f32;
        let pad = 7.0_f32;
        assert_eq!(compute_tray_overflow_width_dip(0, icon_sz, gap, pad), 0.0);
        for n in [1usize, 2, 4, 7] {
            let full_w = compute_tray_overflow_width_dip(n, icon_sz, gap, pad);
            let container_right = 1000.0_f32;
            let container_left = container_right - full_w;
            let mut ov_cursor = container_right - pad;
            let mut rightmost = 0.0_f32;
            let mut leftmost = f32::MAX;
            for idx in 0..n {
                let left = ov_cursor - icon_sz;
                let right = left + icon_sz;
                if idx == 0 {
                    rightmost = right;
                }
                leftmost = left;
                ov_cursor = left - gap;
            }
            assert!(((container_right - rightmost) - pad).abs() < 1e-4, "n={n}");
            assert!(((leftmost - container_left) - pad).abs() < 1e-4, "n={n}");
        }
    }
}
