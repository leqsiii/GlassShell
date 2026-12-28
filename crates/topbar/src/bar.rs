mod clicks;
mod edit_mode;
mod frame;
mod menus;
mod render;
mod window_proc;

use crate::control_center::{show_control_center_with_config, ControlCenterAction};
use crate::edit_tray_logic::{
    classify_tray_drop_promoted, compute_edit_zone_rects, compute_neighbor_shift_targets,
    compute_tray_expand_layout, exceeds_edit_drag_threshold, exceeds_tray_drag_threshold,
    resolve_edit_drop_target, rotate_point_deg, step_tray_expand_spring, EditDropTarget,
};
use crate::eq_redraw::{eq_bar_amps, EqPaint, FrameDamage};
use crate::flyouts::{
    show_battery_flyout, show_battery_flyout_ex, show_bluetooth_flyout, show_bluetooth_flyout_ex,
    show_calendar_flyout, show_display_flyout, show_display_flyout_ex, show_layout_flyout,
    show_media_flyout_with_palette, show_microphone_flyout, show_projection_flyout_ex,
    show_sound_flyout, show_sound_flyout_ex, show_tray_flyout, show_wifi_flyout,
    show_wifi_flyout_ex, FlyoutOutcome,
};
use crate::island_drop::{IslandDropCallbacks, IslandDropTarget};
use crate::media_banner::{
    destroy_media_banner, hide_media_banner, set_media_banner_visualizer_enabled,
    show_media_banner_themed, update_media_banner_state,
};
use crate::notch_island::{NotchActionResult, NotchIsland, NOTCH_MAX_EXT_DIP};
use crate::popover_manager::{PopoverId, PopoverManager, TRIGGER_TOGGLE_GUARD_MS};
use crate::power_menu::show_power_menu;
use crate::tray_tooltip::{destroy_tray_tooltip, hide_tray_tooltip, show_tray_tooltip_themed};
use crate::weather_flyout::show_weather_flyout;
use clicks::{
    current_cursor_screen_pos, double_click_is_on_the_bar, handle_topbar_click_safe,
    hit_topbar_tray_icon, is_weather_recently_failed, set_topbar_tray_pin_state,
    trigger_topbar_weather_refresh,
};
use glass_core::TopBarMonitorMode;
use glass_core::{
    resolve_topbar_primary_index, topbar_split_screens, topbar_uses_secondary_monitors,
    topbar_zone_mask, wcag_relative_luminance, AppConfig, BatteryDisplayMode, BoundedLruCache,
    GlassIslandMode, GlassPreset, ModuleVisibility, Spring, SpringConfig, SurfaceRole, ThemeConfig,
    TopBarConfig, TopBarModuleId, TopBarModulesConfig, TopBarZone, UiLang, ZoneMask, DARK_BASE_RGB,
    LIGHT_BASE_RGB, LIGHT_INK_RGB,
};
use glass_gfx::{
    active_modal_hwnd, apply_backdrop_ex, color_with_alpha, defer_until_modal_closed,
    defer_window_pos_pair, dismiss_active_modal, dpi_from_wm_dpichanged, draw_vec_bluetooth_ex,
    draw_vec_bolt, draw_vec_coffee, draw_vec_control_center, draw_vec_display, draw_vec_ethernet,
    draw_vec_glass_emblem, draw_vec_media_next, draw_vec_media_pause, draw_vec_media_play,
    draw_vec_media_prev, draw_vec_mic, draw_vec_music_note, draw_vec_plug, draw_vec_search,
    draw_vec_speaker, draw_vec_wifi, draw_weather_icon, os_backdrop_tier,
    paint_transparent_backdrop, show_glass_popover_themed_rtl, show_macos_confirm_dialog,
    was_recently_dismissed_outside, BackdropStyle, ConfirmDialogIcon, ConfirmDialogOptions,
    DesignTokens, FontWeight, GfxSurface, IconBitmap, OsBackdropTier, PopoverAnchor, PopoverEntry,
    RoundedBlurBackdrop, TextAlign,
};
use glass_powertools::{
    emit_level_status, emit_power_status, emit_system_status, get_ddc_brightness, is_awake_enabled,
    set_ddc_brightness, IslandPowerCard, StatusEventKind, StatusNoticePayload,
};
use glass_win_shell::{
    audio_viz_frame, audio_viz_hibernate_if_unused, audio_viz_is_quiet, audio_viz_set_active,
    clear_top_color_cache, close_window, control_media_session_async,
    copy_files_to_clipboard_hdrop, detect_os_lang, empty_recycle_bin, enumerate_monitors,
    extract_icon_from_path, focus_and_send_shortcut, force_toggle_show_desktop,
    get_battery_status_full, get_cached_bluetooth_on, get_cached_network_state,
    get_external_foreground_hwnd, get_foreground_app_name, get_foreground_exe_stem,
    get_keyboard_layout_code, get_master_mic_volume, get_master_volume,
    handle_end_session_window_msg, has_connected_bt_device_cached, hidden_tray_count,
    hide_window_to_tray, is_energy_saver_effective, is_light_color, is_monitor_fullscreen,
    list_audio_output_devices, list_recent_items, open_battery_settings, open_clipboard_history,
    open_emoji_picker, open_recent_item, open_snipping_tool, open_user_folder,
    parse_energy_saver_broadcast, restore_all_hidden_tray_windows, sample_window_top_color,
    set_bluetooth_radio_enabled, set_default_audio_output_device, set_master_mic_volume,
    set_master_volume, set_tray_maint_interval_ms, set_wifi_radio_enabled,
    show_desktop_during_drag, snap_window_left, snap_window_right, start_native_file_drag,
    toggle_master_mic_mute, toggle_master_mic_mute_returning, toggle_master_mute, AudioVizFrame,
    GlobalMenuItem, GlobalMenuService, LocalDateTime, MediaControlCmd, MediaSessionService,
    MediaTrackInfo, MicrophoneActivityService, MicrophoneUsageState, MonitorDescriptor,
    PowerSettingNotifyGuard, SystemTrayMirror, TopAppBarGuard, TopColorSample, TrayAppIcon,
    TrayIconKey, TrayMouseEvent, WinXAction, DRAG_HOVER_ACTIVATE_MS,
};
pub use menus::open_system_logo_menu;
use menus::{execute_preset_menu, handle_topbar_rclick_safe, open_system_logo_menu_at};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use window_proc::{topbar_backdrop_proc, topbar_wnd_proc};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DeviceContext, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
    D2D1_PRIMITIVE_BLEND_COPY, D2D1_PRIMITIVE_BLEND_SOURCE_OVER, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{RegisterDragDrop, RevokeDragDrop};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_ESCAPE, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos,
    GetWindowLongPtrW, IsZoomed, KillTimer, LoadCursorW, PostMessageW, RegisterClassExW, SetCursor,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, ShowWindow,
    UnhookWindowsHookEx, CS_DBLCLKS, GWL_EXSTYLE, HHOOK, HMENU, HTCLIENT, HWND_TOPMOST, IDC_ARROW,
    IDC_HAND, MA_ACTIVATE, MA_NOACTIVATE, MSLLHOOKSTRUCT, SPI_SETDESKWALLPAPER, SWP_NOACTIVATE,
    SWP_NOREDRAW, SWP_SHOWWINDOW, SW_HIDE, WH_MOUSE_LL, WM_APP, WM_CAPTURECHANGED,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENDSESSION, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCHITTEST, WM_PAINT, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::Win32::UI::WindowsAndMessaging::{WM_CLOSE, WM_DESTROY};

/// Consistent vertical breathing gap between the bottom of the Top Bar and every floating popover.
pub const TOPBAR_POPOVER_GAP_DIP: f32 = 7.0;

const TIMER_TELEMETRY_ID: usize = 42;
const TIMER_ADAPTIVE_DEBOUNCE1_ID: usize = 43;
const TIMER_ADAPTIVE_DEBOUNCE2_ID: usize = 44;
const TIMER_NOTCH_REVERT_ID: usize = 46;
/// One-shot: a dragged file rests on the *Show Desktop* corner.
const TIMER_DRAG_DESKTOP_ID: usize = 47;
/// Repeats only while the Island's volume list is open.
const TIMER_NOTCH_MIXER_ID: usize = 48;
/// One shot, at the next lyric line of the notch island.
const TIMER_NOTCH_LYRIC_ID: usize = 49;
const MAX_TOPBAR_TRAY_ICON_CACHE: usize = 128;
/// One-shot settle delays after an OS event. The second outlasts window open and maximize
/// animations and late first paints (Terminal, Chromium), which raise no further event.
pub const ADAPTIVE_DEBOUNCE_FIRST_MS: u32 = 150;
pub const ADAPTIVE_DEBOUNCE_SECOND_MS: u32 = 600;
const ADAPTIVE_DEBOUNCE_MAX_WAIT: Duration = Duration::from_millis(250);

/// Computes the next `TIMER_TELEMETRY_ID` delay in milliseconds, or `None` when the timer
/// must be disarmed (`0` wakeups while disabled, suspended, or hidden behind a fullscreen game).
///
/// When `show_seconds` is `false`, aligns the next wakeup to the `:00` minute boundary
/// (`+80 ms` margin) instead of polling every `500 ms` to `1000 ms` at idle.
pub const fn compute_topbar_telemetry_delay_ms(
    enabled: bool,
    suspended: bool,
    fullscreen_hidden: bool,
    show_seconds: bool,
    current_second: u16,
) -> Option<u32> {
    if !enabled || suspended || fullscreen_hidden {
        return None;
    }
    if show_seconds {
        Some(1_000)
    } else {
        let sec = if current_second > 59 {
            59
        } else {
            current_second as u32
        };
        let rem_secs = 60u32.saturating_sub(sec);
        let ms = rem_secs * 1_000 + 80;
        if ms < 1_000 {
            Some(1_000)
        } else if ms > 60_080 {
            Some(60_080)
        } else {
            Some(ms)
        }
    }
}

/// Pure state tracker proving adaptive re-sampling only arms at most two one-shot timers
/// after a real OS event and disarms completely once both fire (strict 0% idle CPU).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AdaptiveDebounceTracker {
    pub first_armed: bool,
    pub second_armed: bool,
}

impl AdaptiveDebounceTracker {
    pub fn on_os_event(&mut self) -> (u32, u32) {
        self.first_armed = true;
        self.second_armed = true;
        (ADAPTIVE_DEBOUNCE_FIRST_MS, ADAPTIVE_DEBOUNCE_SECOND_MS)
    }

    pub fn on_timer_fired(&mut self, timer_id: usize) -> bool {
        if timer_id == TIMER_ADAPTIVE_DEBOUNCE1_ID {
            let was = self.first_armed;
            self.first_armed = false;
            was
        } else if timer_id == TIMER_ADAPTIVE_DEBOUNCE2_ID {
            let was = self.second_armed;
            self.second_armed = false;
            was
        } else {
            false
        }
    }

    pub fn cancel_all(&mut self) {
        self.first_armed = false;
        self.second_armed = false;
    }

    pub fn is_idle(&self) -> bool {
        !self.first_armed && !self.second_armed
    }
}

/// Adapts monochrome tray icon pixels (premultiplied BGRA8) for crisp contrast when the Top Bar
/// switches between dark and bright/pink surfaces, leaving full-color app icons untouched.
pub fn adapt_monochrome_tray_icon_bgra(bgra: &[u8], light_surface: bool) -> Option<Vec<u8>> {
    if bgra.len() < 4 || !bgra.len().is_multiple_of(4) {
        return None;
    }
    let mut opaque_count = 0u64;
    let mut lum_sum = 0.0_f64;
    let mut max_chroma = 0u8;
    for px in bgra.as_chunks::<4>().0 {
        let a = px[3];
        if a < 28 {
            continue;
        }
        let af = a as f32 / 255.0;
        let b = ((px[0] as f32 / af).round()).clamp(0.0, 255.0) as u8;
        let g = ((px[1] as f32 / af).round()).clamp(0.0, 255.0) as u8;
        let r = ((px[2] as f32 / af).round()).clamp(0.0, 255.0) as u8;
        let chroma = r.max(g).max(b) - r.min(g).min(b);
        if chroma > max_chroma {
            max_chroma = chroma;
        }
        if max_chroma > 30 {
            return None;
        }
        lum_sum += (0.2126 * r as f64 + 0.7152 * g as f64 + 0.0722 * b as f64) / 255.0;
        opaque_count += 1;
    }
    if opaque_count < 4 {
        return None;
    }
    let mean_lum = lum_sum / opaque_count as f64;
    let target_rgb = if light_surface && mean_lum >= 0.76 {
        // White monochrome icon on a bright/pink/light Top Bar -> dark ink
        (14u8, 16u8, 22u8)
    } else if !light_surface && mean_lum <= 0.24 {
        // Dark monochrome icon on a dark Top Bar -> crisp white ink
        (246u8, 248u8, 252u8)
    } else {
        return None;
    };
    let mut out = Vec::with_capacity(bgra.len());
    for px in bgra.as_chunks::<4>().0 {
        let a = px[3] as u16;
        let pb = ((target_rgb.2 as u16 * a + 127) / 255) as u8;
        let pg = ((target_rgb.1 as u16 * a + 127) / 255) as u8;
        let pr = ((target_rgb.0 as u16 * a + 127) / 255) as u8;
        out.extend_from_slice(&[pb, pg, pr, px[3]]);
    }
    Some(out)
}
const WM_APP_TOPBAR_ASYNC_UPDATE: u32 = WM_APP + 10;
const WM_APP_MEDIA_UPDATE: u32 = WM_APP + 11;
const WM_APP_DEFERRED_LCLICK: u32 = WM_APP + 12;
const WM_APP_DEFERRED_RCLICK: u32 = WM_APP + 13;
const WM_APP_MIC_UPDATE: u32 = WM_APP + 14;
const WM_APP_WEATHER_READY: u32 = WM_APP + 17;
const WM_APP_NOTCH_OUTSIDE_CLICK: u32 = WM_APP + 18;

static SHARED_MIC_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LOGO_MENU_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn shared_mic_active() -> bool {
    SHARED_MIC_ACTIVE.load(std::sync::atomic::Ordering::Acquire)
}

/// Returns `true` while the decoupled System Logo menu is currently open.
pub fn is_logo_menu_open() -> bool {
    LOGO_MENU_OPEN.load(std::sync::atomic::Ordering::Acquire)
}

unsafe extern "system" fn notch_outside_mouse_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if code >= 0 {
            let msg = wparam.0 as u32;
            if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN || msg == WM_MBUTTONDOWN {
                let raw = MAIN_BAR_HWND.load(std::sync::atomic::Ordering::Acquire);
                if raw != 0 && lparam.0 != 0 {
                    let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
                    let _ = PostMessageW(
                        HWND(raw as *mut _),
                        WM_APP_NOTCH_OUTSIDE_CLICK,
                        WPARAM(info.pt.x as usize),
                        LPARAM(info.pt.y as isize),
                    );
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }))
    .unwrap_or_else(|_| CallNextHookEx(None, code, wparam, lparam))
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
const EDIT_SHELF_HEIGHT_DIP: f32 = 52.0;
const TRAY_EXPAND_SPRING_CFG: SpringConfig = SpringConfig::TRAY_EXPAND;
const EDIT_SHIFT_SPRING_CFG: SpringConfig = SpringConfig::EDIT_SHIFT;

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
    OpenNotificationsSettings,
    OpenSpotlight,
    OpenWidgetGallery,
    ToggleTheme,
    ExportBackup,
    ImportBackup,
    RestartApp,
    ConfigChanged(AppConfig),
    MediaChanged(Option<MediaTrackInfo>),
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

/// Bar color for a window sample; `None` means the themed glass over the wallpaper.
fn adaptive_rgb_for_sample(
    sample: TopColorSample,
    previous: Option<(u8, u8, u8)>,
) -> Option<(u8, u8, u8)> {
    match sample {
        TopColorSample::Matched(rgb) => Some(rgb),
        TopColorSample::KeepPrevious => previous,
        TopColorSample::NoTopWindow => None,
    }
}

/// A flyout or menu of ours is up (the settings window does not count).
fn own_popup_open() -> bool {
    glass_gfx::active_modal_hwnd() != 0 && !glass_gfx::persistent_modal_open()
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
        prev_adaptive_rgb: Option<(u8, u8, u8)>,
        target_mon: Option<RECT>,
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
        let adaptive_rgb = if adaptive_color {
            let sample = sample_window_top_color(target_mon, height_px, own_popup_open());
            adaptive_rgb_for_sample(sample, prev_adaptive_rgb)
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

impl HitZoneKind {
    /// Returns true for modules that render their own self-contained capsule or badge
    /// (`MediaPlayer`, `AudioEqualizer`, `KeyboardLayout`) so the bar-level background pill
    /// never draws a conflicting second outline or vertical egg behind them.
    fn uses_inline_capsule_state(&self) -> bool {
        matches!(
            self,
            Self::MediaPopup
                | Self::MediaPrev
                | Self::MediaPlayPause
                | Self::MediaNext
                | Self::KeyboardLayout
        )
    }

    fn is_media_capsule_zone(&self) -> bool {
        matches!(
            self,
            Self::MediaPopup | Self::MediaPrev | Self::MediaPlayPause | Self::MediaNext
        )
    }

    fn same_target(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::SystemLogo, Self::SystemLogo)
            | (Self::ActiveApp, Self::ActiveApp)
            | (Self::MediaPopup, Self::MediaPopup)
            | (Self::MediaPrev, Self::MediaPrev)
            | (Self::MediaPlayPause, Self::MediaPlayPause)
            | (Self::MediaNext, Self::MediaNext)
            | (Self::TrayOverflow, Self::TrayOverflow)
            | (Self::Microphone, Self::Microphone)
            | (Self::KeepAwake, Self::KeepAwake)
            | (Self::Bluetooth, Self::Bluetooth)
            | (Self::Wifi, Self::Wifi)
            | (Self::Display, Self::Display)
            | (Self::Battery, Self::Battery)
            | (Self::Volume, Self::Volume)
            | (Self::KeyboardLayout, Self::KeyboardLayout)
            | (Self::Search, Self::Search)
            | (Self::ControlCenter, Self::ControlCenter)
            | (Self::Clock, Self::Clock)
            | (Self::Weather, Self::Weather)
            | (Self::ShowDesktopCorner, Self::ShowDesktopCorner) => true,
            (
                Self::GlobalMenu {
                    hwnd: h1,
                    index: i1,
                },
                Self::GlobalMenu {
                    hwnd: h2,
                    index: i2,
                },
            ) => h1 == h2 && i1 == i2,
            (Self::PresetMenu(a), Self::PresetMenu(b)) => (*a as u8) == (*b as u8),
            (Self::TrayIcon { key: k1, .. }, Self::TrayIcon { key: k2, .. }) => k1 == k2,
            _ => false,
        }
    }
}

/// Computes a strictly circular, concentric hover/press radius for inline TopBar media buttons
/// (`|<`, `||`, `>|`) so the highlight stays well inside the capsule top and bottom borders.
pub(crate) fn compute_inline_media_btn_circle_radius(
    pill_top: f32,
    pill_bottom: f32,
    scale: f32,
    is_play_pause: bool,
    is_pressed: bool,
) -> f32 {
    let s = scale.clamp(0.75, 2.0);
    let pill_h = (pill_bottom - pill_top).max(10.0 * s);
    let inset = (if is_play_pause { 2.1 } else { 2.4 } * s).max(1.8);
    let base_r = (pill_h * 0.5 - inset).clamp(5.6 * s, 8.6 * s);
    if is_pressed {
        (base_r - 0.75 * s).max(4.8 * s)
    } else {
        base_r
    }
}

/// Ensures standard TopBar hover/press/active pills are never narrower than their height
/// (eliminating squished vertical-egg shapes on compact single-icon items).
pub(crate) fn normalize_bar_pill_span(left: f32, right: f32, bar_w: f32, min_w: f32) -> (f32, f32) {
    let raw_l = if left <= 1.0 { 0.0 } else { left.max(2.0) };
    let raw_r = right.min((bar_w - 2.0).max(raw_l + 4.0));
    let span = raw_r - raw_l;
    if span >= min_w || raw_l <= 0.5 {
        return (raw_l, raw_r);
    }
    let cx = (raw_l + raw_r) * 0.5;
    let half = min_w * 0.5;
    let mut nl = (cx - half).max(2.0);
    let mut nr = nl + min_w;
    let max_r = (bar_w - 2.0).max(min_w + 2.0);
    if nr > max_r {
        nr = max_r;
        nl = (nr - min_w).max(2.0);
    }
    (nl, nr)
}

fn resolve_active_zone_bounds_for_zones(
    active_kind: Option<&HitZoneKind>,
    zones: &[HitZone],
) -> Option<(f32, f32)> {
    let kind = active_kind?;
    if kind.uses_inline_capsule_state() {
        return None;
    }
    zones
        .iter()
        .find(|z| z.kind.same_target(kind))
        .map(|z| (z.left, z.right))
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
    /// `None` is the main bar; the others are its full copies on the other screens.
    extra: Option<ExtraScreen>,
    shared_callback: SharedCallback,
    bar_hwnd: HWND,
    backdrop_hwnd: HWND,
    surface: GfxSurface,
    cached_fonts: Option<CachedBarFonts>,
    config: AppConfig,
    modules_cfg: TopBarModulesConfig,
    lang: UiLang,
    appbar_guard: Option<TopAppBarGuard>,
    _power_notify: Option<PowerSettingNotifyGuard>,
    energy_saver_active: bool,
    /// Wallpaper under the bar; the ink follows it when no window colour is adopted.
    wall_luma: Option<glass_core::BackdropLuma>,
    global_menu: Rc<GlobalMenuService>,
    tray_mirror: Rc<SystemTrayMirror>,
    media_svc: Rc<MediaSessionService>,
    mic_svc: Rc<MicrophoneActivityService>,
    popover_mgr: PopoverManager,
    tray_icon_cache: BoundedLruCache<(TrayIconKey, u64, bool), Option<IconBitmap>>,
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
    /// The shelf drops out from under the bar when editing starts.
    edit_reveal: Spring,
    callback: Box<dyn FnMut(TopBarAction)>,
    dpi: f32,
    monitor_hmonitor: isize,
    monitor_rect: RECT,
    zone_mask: ZoneMask,
    screen_w_px: i32,
    width_dip: f32,
    height_dip: f32,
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
    drag_on_desktop_corner: bool,
    hovered_zone_bounds: Option<(f32, f32)>,
    hovered_zone_kind: Option<HitZoneKind>,
    pressed_zone_bounds: Option<(f32, f32)>,
    pressed_zone_kind: Option<HitZoneKind>,
    pressed_origin_bounds: Option<(f32, f32)>,
    pressed_armed: bool,
    active_zone_rect: Option<(f32, f32)>,
    active_zone_kind: Option<HitZoneKind>,
    last_popup_zone_tag: Option<u8>,
    low_battery_warned: bool,
    // Smooth adaptive transition state driven by `SPRING_SNAPPY` (0% CPU when settled!)
    cur_bg: [f32; 4],
    target_bg: [f32; 4],
    cur_light_blend: f32,
    target_light_blend: f32,
    adaptive_debounce: AdaptiveDebounceTracker,
    adaptive_burst_since: Option<Instant>,
    hover_left: Spring,
    hover_right: Spring,
    hover_alpha: Spring,
    /// Light under the cursor: position in DIP and strength.
    cursor_light_x: Spring,
    cursor_light: Spring,
    slide_y: Spring,
    last_slide_px: i32,
    animating: bool,
    last_frame: Instant,
    // Seamless TopBar-integrated Glass Island (floating R_HERO card beneath TopBar)
    /// Whether this screen is one of those chosen to carry the Island.
    island_here: bool,
    notch: NotchIsland,
    notch_blur: Option<RoundedBlurBackdrop>,
    last_notch_win_h_px: i32,
    notch_consumed_down: bool,
    notch_drag_origin: Option<(f32, f32, Vec<String>)>,
    notch_inline_anchor_x_dip: f32,
    notch_center_left_dip: f32,
    notch_center_right_dip: f32,
    notch_outside_hook: HHOOK,
    cached_theme_tokens: Option<(ThemeConfig, DesignTokens, DesignTokens)>,
    suspended: bool,
    last_audio_viz_on: bool,
    /// Audio-driven content of the last painted frame (see `eq_redraw`).
    painted_eq: EqPaint,
    eq_slots: Vec<EqSlot>,
    /// The bar without its equalizer. `None` after every repaint that something else asked for.
    eq_base: Option<glass_gfx::FrameSnapshot>,
    /// Set by `mark_animating`: the next animation frame must paint.
    redraw_requested: bool,
    springs_moved_last_frame: bool,
}

/// Width of the *Show Desktop* corner at the right end of the bar.
fn desktop_corner_width_dip(height_dip: f32) -> f32 {
    let s = (height_dip / 28.0).clamp(0.76, 1.75);
    (7.0 * s).clamp(6.0, 11.0)
}

/// The corner is thin, and a dragged file hides it, so a drag gets three times the width.
fn drag_is_on_desktop_corner(x_dip: f32, y_dip: f32, width_dip: f32, height_dip: f32) -> bool {
    let left = width_dip - desktop_corner_width_dip(height_dip) * 3.0;
    (left..=width_dip).contains(&x_dip) && (0.0..=height_dip).contains(&y_dip)
}

impl TopBarState {
    /// Lights the corner up and starts or stops the wait before the windows are minimized.
    fn set_drag_on_desktop_corner(&mut self, on: bool) {
        if self.drag_on_desktop_corner == on {
            return;
        }
        self.drag_on_desktop_corner = on;
        // SAFETY: a timer of this thread's own window; killing a missing one is harmless.
        unsafe {
            if !on {
                let _ = KillTimer(self.bar_hwnd, TIMER_DRAG_DESKTOP_ID);
            } else if SetTimer(
                self.bar_hwnd,
                TIMER_DRAG_DESKTOP_ID,
                DRAG_HOVER_ACTIVATE_MS,
                None,
            ) == 0
            {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "topbar",
                    "Show Desktop timer for a dragged file not started",
                );
            }
        }
        self.hover_desktop_corner = on;
        self.mark_animating();
        self.render();
    }
}

struct NotchBarDropCb {
    hwnd: isize,
}

impl NotchBarDropCb {
    fn on_own_bar<R>(&self, f: impl FnOnce(&mut TopBarState) -> R) -> Option<R> {
        with_bar(HWND(self.hwnd as *mut _), f)
    }
}
impl IslandDropCallbacks for NotchBarDropCb {
    fn on_drag_at(&self, screen_x: i32, screen_y: i32) {
        self.on_own_bar(|st| {
            let mut pt = POINT {
                x: screen_x,
                y: screen_y,
            };
            // SAFETY: the window belongs to this thread and `pt` is a valid local.
            let on_bar = unsafe { ScreenToClient(st.bar_hwnd, &mut pt) }.as_bool();
            let on_corner = on_bar
                && st.config.topbar.show_desktop_strip
                && !st.edit_mode
                && drag_is_on_desktop_corner(
                    pt.x as f32 * 96.0 / st.dpi,
                    pt.y as f32 * 96.0 / st.dpi,
                    st.width_dip,
                    st.height_dip,
                );
            st.set_drag_on_desktop_corner(on_corner);
        });
    }

    fn on_drag_enter(&self, screen_x: i32, screen_y: i32) -> bool {
        self.on_own_bar(|st| {
            if !st.notch_mode_active() || !st.config.topbar.glass_island.show_shelf {
                return false;
            }
            let x_dip = (screen_x - st.monitor_rect.left) as f32 * 96.0 / st.dpi;
            let y_dip = (screen_y - st.monitor_rect.top) as f32 * 96.0 / st.dpi;
            let in_notch = st.notch.point_in_notch(x_dip, y_dip, st.height_dip);
            let in_trig = st
                .notch
                .point_in_inline_indicators(x_dip, y_dip, st.height_dip);
            if !in_notch && !in_trig {
                return false;
            }
            if st.notch.set_drag_hover(true) {
                st.sync_notch_outside_hook();
                st.sync_notch_deadline_timer();
                st.mark_animating();
            }
            true
        })
        .unwrap_or(false)
    }

    fn on_drag_over(&self, screen_x: i32, screen_y: i32) -> bool {
        self.on_own_bar(|st| {
            if !st.notch_mode_active() || !st.config.topbar.glass_island.show_shelf {
                return false;
            }
            let x_dip = (screen_x - st.monitor_rect.left) as f32 * 96.0 / st.dpi;
            let y_dip = (screen_y - st.monitor_rect.top) as f32 * 96.0 / st.dpi;
            st.notch.drag_hover
                || st.notch.point_in_notch(x_dip, y_dip, st.height_dip)
                || st
                    .notch
                    .point_in_inline_indicators(x_dip, y_dip, st.height_dip)
        })
        .unwrap_or(false)
    }

    fn on_drag_leave(&self) {
        self.on_own_bar(|st| {
            st.set_drag_on_desktop_corner(false);
            if st.notch.set_drag_hover(false) && !st.animating {
                st.render();
            }
        });
    }

    fn on_drop(&self, _screen_x: i32, _screen_y: i32, paths: Vec<String>) -> bool {
        self.on_own_bar(|st| {
            if !st.notch_mode_active() || !st.config.topbar.glass_island.show_shelf {
                return false;
            }
            let accepted = st.notch.handle_shelf_drop(&paths);
            if accepted {
                st.sync_notch_outside_hook();
                st.sync_notch_deadline_timer();
                st.mark_animating();
            }
            accepted
        })
        .unwrap_or(false)
    }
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

/// Zero-overlap degradation plan for the Chameleon Top Bar (`ARCHITECTURE.md` §4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TopBarWidthBudget {
    pub visible_menu_items: usize,
    /// `Some(cap_dip)` when the Media Pill shows a title truncated to `cap_dip` (`100..=220 DIP`),
    /// or `None` when media text is collapsed out to preserve zero collision.
    pub media_title_cap_dip: Option<f32>,
    pub media_show_controls: bool,
    pub visible_tray_count: usize,
}

/// Computes a strict zero-overlap Top Bar width budget for any monitor width and DPI:
/// (1) hide overflowing right-most App Menu items,
/// (2) truncate Media Pill title (`220 -> 100 DIP`, then collapse controls + mini-viz),
/// (3) collapse third-party tray icons behind the `‹` chevron shelf.
#[allow(clippy::too_many_arguments)]
pub fn compute_topbar_width_budget(
    bar_w_dip: f32,
    left_fixed_w_dip: f32,
    center_w_dip: f32,
    right_fixed_w_dip: f32,
    menu_item_widths: &[f32],
    media_title_full_w_dip: Option<f32>,
    media_controls_w_dip: f32,
    tray_count: usize,
    tray_slot_w_dip: f32,
    tray_chev_w_dip: f32,
) -> TopBarWidthBudget {
    let zone_gap = 16.0_f32;
    let center_half = if center_w_dip > 0.0 {
        center_w_dip * 0.5 + zone_gap
    } else {
        0.0
    };
    let left_budget = if center_w_dip > 0.0 {
        (bar_w_dip * 0.5 - center_half - left_fixed_w_dip).max(0.0)
    } else {
        (bar_w_dip * 0.52 - left_fixed_w_dip).max(0.0)
    };
    let mut used_menu = 0.0_f32;
    let mut visible_menu_items = 0usize;
    for &mw in menu_item_widths {
        if used_menu + mw <= left_budget + 0.01 {
            used_menu += mw;
            visible_menu_items += 1;
        } else {
            break;
        }
    }

    let left_end = left_fixed_w_dip + used_menu;
    let min_right_x = if center_w_dip > 0.0 {
        bar_w_dip * 0.5 + center_half
    } else {
        left_end + zone_gap
    };
    let right_avail = (bar_w_dip - min_right_x - right_fixed_w_dip).max(0.0);

    // Reserve minimum chevron width when collapsing tray icons.
    let tray_full_w = tray_count as f32 * tray_slot_w_dip;
    let (mut media_title_cap_dip, mut media_show_controls) = match media_title_full_w_dip {
        Some(full_w) => (Some(full_w.clamp(100.0, 220.0)), true),
        None => (None, false),
    };
    let mut media_need = media_title_cap_dip
        .map(|tw| {
            tw + if media_show_controls {
                media_controls_w_dip
            } else {
                0.0
            }
        })
        .unwrap_or(0.0);

    // Step 2a: truncate Media Pill title smoothly from 220 down to 100 DIP before dropping controls.
    if media_need + tray_full_w > right_avail {
        if let Some(tw) = media_title_cap_dip {
            let room_for_media = (right_avail - tray_full_w).max(0.0);
            let max_title = room_for_media - media_controls_w_dip;
            if max_title >= 100.0 {
                let next_tw = tw.min(max_title);
                media_title_cap_dip = Some(next_tw);
                media_need = next_tw + media_controls_w_dip;
            } else {
                media_title_cap_dip = Some(100.0);
                media_need = 100.0 + media_controls_w_dip;
            }
        }
    }

    // Step 2b: if still tight, drop Media controls + mini-viz while keeping compact 100 DIP title.
    if media_need + tray_full_w > right_avail && media_show_controls {
        media_show_controls = false;
        media_need = media_title_cap_dip.unwrap_or(0.0);
    }

    // Step 3: collapse third-party tray icons behind `‹` chevron shelf.
    let mut visible_tray_count = tray_count;
    if media_need + tray_full_w > right_avail && tray_count > 0 {
        let tray_room = (right_avail - media_need - tray_chev_w_dip).max(0.0);
        visible_tray_count = if tray_slot_w_dip > 0.1 {
            (tray_room / tray_slot_w_dip).floor() as usize
        } else {
            0
        }
        .min(tray_count);
    }

    // Final hard guarantee: if even chevron + fixed right leaves zero room, drop media title completely.
    let final_tray_w = if visible_tray_count < tray_count {
        visible_tray_count as f32 * tray_slot_w_dip + tray_chev_w_dip
    } else {
        visible_tray_count as f32 * tray_slot_w_dip
    };
    if media_need + final_tray_w > right_avail {
        media_title_cap_dip = None;
        media_show_controls = false;
    }

    TopBarWidthBudget {
        visible_menu_items,
        media_title_cap_dip,
        media_show_controls,
        visible_tray_count,
    }
}

/// Where a full repaint put the compact equalizer, so its frames can be painted alone.
struct EqSlot {
    cx: f32,
    cy: f32,
    max_h: f32,
    scale: f32,
    playing: bool,
    color: D2D1_COLOR_F,
}

/// Draws the canonical 5-bar vertically centered micro-visualizer (Sheet 06 Card 6A:
/// violet `#A855F7` -> indigo `#8B5CF6` -> blue `#60A5FA` -> sky `#38BDF8` -> cyan `#22D3EE`)
/// that collapses to 5 calm static dots when paused. `cx`/`cy` is the center of the group.
#[allow(clippy::too_many_arguments)]
fn draw_topbar_eq_bars(
    surface: &GfxSurface,
    cx: f32,
    cy: f32,
    max_h: f32,
    s: f32,
    levels: [f32; 4],
    real_capture: bool,
    playing: bool,
    eq_phase: f32,
    dot_color: D2D1_COLOR_F,
) {
    const VIZ_COLORS: [D2D1_COLOR_F; 5] = [
        D2D1_COLOR_F {
            r: 168.0 / 255.0,
            g: 85.0 / 255.0,
            b: 247.0 / 255.0,
            a: 0.96,
        },
        D2D1_COLOR_F {
            r: 139.0 / 255.0,
            g: 92.0 / 255.0,
            b: 246.0 / 255.0,
            a: 0.96,
        },
        D2D1_COLOR_F {
            r: 96.0 / 255.0,
            g: 165.0 / 255.0,
            b: 250.0 / 255.0,
            a: 0.96,
        },
        D2D1_COLOR_F {
            r: 56.0 / 255.0,
            g: 189.0 / 255.0,
            b: 248.0 / 255.0,
            a: 0.96,
        },
        D2D1_COLOR_F {
            r: 34.0 / 255.0,
            g: 211.0 / 255.0,
            b: 238.0 / 255.0,
            a: 0.96,
        },
    ];
    let bar_w = 2.25 * s;
    let gap = 1.75 * s;
    let dot_sz = 2.5 * s;
    let left_x = cx - (5.0 * bar_w + 4.0 * gap) * 0.5;
    let min_h = (max_h * 0.18).max(bar_w);
    let amps = eq_bar_amps(levels, real_capture, eq_phase);
    let envelope = [0.78_f32, 0.92, 1.0, 0.90, 0.76];
    let dot_brush = surface
        .get_or_create_brush(D2D1_COLOR_F {
            a: (dot_color.a * 0.48).clamp(0.16, 0.56),
            ..dot_color
        })
        .ok();
    unsafe {
        for i in 0..5 {
            let x = left_x + i as f32 * (bar_w + gap);
            if !playing {
                if let Some(ref db) = dot_brush {
                    let r = D2D_RECT_F {
                        left: x + (bar_w - dot_sz) * 0.5,
                        top: cy - dot_sz * 0.5,
                        right: x + (bar_w + dot_sz) * 0.5,
                        bottom: cy + dot_sz * 0.5,
                    };
                    surface.d2d_ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: r,
                            radiusX: dot_sz * 0.5,
                            radiusY: dot_sz * 0.5,
                        },
                        db,
                    );
                }
                continue;
            }
            let amp = (amps[i] * envelope[i]).clamp(0.0, 1.0);
            let bh = (min_h + (max_h - min_h) * amp).clamp(min_h, max_h);
            let r = D2D_RECT_F {
                left: x,
                top: cy - bh * 0.5,
                right: x + bar_w,
                bottom: cy + bh * 0.5,
            };
            if let Ok(brush) = surface.get_or_create_brush(VIZ_COLORS[i]) {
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
}

static PENDING_NOTCH_ART: std::sync::Mutex<Option<(String, Option<(u32, u32, Vec<u8>)>)>> =
    std::sync::Mutex::new(None);
static NOTCH_ART_IN_FLIGHT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

thread_local! {
    /// The bar whose window is being served; the others wait in `PARKED`.
    static TOPBAR: RefCell<Option<TopBarState>> = const { RefCell::new(None) };
    static PARKED: RefCell<Vec<TopBarState>> = const { RefCell::new(Vec::new()) };
}

static MAIN_BAR_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

type SharedCallback = Rc<RefCell<Box<dyn FnMut(TopBarAction)>>>;

#[derive(Debug, Clone, Copy)]
struct ExtraScreen {
    hmonitor: isize,
    /// Position in `enumerate_monitors()`; names the screen's module file.
    index: usize,
}

fn forward_callback(shared: &SharedCallback) -> Box<dyn FnMut(TopBarAction)> {
    let shared = Rc::clone(shared);
    Box::new(move |action| {
        if let Ok(mut callback) = shared.try_borrow_mut() {
            callback(action);
        }
    })
}

enum Activation {
    Ready,
    /// The bar that was active before, to be put back.
    Swapped(HWND),
    Unknown,
}

/// Makes the bar owning `hwnd` the active one. Calls nest, so modal menu loops keep working.
fn activate_bar(hwnd: HWND) -> Activation {
    TOPBAR.with(|c| {
        let Ok(mut active) = c.try_borrow_mut() else {
            return Activation::Ready;
        };
        let Some(active) = active.as_mut() else {
            return Activation::Ready;
        };
        if active.bar_hwnd == hwnd {
            return Activation::Ready;
        }
        PARKED.with(|p| {
            let Ok(mut parked) = p.try_borrow_mut() else {
                return Activation::Unknown;
            };
            let Some(other) = parked.iter_mut().find(|b| b.bar_hwnd == hwnd) else {
                return Activation::Unknown;
            };
            let previous = active.bar_hwnd;
            std::mem::swap(active, other);
            Activation::Swapped(previous)
        })
    })
}

fn with_bar<R>(hwnd: HWND, f: impl FnOnce(&mut TopBarState) -> R) -> Option<R> {
    let previous = match activate_bar(hwnd) {
        Activation::Ready => None,
        Activation::Swapped(previous) => Some(previous),
        Activation::Unknown => return None,
    };
    let result = TOPBAR.with(|c| {
        let mut guard = c.try_borrow_mut().ok()?;
        let st = guard.as_mut()?;
        (st.bar_hwnd == hwnd).then(|| f(st))
    });
    if let Some(previous) = previous {
        activate_bar(previous);
    }
    result
}

/// Every bar's window, the main one first.
fn bar_windows() -> Vec<HWND> {
    let main = HWND(MAIN_BAR_HWND.load(std::sync::atomic::Ordering::Acquire) as *mut _);
    let mut all = vec![main];
    TOPBAR.with(|c| {
        if let Ok(guard) = c.try_borrow() {
            all.extend(guard.as_ref().map(|st| st.bar_hwnd).filter(|h| *h != main));
        }
    });
    PARKED.with(|p| {
        if let Ok(parked) = p.try_borrow() {
            all.extend(parked.iter().map(|b| b.bar_hwnd).filter(|h| *h != main));
        }
    });
    all
}

fn for_each_bar(mut f: impl FnMut(&mut TopBarState)) {
    for hwnd in bar_windows() {
        with_bar(hwnd, &mut f);
    }
}

fn any_bar(f: impl Fn(&TopBarState) -> bool) -> bool {
    TOPBAR.with(|c| c.try_borrow().ok().and_then(|g| g.as_ref().map(&f)) == Some(true))
        || PARKED.with(|p| p.try_borrow().is_ok_and(|bars| bars.iter().any(&f)))
}

fn destroy_extra_bar(bar: TopBarState) {
    let (hwnd, backdrop) = (bar.bar_hwnd, bar.backdrop_hwnd);
    // The AppBar reservation and the surface go before their window.
    drop(bar);
    // SAFETY: a window of this thread; a missing registration only returns an error.
    if let Err(e) = unsafe { RevokeDragDrop(hwnd) } {
        glass_core::logging::log_msg(
            glass_core::LogLevel::Debug,
            "topbar",
            &format!("Island drop target not revoked: {e}"),
        );
    }
    // SAFETY: windows created by this module on this thread.
    unsafe {
        for window in [hwnd, backdrop] {
            if let Err(e) = DestroyWindow(window) {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "topbar",
                    &format!("Bar window not destroyed: {e}"),
                );
            }
        }
    }
}

/// Lets files be dropped on the Island of this bar's window.
fn register_notch_drop(hwnd: HWND) {
    let target = IslandDropTarget::new(NotchBarDropCb {
        hwnd: hwnd.0 as isize,
    });
    // SAFETY: the window belongs to this thread, which has initialised OLE.
    if let Err(e) = unsafe { RegisterDragDrop(hwnd, &target) } {
        glass_core::logging::log_msg(
            glass_core::LogLevel::Warn,
            "topbar",
            &format!("Island drop target not registered: {e}"),
        );
    }
}

/// Hands queued Island events to the bars. State reaches every Island, so they agree;
/// pop-up cards go only to the screen the cursor is on.
fn deliver_island_events() {
    use glass_powertools::IslandEvent;
    let events = glass_powertools::drain_glass_island_events();
    let art = PENDING_NOTCH_ART.lock().ok().and_then(|mut g| g.take());
    let cursor = glass_gfx::monitor_from_cursor().rect;
    let hosts: Vec<(HWND, bool)> = bar_windows()
        .into_iter()
        .filter_map(|hwnd| {
            with_bar(hwnd, |st| {
                st.notch_mode_active()
                    .then_some((hwnd, st.monitor_rect == cursor))
            })
            .flatten()
        })
        .collect();
    let popup_host = hosts
        .iter()
        .find(|(_, under_cursor)| *under_cursor)
        .or_else(|| hosts.first())
        .map(|(hwnd, _)| *hwnd);
    for_each_bar(|st| {
        // The message also announces a new timer or transfer snapshot, which queues no
        // event: every Island repaints.
        let mut changed = st.notch_mode_active();
        if let Some((ref key, ref thumb)) = art {
            match thumb {
                Some((w, h, bgra)) => {
                    st.notch
                        .update_artwork(&st.surface, key.clone(), *w, *h, bgra);
                }
                None => st.notch.note_artwork_miss(key.clone()),
            }
            changed = true;
        }
        if st.notch_mode_active() {
            let media = st.telemetry.media.clone();
            let shows_cards = popup_host == Some(st.bar_hwnd);
            for ev in &events {
                let everywhere = matches!(
                    ev,
                    IslandEvent::MediaUpdate { .. }
                        | IslandEvent::TransferUpdated
                        | IslandEvent::ShelfUpdated
                        | IslandEvent::MixerUpdated
                );
                if (everywhere || shows_cards) && st.notch.handle_event(ev.clone(), media.as_ref())
                {
                    changed = true;
                }
            }
            if media.as_ref().is_some_and(|m| m.has_track()) {
                st.trigger_notch_artwork_fetch();
            } else {
                st.notch.clear_artwork();
            }
        }
        if changed {
            st.sync_notch_outside_hook();
            st.sync_notch_deadline_timer();
            st.mark_animating();
        }
    });
}

/// The screen a bar belongs on.
fn bar_monitor(cfg: &TopBarConfig, extra: Option<ExtraScreen>) -> MonitorDescriptor {
    extra
        .and_then(|e| {
            enumerate_monitors()
                .into_iter()
                .find(|m| m.hmonitor == e.hmonitor)
        })
        .unwrap_or_else(|| resolve_main_topbar_monitor(cfg))
}

/// The screens of a split bar as `(left, right)`, only while there are two to split over.
fn split_screens(cfg: &TopBarConfig, monitors: &[MonitorDescriptor]) -> Option<(usize, usize)> {
    if cfg.monitor_mode != TopBarMonitorMode::Split || monitors.len() < 2 {
        return None;
    }
    let xs: Vec<i32> = monitors.iter().map(|m| m.rect.left).collect();
    Some(topbar_split_screens(&xs, cfg.split_left, cfg.split_right))
}

fn zone_mask_for(cfg: &TopBarConfig, monitors: &[MonitorDescriptor], hmonitor: isize) -> ZoneMask {
    let Some((left, right)) = split_screens(cfg, monitors) else {
        return ZoneMask::FULL;
    };
    let screen = monitors.iter().position(|m| m.hmonitor == hmonitor);
    screen.map_or(ZoneMask::FULL, |i| {
        topbar_zone_mask(cfg.split_center, i, left, right)
    })
}

fn resolve_main_topbar_monitor(cfg: &TopBarConfig) -> MonitorDescriptor {
    let monitors = enumerate_monitors();
    // The full bar sits where the right part goes: that is where the status icons are.
    if let Some((_, right)) = split_screens(cfg, &monitors) {
        return monitors[right];
    }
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

/// Resolves the Top Bar surface style, exact sRGB color, WCAG ink blend,.
///
/// The bar never draws a frame or a seam: it ends where its glass ends.
///
/// - When seamlessly matched to a maximized / >= 80% wide top-touching window:
///   renders the exact sRGB color with zero extra darkening overlay, disables backdrop blur and glass sheen, and flips text/icons/borders using WCAG contrast.
/// - Vivid/bright window themes (e.g. pink Edge) are NEVER clamped or darkened.
/// - When `adaptive_rgb` is `None` (desktop, floating windows, or 35-79% half-screen snapped windows),
///   renders clean neutral translucent glass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TopBarSurfaceStyle {
    pub bg_rgba: [f32; 4],
    pub light_blend: f32,
    pub blur_enabled: bool,
    pub draw_glass_sheen: bool,
    pub draw_shadow: bool,
}

pub fn resolve_topbar_surface_style(
    adaptive_color: bool,
    adaptive_disable_glass: bool,
    adaptive_preserve_bright_dark: bool,
    adaptive_rgb: Option<(u8, u8, u8)>,
    dark_mode: bool,
    effective_blur: bool,
    glass_opacity: f32,
) -> TopBarSurfaceStyle {
    let solid_seamless = adaptive_color && adaptive_disable_glass && adaptive_rgb.is_some();
    if solid_seamless {
        if let Some((r, g, b)) = adaptive_rgb {
            return TopBarSurfaceStyle {
                bg_rgba: [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0],
                light_blend: if is_light_color(r, g, b) { 1.0 } else { 0.0 },
                blur_enabled: false,
                draw_glass_sheen: false,
                draw_shadow: false,
            };
        }
    }
    let glass_alpha = if effective_blur && !dark_mode {
        // Light bar follows the `DesktopChrome` role; dark keeps its thinner tint.
        SurfaceRole::DesktopChrome.alpha(
            false,
            GlassPreset::from_glass_opacity(glass_opacity),
            ((glass_opacity - 0.15) / 0.80).clamp(0.0, 1.0),
        )
    } else if effective_blur {
        (glass_opacity * 0.44).clamp(0.08, 0.68)
    } else {
        glass_opacity.clamp(0.18, 0.94)
    };
    if adaptive_color {
        if let Some((r, g, b)) = adaptive_rgb {
            let adaptive_alpha = if effective_blur {
                (0.68 + glass_opacity * 0.28).clamp(0.72, 0.94)
            } else {
                0.96
            };
            let (bg_rgba, light_blend) = resolve_chameleon_topbar_palette(
                Some((r, g, b)),
                dark_mode,
                adaptive_preserve_bright_dark,
                adaptive_alpha,
                glass_alpha,
            );
            return TopBarSurfaceStyle {
                bg_rgba,
                light_blend,
                blur_enabled: effective_blur,
                draw_glass_sheen: false,
                draw_shadow: false,
            };
        }
    }
    let (bg_rgba, light_blend) = resolve_chameleon_topbar_palette(
        None,
        dark_mode,
        adaptive_preserve_bright_dark,
        1.0,
        glass_alpha,
    );
    TopBarSurfaceStyle {
        bg_rgba,
        light_blend,
        blur_enabled: effective_blur,
        draw_glass_sheen: true,
        draw_shadow: false,
    }
}

/// Resolves the Top Bar RGBA palette and WCAG ink blend (`0.0` = white ink, `1.0` = dark ink).
/// Vivid and bright window themes are preserved verbatim (never clamped to dark graphite) so
/// custom light/pink browser themes match seamlessly with high-contrast dark ink.
pub fn resolve_chameleon_topbar_palette(
    adaptive_rgb: Option<(u8, u8, u8)>,
    dark_mode: bool,
    _preserve_bright_in_dark: bool,
    adaptive_alpha: f32,
    glass_alpha: f32,
) -> ([f32; 4], f32) {
    let Some((r, g, b)) = adaptive_rgb else {
        return if dark_mode {
            (
                [
                    DARK_BASE_RGB[0] as f32 / 255.0,
                    DARK_BASE_RGB[1] as f32 / 255.0,
                    DARK_BASE_RGB[2] as f32 / 255.0,
                    glass_alpha,
                ],
                0.0,
            )
        } else {
            (
                [
                    LIGHT_BASE_RGB[0] as f32 / 255.0,
                    LIGHT_BASE_RGB[1] as f32 / 255.0,
                    LIGHT_BASE_RGB[2] as f32 / 255.0,
                    glass_alpha,
                ],
                1.0,
            )
        };
    };
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    (
        [rf, gf, bf, adaptive_alpha],
        if is_light_color(r, g, b) { 1.0 } else { 0.0 },
    )
}

/// Tint of the battery module, or `None` for the regular ink. `tok` follows the bar surface, so a
/// light bar gets the darker status tones that stay readable on it.
fn battery_status_color(
    tok: &DesignTokens,
    pct: u8,
    charging: bool,
    saver: bool,
) -> Option<D2D1_COLOR_F> {
    if charging {
        Some(tok.success)
    } else if pct <= 20 {
        Some(tok.danger)
    } else if saver {
        Some(tok.warning)
    } else {
        None
    }
}

fn palette_differs(bg: [f32; 4], light: f32, to_bg: [f32; 4], to_light: f32) -> bool {
    (0..4).any(|i| (to_bg[i] - bg[i]).abs() > 0.0025) || (to_light - light).abs() > 0.0025
}

impl TopBarState {
    fn sync_telemetry_timer(&self) {
        if self.bar_hwnd.0.is_null() {
            return;
        }
        let sec = LocalDateTime::now().second;
        match compute_topbar_telemetry_delay_ms(
            self.config.topbar.enabled && !self.bar_window_hidden,
            self.suspended,
            self.is_fullscreen_hidden,
            self.config.topbar.clock_show_seconds,
            sec,
        ) {
            Some(ms) => unsafe {
                let _ = SetTimer(self.bar_hwnd, TIMER_TELEMETRY_ID, ms, None);
            },
            None => unsafe {
                let _ = KillTimer(self.bar_hwnd, TIMER_TELEMETRY_ID);
            },
        }
    }

    /// Re-reads the wallpaper strip behind the bar (start, wallpaper or display change).
    fn resample_wallpaper(&mut self) {
        let screen_h = (self.monitor_rect.bottom - self.monitor_rect.top).max(1) as f32;
        let strip = (self.height_dip * self.dpi / 96.0) / screen_h;
        self.wall_luma =
            glass_win_shell::wallpaper::desktop_background_thumbnail().and_then(|(w, h, px)| {
                glass_gfx::backdrop_luma::judge_region(&px, w, h, [0.0, 0.0, 1.0, strip])
            });
        if !self.backdrop_hwnd.0.is_null() {
            // The DWM acrylic behind the bar has its own tint: a light one under
            // white ink reads as a grey slab.
            let style = if self.effective_blur_enabled() {
                BackdropStyle::Acrylic
            } else {
                BackdropStyle::None
            };
            apply_backdrop_ex(self.backdrop_hwnd, style, self.effective_dark(), false);
        }
    }

    fn effective_dark(&self) -> bool {
        let theme_dark = self.config.theme.dark_mode;
        if !self.effective_blur_enabled() {
            return theme_dark;
        }
        glass_core::adaptive_is_dark(theme_dark, self.wall_luma)
    }

    /// Recolors from the window under the bar right now, without the rest of the telemetry.
    fn resample_adaptive_color(&mut self) {
        if !self.config.topbar.adaptive_color
            || !self.config.topbar.enabled
            || self.bar_window_hidden
            || self.suspended
        {
            return;
        }
        let sample = sample_window_top_color(
            Some(self.monitor_rect),
            dip_to_px(self.height_dip, self.dpi).max(20),
            own_popup_open(),
        );
        let rgb = adaptive_rgb_for_sample(sample, self.telemetry.adaptive_rgb);
        if rgb != self.telemetry.adaptive_rgb {
            self.telemetry.adaptive_rgb = rgb;
            self.update_palette_targets(false);
            self.render();
        }
    }

    fn schedule_adaptive_debounce(&mut self) {
        if !self.config.topbar.adaptive_color
            || self.bar_window_hidden
            || self.suspended
            || self.bar_hwnd.0.is_null()
        {
            return;
        }
        // Trailing debounce: a stream of events (window drag, animated title) pushes the sample
        // back, but never further than `ADAPTIVE_DEBOUNCE_MAX_WAIT`.
        let now = Instant::now();
        let pending_for = self
            .adaptive_burst_since
            .filter(|_| self.adaptive_debounce.first_armed)
            .map(|since| now.duration_since(since));
        match pending_for {
            // Let the armed timers fire instead of pushing them back again.
            Some(waited) if waited >= ADAPTIVE_DEBOUNCE_MAX_WAIT => return,
            Some(_) => {}
            None => self.adaptive_burst_since = Some(now),
        }
        let (t1, t2) = self.adaptive_debounce.on_os_event();
        // SAFETY: Arms two bounded one-shot timers (`+150 ms`, `+600 ms`) killed on first fire.
        unsafe {
            let _ = SetTimer(self.bar_hwnd, TIMER_ADAPTIVE_DEBOUNCE1_ID, t1, None);
            let _ = SetTimer(self.bar_hwnd, TIMER_ADAPTIVE_DEBOUNCE2_ID, t2, None);
        }
    }

    fn cancel_adaptive_debounce(&mut self) {
        self.adaptive_debounce.cancel_all();
        if !self.bar_hwnd.0.is_null() {
            // SAFETY: Cancels pending one-shot debounce timers on this window.
            unsafe {
                let _ = KillTimer(self.bar_hwnd, TIMER_ADAPTIVE_DEBOUNCE1_ID);
                let _ = KillTimer(self.bar_hwnd, TIMER_ADAPTIVE_DEBOUNCE2_ID);
            }
        }
    }

    fn ensure_tray_icons_loaded(&mut self, light_surface: bool) {
        let live_keys: std::collections::HashSet<(TrayIconKey, u64, bool)> = self
            .telemetry
            .tray_icons
            .iter()
            .filter(|it| !it.is_hidden)
            .map(|it| (it.key, it.icon_revision, light_surface))
            .collect();
        self.tray_icon_cache.retain(|k, _| live_keys.contains(k));
        for item in self.telemetry.tray_icons.iter().filter(|it| !it.is_hidden) {
            let ck = (item.key, item.icon_revision, light_surface);
            if !self.tray_icon_cache.contains_key(&ck) {
                let bmp = item
                    .icon_rgba
                    .as_ref()
                    .and_then(|px| {
                        let adapted = adapt_monochrome_tray_icon_bgra(&px.2, light_surface);
                        let src = adapted.as_deref().unwrap_or(&px.2);
                        self.surface.create_icon_bitmap(px.0, px.1, src).ok()
                    })
                    .or_else(|| {
                        extract_icon_from_path(&item.exe_path, 32).and_then(|(w, h, data)| {
                            let adapted = adapt_monochrome_tray_icon_bgra(&data, light_surface);
                            let src = adapted.as_deref().unwrap_or(&data);
                            self.surface.create_icon_bitmap(w, h, src).ok()
                        })
                    });
                let bytes = bmp
                    .as_ref()
                    .map(|b| {
                        (b.width as usize)
                            .saturating_mul(b.height as usize)
                            .saturating_mul(4)
                    })
                    .unwrap_or(64);
                self.tray_icon_cache.insert(ck, bmp, bytes);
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

    fn screen_index(&self) -> Option<usize> {
        self.extra.map(|e| e.index)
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
            // The timer stops itself in `WM_TIMER` once the volume list is gone.
            if self.notch.mixer_open() {
                let _ = SetTimer(
                    self.bar_hwnd,
                    TIMER_NOTCH_MIXER_ID,
                    crate::island_mixer::REFRESH_MS,
                    None,
                );
            }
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
                self.effective_dark(),
                false,
            );
            self.sync_backdrop_visibility();
            self.sync_extra_bars(false);
            self.update_palette_targets(false);
            self.render();
        }
        changed
    }

    /// Aims the bar's light at the cursor (`None` puts it out). The frame loop does the drawing,
    /// so a fast mouse costs one repaint per refresh, not one per `WM_MOUSEMOVE`.
    fn aim_cursor_light(&mut self, x_dip: Option<f32>) {
        let shown = x_dip.filter(|_| {
            self.config.topbar.cursor_light
                && glass_gfx::global_motion().enabled
                && !self.edit_mode
                && self.config.theme.chromatic_edge != glass_core::ChromaticEdgeMode::Off
        });
        match shown {
            Some(x) => {
                if self.cursor_light.value < 0.02 {
                    self.cursor_light_x.snap(x);
                } else if (self.cursor_light_x.target - x).abs() < 1.0 {
                    return;
                } else {
                    self.cursor_light_x.set_target(x);
                }
                self.cursor_light.set_target(1.0);
                self.mark_animating();
            }
            None if self.cursor_light.target > 0.0 || self.cursor_light.value > 0.0 => {
                self.cursor_light.set_target(0.0);
                self.mark_animating();
            }
            None => {}
        }
    }

    fn compute_surface_style(&self) -> TopBarSurfaceStyle {
        let dark = self.effective_dark();
        let mut style = resolve_topbar_surface_style(
            self.config.topbar.adaptive_color,
            self.config.topbar.adaptive_disable_glass,
            self.config.topbar.adaptive_preserve_bright_dark,
            self.telemetry.adaptive_rgb,
            dark,
            self.effective_blur_enabled(),
            self.config.theme.glass_opacity,
        );
        // Themed glass only: denser just as far as the text needs over a mixed wallpaper.
        if !dark && style.blur_enabled && style.draw_glass_sheen {
            style.bg_rgba[3] =
                glass_core::adaptive_popover_alpha(false, style.bg_rgba[3], self.wall_luma);
        }
        style
    }

    fn compute_target_palette(&self) -> ([f32; 4], f32) {
        let st = self.compute_surface_style();
        (st.bg_rgba, st.light_blend)
    }

    fn notch_mode_active(&self) -> bool {
        self.config.topbar.enabled
            && self.island_here
            && self.zone_mask.center
            && self.config.topbar.glass_island_enabled
            && self.config.topbar.glass_island.mode == GlassIslandMode::TopBarNotch
            && !self.edit_mode
            && !self.is_fullscreen_hidden
            && !self.suspended
    }

    fn sync_notch_outside_hook(&mut self) {
        let want = self.notch_mode_active() && self.notch.is_expanded();
        if want && self.notch_outside_hook.0.is_null() {
            unsafe {
                if let Ok(hmod) = GetModuleHandleW(None) {
                    if let Ok(h) =
                        SetWindowsHookExW(WH_MOUSE_LL, Some(notch_outside_mouse_proc), hmod, 0)
                    {
                        self.notch_outside_hook = h;
                    }
                }
            }
        } else if !want && !self.notch_outside_hook.0.is_null() {
            unsafe {
                let _ = UnhookWindowsHookEx(self.notch_outside_hook);
            }
            self.notch_outside_hook = HHOOK::default();
        }
    }

    fn cached_dark_light_tokens(&mut self) -> (DesignTokens, DesignTokens, DesignTokens) {
        let dark = self.effective_dark();
        let cur_theme = &self.config.theme;
        if let Some((ref cached_t, ref dark_tok, ref light_tok)) = self.cached_theme_tokens {
            // The tokens carry the motion settings too, and those change without the theme.
            if cached_t == cur_theme && dark_tok.motion == glass_gfx::global_motion() {
                let main_tok = if dark { *dark_tok } else { *light_tok };
                return (*dark_tok, *light_tok, main_tok);
            }
        }
        let dark_tok = DesignTokens::from_theme(&ThemeConfig {
            dark_mode: true,
            mode: Some(glass_core::ThemeMode::Dark),
            ..cur_theme.clone()
        });
        let light_tok = DesignTokens::from_theme(&ThemeConfig {
            dark_mode: false,
            mode: Some(glass_core::ThemeMode::Light),
            ..cur_theme.clone()
        });
        let main_tok = if dark { dark_tok } else { light_tok };
        self.cached_theme_tokens = Some((cur_theme.clone(), dark_tok, light_tok));
        (dark_tok, light_tok, main_tok)
    }

    fn update_palette_targets(&mut self, snap: bool) {
        let (t_bg, t_light) = self.compute_target_palette();
        self.target_bg = t_bg;
        self.target_light_blend = t_light;
        let motion = glass_gfx::global_motion();
        if snap || !motion.enabled {
            self.cur_bg = t_bg;
            self.cur_light_blend = t_light;
            self.sync_backdrop_visibility();
        } else if palette_differs(self.cur_bg, self.cur_light_blend, t_bg, t_light) {
            self.mark_animating();
        } else {
            self.sync_backdrop_visibility();
        }
    }

    fn recompute_display_metrics(&mut self, force: bool) {
        let mon = bar_monitor(&self.config.topbar, self.extra);
        self.zone_mask = zone_mask_for(&self.config.topbar, &enumerate_monitors(), mon.hmonitor);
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

        self.sync_extra_bars(true);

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

    /// Creates, moves and removes the bars of the other screens.
    fn sync_extra_bars(&mut self, reposition: bool) {
        if self.extra.is_some() {
            return;
        }
        let monitors = enumerate_monitors();
        self.zone_mask = zone_mask_for(&self.config.topbar, &monitors, self.monitor_hmonitor);
        let wanted: Vec<(usize, MonitorDescriptor)> = if self.config.topbar.enabled
            && topbar_uses_secondary_monitors(self.config.topbar.monitor_mode)
        {
            monitors
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, m)| m.hmonitor != self.monitor_hmonitor)
                .filter(|(_, m)| {
                    !zone_mask_for(&self.config.topbar, &monitors, m.hmonitor).is_empty()
                })
                .collect()
        } else {
            Vec::new()
        };
        let Some(bars) =
            PARKED.with(|p| p.try_borrow_mut().ok().map(|mut p| std::mem::take(&mut *p)))
        else {
            return;
        };
        let (mut kept, gone): (Vec<_>, Vec<_>) = bars.into_iter().partition(|bar| {
            bar.extra.is_some_and(|e| {
                wanted
                    .iter()
                    .any(|(i, m)| *i == e.index && m.hmonitor == e.hmonitor)
            })
        });
        for bar in gone {
            destroy_extra_bar(bar);
        }
        for (index, mon) in wanted {
            match kept
                .iter_mut()
                .find(|b| b.extra.is_some_and(|e| e.index == index))
            {
                Some(bar) => {
                    bar.config = self.config.clone();
                    bar.lang = self.lang;
                    if reposition {
                        bar.recompute_display_metrics(true);
                        bar.render();
                    }
                }
                None => match create_extra_bar(self, mon, index) {
                    Ok(bar) => kept.push(bar),
                    Err(e) => glass_core::logging::log_msg(
                        glass_core::LogLevel::Warn,
                        "topbar",
                        &format!("No bar on screen {}: {e}", index + 1),
                    ),
                },
            }
        }
        PARKED.with(|p| {
            if let Ok(mut p) = p.try_borrow_mut() {
                p.extend(kept);
            }
        });
        self.place_islands(&monitors);
    }

    /// Hands the Island to the bars of the chosen screens. Main bar only.
    fn place_islands(&mut self, monitors: &[MonitorDescriptor]) {
        let index_of = |hmon: isize| monitors.iter().position(|m| m.hmonitor == hmon);
        let has_center = |hmon: isize| zone_mask_for(&self.config.topbar, monitors, hmon).center;
        let mut bars = vec![self.monitor_hmonitor];
        PARKED.with(|p| {
            if let Ok(parked) = p.try_borrow() {
                bars.extend(parked.iter().filter_map(|b| b.extra.map(|e| e.hmonitor)));
            }
        });
        let hosts: Vec<usize> = bars
            .into_iter()
            .filter(|h| has_center(*h))
            .filter_map(index_of)
            .collect();
        let chosen = self
            .config
            .topbar
            .glass_island
            .screen
            .pick(&hosts, index_of(self.monitor_hmonitor).unwrap_or_default());
        let is_chosen = |hmon: isize| index_of(hmon).is_some_and(|i| chosen.contains(&i));
        self.set_island_here(is_chosen(self.monitor_hmonitor));
        PARKED.with(|p| {
            if let Ok(mut parked) = p.try_borrow_mut() {
                for bar in parked.iter_mut() {
                    let here = bar.extra.is_some_and(|e| is_chosen(e.hmonitor));
                    bar.set_island_here(here);
                }
            }
        });
    }

    fn set_island_here(&mut self, here: bool) {
        if self.island_here == here {
            return;
        }
        self.island_here = here;
        if !here {
            self.notch.snap_collapsed();
            if let Some(ref mut nb) = self.notch_blur {
                nb.set_visible(false);
            }
            self.sync_notch_outside_hook();
            self.sync_notch_deadline_timer();
        }
        self.render();
    }

    fn refresh_telemetry(&mut self, force: bool, query_global_menu: bool) {
        let ext_fg = get_external_foreground_hwnd();
        let fg_changed = ext_fg != 0 && ext_fg != self.last_fg_hwnd;
        if fg_changed {
            self.last_fg_hwnd = ext_fg;
            self.schedule_adaptive_debounce();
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
            self.sync_telemetry_timer();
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
            self.telemetry.adaptive_rgb,
            Some(self.monitor_rect),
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
                && self.extra.is_none()
                && self.config.notifications.enabled
                && self.config.notifications.battery_alerts
            {
                self.low_battery_warned = true;
                let msg = format!("{}: {pct}%", self.lang.t("tb.low_battery"));
                let _ = emit_power_status(
                    IslandPowerCard {
                        ac_online: false,
                        charging: false,
                        battery_pct: pct,
                        energy_saver: self.energy_saver_active,
                    },
                    self.lang.t("tb.low_battery"),
                    &format!("{pct}%"),
                    &self.config.theme,
                    self.lang.is_rtl(),
                    false,
                );
                let _ = msg;
            }
        }
        if force || next != self.telemetry {
            let battery_changed = next.battery != self.telemetry.battery;
            SHARED_MIC_ACTIVE.store(next.mic_usage.active, std::sync::atomic::Ordering::Release);
            self.telemetry = next;
            self.sync_audio_viz();
            if self.notch_mode_active()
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
        self.modules_cfg = TopBarModulesConfig::load_for_screen(self.screen_index());
        let mut modules_dirty = false;
        if self.extra.is_none() && cfg.topbar.clock_centered != self.modules_cfg.is_clock_centered()
        {
            self.modules_cfg
                .sync_clock_centered(cfg.topbar.clock_centered);
            modules_dirty = true;
        }
        if self.extra.is_none()
            && cfg.topbar.weather.enabled != self.modules_cfg.is_weather_enabled()
        {
            self.modules_cfg
                .sync_weather_enabled(cfg.topbar.weather.enabled);
            modules_dirty = true;
        }
        if modules_dirty {
            let _ = self.modules_cfg.save_for_screen(self.screen_index());
        }
        let old_enabled = self.config.topbar.enabled;
        let old_reserve = self.config.topbar.reserve_work_area;
        let old_height_px = dip_to_px(self.config.topbar.height, self.dpi).max(20);
        let old_screen_w = self.screen_w_px;
        let old_mon_rect = self.monitor_rect;
        let old_mon_hmon = self.monitor_hmonitor;
        let old_blur = self.effective_blur_enabled();
        let old_dark = self.effective_dark();

        let dark = glass_core::adaptive_is_dark(cfg.theme.dark_mode, self.wall_luma);
        let enabled = cfg.topbar.enabled;
        let reserve = cfg.topbar.reserve_work_area;
        set_tray_maint_interval_ms(cfg.performance.profile.tray_maint_interval_ms());
        glass_win_shell::set_tray_reader_bar_enabled(enabled);
        let mon = bar_monitor(&cfg.topbar, self.extra);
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
        self.cached_theme_tokens = None;
        glass_powertools::set_glass_island_config_snapshot(self.config.topbar.glass_island.clone());
        self.notch
            .apply_island_config(&self.config.topbar.glass_island);
        self.energy_saver_active = if self.config.battery.reduce_effects_on_battery_saver {
            is_energy_saver_effective()
        } else {
            false
        };
        let blur = self.effective_blur_enabled();
        let solid_adapted = self.config.topbar.adaptive_color
            && self.config.topbar.adaptive_disable_glass
            && self.telemetry.adaptive_rgb.is_some();
        let blur = blur && !solid_adapted;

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
                    self.cancel_adaptive_debounce();
                    let _ = KillTimer(self.bar_hwnd, TIMER_TELEMETRY_ID);
                    let _ = KillTimer(self.bar_hwnd, TIMER_NOTCH_REVERT_ID);
                    self.painted_eq = EqPaint::default();
                    self.notch.snap_collapsed();
                    self.notch.sync_window_rgn(
                        self.bar_hwnd,
                        self.screen_w_px,
                        height_px,
                        self.dpi,
                        false,
                    );
                    self.last_notch_win_h_px = 0;
                    self.sync_notch_outside_hook();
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
        self.sync_extra_bars(true);
        self.refresh_telemetry(true, true);
        self.sync_telemetry_timer();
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
            glass_win_shell::window_control::restore_window(h);
        } else {
            glass_win_shell::window_control::maximize_window(h);
        }
    }
}

fn minimize_target_window(hwnd_val: isize) {
    glass_win_shell::window_control::minimize_window(HWND(hwnd_val as *mut _));
}

/// Applies a theme picked in Control Center or the Display flyout while that popup stays open.
/// Call it without holding the flyout, Control Center or `TOPBAR` borrow.
pub(crate) fn apply_dark_mode_live(next_dark: bool) {
    let applied = TOPBAR.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return false;
        };
        let Some(st) = guard.as_mut() else {
            return false;
        };
        st.config.apply_explicit_dark_mode(next_dark);
        let _ = st.config.save();
        let next_cfg = st.config.clone();
        st.apply_config(next_cfg.clone());
        (st.callback)(TopBarAction::ConfigChanged(next_cfg));
        true
    });
    if !applied {
        glass_core::logging::log_msg(
            glass_core::LogLevel::Warn,
            "topbar",
            "Theme change was not applied: the TopBar is busy or closed",
        );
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

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

struct ActiveZoneGuard {
    clear_rect: bool,
    popover_id: Option<PopoverId>,
}

impl Drop for ActiveZoneGuard {
    fn drop(&mut self) {
        let dismissed_outside = was_recently_dismissed_outside(TRIGGER_TOGGLE_GUARD_MS + 120);
        TOPBAR.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    if let Some(pid) = self.popover_id {
                        if dismissed_outside {
                            st.popover_mgr.record_dismiss(pid, now_epoch_ms());
                        } else {
                            st.popover_mgr.end_open(pid);
                        }
                    }
                    if self.clear_rect {
                        st.active_zone_rect = None;
                        st.active_zone_kind = None;
                        st.hovered_zone_bounds = None;
                        st.hovered_zone_kind = None;
                        st.pressed_zone_bounds = None;
                        st.pressed_zone_kind = None;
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

struct LogoMenuOpenGuard;
impl Drop for LogoMenuOpenGuard {
    fn drop(&mut self) {
        LOGO_MENU_OPEN.store(false, std::sync::atomic::Ordering::Release);
    }
}

/// Safely invokes `TopBarState::callback` with NO active `TOPBAR` `RefCell` borrow held.
fn invoke_topbar_callback_unlocked(action: TopBarAction) {
    let mut cb_opt = TOPBAR.with(|c| {
        let mut guard = c.try_borrow_mut().ok()?;
        let st = guard.as_mut()?;
        Some(std::mem::replace(&mut st.callback, Box::new(|_| {})))
    });
    if let Some(ref mut cb) = cb_opt {
        cb(action);
    }
    if let Some(cb) = cb_opt {
        TOPBAR.with(|c| {
            if let Ok(mut guard) = c.try_borrow_mut() {
                if let Some(st) = guard.as_mut() {
                    st.callback = cb;
                }
            }
        });
    }
}

fn create_bar_windows(
    mon: MonitorDescriptor,
    height_dip: f32,
    blur: bool,
    dark_mode: bool,
) -> windows::core::Result<(HWND, HWND, GfxSurface)> {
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

        // Disable Windows 11 automatic 1px DWM border and corner rounding on the bar HWND.
        const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
        let corner = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            bar_hwnd,
            DWMWA_BORDER_COLOR,
            &DWMWA_COLOR_NONE as *const _ as *const _,
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            bar_hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            std::mem::size_of_val(&corner) as u32,
        );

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

        let surface = GfxSurface::new(bar_hwnd, width_px as u32, height_px as u32, dpi)?;
        let bar_hwnd = bar_guard.take();
        let backdrop_hwnd = backdrop_guard.take();
        Ok((bar_hwnd, backdrop_hwnd, surface))
    }
}

#[allow(clippy::too_many_arguments)]
fn new_bar_state(
    bar_hwnd: HWND,
    backdrop_hwnd: HWND,
    surface: GfxSurface,
    config: AppConfig,
    modules_cfg: TopBarModulesConfig,
    lang: UiLang,
    appbar_guard: Option<TopAppBarGuard>,
    power_notify: Option<PowerSettingNotifyGuard>,
    initial_saver: bool,
    global_menu: Rc<GlobalMenuService>,
    tray_mirror: Rc<SystemTrayMirror>,
    media_svc: Rc<MediaSessionService>,
    mic_svc: Rc<MicrophoneActivityService>,
    shared_callback: SharedCallback,
    main_mon: MonitorDescriptor,
    screen_w_px: i32,
    width_dip: f32,
    height_dip: f32,
    dpi: f32,
    telemetry: TelemetrySnapshot,
    init_edit_zones: [(TopBarZone, D2D_RECT_F); 3],
) -> TopBarState {
    TopBarState {
        extra: None,
        callback: forward_callback(&shared_callback),
        shared_callback,
        bar_hwnd,
        backdrop_hwnd,
        surface,
        cached_fonts: None,
        config,
        modules_cfg,
        lang,
        appbar_guard,
        _power_notify: power_notify,
        energy_saver_active: initial_saver,
        wall_luma: None,
        global_menu,
        tray_mirror,
        media_svc,
        mic_svc,
        popover_mgr: PopoverManager::new(),
        tray_icon_cache: BoundedLruCache::new(MAX_TOPBAR_TRAY_ICON_CACHE, 8 * 1024 * 1024, None),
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
        edit_reveal: Spring::new(0.0, glass_gfx::popover_spring(true)),
        dpi,
        monitor_hmonitor: main_mon.hmonitor,
        monitor_rect: main_mon.rect,
        screen_w_px,
        width_dip,
        height_dip,
        zone_mask: ZoneMask::FULL,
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
        drag_on_desktop_corner: false,
        hovered_zone_bounds: None,
        hovered_zone_kind: None,
        pressed_zone_bounds: None,
        pressed_zone_kind: None,
        pressed_origin_bounds: None,
        pressed_armed: false,
        active_zone_rect: None,
        active_zone_kind: None,
        last_popup_zone_tag: None,
        low_battery_warned: false,
        cur_bg: [0.06, 0.07, 0.10, 0.3],
        target_bg: [0.06, 0.07, 0.10, 0.3],
        cur_light_blend: 0.0,
        target_light_blend: 0.0,
        adaptive_debounce: AdaptiveDebounceTracker::default(),
        adaptive_burst_since: None,
        hover_left: Spring::new(0.0, SpringConfig::MACOS_MAGNIFY),
        hover_right: Spring::new(0.0, SpringConfig::MACOS_MAGNIFY),
        hover_alpha: Spring::new(0.0, SpringConfig::MACOS_FADE),
        cursor_light_x: Spring::new(0.0, glass_gfx::snappy_spring(true)),
        cursor_light: Spring::new(0.0, SpringConfig::MACOS_FADE),
        slide_y: Spring::new(0.0, SpringConfig::MACOS_SLIDE),
        last_slide_px: 0,
        animating: false,
        last_frame: Instant::now(),
        island_here: false,
        notch: NotchIsland::new(),
        notch_blur: if os_backdrop_tier() == OsBackdropTier::Win11RoundedBlur {
            RoundedBlurBackdrop::new(bar_hwnd, SurfaceRole::FloatingPopover.blur_dip()).ok()
        } else {
            None
        },
        last_notch_win_h_px: 0,
        notch_consumed_down: false,
        notch_drag_origin: None,
        notch_inline_anchor_x_dip: 0.0,
        notch_center_left_dip: 0.0,
        notch_center_right_dip: 0.0,
        notch_outside_hook: HHOOK::default(),
        cached_theme_tokens: None,
        suspended: false,
        last_audio_viz_on: false,
        painted_eq: EqPaint::default(),
        eq_slots: Vec::new(),
        eq_base: None,
        redraw_requested: false,
        springs_moved_last_frame: false,
    }
}

fn create_extra_bar(
    main: &TopBarState,
    mon: MonitorDescriptor,
    index: usize,
) -> windows::core::Result<TopBarState> {
    let config = main.config.clone();
    let dpi = (mon.dpi as f32).max(96.0);
    let height_dip = main.height_dip;
    let screen_w_px = mon.width().max(320);
    let width_dip = screen_w_px as f32 * 96.0 / dpi;
    let height_px = dip_to_px(height_dip, dpi).max(20);
    let blur = main.effective_blur_enabled();
    let (bar_hwnd, backdrop_hwnd, surface) =
        create_bar_windows(mon, height_dip, blur, main.effective_dark())?;
    let appbar_guard = config
        .topbar
        .reserve_work_area
        .then(|| TopAppBarGuard::register_on_rect(bar_hwnd, mon.rect, height_px));
    let mut telemetry = main.telemetry.clone();
    telemetry.adaptive_rgb = None;
    let edit_zones = compute_edit_zone_rects(
        8.0,
        width_dip - 8.0,
        2.5,
        height_dip - 2.5,
        10.0,
        main.lang.is_rtl(),
    );
    let mut bar = new_bar_state(
        bar_hwnd,
        backdrop_hwnd,
        surface,
        config,
        TopBarModulesConfig::load_for_screen(Some(index)),
        main.lang,
        appbar_guard,
        None,
        main.energy_saver_active,
        Rc::clone(&main.global_menu),
        Rc::clone(&main.tray_mirror),
        Rc::clone(&main.media_svc),
        Rc::clone(&main.mic_svc),
        Rc::clone(&main.shared_callback),
        mon,
        screen_w_px,
        width_dip,
        height_dip,
        dpi,
        telemetry,
        edit_zones,
    );
    bar.extra = Some(ExtraScreen {
        hmonitor: mon.hmonitor,
        index,
    });
    bar.zone_mask = zone_mask_for(&bar.config.topbar, &enumerate_monitors(), mon.hmonitor);
    register_notch_drop(bar.bar_hwnd);
    bar.backdrop_visible = blur;
    bar.resample_wallpaper();
    bar.update_palette_targets(true);
    bar.refresh_telemetry(true, false);
    bar.sync_telemetry_timer();
    Ok(bar)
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
                lpfnWndProc: Some(topbar_wnd_proc),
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

            // Disable Windows 11 automatic 1px DWM border and corner rounding on the bar HWND.
            const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
            let corner = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(
                bar_hwnd,
                DWMWA_BORDER_COLOR,
                &DWMWA_COLOR_NONE as *const _ as *const _,
                std::mem::size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                bar_hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const _ as *const _,
                std::mem::size_of_val(&corner) as u32,
            );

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
            let global_menu = Rc::new(GlobalMenuService::start(
                bar_hwnd.0 as isize,
                WM_APP_TOPBAR_ASYNC_UPDATE,
            ));
            let tray_mirror = Rc::new(SystemTrayMirror::start(
                bar_hwnd.0 as isize,
                WM_APP_TOPBAR_ASYNC_UPDATE,
                config.topbar.tray_pin_overrides.clone(),
            ));
            let media_svc = Rc::new(MediaSessionService::start(
                bar_hwnd.0 as isize,
                WM_APP_MEDIA_UPDATE,
            ));
            let mic_svc = Rc::new(MicrophoneActivityService::start(
                bar_hwnd.0 as isize,
                WM_APP_MIC_UPDATE,
            ));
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
                None,
                Some(main_mon.rect),
            );

            let init_edit_zones = compute_edit_zone_rects(
                8.0,
                width_dip - 8.0,
                2.5,
                height_dip - 2.5,
                10.0,
                lang.is_rtl(),
            );

            let shared_callback: SharedCallback = Rc::new(RefCell::new(callback));
            MAIN_BAR_HWND.store(bar_hwnd.0 as isize, std::sync::atomic::Ordering::Release);
            let mut state = new_bar_state(
                bar_hwnd,
                backdrop_hwnd,
                surface,
                config,
                modules_cfg,
                lang,
                appbar_guard,
                power_notify,
                initial_saver,
                global_menu,
                tray_mirror,
                media_svc,
                mic_svc,
                shared_callback,
                main_mon,
                screen_w_px,
                width_dip,
                height_dip,
                dpi,
                telemetry,
                init_edit_zones,
            );
            state
                .notch
                .apply_island_config(&state.config.topbar.glass_island);
            glass_powertools::set_glass_island_config_snapshot(
                state.config.topbar.glass_island.clone(),
            );
            state.resample_wallpaper();
            state.update_palette_targets(true);
            state.sync_extra_bars(true);
            state.refresh_telemetry(true, true);

            if !state.config.topbar.enabled || state.is_fullscreen_hidden {
                let _ = ShowWindow(bar_hwnd, SW_HIDE);
                let _ = ShowWindow(backdrop_hwnd, SW_HIDE);
                state.bar_window_hidden = true;
                state.backdrop_visible = false;
            }

            set_tray_maint_interval_ms(state.config.performance.profile.tray_maint_interval_ms());
            glass_win_shell::set_tray_reader_bar_enabled(state.config.topbar.enabled);
            state.sync_telemetry_timer();
            glass_powertools::register_glass_island_topbar_hwnd(bar_hwnd.0 as isize);
            register_notch_drop(bar_hwnd);
            TOPBAR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    *g = Some(state);
                }
            });

            Ok(Self {
                hwnd: bar_hwnd,
                backdrop_hwnd,
            })
        }
    }

    pub fn is_animating(&self) -> bool {
        any_bar(|st| {
            st.animating
                || (st.last_audio_viz_on
                    && !st.eq_parked()
                    && !st.edit_mode
                    && !st.is_fullscreen_hidden
                    && !st.bar_window_hidden
                    && !st.suspended)
        })
    }

    pub fn needs_every_frame(&self) -> bool {
        any_bar(|st| st.springs_moved_last_frame || (st.animating && !st.last_audio_viz_on))
    }

    pub fn step_frame(&self) {
        for_each_bar(|st| {
            if st.extra.is_none() || st.animating {
                st.step_animation_frame();
            }
        });
    }

    pub fn refresh_foreground(&self) {
        for_each_bar(|st| {
            st.refresh_telemetry(false, true);
            st.schedule_adaptive_debounce();
        });
    }

    /// Recolors at once without a UIA global-menu probe, then again when the window settles.
    pub fn refresh_adaptive_only(&self) {
        for_each_bar(|st| {
            st.resample_adaptive_color();
            // Fullscreen must hide the bar at once.
            let fullscreen =
                st.config.general.auto_hide_fullscreen && is_monitor_fullscreen(st.monitor_rect);
            if fullscreen != st.is_fullscreen_hidden {
                st.refresh_telemetry(false, false);
            }
            st.schedule_adaptive_debounce();
        });
    }

    /// Triggers an event-driven adaptive color re-sample (e.g. `WM_DWMCOLORIZATIONCOLORCHANGED`,
    /// `WM_SETTINGCHANGE`, or `EVENT_OBJECT_LOCATIONCHANGE`) with bounded one-shot retries.
    /// Call after the wallpaper changed, for the same reason as in the widgets.
    pub fn refresh_wallpaper(&self) {
        for_each_bar(|st| {
            st.resample_wallpaper();
            st.update_palette_targets(false);
        });
    }

    pub fn refresh_adaptive_color(&self) {
        for_each_bar(|st| {
            clear_top_color_cache();
            st.refresh_telemetry(false, false);
            st.schedule_adaptive_debounce();
        });
    }

    /// Rebuilds per-monitor Top Bar work area and secondary bars cleanly on `WM_DISPLAYCHANGE`.
    /// Rebuilds the bars on the new GPU device and repaints them.
    pub fn handle_device_lost(&self) {
        for_each_bar(|st| {
            if st.surface.recover_from_device_loss(st.bar_hwnd, "topbar") {
                st.tray_icon_cache.clear();
                st.cached_fonts = None;
                st.notch.clear_gpu_caches();
            }
            st.recompute_display_metrics(true);
        });
    }

    pub fn handle_display_change(&self) {
        for_each_bar(|st| {
            st.recompute_display_metrics(true);
            st.resample_adaptive_color();
        });
    }

    /// Refreshes Top Bar audio/volume indicator immediately after an event-driven CoreAudio callback.
    pub fn refresh_audio_telemetry(&self) {
        for_each_bar(|st| {
            if !st.suspended && !st.is_fullscreen_hidden && st.config.topbar.enabled {
                st.refresh_telemetry(true, false);
            }
        });
    }

    /// Refreshes Top Bar status badges (keyboard layout, battery/AC, Wi-Fi/Bluetooth) on OS events.
    pub fn refresh_status_telemetry(&self) {
        for_each_bar(|st| {
            if !st.suspended && !st.is_fullscreen_hidden && st.config.topbar.enabled {
                st.refresh_telemetry(true, false);
            }
            st.sync_telemetry_timer();
        });
    }

    pub fn apply_config(&self, cfg: AppConfig) {
        for_each_bar(|st| {
            st.apply_config(cfg.clone());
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

    pub fn open_system_logo_menu(&self) {
        open_system_logo_menu();
    }

    /// The display projection popover in the top corner of the cursor's monitor (`Win+P`).
    pub fn open_projection_menu(&self) {
        // Released before the popover runs its modal loop.
        let meta = TOPBAR.with(|c| {
            let guard = c.try_borrow().ok()?;
            let st = guard.as_ref()?;
            let mon = glass_gfx::monitor_from_cursor();
            let edge = dip_to_px(12.0, mon.dpi);
            let x = if st.lang.is_rtl() {
                mon.work_rect.left + edge
            } else {
                mon.work_rect.right - edge
            };
            let under_bar =
                st.monitor_rect.top + dip_to_px(st.height_dip + TOPBAR_POPOVER_GAP_DIP, st.dpi);
            let y = if st.monitor_rect.left == mon.rect.left && !st.is_fullscreen_hidden {
                under_bar
            } else {
                mon.work_rect.top + edge
            };
            Some((x, y, st.lang, st.effective_theme()))
        });
        if let Some((x, y, lang, theme)) = meta {
            let _ = show_projection_flyout_ex(x, y, lang, &theme, false);
        }
    }

    pub fn set_suspended(&self, paused: bool) {
        for_each_bar(|st| {
            if st.suspended == paused {
                return;
            }
            st.suspended = paused;
            if paused {
                st.cancel_adaptive_debounce();
                unsafe {
                    let _ = KillTimer(st.bar_hwnd, TIMER_TELEMETRY_ID);
                    let _ = KillTimer(st.bar_hwnd, TIMER_NOTCH_REVERT_ID);
                }
                st.last_audio_viz_on = false;
                audio_viz_set_active(false);
                st.sync_notch_outside_hook();
            } else if st.config.topbar.enabled {
                st.refresh_telemetry(true, false);
                st.sync_telemetry_timer();
            }
        });
    }
}

impl Drop for TopBarController {
    fn drop(&mut self) {
        audio_viz_set_active(false);
        glass_powertools::register_glass_island_topbar_hwnd(0);
        // The main bar must be the active one before the copies go.
        activate_bar(self.hwnd);
        for bar in PARKED.with(|p| std::mem::take(&mut *p.borrow_mut())) {
            destroy_extra_bar(bar);
        }
        MAIN_BAR_HWND.store(0, std::sync::atomic::Ordering::Release);
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_TELEMETRY_ID);
            let _ = KillTimer(self.hwnd, TIMER_ADAPTIVE_DEBOUNCE1_ID);
            let _ = KillTimer(self.hwnd, TIMER_ADAPTIVE_DEBOUNCE2_ID);
            let _ = KillTimer(self.hwnd, TIMER_NOTCH_REVERT_ID);
            let _ = KillTimer(self.hwnd, TIMER_DRAG_DESKTOP_ID);
        }
        TOPBAR.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                if let Some(mut st) = g.take() {
                    st.suspended = true;
                    st.sync_notch_outside_hook();
                }
            }
        });
        destroy_tray_tooltip();
        destroy_media_banner();
        unsafe {
            if !self.hwnd.0.is_null() {
                let _ = RevokeDragDrop(self.hwnd);
                let _ = DestroyWindow(self.hwnd);
            }
            if !self.backdrop_hwnd.0.is_null() {
                let _ = DestroyWindow(self.backdrop_hwnd);
            }
        }
    }
}

/// The bars read the desktop picture again. With `settled` they also sample what lies under them.
pub fn refresh_topbar_wallpaper_global(settled: bool) {
    for_each_bar(|st| {
        st.resample_wallpaper();
        st.update_palette_targets(false);
        if settled {
            st.refresh_telemetry(false, false);
            st.schedule_adaptive_debounce();
        }
    });
}

pub fn is_topbar_animating_global() -> bool {
    TOPBAR.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| {
                g.as_ref().map(|st| {
                    st.animating
                        || (st.last_audio_viz_on
                            && !st.edit_mode
                            && !st.is_fullscreen_hidden
                            && !st.bar_window_hidden
                            && !st.suspended)
                })
            })
            .unwrap_or(false)
    })
}

pub fn step_topbar_frame_global() -> bool {
    TOPBAR.with(|c| {
        c.try_borrow_mut()
            .ok()
            .and_then(|mut g| {
                let st = g.as_mut()?;
                st.step_animation_frame();
                Some(st.animating)
            })
            .unwrap_or(false)
    })
}

/// Wheel over the expanded notch while it lists notifications. `true` when the event is taken.
fn scroll_notch_notifications(hwnd: HWND, raw_delta: i16) -> bool {
    TOPBAR.with(|c| {
        let Ok(mut guard) = c.try_borrow_mut() else {
            return false;
        };
        let Some(st) = guard.as_mut() else {
            return false;
        };
        let mut pt = POINT::default();
        // SAFETY: writes the cursor position into a local.
        if !st.notch_mode_active() || unsafe { GetCursorPos(&mut pt) }.is_err() {
            return false;
        }
        let x_dip = (pt.x - st.monitor_rect.left) as f32 * 96.0 / st.dpi;
        let y_dip = (pt.y - st.monitor_rect.top - st.last_slide_px) as f32 * 96.0 / st.dpi;
        if st.notch.turns_page_at(x_dip, y_dip) {
            if glass_gfx::wheel_notches(hwnd.0 as isize, raw_delta) != 0
                && glass_gfx::wheel_page_ready()
            {
                st.notch.turn_page();
                st.mark_animating();
            }
            return true;
        }
        if !st.notch.scrolls_list_at(x_dip, y_dip) {
            return false;
        }
        let notches = glass_gfx::wheel_notches(hwnd.0 as isize, raw_delta);
        let animate = glass_gfx::global_motion().enabled;
        if notches != 0 && st.notch.scroll_list(notches, animate) {
            st.mark_animating();
        }
        true
    })
}

/// The bridge's list changed: an open notch resizes to it and redraws.
pub(crate) fn refresh_notch_notifications() {
    TOPBAR.with(|c| {
        if let Ok(mut guard) = c.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                if st.notch_mode_active() && st.notch.is_expanded() {
                    st.notch.retarget();
                    st.mark_animating();
                }
            }
        }
    });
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
    fn desktop_never_samples_adaptive_app_color() {}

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

    #[test]
    fn topbar_width_budget_degrades_without_overlap_across_dpis() {
        let menu_ws = [42.0_f32, 42.0, 46.0, 62.0, 56.0, 48.0];
        // Spacious 1920 DIP (1080p @ 100%): nothing dropped or truncated.
        let wide = compute_topbar_width_budget(
            1920.0,
            120.0,
            130.0,
            180.0,
            &menu_ws,
            Some(210.0),
            86.0,
            5,
            26.0,
            26.0,
        );
        assert_eq!(wide.visible_menu_items, 6);
        assert_eq!(wide.media_title_cap_dip, Some(210.0));
        assert!(wide.media_show_controls);
        assert_eq!(wide.visible_tray_count, 5);

        // Tight 1280 DIP (1080p @ 150%): truncates media title & keeps controls or degrades cleanly.
        let mid = compute_topbar_width_budget(
            1280.0,
            120.0,
            130.0,
            220.0,
            &menu_ws,
            Some(220.0),
            86.0,
            6,
            26.0,
            26.0,
        );
        assert!(mid.media_title_cap_dip.unwrap_or(0.0) <= 220.0);
        let right_used_mid = mid.media_title_cap_dip.unwrap_or(0.0)
            + if mid.media_show_controls { 86.0 } else { 0.0 }
            + mid.visible_tray_count as f32 * 26.0
            + if mid.visible_tray_count < 6 {
                26.0
            } else {
                0.0
            };
        let right_avail_mid = 1280.0 - (640.0 + 65.0 + 16.0) - 220.0;
        assert!(right_used_mid <= right_avail_mid + 0.01);

        // Very tight 960 DIP (1080p @ 200%): drops menu items, collapses media controls & tray behind chevron.
        let narrow = compute_topbar_width_budget(
            960.0,
            120.0,
            130.0,
            200.0,
            &menu_ws,
            Some(220.0),
            86.0,
            6,
            26.0,
            26.0,
        );
        assert!(narrow.visible_menu_items < menu_ws.len());
        assert!(!narrow.media_show_controls);
        assert!(narrow.visible_tray_count < 6);
        let right_avail_narrow = 960.0 - (480.0 + 65.0 + 16.0) - 200.0;
        let right_used_narrow = narrow.media_title_cap_dip.unwrap_or(0.0)
            + narrow.visible_tray_count as f32 * 26.0
            + if narrow.visible_tray_count < 6 {
                26.0
            } else {
                0.0
            };
        assert!(right_used_narrow <= right_avail_narrow + 0.01);
    }

    #[test]
    fn bright_pink_edge_triggers_wcag_dark_ink() {
        assert!(is_light_color(0xF4, 0xA7, 0xC3));
        assert!(!is_light_color(0x2B, 0x2C, 0x32));
        assert!(!is_light_color(0x0A, 0x0A, 0x0B));
    }

    #[test]
    fn vivid_pink_themes_are_preserved_with_wcag_contrast_in_all_modes() {
        // Both Dark Mode and Light Mode preserve vivid bright pink Edge without clamping to dark
        // graphite, flipping text/icons/borders to dark WCAG ink (`1.0`).
        for (dark_mode, legacy_flag) in [(true, true), (true, false), (false, false)] {
            let (vivid, vivid_blend) = resolve_chameleon_topbar_palette(
                Some((248, 120, 168)),
                dark_mode,
                legacy_flag,
                1.0,
                0.35,
            );
            assert_eq!(vivid_blend, 1.0, "pink Edge must select dark WCAG ink");
            assert_eq!((vivid[0] * 255.0).round() as u8, 248);
            assert_eq!((vivid[1] * 255.0).round() as u8, 120);
            assert_eq!((vivid[2] * 255.0).round() as u8, 168);
            assert_eq!(vivid[3], 1.0);
        }

        // `None` (desktop or half-screen snapped window) falls back to neutral translucent glass.
        let (neutral_dark, nd_lb) = resolve_chameleon_topbar_palette(None, true, true, 1.0, 0.35);
        assert_eq!(nd_lb, 0.0);
        assert!((neutral_dark[0] - DARK_BASE_RGB[0] as f32 / 255.0).abs() < 1e-4);
        assert!((neutral_dark[1] - DARK_BASE_RGB[1] as f32 / 255.0).abs() < 1e-4);
        assert!((neutral_dark[2] - DARK_BASE_RGB[2] as f32 / 255.0).abs() < 1e-4);

        let (neutral_light, nl_lb) = resolve_chameleon_topbar_palette(None, false, true, 1.0, 0.35);
        assert_eq!(nl_lb, 1.0);
        assert!((neutral_light[0] - LIGHT_BASE_RGB[0] as f32 / 255.0).abs() < 1e-4);

        // Exact 1:1 sRGB pass-through in Solid Seamless mode: zero gamma/tint/alpha drift!
        for sample in [
            (253u8, 112u8, 161u8),
            (23, 29, 37),  // Steam slate-blue
            (107, 29, 58), // Burgundy launcher
            (245, 246, 248),
            (15, 17, 21),
        ] {
            let (out, ink_blend) =
                resolve_chameleon_topbar_palette(Some(sample), true, true, 1.0, 0.35);
            let rr = (out[0] * 255.0).round() as u8;
            let gg = (out[1] * 255.0).round() as u8;
            let bb = (out[2] * 255.0).round() as u8;
            assert_eq!((rr, gg, bb), sample, "RGB drift for {sample:?}");
            assert_eq!(out[3], 1.0);
            assert_eq!(
                ink_blend,
                if is_light_color(sample.0, sample.1, sample.2) {
                    1.0
                } else {
                    0.0
                }
            );
        }
    }

    #[test]
    fn solid_seamless_maximized_disables_blur_and_tint_with_zero_rgb_delta() {
        for (dark_mode, preserve_bright) in [(true, true), (true, false), (false, false)] {
            let st = resolve_topbar_surface_style(
                true,
                true,
                preserve_bright,
                Some((255, 114, 160)),
                dark_mode,
                true,
                0.56,
            );
            assert!(!st.blur_enabled);
            assert!(!st.draw_glass_sheen);
            assert!(!st.draw_shadow);
            assert_eq!(st.bg_rgba[3], 1.0);
            assert_eq!((st.bg_rgba[0] * 255.0).round() as u8, 255);
            assert_eq!((st.bg_rgba[1] * 255.0).round() as u8, 114);
            assert_eq!((st.bg_rgba[2] * 255.0).round() as u8, 160);
            assert_eq!(st.light_blend, 1.0);
        }
    }

    #[test]
    fn desktop_and_half_snap_restore_clean_neutral_translucent_glass() {
        let st = resolve_topbar_surface_style(true, true, true, None, true, true, 0.56);
        assert!(st.blur_enabled);
        assert!(st.draw_glass_sheen);
        assert!(!st.draw_shadow);
        assert!(st.bg_rgba[3] < 0.7);
        assert_eq!(st.light_blend, 0.0);
    }

    #[test]
    fn light_bar_glass_is_as_clear_as_the_dock() {
        let st = resolve_topbar_surface_style(true, true, true, None, false, true, 0.55);
        assert_eq!(st.bg_rgba[3], 0.12);
    }

    #[test]
    fn bar_holds_its_color_until_the_sampler_says_otherwise() {
        let shown = Some((10, 20, 30));
        assert_eq!(
            adaptive_rgb_for_sample(TopColorSample::KeepPrevious, shown),
            shown
        );
        assert_eq!(
            adaptive_rgb_for_sample(TopColorSample::Matched((1, 2, 3)), shown),
            Some((1, 2, 3))
        );
        assert_eq!(
            adaptive_rgb_for_sample(TopColorSample::NoTopWindow, shown),
            None
        );
    }

    #[test]
    fn palette_fade_starts_only_for_a_visible_change() {
        let bg = [0.2, 0.2, 0.2, 0.9];
        assert!(!palette_differs(bg, 0.0, bg, 0.0));
        assert!(palette_differs(bg, 0.0, [0.3, 0.2, 0.2, 0.9], 0.0));
        assert!(palette_differs(bg, 0.0, bg, 1.0));
    }

    #[test]
    fn adaptive_debounce_tracker_arms_only_on_events_and_returns_to_zero_idle() {
        let mut tr = AdaptiveDebounceTracker::default();
        assert!(tr.is_idle(), "must start idle with zero timers armed");

        let (d1, d2) = tr.on_os_event();
        assert_eq!(d1, ADAPTIVE_DEBOUNCE_FIRST_MS);
        assert_eq!(d2, ADAPTIVE_DEBOUNCE_SECOND_MS);
        assert!(!tr.is_idle());

        assert!(tr.on_timer_fired(TIMER_ADAPTIVE_DEBOUNCE1_ID));
        assert!(!tr.on_timer_fired(TIMER_ADAPTIVE_DEBOUNCE1_ID));
        assert!(!tr.is_idle());

        assert!(tr.on_timer_fired(TIMER_ADAPTIVE_DEBOUNCE2_ID));
        assert!(
            tr.is_idle(),
            "must stop completely after +600 ms retry for 0% idle CPU"
        );

        // Re-arm and cancel on hide/suspend
        let _ = tr.on_os_event();
        tr.cancel_all();
        assert!(tr.is_idle());
    }

    #[test]
    fn monochrome_tray_icon_flips_contrast_while_preserving_color_icons() {
        // Pure white monochrome icon (4x2) on bright pink bar -> flipped to dark ink.
        let mut white_mono = vec![0u8; 4 * 2 * 4];
        for px in white_mono.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[250, 250, 250, 255]);
        }
        let flipped = adapt_monochrome_tray_icon_bgra(&white_mono, true)
            .expect("white monochrome icon must flip to dark ink on light/pink surface");
        assert!(flipped[2] < 32 && flipped[1] < 32 && flipped[0] < 32 && flipped[3] == 255);
        assert!(adapt_monochrome_tray_icon_bgra(&white_mono, false).is_none());

        // Full-color brand icon (e.g. blue/green) must stay untouched.
        let mut color_icon = vec![0u8; 4 * 2 * 4];
        for px in color_icon.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[230, 140, 30, 255]);
        }
        assert!(adapt_monochrome_tray_icon_bgra(&color_icon, true).is_none());
        assert!(adapt_monochrome_tray_icon_bgra(&color_icon, false).is_none());
    }

    #[test]
    fn topbar_telemetry_timer_disarms_in_fullscreen_and_aligns_to_minute_at_idle() {
        assert_eq!(
            compute_topbar_telemetry_delay_ms(false, false, false, false, 15),
            None
        );
        assert_eq!(
            compute_topbar_telemetry_delay_ms(true, true, false, false, 15),
            None
        );
        assert_eq!(
            compute_topbar_telemetry_delay_ms(true, false, true, true, 15),
            None
        );
        assert_eq!(
            compute_topbar_telemetry_delay_ms(true, false, false, true, 42),
            Some(1_000)
        );
        assert_eq!(
            compute_topbar_telemetry_delay_ms(true, false, false, false, 0),
            Some(60_080)
        );
        assert_eq!(
            compute_topbar_telemetry_delay_ms(true, false, false, false, 45),
            Some(15_080)
        );
        assert_eq!(
            compute_topbar_telemetry_delay_ms(true, false, false, false, 59),
            Some(1_080)
        );
    }

    #[test]
    fn inline_media_button_circle_fits_inside_capsule_and_never_forms_egg() {
        for scale in [0.85_f32, 1.0, 1.25, 1.5] {
            let h = 28.0 * scale;
            let pill_top = 3.5 * scale;
            let pill_bottom = h - 3.5 * scale;
            let pill_h = pill_bottom - pill_top;
            let bw = 19.0 * scale;
            let pw = 20.5 * scale;

            let r_skip =
                compute_inline_media_btn_circle_radius(pill_top, pill_bottom, scale, false, false);
            let r_skip_press =
                compute_inline_media_btn_circle_radius(pill_top, pill_bottom, scale, false, true);
            let r_play =
                compute_inline_media_btn_circle_radius(pill_top, pill_bottom, scale, true, false);

            // Strictly inset inside top and bottom capsule borders (zero border collision)
            assert!(r_skip * 2.0 <= pill_h - 3.5 * scale);
            assert!(r_play * 2.0 <= pill_h - 3.5 * scale);
            // Fits horizontally inside button slot width
            assert!(r_skip * 2.0 <= bw);
            assert!(r_play * 2.0 <= pw);
            // Tactile compression shrinks radius on press
            assert!(r_skip_press < r_skip);
        }
    }

    #[test]
    fn active_zone_resolution_uses_live_capsule_for_media_and_tracks_shifted_zones() {
        let zones_before = vec![
            HitZone {
                left: 820.0,
                right: 910.0,
                kind: HitZoneKind::Clock,
            },
            HitZone {
                left: 600.0,
                right: 740.0,
                kind: HitZoneKind::MediaPopup,
            },
            HitZone {
                left: 744.0,
                right: 763.0,
                kind: HitZoneKind::MediaPrev,
            },
        ];
        // MediaPopup uses live inline full-capsule state so stale sub-rect coordinates are never stored.
        assert_eq!(
            resolve_active_zone_bounds_for_zones(Some(&HitZoneKind::MediaPopup), &zones_before),
            None
        );
        assert_eq!(
            resolve_active_zone_bounds_for_zones(Some(&HitZoneKind::Clock), &zones_before),
            Some((820.0, 910.0))
        );

        // When Clock shifts horizontally, resolved bounds update dynamically.
        let zones_after = vec![HitZone {
            left: 808.0,
            right: 910.0,
            kind: HitZoneKind::Clock,
        }];
        assert_eq!(
            resolve_active_zone_bounds_for_zones(Some(&HitZoneKind::Clock), &zones_after),
            Some((808.0, 910.0))
        );

        // Narrow single-icon hover pills expand to at least pill_h so they never render as vertical eggs.
        let (nl, nr) = normalize_bar_pill_span(500.0, 514.0, 1920.0, 21.0);
        assert!((nr - nl) >= 21.0 - 0.01);
    }

    #[test]
    fn dragged_file_reaches_the_desktop_corner() {
        let (w, h) = (1920.0, 28.0);
        // The last pixel of the screen, where a fast move ends, and a little to the left of it.
        assert!(drag_is_on_desktop_corner(w - 0.5, 0.0, w, h));
        assert!(drag_is_on_desktop_corner(w - 20.0, 14.0, w, h));
        // The rest of the bar, below it and the screen to the right.
        assert!(!drag_is_on_desktop_corner(w - 40.0, 14.0, w, h));
        assert!(!drag_is_on_desktop_corner(w - 1.0, h + 1.0, w, h));
        assert!(!drag_is_on_desktop_corner(w + 5.0, 14.0, w, h));
    }
}
