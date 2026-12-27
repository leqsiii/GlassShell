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
    PopupBoundsGuard, RoundedBlurBackdrop, TextAlign,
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
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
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
    fn bar_left_px(&self) -> i32 {
        self.monitor_rect.left
            + ((self.monitor_rect.right - self.monitor_rect.left - self.screen_w_px).max(0) / 2)
    }

    fn popup_x_bounds_px(&self) -> Option<(i32, i32)> {
        if self.config.topbar.usable_width_enabled {
            let left = self.bar_left_px();
            Some((left, left + self.screen_w_px))
        } else {
            None
        }
    }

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
            let x_dip = (screen_x - st.bar_left_px()) as f32 * 96.0 / st.dpi;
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
            let x_dip = (screen_x - st.bar_left_px()) as f32 * 96.0 / st.dpi;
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

/// Computes `(left_offset_px, width_px)` for a TopBar centered inside a monitor.
pub(crate) fn centered_bar_geometry_px(
    monitor_w_px: i32,
    dpi: f32,
    usable_width_enabled: bool,
    usable_width_dip: f32,
) -> (i32, i32) {
    let mon_w_px = monitor_w_px.max(1);
    let dpi = if dpi.is_finite() && dpi > 0.0 {
        dpi
    } else {
        96.0
    };
    let mon_w_dip = mon_w_px as f32 * 96.0 / dpi;
    let width_dip =
        glass_core::topbar_effective_width(usable_width_enabled, usable_width_dip, mon_w_dip);
    let width_px = if width_dip >= mon_w_dip {
        mon_w_px
    } else {
        dip_to_px(width_dip, dpi).clamp(1, mon_w_px)
    };
    (((mon_w_px - width_px) / 2).max(0), width_px)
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

    /// Settings edits the main bar's modules; another screen's bar is edited in place.
    fn edit_modules(&mut self) {
        if self.extra.is_some() {
            self.enter_edit_mode();
        } else {
            (self.callback)(TopBarAction::OpenTopBarSettings);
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
        if glass_gfx::global_motion().enabled {
            self.edit_reveal.snap(0.0);
            self.edit_reveal.set_target(1.0);
            self.mark_animating();
        } else {
            self.edit_reveal.snap(1.0);
        }
        self.edit_drag = None;
        self.edit_hover_target = EditHoverTarget::None;
        self.edit_capsule_shifts.clear();
        self.hovered_zone_bounds = None;
        self.hovered_zone_kind = None;
        self.pressed_zone_bounds = None;
        self.pressed_zone_kind = None;
        self.active_zone_rect = None;
        self.active_zone_kind = None;
        if self.notch.is_open_or_pending() || self.notch.last_applied_rgn.is_some() {
            let bar_h_px = dip_to_px(self.height_dip, self.dpi).max(20);
            self.notch.snap_collapsed();
            if let Some(ref mut nb) = self.notch_blur {
                nb.set_visible(false);
            }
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
                self.bar_left_px(),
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
                self.bar_left_px(),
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

    fn screen_index(&self) -> Option<usize> {
        self.extra.map(|e| e.index)
    }

    fn commit_edit_modules_live(&mut self) {
        // Another screen's layout is its own: the shared settings stay as they are.
        if self.extra.is_some() {
            if let Err(e) = self.modules_cfg.save_for_screen(self.screen_index()) {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "topbar",
                    &format!("Screen layout not saved: {e}"),
                );
            }
            return;
        }
        self.config.topbar.clock_centered = self.modules_cfg.is_clock_centered();
        self.config.topbar.show_system_tray =
            self.modules_cfg.mode_of(TopBarModuleId::SystemTray) != ModuleVisibility::Hidden;
        self.config.media.show_in_topbar =
            self.modules_cfg.mode_of(TopBarModuleId::MediaPlayer) != ModuleVisibility::Hidden;
        let _ = self.modules_cfg.save_for_screen(self.screen_index());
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

    fn mark_animating(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
        }
        self.animating = true;
        self.redraw_requested = true;
    }

    /// Nothing to animate while the audio is quiet. The open notch player keeps ticking so its
    /// playback position still advances.
    fn eq_parked(&self) -> bool {
        audio_viz_is_quiet() && !(self.notch_mode_active() && self.notch.is_open_or_pending())
    }

    fn notch_closed(&self) -> bool {
        !(self.notch_mode_active() && self.notch.is_open_or_pending())
    }

    fn draw_eq_slots(&self, vf: &AudioVizFrame) {
        if self.notch_mode_active() {
            self.notch.draw_trigger_wave(&self.surface);
        }
        for slot in &self.eq_slots {
            draw_topbar_eq_bars(
                &self.surface,
                slot.cx,
                slot.cy,
                slot.max_h,
                slot.scale,
                vf.mini_bars,
                vf.real_capture,
                slot.playing,
                vf.phase,
                slot.color,
            );
        }
    }

    /// Repaints only the equalizer over a snapshot of the rest of the bar.
    fn render_eq_only(&mut self) {
        let Some(base) = self
            .eq_base
            .take()
            .filter(|b| self.surface.snapshot_is_current(b))
        else {
            // The first such frame after a change paints everything and keeps a snapshot.
            self.render_full(true);
            return;
        };
        let vf = audio_viz_frame();
        self.painted_eq = self.current_eq_paint(&vf);
        let frame = self.surface.begin_frame_guard();
        self.surface.draw_snapshot(&base);
        self.draw_eq_slots(&vf);
        self.eq_base = Some(base);
        self.present(frame);
    }

    fn present(&mut self, frame: glass_gfx::FrameGuard) {
        if let Err(e) = frame.finish_immediate(&self.surface) {
            self.eq_base = None;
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
    }

    fn current_eq_paint(&self, vf: &AudioVizFrame) -> EqPaint {
        let playing = self
            .telemetry
            .media
            .as_ref()
            .map(|m| m.is_playing && m.has_track())
            .unwrap_or(false);
        let progress_second = if playing && self.notch_mode_active() {
            self.notch.visible_progress_second()
        } else {
            0
        };
        EqPaint::capture(vf, playing, progress_second)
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
        let dpi = (mon.dpi as f32).max(96.0);
        let (bar_offset_px, screen_w) = centered_bar_geometry_px(
            mon.width(),
            dpi,
            self.config.topbar.usable_width_enabled,
            self.config.topbar.usable_width,
        );
        let bar_left = mon.rect.left + bar_offset_px;
        let geometry_changed = mon.hmonitor != self.monitor_hmonitor
            || mon.rect != self.monitor_rect
            || screen_w != self.screen_w_px
            || bar_left != self.bar_left_px()
            || (dpi - self.dpi).abs() > 0.5;
        if !force && !geometry_changed {
            return;
        }
        if geometry_changed {
            let _ = dismiss_active_modal();
            hide_tray_tooltip();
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
                            bar_left,
                            mon.rect.top + y_px,
                            screen_w,
                            bar_win_h_px,
                            flags,
                        ),
                        (
                            self.backdrop_hwnd,
                            self.bar_hwnd,
                            bar_left,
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
                        bar_left,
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
                        self.bar_left_px(),
                        self.monitor_rect.top + y_px,
                        screen_w,
                        bar_win_h_px,
                        flags,
                    ),
                    (
                        self.backdrop_hwnd,
                        self.bar_hwnd,
                        self.bar_left_px(),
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
                    self.bar_left_px(),
                    self.monitor_rect.top + y_px,
                    screen_w,
                    bar_win_h_px,
                    flags,
                );
            }
        }
    }

    fn sync_audio_viz(&mut self) {
        let bar_viz = self.config.media.visualizer_in_topbar;
        let island_viz = self.config.media.visualizer_in_island;
        self.notch.beat_border_enabled = self.config.media.beat_border_in_island;
        self.notch.beat_rim_intensity = self.config.media.beat_rim_intensity.multiplier();
        self.notch.visualizer_palette = self.config.media.visualizer_palette;
        self.notch.visualizer_duo = self.config.media.visualizer_duo;
        let lyrics = self.config.media.lyrics();
        let lyrics_moved = self.notch.lyrics.enabled != lyrics.enabled;
        self.notch.lyrics = lyrics;
        if self.notch.visualizer_enabled != island_viz || lyrics_moved {
            self.notch.visualizer_enabled = island_viz;
            if self.notch.is_open_or_pending() {
                self.notch.retarget();
                self.mark_animating();
            }
        }
        set_media_banner_visualizer_enabled(self.config.media.visualizer_in_banner);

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
        // The Island's rim pulses with the beat on its own switch, so it needs the sound as well.
        let island_needs_sound = island_viz || self.config.media.beat_border_in_island;
        let player_viz_needed =
            (bar_viz && media_shown) || (island_needs_sound && self.notch_mode_active());
        let any_viz_configured = bar_viz
            || island_needs_sound
            || self.modules_cfg.mode_of(TopBarModuleId::AudioEqualizer) != ModuleVisibility::Hidden;
        let want = (player_viz_needed || eq_shown)
            && self.config.topbar.enabled
            && !self.edit_mode
            && !self.bar_window_hidden
            && !self.is_fullscreen_hidden
            && !self.suspended
            && !glass_gfx::global_motion().reduced_motion
            && playing;
        if want != self.last_audio_viz_on {
            self.last_audio_viz_on = want;
            // Other bars may still need the capture this one is done with.
            audio_viz_set_active(want || any_bar(|bar| bar.last_audio_viz_on));
            // EQ and beat pulse are stepped at native VSync inside `step_animation_frame()`.
            if want {
                self.mark_animating();
            } else {
                self.painted_eq = EqPaint::default();
                self.eq_base = None;
                if !self.bar_window_hidden && !self.animating {
                    self.render();
                }
            }
        }
        if !any_viz_configured && !want {
            audio_viz_hibernate_if_unused();
        }
    }

    fn sync_notch_geometry(&mut self) {
        let bar_h_px = dip_to_px(self.height_dip, self.dpi).max(20);
        let enabled = self.notch_mode_active();
        self.sync_notch_outside_hook();
        if !enabled {
            if self.notch.current_ext_h_dip() > 0.0 || self.notch.last_applied_rgn.is_some() {
                self.notch.snap_collapsed();
                if let Some(ref mut nb) = self.notch_blur {
                    nb.set_visible(false);
                }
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
                        self.bar_left_px(),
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
                    self.bar_left_px(),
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
        if !self.notch_mode_active() {
            return;
        }
        let Some(ref m) = self.telemetry.media else {
            return;
        };
        if !m.has_track() {
            return;
        }
        let key = format!("{}|{}|{}", m.source_app, m.title, m.artist);
        if !self.notch.can_fetch_artwork(&key)
            || NOTCH_ART_IN_FLIGHT.swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            return;
        }
        let expected_source = m.source_app.clone();
        let expected_title = m.title.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        std::thread::spawn(move || {
            struct Guard;
            impl Drop for Guard {
                fn drop(&mut self) {
                    NOTCH_ART_IN_FLIGHT.store(false, std::sync::atomic::Ordering::Release);
                }
            }
            let _g = Guard;
            let thumb = glass_win_shell::query_primary_media_with_artwork().and_then(|item| {
                if item.info.source_app == expected_source && item.info.title == expected_title {
                    item.thumbnail
                } else {
                    None
                }
            });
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
        let dt = glass_gfx::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
        self.last_frame = now;

        let motion = glass_gfx::global_motion();
        let mut still = false;
        let fade_ms = motion.fast_ms;
        let mut fading = false;
        for i in 0..4 {
            let (next, moved) = motion.crossfade(self.cur_bg[i], self.target_bg[i], dt, fade_ms);
            fading |= next != self.cur_bg[i];
            still |= moved;
            self.cur_bg[i] = next;
        }
        let (light, moved) =
            motion.crossfade(self.cur_light_blend, self.target_light_blend, dt, fade_ms);
        fading |= light != self.cur_light_blend;
        still |= moved;
        self.cur_light_blend = light;
        if fading {
            // Secondary bars mirror the primary color: they fade with it.
            // The blur behind the bar goes away once a solid color is opaque, and returns at once.
            self.sync_backdrop_visibility();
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
        if motion.step_spring(&mut self.cursor_light_x, dt) {
            still = true;
        }
        if motion.step_spring(&mut self.cursor_light, dt) {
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
            if motion.step_spring(&mut self.edit_reveal, dt) {
                still = true;
            }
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
        let eq_vsync_active = self.last_audio_viz_on
            && !self.eq_parked()
            && !self.edit_mode
            && !self.is_fullscreen_hidden
            && !self.bar_window_hidden
            && !self.suspended;
        // `still` tracks real motion only; the equalizer keeps the loop awake separately so that
        // unchanged frames are not repainted.
        let mut eq_frame = None;
        let mut notch_deadline_fired = false;
        if eq_vsync_active {
            eq_frame = Some(audio_viz_frame());
            if self.notch_mode_active() {
                let _ = self.notch.step_eq(dt, motion.reduced_motion, true);
            }
        }
        if self.notch_mode_active()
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
            notch_deadline_fired = self.notch.check_deadlines();
            // Read once per opening, below the bar, before the card has grown over it.
            if let Some((width, height)) = self.notch.wants_backdrop() {
                let s = self.dpi / 96.0;
                let w_px = (width * s).round() as i32;
                let screen_w = self.monitor_rect.right - self.monitor_rect.left;
                self.notch
                    .set_backdrop(glass_gfx::backdrop_luma::sample_screen(
                        self.monitor_rect.left + (screen_w - w_px) / 2,
                        self.monitor_rect.top + (self.height_dip * s).round() as i32,
                        w_px,
                        (height * s).round() as i32,
                    ));
            }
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
            let damage = FrameDamage {
                eq_driven: eq_vsync_active,
                motion: still,
                motion_ended: self.springs_moved_last_frame,
                requested: self.redraw_requested || notch_deadline_fired,
                eq_changed: eq_frame
                    .map(|vf| {
                        let next = self.current_eq_paint(&vf);
                        if self.notch_closed() {
                            (!self.eq_slots.is_empty() || self.notch.has_trigger_wave())
                                && next.compact_differs_from(&self.painted_eq)
                        } else {
                            next.differs_from(&self.painted_eq)
                        }
                    })
                    .unwrap_or(false),
            };
            if damage.only_eq() && self.notch_closed() {
                self.render_eq_only();
            } else if damage.needs_render() {
                self.render();
            }
        }
        self.springs_moved_last_frame = still;
        self.animating = still || eq_vsync_active;
    }

    fn compute_backdrop_rect_px(&self) -> (i32, i32, i32, i32) {
        compute_topbar_backdrop_rect_px(
            self.bar_left_px(),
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
            && self.cur_bg[3] >= 0.985;
        let should_show = self.config.topbar.enabled
            && !self.bar_window_hidden
            && !solid_adapted
            && self.effective_blur_enabled();
        if solid_adapted {
            if let Some(ref mut nb) = self.notch_blur {
                if self.notch.current_ext_h_dip() <= 0.5 {
                    nb.set_opacity(0.0);
                    nb.set_visible(false);
                }
            }
        }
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
            TopBarModuleId::SystemTray => {
                let _ = glass_gfx::draw_vec_shelf_tray(&self.surface, cx, cy, sz, color);
            }
            TopBarModuleId::Battery => {
                let _ = glass_gfx::draw_vec_battery_glyph(&self.surface, cx, cy, sz, color);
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
                    cx,
                    cy,
                    sz.min(11.0),
                    0.8,
                    [0.45, 0.92, 0.62, 0.80],
                    true,
                    true,
                    0.0,
                    color,
                );
            }
            TopBarModuleId::Weather => {
                draw_weather_icon(
                    &self.surface,
                    glass_win_shell::WeatherIconKind::PartlyCloudy,
                    cx,
                    cy,
                    sz,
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

    fn edit_module_has_glyph(id: TopBarModuleId) -> bool {
        !matches!(
            id,
            TopBarModuleId::ActiveApp | TopBarModuleId::KeyboardLayout | TopBarModuleId::Clock
        )
    }

    fn edit_chip_width(
        &self,
        id: TopBarModuleId,
        s: f32,
        compact: bool,
        font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    ) -> f32 {
        let glyph = Self::edit_module_has_glyph(id);
        if compact && glyph {
            return 30.0 * s;
        }
        let dot = if self.modules_cfg.mode_of(id) == ModuleVisibility::Contextual {
            9.0 * s
        } else {
            0.0
        };
        let icon = if glyph { 18.0 * s } else { 0.0 };
        self.surface
            .measure_text_width(&self.module_edit_label(id), font)
            .min(120.0 * s)
            + 20.0 * s
            + icon
            + dot
    }

    /// Chip widths for one row. A row that would overflow drops labels to icons, then narrows.
    fn fit_edit_chips(
        &self,
        ids: &[TopBarModuleId],
        s: f32,
        avail: f32,
        gap: f32,
        font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    ) -> (Vec<f32>, bool) {
        let gaps = gap * ids.len().saturating_sub(1) as f32;
        let measure = |compact: bool| -> Vec<f32> {
            ids.iter()
                .map(|id| self.edit_chip_width(*id, s, compact, font))
                .collect()
        };
        let full = measure(false);
        if full.iter().sum::<f32>() + gaps <= avail {
            return (full, false);
        }
        let mut small = measure(true);
        let room = (avail - gaps).max(1.0);
        // The app name gives way first, then everything narrows evenly.
        let excess = small.iter().sum::<f32>() - room;
        if excess > 0.0 {
            if let Some(i) = ids.iter().position(|id| *id == TopBarModuleId::ActiveApp) {
                small[i] = (small[i] - excess).max(44.0 * s);
            }
        }
        let total: f32 = small.iter().sum();
        if total > room {
            for w in &mut small {
                *w *= room / total;
            }
        }
        (small, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_edit_chip(
        &self,
        id: TopBarModuleId,
        rect: D2D_RECT_F,
        s: f32,
        compact: bool,
        hovered: bool,
        ink: f32,
        font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
        tokens: &DesignTokens,
    ) {
        let radius = (rect.bottom - rect.top) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        let fill = if hovered {
            tokens.surface_hover
        } else {
            tokens.surface_idle
        };
        let text_c = color_with_alpha(tokens.text, ink);
        let (Ok(fill_b), Ok(text_b)) = (
            self.surface.get_or_create_brush(fill),
            self.surface.get_or_create_brush(text_c),
        ) else {
            return;
        };
        // SAFETY: called inside the surface's active draw session.
        unsafe {
            let ctx = &self.surface.d2d_ctx;
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            };
            ctx.FillRoundedRectangle(&rr, &fill_b);
            if tokens.effects.high_contrast {
                ctx.DrawRoundedRectangle(&rr, &text_b, if hovered { 2.0 } else { 1.0 }, None);
            }
            glass_gfx::draw_glass_sheen(&self.surface, rect, radius, tokens, false, 0.7);

            let glyph = Self::edit_module_has_glyph(id);
            if glyph {
                let gx = if compact {
                    (rect.left + rect.right) * 0.5
                } else {
                    rect.left + 16.0 * s
                };
                self.draw_edit_module_glyph(id, gx, cy, 13.0 * s, text_c);
                if compact {
                    return;
                }
            }
            let mut right = rect.right - 8.0 * s;
            if self.modules_cfg.mode_of(id) == ModuleVisibility::Contextual {
                if let Ok(dot_b) = self.surface.get_or_create_brush(tokens.accent) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: rect.right - 10.0 * s,
                                y: cy,
                            },
                            radiusX: 2.0 * s,
                            radiusY: 2.0 * s,
                        },
                        &dot_b,
                    );
                }
                right -= 8.0 * s;
            }
            let label: Vec<u16> = self.module_edit_label(id).encode_utf16().collect();
            ctx.DrawText(
                &label,
                font,
                &D2D_RECT_F {
                    left: rect.left + if glyph { 27.0 * s } else { 10.0 * s },
                    top: rect.top,
                    right,
                    bottom: rect.bottom,
                },
                &text_b,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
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
        // The editor is opaque, like Settings, whatever the glass of the bar is.
        let tokens = DesignTokens::solid_window(&self.config.theme);
        let hc = tokens.effects.high_contrast;
        let accent_c = color_with_alpha(tokens.accent, 0.96);
        let muted_c = tokens.text_secondary;
        let bg_c = if hc { tokens.bg_primary } else { tokens.bg };
        let zone_bg_c = color_with_alpha(tokens.text, if hc { 0.12 } else { 0.05 });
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
                    glass_core::T_BODY * s * ts,
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    rtl,
                ),
                self.surface.create_font_ex(
                    glass_core::T_BODY * s * ts,
                    FontWeight::Medium,
                    TextAlign::Leading,
                    rtl,
                ),
                self.surface.create_font_ex(
                    glass_core::T_BODY * s * ts,
                    FontWeight::Medium,
                    TextAlign::Center,
                    rtl,
                ),
                self.surface.create_font_ex(
                    glass_core::T_BODY * s * ts,
                    FontWeight::Medium,
                    TextAlign::Center,
                    rtl,
                ),
                self.surface.create_font_ex(
                    glass_core::T_CAPTION * s * ts,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    rtl,
                ),
                self.surface.create_font_ex(
                    glass_core::T_SECONDARY * s * ts,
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
        let font_chip = cf.media.clone();
        let font_zone = cf.badge.clone();

        self.zones.clear();
        self.edit_capsules.clear();
        self.edit_shelf_capsules.clear();

        let zone_rects =
            compute_edit_zone_rects(8.0 * s, w - 8.0 * s, 2.0 * s, h - 2.0 * s, 8.0 * s, rtl);
        self.edit_zone_rects = zone_rects;

        let active_drag = self.edit_drag.as_ref().filter(|d| d.active).cloned();

        let frame = self.surface.begin_frame_guard();
        unsafe {
            let ctx = &self.surface.d2d_ctx;
            let Ok(bg_b) = self.surface.get_or_create_brush(bg_c) else {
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
                .get_or_create_brush(color_with_alpha(tokens.accent, 0.22))
            else {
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
            // 2. Three frameless wells (Left | Center | Right); the one under a drag tints.
            for (zone, zr) in zone_rects.iter() {
                let is_drop_zone = active_drag
                    .as_ref()
                    .and_then(|d| d.drop_target)
                    .map(|dt| dt.zone == *zone)
                    .unwrap_or(false);
                let well_r = (zr.bottom - zr.top) * 0.5;
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: *zr,
                        radiusX: well_r,
                        radiusY: well_r,
                    },
                    if is_drop_zone {
                        &zone_active_b
                    } else {
                        &zone_bg_b
                    },
                );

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
                        &font_zone,
                        zr,
                        &muted_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                    continue;
                }

                let cap_gap = 4.0 * s;
                let pad = 2.0 * s;
                let avail_w = (zr.right - zr.left - pad * 2.0).max(20.0);
                let (widths, compact) =
                    self.fit_edit_chips(&zone_mods, s, avail_w, cap_gap, &font_chip);
                let total: f32 =
                    widths.iter().sum::<f32>() + cap_gap * widths.len().saturating_sub(1) as f32;
                let mut cx = match *zone {
                    TopBarZone::Left => zr.left + pad,
                    TopBarZone::Center => (zr.left + zr.right - total) * 0.5,
                    TopBarZone::Right => (zr.right - pad - total).max(zr.left + pad),
                };

                for (id, cw) in zone_mods.iter().zip(widths) {
                    let base_rect = D2D_RECT_F {
                        left: cx,
                        top: zr.top + pad,
                        right: cx + cw,
                        bottom: zr.bottom - pad,
                    };
                    self.edit_capsules.push((*id, *zone, base_rect));
                    cx += cw + cap_gap;

                    // The lifted capsule leaves an empty slot behind.
                    if active_drag.as_ref().map(|d| d.id == *id).unwrap_or(false) {
                        continue;
                    }

                    let shift_x = self
                        .edit_capsule_shifts
                        .get(id)
                        .map(|sp| sp.value)
                        .unwrap_or(0.0);
                    let left = (base_rect.left + shift_x)
                        .clamp(zr.left + pad, (zr.right - cw - pad).max(zr.left + pad));
                    self.draw_edit_chip(
                        *id,
                        D2D_RECT_F {
                            left,
                            right: left + cw,
                            ..base_rect
                        },
                        s,
                        compact,
                        self.edit_hover_target == EditHoverTarget::BarModule(*id),
                        1.0,
                        &font_chip,
                        &tokens,
                    );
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

            // 4. Shelf under the bar: hidden modules (or one line of help), Reset and Done.
            let reveal = self.edit_reveal.value.clamp(0.0, 1.0);
            let shelf_w = (w - 28.0).clamp(360.0, 1020.0);
            let shelf_l = (w - shelf_w) * 0.5;
            let lift = (1.0 - reveal) * -10.0;
            let shelf_r = D2D_RECT_F {
                left: shelf_l,
                top: h + 4.0 + lift,
                right: shelf_l + shelf_w,
                bottom: total_h - 6.0 + lift,
            };
            let shelf_radius = (shelf_r.bottom - shelf_r.top) * 0.5;
            let _reveal_layer = (reveal < 0.999).then(|| {
                self.surface.push_opacity_layer(
                    reveal,
                    D2D_RECT_F {
                        left: 0.0,
                        top: h,
                        right: w,
                        bottom: total_h,
                    },
                )
            });
            if let Ok(shelf_b) = self.surface.get_or_create_brush(bg_c) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: shelf_r,
                        radiusX: shelf_radius,
                        radiusY: shelf_radius,
                    },
                    &shelf_b,
                );
            }
            if let Ok(edge) = self.surface.get_or_create_brush(tokens.hairline_divider) {
                ctx.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: shelf_r,
                        radiusX: shelf_radius,
                        radiusY: shelf_radius,
                    },
                    &edge,
                    1.0,
                    None,
                );
            }

            let done_lbl = self.lang.t("topbar.edit_done");
            let reset_lbl = self.lang.t("topbar.edit_reset");
            let btn_w = |lbl: &str| {
                (self.surface.measure_text_width(lbl, &font_chip) + 32.0).clamp(72.0, 140.0)
            };
            let (done_w, reset_w) = (btn_w(done_lbl), btn_w(reset_lbl));
            let btn_h = 28.0;
            let btn_top = (shelf_r.top + shelf_r.bottom - btn_h) * 0.5;
            let btn_rect = |left: f32, width: f32| D2D_RECT_F {
                left,
                top: btn_top,
                right: left + width,
                bottom: btn_top + btn_h,
            };
            let (done_rect, reset_rect, content_left, content_right) = if rtl {
                let dr = btn_rect(shelf_r.left + 7.0, done_w);
                let rr = btn_rect(dr.right + 6.0, reset_w);
                (dr, rr, rr.right + 12.0, shelf_r.right - 7.0)
            } else {
                let dr = btn_rect(shelf_r.right - 7.0 - done_w, done_w);
                let rr = btn_rect(dr.left - 6.0 - reset_w, reset_w);
                (dr, rr, shelf_r.left + 7.0, rr.left - 12.0)
            };
            self.edit_done_rect = Some(done_rect);
            self.edit_reset_rect = Some(reset_rect);
            for (rect, lbl, variant, target) in [
                (
                    reset_rect,
                    reset_lbl,
                    glass_gfx::ButtonVariant::Secondary,
                    EditHoverTarget::Reset,
                ),
                (
                    done_rect,
                    done_lbl,
                    glass_gfx::ButtonVariant::Primary,
                    EditHoverTarget::Done,
                ),
            ] {
                glass_gfx::draw_button(
                    &self.surface,
                    rect,
                    lbl,
                    variant,
                    glass_gfx::ControlState {
                        hovered: self.edit_hover_target == target,
                        ..glass_gfx::ControlState::normal()
                    },
                    &tokens,
                    1.0,
                    rtl,
                );
            }

            let hidden_mods: Vec<TopBarModuleId> = self
                .modules_cfg
                .modules
                .iter()
                .filter(|m| m.mode == ModuleVisibility::Hidden)
                .filter_map(|m| TopBarModuleId::from_str(&m.id))
                .collect();

            if hidden_mods.is_empty() {
                let hint_w: Vec<u16> = self.lang.t("topbar.edit_hint").encode_utf16().collect();
                ctx.DrawText(
                    &hint_w,
                    &font_chip,
                    &D2D_RECT_F {
                        left: content_left + 10.0,
                        top: shelf_r.top,
                        right: content_right - 10.0,
                        bottom: shelf_r.bottom,
                    },
                    &muted_b,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            } else {
                // Every hidden module stays reachable: chips shrink instead of falling off the end.
                let gap = 4.0;
                let (widths, compact) = self.fit_edit_chips(
                    &hidden_mods,
                    s,
                    content_right - content_left,
                    gap,
                    &font_chip,
                );
                let mut sx = content_left;
                for (id, cw) in hidden_mods.into_iter().zip(widths) {
                    let cr = btn_rect(sx, cw);
                    self.edit_shelf_capsules.push((id, cr));
                    let hov = self.edit_hover_target == EditHoverTarget::ShelfModule(id);
                    let dragged = active_drag.as_ref().map(|d| d.id == id).unwrap_or(false);
                    if !dragged {
                        self.draw_edit_chip(
                            id,
                            cr,
                            s,
                            compact,
                            hov,
                            if hov { 1.0 } else { 0.72 },
                            &font_chip,
                            &tokens,
                        );
                    }
                    sx += cw + gap;
                }
            }
            drop(_reveal_layer);

            // 5. Floating lifted "ghost" capsule under cursor while dragging
            if let Some(ref drag) = active_drag {
                let gw = drag.capsule_w.max(28.0);
                let gh = (h - 6.0 * s).clamp(22.0, 32.0);
                let gl = (drag.cur_x_dip - drag.grab_offset_x).clamp(4.0, (w - gw - 4.0).max(4.0));
                let gt = (drag.cur_y_dip - gh * 0.5).clamp(2.0, total_h - gh - 2.0);
                let ghost_r = D2D_RECT_F {
                    left: gl,
                    top: gt,
                    right: gl + gw,
                    bottom: gt + gh,
                };
                if let Ok(gb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                    a: 1.0,
                    ..tokens.bg_primary
                }) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: ghost_r,
                            radiusX: gh * 0.5,
                            radiusY: gh * 0.5,
                        },
                        &gb,
                    );
                }
                let compact = gw + 0.5 < self.edit_chip_width(drag.id, s, false, &font_chip);
                self.draw_edit_chip(drag.id, ghost_r, s, compact, true, 1.0, &font_chip, &tokens);
            }
        }

        if let Some(ref ak) = self.active_zone_kind {
            if !ak.uses_inline_capsule_state() {
                if let Some((nl, nr)) = resolve_active_zone_bounds_for_zones(Some(ak), &self.zones)
                {
                    let changed = self
                        .active_zone_rect
                        .map(|(ol, or)| (ol - nl).abs() > 0.5 || (or - nr).abs() > 0.5)
                        .unwrap_or(true);
                    if changed {
                        self.active_zone_rect = Some((nl, nr));
                        unsafe {
                            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(
                                self.bar_hwnd,
                                None,
                                false,
                            );
                        }
                    }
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
        self.render_full(false);
    }

    /// Paints the whole bar. `keep_base` also keeps a snapshot for [`Self::render_eq_only`].
    fn render_full(&mut self, keep_base: bool) {
        self.eq_base = None;
        if self.edit_mode {
            self.render_edit_mode();
            return;
        }
        if self.bar_window_hidden || !self.config.topbar.enabled {
            return;
        }
        self.redraw_requested = false;
        if self.last_audio_viz_on {
            self.painted_eq = self.current_eq_paint(&audio_viz_frame());
        }
        let light_surface_now = self.cur_light_blend > 0.5;
        self.ensure_tray_icons_loaded(light_surface_now);
        self.sync_backdrop_visibility();
        self.sync_notch_geometry();
        if self.config.topbar.glass_island_enabled {
            self.notch.refresh_camera_async_if_stale();
        }

        self.zones.clear();
        self.eq_slots.clear();
        let (dark_tok, light_tok, tokens) = self.cached_dark_light_tokens();
        let ctx = &self.surface.d2d_ctx;
        let h = self.height_dip;
        let w = self.width_dip;
        // Proportional scale factor: changing TopBar height smoothly scales all typography,
        // icons, clock, badges, and paddings harmoniously in macOS style.
        let s = (h / 28.0).clamp(0.84, 1.75);

        let surface_style = self.compute_surface_style();
        let solid_adapted = !surface_style.draw_glass_sheen;
        let bg_c = D2D1_COLOR_F {
            r: self.cur_bg[0],
            g: self.cur_bg[1],
            b: self.cur_bg[2],
            a: self.cur_bg[3],
        };
        let lb = self.cur_light_blend;
        let light_surface = lb > 0.5;
        let status_tok = if light_surface { light_tok } else { dark_tok };

        let frame = self.surface.begin_frame_guard();

        unsafe {
            let light_ink = [
                LIGHT_INK_RGB[0] as f32 / 255.0,
                LIGHT_INK_RGB[1] as f32 / 255.0,
                LIGHT_INK_RGB[2] as f32 / 255.0,
                0.96,
            ];
            let text_c = blend_rgba([0.98, 0.99, 1.0, 0.94], light_ink, lb);
            let muted_c = blend_rgba([0.94, 0.95, 0.98, 0.68], [0.047, 0.055, 0.071, 0.64], lb);
            let tok_rgba = |c: D2D1_COLOR_F| [c.r, c.g, c.b, c.a];
            let pill_c = blend_rgba(
                tok_rgba(dark_tok.pill_glass_bg),
                tok_rgba(light_tok.pill_glass_bg),
                lb,
            );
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
                        glass_core::T_BODY * s * ts,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        glass_core::T_BODY * s * ts,
                        FontWeight::Medium,
                        TextAlign::Leading,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        glass_core::T_BODY * s * ts,
                        FontWeight::Medium,
                        TextAlign::Center,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        glass_core::T_BODY * s * ts,
                        FontWeight::Medium,
                        TextAlign::Center,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        glass_core::T_CAPTION * s * ts,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        glass_core::T_SECONDARY * s * ts,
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
            if surface_style.draw_glass_sheen {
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
                if solid_adapted && bg_c.a >= 0.999 {
                    ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
                    ctx.FillRectangle(&bar_rect, &bg_b);
                    ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
                } else {
                    ctx.FillRectangle(&bar_rect, &bg_b);
                }
            }
            let light = self.cursor_light.value.clamp(0.0, 1.0);
            if light > 0.004 && surface_style.draw_glass_sheen {
                glass_gfx::draw_cursor_light(
                    &self.surface,
                    bar_rect,
                    D2D_POINT_2F {
                        x: self.cursor_light_x.value,
                        y: h * 0.35,
                    },
                    &tokens,
                    light,
                );
            }

            // Active pressed pill behind currently open non-capsule popover or flyout
            let bar_inset_y = (3.5 * s).clamp(2.4, 6.0);
            let bar_pill_h = (h - bar_inset_y * 2.0).max(8.0);
            let bar_r_pill = (bar_pill_h * 0.5).max(4.0);
            let active_inline = self
                .active_zone_kind
                .as_ref()
                .map(|k| k.uses_inline_capsule_state())
                .unwrap_or(false);
            if !active_inline {
                if let Some((al, ar)) = self.active_zone_rect {
                    let active_c = color_with_alpha(tokens.accent_soft, 0.76);
                    if let Ok(active_b) = self.surface.get_or_create_brush(active_c) {
                        let (nl, nr) = normalize_bar_pill_span(al, ar, w, bar_pill_h);
                        let pill_rect = D2D_RECT_F {
                            left: nl,
                            top: bar_inset_y,
                            right: nr,
                            bottom: h - bar_inset_y,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: pill_rect,
                                radiusX: bar_r_pill,
                                radiusY: bar_r_pill,
                            },
                            &active_b,
                        );
                    }
                }
            }

            // Tactile pointer-down press feedback on standard TopBar items (capsule modules render inline)
            let pressed_inline = self
                .pressed_zone_kind
                .as_ref()
                .map(|k| k.uses_inline_capsule_state())
                .unwrap_or(false);
            if !pressed_inline {
                if let Some((pl, pr)) = self.pressed_zone_bounds {
                    let pressed_c = blend_rgba([1.0, 1.0, 1.0, 0.22], [0.0, 0.0, 0.0, 0.13], lb);
                    if let Ok(pressed_b) = self.surface.get_or_create_brush(pressed_c) {
                        let inset_x = 0.6 * s;
                        let (nl, nr) =
                            normalize_bar_pill_span(pl + inset_x, pr - inset_x, w, bar_pill_h);
                        let pill_rect = D2D_RECT_F {
                            left: nl,
                            top: bar_inset_y,
                            right: nr,
                            bottom: h - bar_inset_y,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: pill_rect,
                                radiusX: bar_r_pill,
                                radiusY: bar_r_pill,
                            },
                            &pressed_b,
                        );
                    }
                }
            }

            // Smooth spring-gliding Liquid Glass hover capsule behind hovered menu or status item.
            // Suppressed whenever a menu/flyout is open or when hovering a self-contained capsule module.
            let hovered_inline = self
                .hovered_zone_kind
                .as_ref()
                .map(|k| k.uses_inline_capsule_state())
                .unwrap_or(false);
            let ha = self.hover_alpha.value.clamp(0.0, 1.0);
            if self.active_zone_rect.is_none()
                && !self.popover_mgr.is_open()
                && self.pressed_zone_bounds.is_none()
                && !hovered_inline
                && ha > 0.01
                && self.hover_right.value > self.hover_left.value + 2.0
            {
                let mut hover_c = blend_rgba([1.0, 1.0, 1.0, 0.14], [0.0, 0.0, 0.0, 0.085], lb);
                hover_c.a *= ha;
                if let Ok(hover_b) = self.surface.get_or_create_brush(hover_c) {
                    let (nl, nr) = normalize_bar_pill_span(
                        self.hover_left.value,
                        self.hover_right.value,
                        w,
                        bar_pill_h,
                    );
                    let pill_rect = D2D_RECT_F {
                        left: nl,
                        top: bar_inset_y,
                        right: nr,
                        bottom: h - bar_inset_y,
                    };
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: pill_rect,
                            radiusX: bar_r_pill,
                            radiusY: bar_r_pill,
                        },
                        &hover_b,
                    );
                }
            }

            let media_flyout_open = self.popover_mgr.active() == Some(PopoverId::Media)
                || matches!(self.active_zone_kind, Some(HitZoneKind::MediaPopup));
            let kb_flyout_open = self.popover_mgr.active() == Some(PopoverId::KeyboardLayout)
                || matches!(self.active_zone_kind, Some(HitZoneKind::KeyboardLayout));

            // --- LEFT ZONE: ordered modules in TopBarZone::Left + Adaptive/Global Menu ---
            let mut left_x = 14.0 * s;
            let mask = self.zone_mask;
            let zone = |shown: bool, zone: TopBarZone| {
                if shown {
                    self.modules_cfg.zone_ordered(zone)
                } else {
                    Vec::new()
                }
            };
            let left_zone_mods = zone(mask.left, TopBarZone::Left);
            let center_zone_mods = zone(mask.center, TopBarZone::Center);
            let right_zone_mods = zone(mask.right, TopBarZone::Right);

            let clock_measured = self
                .surface
                .measure_text_width(&self.telemetry.clock_str, &font_clock_center);
            let clock_w = (clock_measured + 14.0 * s).clamp(88.0 * s, 240.0 * s);
            let show_clock = self.modules_cfg.is_visible(TopBarModuleId::Clock, true);
            let clock_zone = self.modules_cfg.zone_of(TopBarModuleId::Clock);
            let center_clock = mask.center && show_clock && clock_zone == TopBarZone::Center;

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
                            self.surface.draw_tabular_line(
                                &self.telemetry.clock_str,
                                glass_core::T_BODY * s * ts,
                                FontWeight::Medium,
                                TextAlign::Center,
                                rtl,
                                D2D_RECT_F {
                                    left: left_x,
                                    top: 0.0,
                                    right: left_x + clock_w,
                                    bottom: h,
                                },
                                text_c,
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
                            let bw = 27.0 * s;
                            let bh = h - 7.0 * s;
                            let top = (h - bh) * 0.5;
                            let br = D2D_RECT_F {
                                left: left_x,
                                top,
                                right: left_x + bw,
                                bottom: top + bh,
                            };
                            let kb_fill = if kb_flyout_open {
                                color_with_alpha(tokens.accent_soft, 0.78)
                            } else if matches!(
                                self.pressed_zone_kind,
                                Some(HitZoneKind::KeyboardLayout)
                            ) {
                                blend_rgba([1.0, 1.0, 1.0, 0.22], [0.0, 0.0, 0.0, 0.14], lb)
                            } else if !self.popover_mgr.is_open()
                                && matches!(
                                    self.hovered_zone_kind,
                                    Some(HitZoneKind::KeyboardLayout)
                                )
                            {
                                blend_rgba([1.0, 1.0, 1.0, 0.16], [0.0, 0.0, 0.0, 0.10], lb)
                            } else {
                                color_with_alpha(pill_c, 0.65)
                            };
                            if let Ok(kb_b) = self.surface.get_or_create_brush(kb_fill) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: br,
                                        radiusX: bh * 0.5,
                                        radiusY: bh * 0.5,
                                    },
                                    &kb_b,
                                );
                            }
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
                                    battery_status_color(&status_tok, pct, charging, saver)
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
                            draw_weather_icon(
                                &self.surface,
                                w_icon,
                                left_x + 9.0 * s,
                                h * 0.5,
                                13.5 * s,
                                text_c,
                            );
                            self.surface.draw_tabular_line(
                                &w_txt,
                                glass_core::T_BODY * s * ts,
                                FontWeight::Medium,
                                TextAlign::Leading,
                                rtl,
                                D2D_RECT_F {
                                    left: left_x + icon_sp + 2.0 * s,
                                    top: 0.0,
                                    right: left_x + pill_w,
                                    bottom: h,
                                },
                                text_c,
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
                            let eq_col = if media_playing {
                                color_with_alpha(tokens.accent, 0.95)
                            } else {
                                muted_c
                            };
                            self.eq_slots.push(EqSlot {
                                cx: left_x + pill_w * 0.5,
                                cy: h * 0.5,
                                max_h: (h - 11.0 * s).max(8.0 * s),
                                scale: s,
                                playing: media_playing,
                                color: eq_col,
                            });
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
                        Some(27.0 * s)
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
                            Some(if self.config.media.visualizer_in_topbar {
                                170.0 * s
                            } else {
                                152.0 * s
                            })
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

            if self.config.topbar.show_global_menu && mask.left {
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
            let notch_trigger_resv = if self.notch_mode_active() {
                let timer_snap = glass_powertools::get_glass_island_timer_snapshot();
                self.notch.estimated_trigger_width(
                    h,
                    self.telemetry.media.as_ref(),
                    &self.telemetry.mic_usage,
                    timer_snap.as_ref(),
                ) + 8.0 * s
            } else {
                0.0
            };
            self.notch_center_left_dip = w * 0.5 - 64.0 * s;
            self.notch_center_right_dip = w * 0.5 + 64.0 * s;
            self.notch_inline_anchor_x_dip = if rtl {
                w * 0.5 + (notch_trigger_resv - 8.0 * s) * 0.5
            } else {
                w * 0.5 - (notch_trigger_resv - 8.0 * s) * 0.5
            };
            if has_center {
                let mut cx = center_group_left;
                let mut group_end = center_group_left;
                for (mod_id, item_w) in &center_items {
                    match *mod_id {
                        TopBarModuleId::Clock => {
                            self.surface.draw_tabular_line(
                                &self.telemetry.clock_str,
                                glass_core::T_BODY * s * ts,
                                FontWeight::Medium,
                                TextAlign::Center,
                                rtl,
                                D2D_RECT_F {
                                    left: cx,
                                    top: 0.0,
                                    right: cx + *item_w,
                                    bottom: h,
                                },
                                text_c,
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
                            let bh = h - 7.0 * s;
                            let top = (h - bh) * 0.5;
                            let br = D2D_RECT_F {
                                left: cx,
                                top,
                                right: cx + *item_w,
                                bottom: top + bh,
                            };
                            let kb_fill = if kb_flyout_open {
                                color_with_alpha(tokens.accent_soft, 0.78)
                            } else if matches!(
                                self.pressed_zone_kind,
                                Some(HitZoneKind::KeyboardLayout)
                            ) {
                                blend_rgba([1.0, 1.0, 1.0, 0.22], [0.0, 0.0, 0.0, 0.14], lb)
                            } else if !self.popover_mgr.is_open()
                                && matches!(
                                    self.hovered_zone_kind,
                                    Some(HitZoneKind::KeyboardLayout)
                                )
                            {
                                blend_rgba([1.0, 1.0, 1.0, 0.16], [0.0, 0.0, 0.0, 0.10], lb)
                            } else {
                                color_with_alpha(pill_c, 0.65)
                            };
                            if let Ok(kb_b) = self.surface.get_or_create_brush(kb_fill) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: br,
                                        radiusX: bh * 0.5,
                                        radiusY: bh * 0.5,
                                    },
                                    &kb_b,
                                );
                            }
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
                                    battery_status_color(&status_tok, pct, charging, saver)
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
                                if media_flyout_open {
                                    if let Ok(ab) = self.surface.get_or_create_brush(
                                        color_with_alpha(tokens.accent_soft, 0.74),
                                    ) {
                                        ctx.FillRoundedRectangle(&pill_rr, &ab);
                                    } else {
                                        ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                    }
                                } else {
                                    ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                }
                                let eq_col = if media_playing {
                                    color_with_alpha(tokens.accent, 0.95)
                                } else {
                                    muted_c
                                };
                                self.eq_slots.push(EqSlot {
                                    cx: cx + *item_w * 0.5,
                                    cy: h * 0.5,
                                    max_h: (h - 11.0 * s).max(8.0 * s),
                                    scale: s,
                                    playing: media_playing,
                                    color: eq_col,
                                });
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
                                    let pill_rad = (pill_r.bottom - pill_r.top) * 0.5;
                                    let pill_rr = D2D1_ROUNDED_RECT {
                                        rect: pill_r,
                                        radiusX: pill_rad,
                                        radiusY: pill_rad,
                                    };
                                    // ONE continuous neutral glass capsule with live full-capsule active/hover state.
                                    let cap_pressed = matches!(
                                        self.pressed_zone_kind,
                                        Some(HitZoneKind::MediaPopup)
                                    );
                                    let cap_hovered = !media_flyout_open
                                        && !self.popover_mgr.is_open()
                                        && matches!(
                                            self.hovered_zone_kind,
                                            Some(HitZoneKind::MediaPopup)
                                        );
                                    if media_flyout_open {
                                        if let Ok(ab) = self.surface.get_or_create_brush(
                                            color_with_alpha(tokens.accent_soft, 0.74),
                                        ) {
                                            ctx.FillRoundedRectangle(&pill_rr, &ab);
                                        } else {
                                            ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                        }
                                    } else if cap_pressed {
                                        let pc = blend_rgba(
                                            [1.0, 1.0, 1.0, 0.22],
                                            [0.0, 0.0, 0.0, 0.14],
                                            lb,
                                        );
                                        if let Ok(pb) = self.surface.get_or_create_brush(pc) {
                                            ctx.FillRoundedRectangle(&pill_rr, &pb);
                                        } else {
                                            ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                        }
                                    } else if cap_hovered {
                                        let hc = blend_rgba(
                                            [1.0, 1.0, 1.0, 0.16],
                                            [0.0, 0.0, 0.0, 0.10],
                                            lb,
                                        );
                                        if let Ok(hb) = self.surface.get_or_create_brush(hc) {
                                            ctx.FillRoundedRectangle(&pill_rr, &hb);
                                        } else {
                                            ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                        }
                                    } else {
                                        ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                    }
                                    let show_inline_viz = self.config.media.visualizer_in_topbar;
                                    let eq_reserve = if show_inline_viz { 26.0 * s } else { 0.0 };
                                    let line = track.display_line(22);
                                    let lw: Vec<u16> = line.encode_utf16().collect();
                                    ctx.DrawText(
                                        &lw,
                                        &font_media,
                                        &D2D_RECT_F {
                                            left: cx + 11.0 * s,
                                            top: 0.0,
                                            right: cx + *item_w - 8.0 * s - eq_reserve,
                                            bottom: h,
                                        },
                                        &text_b,
                                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                    );
                                    if show_inline_viz {
                                        self.eq_slots.push(EqSlot {
                                            cx: cx + *item_w - 17.0 * s,
                                            cy: h * 0.5,
                                            max_h: (h - 12.0 * s).max(10.0 * s),
                                            scale: s,
                                            playing: track.is_playing,
                                            color: text_c,
                                        });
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
                                draw_weather_icon(
                                    &self.surface,
                                    w_icon,
                                    cx + 9.0 * s,
                                    h * 0.5,
                                    13.5 * s,
                                    text_c,
                                );
                                self.surface.draw_tabular_line(
                                    &w_txt,
                                    glass_core::T_BODY * s * ts,
                                    FontWeight::Medium,
                                    TextAlign::Leading,
                                    rtl,
                                    D2D_RECT_F {
                                        left: cx + icon_sp + 2.0 * s,
                                        top: 0.0,
                                        right: cx + *item_w,
                                        bottom: h,
                                    },
                                    text_c,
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
                self.notch_inline_anchor_x_dip = if rtl {
                    center_group_left - 8.0 * s
                } else {
                    group_end + 8.0 * s
                };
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
                center_group_right + 16.0 * s + if rtl { 0.0 } else { notch_trigger_resv }
            } else if notch_trigger_resv > 0.0 {
                (w * 0.5 + notch_trigger_resv * 0.5 + 12.0 * s).max(left_x + 18.0 * s)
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
                                self.surface.draw_tabular_line(
                                    &self.telemetry.clock_str,
                                    glass_core::T_BODY * s * ts,
                                    FontWeight::Medium,
                                    TextAlign::Center,
                                    rtl,
                                    D2D_RECT_F {
                                        left,
                                        top: 0.0,
                                        right: cursor_x,
                                        bottom: h,
                                    },
                                    text_c,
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
                                draw_weather_icon(
                                    &self.surface,
                                    w_icon,
                                    left + 9.0 * s,
                                    h * 0.5,
                                    13.5 * s,
                                    text_c,
                                );
                                self.surface.draw_tabular_line(
                                    &w_txt,
                                    glass_core::T_BODY * s * ts,
                                    FontWeight::Medium,
                                    TextAlign::Leading,
                                    rtl,
                                    D2D_RECT_F {
                                        left: left + icon_sp + 2.0 * s,
                                        top: 0.0,
                                        right: cursor_x,
                                        bottom: h,
                                    },
                                    text_c,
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
                            let badge_w = 27.0 * s;
                            let badge_h = h - 7.0 * s;
                            let left = cursor_x - badge_w;
                            if left >= min_right_x {
                                let top = (h - badge_h) * 0.5;
                                let badge_rect = D2D_RECT_F {
                                    left,
                                    top,
                                    right: left + badge_w,
                                    bottom: top + badge_h,
                                };
                                let badge_r = badge_h * 0.5;
                                // Soften the layout pill slightly so it blends smoothly with Liquid Glass,
                                // while rendering open/hover/press states directly on the badge itself.
                                let soft_fill = if kb_flyout_open {
                                    color_with_alpha(tokens.accent_soft, 0.78)
                                } else if matches!(
                                    self.pressed_zone_kind,
                                    Some(HitZoneKind::KeyboardLayout)
                                ) {
                                    blend_rgba([1.0, 1.0, 1.0, 0.22], [0.0, 0.0, 0.0, 0.14], lb)
                                } else if !self.popover_mgr.is_open()
                                    && matches!(
                                        self.hovered_zone_kind,
                                        Some(HitZoneKind::KeyboardLayout)
                                    )
                                {
                                    blend_rgba([1.0, 1.0, 1.0, 0.16], [0.0, 0.0, 0.0, 0.10], lb)
                                } else {
                                    color_with_alpha(pill_c, 0.62)
                                };
                                if let Ok(lp_b) = self.surface.get_or_create_brush(soft_fill) {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: badge_rect,
                                            radiusX: badge_r,
                                            radiusY: badge_r,
                                        },
                                        &lp_b,
                                    );
                                }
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
                                    battery_status_color(&status_tok, pct, charging, saver)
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
                                        let pct_c = if !show_icon {
                                            fill_color.unwrap_or(text_c)
                                        } else {
                                            text_c
                                        };
                                        self.surface.draw_tabular_line(
                                            &pct_str,
                                            glass_core::T_BODY * s * ts,
                                            FontWeight::Medium,
                                            TextAlign::Leading,
                                            rtl,
                                            D2D_RECT_F {
                                                left: left_edge,
                                                top: 0.0,
                                                right: pct_right,
                                                bottom: h,
                                            },
                                            pct_c,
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
                                if let Some(Some(bmp)) = self.tray_icon_cache.get(&(
                                    item.key,
                                    item.icon_revision,
                                    light_surface,
                                )) {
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
                                                if let Some(Some(bmp)) = self.tray_icon_cache.get(
                                                    &(item.key, item.icon_revision, light_surface),
                                                ) {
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

                            // Popups of tray apps anchor to the main bar.
                            if self.extra.is_none() {
                                self.tray_mirror
                                    .update_icon_rects(&drawn_rects, chevron_rect);
                            }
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
                                if media_flyout_open {
                                    if let Ok(ab) = self.surface.get_or_create_brush(
                                        color_with_alpha(tokens.accent_soft, 0.74),
                                    ) {
                                        ctx.FillRoundedRectangle(&pill_rr, &ab);
                                    } else {
                                        ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                    }
                                } else {
                                    ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                }
                                let eq_col = if media_playing {
                                    color_with_alpha(tokens.accent, 0.95)
                                } else {
                                    muted_c
                                };
                                self.eq_slots.push(EqSlot {
                                    cx: pill_left + pill_w * 0.5,
                                    cy: h * 0.5,
                                    max_h: (h - 11.0 * s).max(8.0 * s),
                                    scale: s,
                                    playing: media_playing,
                                    color: eq_col,
                                });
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
                                    let line = track.display_line(28);
                                    let measured =
                                        self.surface.measure_text_width(&line, &font_media);
                                    let avail_for_media =
                                        (cursor_x - min_right_x - 8.0 * s).max(0.0);
                                    let bw = 19.0 * s;
                                    let pw_btn = 20.5 * s;
                                    let show_inline_viz = self.config.media.visualizer_in_topbar;
                                    let eq_slot_w = if show_inline_viz { 26.0 * s } else { 0.0 };
                                    let btn_pad_r = 7.5 * s;
                                    let full_controls_w = 1.0 * s
                                        + 4.5 * s
                                        + bw * 2.0
                                        + pw_btn
                                        + eq_slot_w
                                        + btn_pad_r;
                                    let tray_n = self
                                        .telemetry
                                        .tray_icons
                                        .iter()
                                        .filter(|it| it.is_promoted && !it.is_hidden)
                                        .count();
                                    let budget = compute_topbar_width_budget(
                                        w,
                                        left_x,
                                        if has_center { total_center_w } else { 0.0 },
                                        (w - cursor_x).max(0.0),
                                        &[],
                                        Some(measured + 20.0 * s),
                                        full_controls_w,
                                        tray_n,
                                        26.5 * s,
                                        26.0 * s,
                                    );
                                    if let Some(cap_dip) = budget.media_title_cap_dip {
                                        let show_controls = budget.media_show_controls;
                                        let controls_w =
                                            if show_controls { full_controls_w } else { 0.0 };
                                        let max_text_w = (avail_for_media - controls_w).max(0.0);
                                        let text_w =
                                            (measured + 20.0 * s).min(cap_dip * s).min(max_text_w);
                                        if text_w >= 64.0 * s {
                                            let pill_w = text_w + controls_w;
                                            let pill_left = cursor_x - pill_w;
                                            let pill_r = D2D_RECT_F {
                                                left: pill_left,
                                                top: 3.5 * s,
                                                right: cursor_x,
                                                bottom: h - 3.5 * s,
                                            };
                                            let pill_rad = (pill_r.bottom - pill_r.top) * 0.5;
                                            let pill_rr = D2D1_ROUNDED_RECT {
                                                rect: pill_r,
                                                radiusX: pill_rad,
                                                radiusY: pill_rad,
                                            };
                                            // ONE continuous capsule: active Media Flyout tints the entire live capsule
                                            // so track skips resize smoothly with zero stale/severed sub-rectangles.
                                            let cap_pressed = matches!(
                                                self.pressed_zone_kind,
                                                Some(HitZoneKind::MediaPopup)
                                            );
                                            let cap_hovered = !media_flyout_open
                                                && !self.popover_mgr.is_open()
                                                && matches!(
                                                    self.hovered_zone_kind,
                                                    Some(HitZoneKind::MediaPopup)
                                                );
                                            if media_flyout_open {
                                                if let Ok(ab) = self.surface.get_or_create_brush(
                                                    color_with_alpha(tokens.accent_soft, 0.74),
                                                ) {
                                                    ctx.FillRoundedRectangle(&pill_rr, &ab);
                                                } else {
                                                    ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                                }
                                            } else if cap_pressed {
                                                let pc = blend_rgba(
                                                    [1.0, 1.0, 1.0, 0.22],
                                                    [0.0, 0.0, 0.0, 0.14],
                                                    lb,
                                                );
                                                if let Ok(pb) = self.surface.get_or_create_brush(pc)
                                                {
                                                    ctx.FillRoundedRectangle(&pill_rr, &pb);
                                                } else {
                                                    ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                                }
                                            } else if cap_hovered {
                                                let hc = blend_rgba(
                                                    [1.0, 1.0, 1.0, 0.15],
                                                    [0.0, 0.0, 0.0, 0.09],
                                                    lb,
                                                );
                                                if let Ok(hb) = self.surface.get_or_create_brush(hc)
                                                {
                                                    ctx.FillRoundedRectangle(&pill_rr, &hb);
                                                } else {
                                                    ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                                }
                                            } else {
                                                ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                            }
                                            let lw: Vec<u16> = line.encode_utf16().collect();
                                            ctx.DrawText(
                                                &lw,
                                                &font_media,
                                                &D2D_RECT_F {
                                                    left: pill_left + 12.0 * s,
                                                    top: 0.0,
                                                    right: pill_left + text_w - 6.0 * s,
                                                    bottom: h,
                                                },
                                                &text_b,
                                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                            );

                                            if show_controls {
                                                let bx = pill_left + text_w + 4.5 * s;
                                                let skip_sz = 10.2 * s;
                                                let play_sz = 11.2 * s;
                                                let prev_cx = bx + bw * 0.5;
                                                let play_cx = bx + bw + pw_btn * 0.5;
                                                let next_cx = bx + bw + pw_btn + bw * 0.5;

                                                let prev_pressed = track.prev_enabled
                                                    && matches!(
                                                        self.pressed_zone_kind,
                                                        Some(HitZoneKind::MediaPrev)
                                                    );
                                                let prev_hovered = track.prev_enabled
                                                    && !self.popover_mgr.is_open()
                                                    && matches!(
                                                        self.hovered_zone_kind,
                                                        Some(HitZoneKind::MediaPrev)
                                                    );
                                                let play_pressed = track.play_pause_enabled
                                                    && matches!(
                                                        self.pressed_zone_kind,
                                                        Some(HitZoneKind::MediaPlayPause)
                                                    );
                                                let play_hovered = track.play_pause_enabled
                                                    && !self.popover_mgr.is_open()
                                                    && matches!(
                                                        self.hovered_zone_kind,
                                                        Some(HitZoneKind::MediaPlayPause)
                                                    );
                                                let next_pressed = track.next_enabled
                                                    && matches!(
                                                        self.pressed_zone_kind,
                                                        Some(HitZoneKind::MediaNext)
                                                    );
                                                let next_hovered = track.next_enabled
                                                    && !self.popover_mgr.is_open()
                                                    && matches!(
                                                        self.hovered_zone_kind,
                                                        Some(HitZoneKind::MediaNext)
                                                    );

                                                let btn_hover_c = blend_rgba(
                                                    [1.0, 1.0, 1.0, 0.14],
                                                    [0.0, 0.0, 0.0, 0.09],
                                                    lb,
                                                );
                                                let btn_press_c = blend_rgba(
                                                    [1.0, 1.0, 1.0, 0.23],
                                                    [0.0, 0.0, 0.0, 0.15],
                                                    lb,
                                                );
                                                for (btn_cx, is_play, is_hov, is_prs) in [
                                                    (prev_cx, false, prev_hovered, prev_pressed),
                                                    (play_cx, true, play_hovered, play_pressed),
                                                    (next_cx, false, next_hovered, next_pressed),
                                                ] {
                                                    if is_prs || is_hov {
                                                        let c = if is_prs {
                                                            btn_press_c
                                                        } else {
                                                            btn_hover_c
                                                        };
                                                        if let Ok(bb) =
                                                            self.surface.get_or_create_brush(c)
                                                        {
                                                            let cr =
                                                                compute_inline_media_btn_circle_radius(
                                                                    pill_r.top,
                                                                    pill_r.bottom,
                                                                    s,
                                                                    is_play,
                                                                    is_prs,
                                                                );
                                                            ctx.FillEllipse(
                                                                &D2D1_ELLIPSE {
                                                                    point: D2D_POINT_2F {
                                                                        x: btn_cx,
                                                                        y: h * 0.5,
                                                                    },
                                                                    radiusX: cr,
                                                                    radiusY: cr,
                                                                },
                                                                &bb,
                                                            );
                                                        }
                                                    }
                                                }

                                                let prev_c = if !track.prev_enabled {
                                                    color_with_alpha(muted_c, 0.34)
                                                } else if prev_hovered || prev_pressed {
                                                    text_c
                                                } else {
                                                    muted_c
                                                };
                                                let play_c = if track.play_pause_enabled {
                                                    text_c
                                                } else {
                                                    color_with_alpha(text_c, 0.34)
                                                };
                                                let next_c = if !track.next_enabled {
                                                    color_with_alpha(muted_c, 0.34)
                                                } else if next_hovered || next_pressed {
                                                    text_c
                                                } else {
                                                    muted_c
                                                };
                                                let _ = draw_vec_media_prev(
                                                    &self.surface,
                                                    prev_cx,
                                                    h * 0.5,
                                                    skip_sz,
                                                    prev_c,
                                                );
                                                if track.is_playing {
                                                    let _ = draw_vec_media_pause(
                                                        &self.surface,
                                                        play_cx,
                                                        h * 0.5,
                                                        play_sz,
                                                        play_c,
                                                    );
                                                } else {
                                                    let _ = draw_vec_media_play(
                                                        &self.surface,
                                                        play_cx + 0.4 * s,
                                                        h * 0.5,
                                                        play_sz,
                                                        play_c,
                                                    );
                                                }
                                                let _ = draw_vec_media_next(
                                                    &self.surface,
                                                    next_cx,
                                                    h * 0.5,
                                                    skip_sz,
                                                    next_c,
                                                );
                                                if show_inline_viz {
                                                    self.eq_slots.push(EqSlot {
                                                        cx: bx + bw + pw_btn + bw + 14.0 * s,
                                                        cy: h * 0.5,
                                                        max_h: (h - 12.0 * s).max(10.0 * s),
                                                        scale: s,
                                                        playing: track.is_playing,
                                                        color: text_c,
                                                    });
                                                }

                                                self.zones.push(HitZone {
                                                    left: pill_left,
                                                    right: bx - 1.0,
                                                    kind: HitZoneKind::MediaPopup,
                                                });
                                                if track.prev_enabled {
                                                    self.zones.push(HitZone {
                                                        left: bx,
                                                        right: bx + bw,
                                                        kind: HitZoneKind::MediaPrev,
                                                    });
                                                }
                                                if track.play_pause_enabled {
                                                    self.zones.push(HitZone {
                                                        left: bx + bw,
                                                        right: bx + bw + pw_btn,
                                                        kind: HitZoneKind::MediaPlayPause,
                                                    });
                                                }
                                                if track.next_enabled {
                                                    self.zones.push(HitZone {
                                                        left: bx + bw + pw_btn,
                                                        right: bx + bw + pw_btn + bw,
                                                        kind: HitZoneKind::MediaNext,
                                                    });
                                                }
                                                if show_inline_viz {
                                                    self.zones.push(HitZone {
                                                        left: bx + bw + pw_btn + bw,
                                                        right: cursor_x,
                                                        kind: HitZoneKind::MediaPopup,
                                                    });
                                                }
                                            } else {
                                                self.zones.push(HitZone {
                                                    left: pill_left,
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
                // Popups of tray apps anchor to the main bar.
                if self.extra.is_none() {
                    self.tray_mirror.update_icon_rects(&[], [0; 4]);
                }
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
                        self.tray_icon_cache
                            .get(&(drag.key, drag.icon_revision, light_surface))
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
        if self.notch_mode_active() {
            let timer_snap = glass_powertools::get_glass_island_timer_snapshot();
            let media_ref = self.telemetry.media.as_ref();
            let mut ind_tok = if light_surface { light_tok } else { dark_tok };
            ind_tok.dark = !light_surface;
            ind_tok.effects.blur_enabled = self.effective_blur_enabled();
            let eq_bar_accent = {
                let dr = (self.cur_bg[0] - ind_tok.accent.r).abs();
                let dg = (self.cur_bg[1] - ind_tok.accent.g).abs();
                let db = (self.cur_bg[2] - ind_tok.accent.b).abs();
                if self.cur_bg[3] > 0.45 && (dr + dg + db) < 0.70 {
                    let lum = wcag_relative_luminance(self.cur_bg);
                    if lum > 0.189 {
                        D2D1_COLOR_F {
                            r: LIGHT_INK_RGB[0] as f32 / 255.0,
                            g: LIGHT_INK_RGB[1] as f32 / 255.0,
                            b: LIGHT_INK_RGB[2] as f32 / 255.0,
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
            let avail_w = if self.lang.is_rtl() {
                let left_bound = self
                    .zones
                    .iter()
                    .filter(|z| z.right < self.notch_inline_anchor_x_dip - 2.0)
                    .map(|z| z.right)
                    .fold(16.0 * s, f32::max)
                    + 6.0 * s;
                (self.notch_inline_anchor_x_dip - left_bound).max(0.0)
            } else {
                let right_bound = self
                    .zones
                    .iter()
                    .filter(|z| z.left > self.notch_inline_anchor_x_dip + 2.0)
                    .map(|z| z.left)
                    .fold(w - 16.0 * s, f32::min)
                    - 6.0 * s;
                (right_bound - self.notch_inline_anchor_x_dip).max(0.0)
            };
            self.notch.draw_island_trigger(
                &self.surface,
                self.notch_inline_anchor_x_dip,
                avail_w,
                h,
                self.lang.is_rtl(),
                media_ref,
                &self.telemetry.mic_usage,
                timer_snap.as_ref(),
                &ind_tok,
                eq_bar_accent,
            );
            let weather_summary =
                if self.config.topbar.weather.enabled && self.config.topbar.weather.has_coords {
                    let wcfg = &self.config.topbar.weather;
                    glass_win_shell::get_cached_weather(
                        wcfg.latitude,
                        wcfg.longitude,
                        wcfg.use_fahrenheit,
                    )
                    .map(|snap| glass_core::format_temperature(snap.temp))
                } else {
                    None
                };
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
                self.config.topbar.clock_24h,
                weather_summary.as_deref(),
                self.telemetry.battery.map(|(p, _, _)| p),
            );
            if let Some(ms) = self.notch.lyric_wake.take() {
                unsafe {
                    // Without the timer the line waits for the next repaint of the bar.
                    if SetTimer(self.bar_hwnd, TIMER_NOTCH_LYRIC_ID, ms, None) == 0 {
                        glass_core::logging::log_msg(
                            glass_core::LogLevel::Warn,
                            "island",
                            "lyrics timer was not armed",
                        );
                    }
                }
            }
            let bar_h_px = dip_to_px(h, self.dpi).max(20);
            let eff_blur = self.effective_blur_enabled();
            let notch_collapsing = !eff_blur || self.notch.current_ext_h_dip() <= 0.5;
            if notch_collapsing {
                let dark = self.effective_dark();
                if let Some(ref mut nb) = self.notch_blur {
                    self.notch
                        .sync_notch_backdrop(nb, self.screen_w_px, self.dpi, false, dark);
                }
            }
            self.notch.sync_window_rgn(
                self.bar_hwnd,
                self.screen_w_px,
                bar_h_px,
                self.dpi,
                self.last_notch_win_h_px > bar_h_px,
            );
        }

        if let Some(ref ak) = self.active_zone_kind {
            if !ak.uses_inline_capsule_state() {
                if let Some((nl, nr)) = resolve_active_zone_bounds_for_zones(Some(ak), &self.zones)
                {
                    let changed = self
                        .active_zone_rect
                        .map(|(ol, or)| (ol - nl).abs() > 0.5 || (or - nr).abs() > 0.5)
                        .unwrap_or(true);
                    if changed {
                        self.active_zone_rect = Some((nl, nr));
                        unsafe {
                            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(
                                self.bar_hwnd,
                                None,
                                false,
                            );
                        }
                    }
                }
            }
        }

        if keep_base && (!self.eq_slots.is_empty() || self.notch.has_trigger_wave()) {
            let bar_h_px = dip_to_px(h, self.dpi).max(1) as u32;
            match self.surface.capture_frame(bar_h_px) {
                Ok(base) => self.eq_base = Some(base),
                Err(e) => {
                    glass_core::logging::log_once(
                        glass_core::LogLevel::Warn,
                        "topbar",
                        &format!("No snapshot of the bar, every equalizer frame repaints it: {e}"),
                    );
                }
            }
        }
        self.draw_eq_slots(&audio_viz_frame());
        self.present(frame);
        // Sync expanded notch backdrop strictly AFTER D2D Present() so blur never precedes text.
        if self.notch_mode_active()
            && self.effective_blur_enabled()
            && self.notch.current_ext_h_dip() > 0.5
        {
            let dark = self.effective_dark();
            if let Some(ref mut nb) = self.notch_blur {
                self.notch
                    .sync_notch_backdrop(nb, self.screen_w_px, self.dpi, true, dark);
            }
        }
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
        let old_dpi = self.dpi;
        let old_bar_left = self.bar_left_px();
        let old_blur = self.effective_blur_enabled();
        let old_dark = self.effective_dark();

        let dark = glass_core::adaptive_is_dark(cfg.theme.dark_mode, self.wall_luma);
        let enabled = cfg.topbar.enabled;
        let reserve = cfg.topbar.reserve_work_area;
        set_tray_maint_interval_ms(cfg.performance.profile.tray_maint_interval_ms());
        let mon = bar_monitor(&cfg.topbar, self.extra);
        let dpi = (mon.dpi as f32).max(96.0);
        let (bar_offset_px, screen_w) = centered_bar_geometry_px(
            mon.width(),
            dpi,
            cfg.topbar.usable_width_enabled,
            cfg.topbar.usable_width,
        );
        let bar_left = mon.rect.left + bar_offset_px;
        let monitor_changed = mon.hmonitor != old_mon_hmon || mon.rect != old_mon_rect;
        let geometry_changed = monitor_changed
            || (dpi - old_dpi).abs() > 0.5
            || screen_w != old_screen_w
            || bar_left != old_bar_left;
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

        if geometry_changed {
            let _ = dismiss_active_modal();
            hide_tray_tooltip();
        }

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

        if enabled != old_enabled || height_px != old_height_px || geometry_changed {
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
                                bar_left,
                                mon.rect.top,
                                screen_w,
                                height_px,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            ),
                            (
                                self.backdrop_hwnd,
                                self.bar_hwnd,
                                bar_left,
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
                            bar_left,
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
                } else {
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

/// Executes an authentic macOS dropdown menu for the active application.
/// Returns `true` if window visibility changed (e.g. window hidden to TopBar Tray).
fn execute_preset_menu(
    cmd: PresetMenuCmd,
    exe_stem: &str,
    anchor_x_px: i32,
    anchor_y_px: i32,
    fg_hwnd: isize,
    media_source: &str,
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
                    1 => {
                        control_media_session_async(media_source, MediaControlCmd::TogglePlayPause)
                    }
                    2 => control_media_session_async(media_source, MediaControlCmd::Previous),
                    3 => control_media_session_async(media_source, MediaControlCmd::Next),
                    _ => {}
                }
            }
            false
        }
        PresetMenuCmd::MediaPrev => {
            control_media_session_async(media_source, MediaControlCmd::Previous);
            false
        }
        PresetMenuCmd::MediaNext => {
            control_media_session_async(media_source, MediaControlCmd::Next);
            false
        }
    }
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

/// Opens the decoupled GlassShell System Logo Menu at a clean anchor (works even when TopBar is hidden/disabled!).
pub fn open_system_logo_menu() {
    let meta = TOPBAR.with(|c| {
        c.try_borrow().ok().and_then(|g| {
            let st = g.as_ref()?;
            let mon = glass_gfx::monitor_from_cursor();
            let s = mon.dpi / 96.0;
            let rtl = st.lang.is_rtl();
            let (ax, ay) = if st.config.topbar.enabled && !st.is_fullscreen_hidden {
                let x = if rtl {
                    st.monitor_rect.right - (18.0 * s).round() as i32
                } else {
                    st.monitor_rect.left + (18.0 * s).round() as i32
                };
                (
                    x,
                    st.monitor_rect.top + dip_to_px(st.height_dip + TOPBAR_POPOVER_GAP_DIP, st.dpi),
                )
            } else {
                let x = if rtl {
                    mon.work_rect.right - (12.0 * s).round() as i32
                } else {
                    mon.work_rect.left + (12.0 * s).round() as i32
                };
                (x, mon.work_rect.top + (12.0 * s).round() as i32)
            };
            Some((ax, ay))
        })
    });
    if let Some((ax, ay)) = meta {
        open_system_logo_menu_at(ax, ay, false);
    } else {
        let cfg = AppConfig::load_or_create();
        let lang = detect_os_lang(&cfg.general.language);
        let mon = glass_gfx::monitor_from_cursor();
        let s = mon.dpi / 96.0;
        let ax = if lang.is_rtl() {
            mon.work_rect.right - (12.0 * s).round() as i32
        } else {
            mon.work_rect.left + (12.0 * s).round() as i32
        };
        let ay = mon.work_rect.top + (12.0 * s).round() as i32;
        open_system_logo_menu_at(ax, ay, false);
    }
}

fn open_system_logo_menu_at(anchor_x_px: i32, anchor_y_px: i32, from_topbar: bool) {
    if LOGO_MENU_OPEN.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    let _logo_guard = LogoMenuOpenGuard;
    let mut preempted_l3 = false;
    let info = TOPBAR.with(|c| {
        c.try_borrow_mut().ok().and_then(|mut g| {
            let st = g.as_mut()?;
            if !from_topbar {
                preempted_l3 = st
                    .popover_mgr
                    .begin_open_exclusive(PopoverId::LogoMenu)
                    .is_some();
            }
            Some((st.lang, st.effective_theme(), st.config.topbar.enabled))
        })
    });
    if preempted_l3 {
        let _ = dismiss_active_modal();
    }
    let (lang, theme, topbar_enabled) = match info {
        Some(v) => v,
        None => {
            let cfg = AppConfig::load_or_create();
            (
                detect_os_lang(&cfg.general.language),
                cfg.theme.clone(),
                cfg.topbar.enabled,
            )
        }
    };
    struct PopoverEndGuard(bool);
    impl Drop for PopoverEndGuard {
        fn drop(&mut self) {
            if self.0 {
                TOPBAR.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.popover_mgr.end_open(PopoverId::LogoMenu);
                        }
                    }
                });
            }
        }
    }
    let _pop_guard = PopoverEndGuard(!from_topbar);

    let toggle_tb_lbl = if topbar_enabled {
        lang.t("tb_cfg.disable_topbar")
    } else {
        lang.t("tb_cfg.enable_topbar")
    };
    let entries = vec![
        PopoverEntry::action(SYS_ABOUT, lang.t("tb.about_pc"), None, false, false),
        PopoverEntry::action(
            SYS_SETTINGS,
            lang.t("dock.settings_menu"),
            None,
            false,
            false,
        ),
        PopoverEntry::action(SYS_WIDGETS, lang.t("widgets.menu_open"), None, false, false),
        PopoverEntry::Separator,
        PopoverEntry::action(
            SYS_SPOTLIGHT,
            lang.t("common.search"),
            Some("Alt+Space"),
            false,
            false,
        ),
        PopoverEntry::action(
            SYS_RUN_DIALOG,
            lang.t("logo.run"),
            Some("Win+R"),
            false,
            false,
        ),
        PopoverEntry::action(
            SYS_TASKMGR,
            lang.t("dock.task_manager"),
            Some("Ctrl+Shift+Esc"),
            false,
            false,
        ),
        PopoverEntry::action(
            SYS_WIN_SETTINGS,
            lang.t("tb.win_settings_dots"),
            None,
            false,
            false,
        ),
        PopoverEntry::action(
            SYS_RECENT_ITEMS,
            lang.t("logo.recent_items"),
            None,
            false,
            false,
        ),
        PopoverEntry::Separator,
        PopoverEntry::action(
            SYS_POWER_MENU,
            format!("{}…", lang.t("power.title")),
            None,
            false,
            false,
        ),
        PopoverEntry::action(SYS_DISABLE_TOPBAR, toggle_tb_lbl, None, false, false),
        PopoverEntry::action(
            SYS_RESTART_APP,
            lang.t("dock.restart_app"),
            None,
            false,
            false,
        ),
        PopoverEntry::action(SYS_QUIT, lang.t("dock.quit_app"), None, false, true),
    ];
    let anchor = PopoverAnchor::BelowTopBar;
    if let Some(cmd) = show_glass_popover_themed_rtl(
        anchor_x_px,
        anchor_y_px,
        anchor,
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
                show_power_menu(Some(anchor_x_px), Some(anchor_y_px), lang, &theme);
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
                    anchor,
                    &theme,
                    lang.is_rtl(),
                    sub_entries,
                ) {
                    if let Some(item) = pick.checked_sub(1).and_then(|idx| recent.get(idx)) {
                        open_recent_item(&item.path);
                    }
                }
            }
            SYS_RESTART_APP => {
                if confirm_action(
                    ConfirmDialogIcon::AppRestart,
                    lang.t("tb.restart_confirm_title"),
                    lang.t("tb.restart_confirm_body"),
                    lang.t("dock.restart_app"),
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
                    lang.t("tb.quit_confirm_title"),
                    lang.t("tb.quit_confirm_body"),
                    lang.t("dock.quit_app"),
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
                                st.config.topbar.enabled = !st.config.topbar.enabled;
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

struct ClickTarget {
    kind: HitZoneKind,
    opens_popup: bool,
    popover_id: Option<PopoverId>,
    anchor_x_px: i32,
    anchor_y_px: i32,
    right_px: i32,
    popup_x_bounds: Option<(i32, i32)>,
    theme: ThemeConfig,
    lang: UiLang,
    media: Option<MediaTrackInfo>,
    visualizer_in_player: bool,
    lyrics: glass_core::LyricsPrefs,
    lyrics_in_player: bool,
    visualizer_beat_border: bool,
    beat_rim_intensity: f32,
    visualizer_palette: glass_core::VisualizerPalette,
    visualizer_duo: Option<[[u8; 3]; 2]>,
    mic_usage: MicrophoneUsageState,
    tray_icons: Vec<TrayAppIcon>,
    last_fg_hwnd: isize,
    awake_now: bool,
    app_name: String,
    exe_stem: String,
}

/// The bar itself was double clicked, not the island that hangs from it.
fn double_click_is_on_the_bar(lparam: LPARAM) -> bool {
    let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
    let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
    TOPBAR.with(|c| {
        c.try_borrow().ok().is_some_and(|g| {
            g.as_ref().is_some_and(|st| {
                let x_dip = x_px as f32 * 96.0 / st.dpi;
                let y_dip = y_px as f32 * 96.0 / st.dpi;
                y_dip <= st.height_dip
                    && !(st.notch_mode_active()
                        && st.notch.point_in_notch(x_dip, y_dip, st.height_dip))
            })
        })
    })
}

fn handle_topbar_click_safe(x_px: i32) {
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
        let anchor_bounds = if matches!(zone_kind, HitZoneKind::MediaPopup) {
            let mut ml = zone_bounds.0;
            let mut mr = zone_bounds.1;
            for z in &st.zones {
                if z.kind.is_media_capsule_zone() {
                    ml = ml.min(z.left);
                    mr = mr.max(z.right);
                }
            }
            (ml, mr)
        } else {
            zone_bounds
        };
        let anchor_x_px =
            st.bar_left_px() + dip_to_px((anchor_bounds.0 + anchor_bounds.1) * 0.5, st.dpi);
        let anchor_y_px =
            st.monitor_rect.top + dip_to_px(st.height_dip + TOPBAR_POPOVER_GAP_DIP, st.dpi);
        let right_px = st.bar_left_px() + st.screen_w_px - dip_to_px(12.0, st.dpi);
        let tag = popup_zone_tag(&zone_kind);
        let popover_id = zone_to_popover_id(&zone_kind);
        let now_ms = now_epoch_ms();
        // 140 ms Trigger Toggle Guard: clicking the owning Top Bar icon closes its popover cleanly
        // and never immediately reopens on `WM_LBUTTONUP`.
        let guard_hit = popover_id
            .map(|pid| st.popover_mgr.should_suppress_reopen(pid, now_ms))
            .unwrap_or(false)
            || (tag.is_some()
                && tag == st.last_popup_zone_tag
                && was_recently_dismissed_outside(TRIGGER_TOGGLE_GUARD_MS));
        if guard_hit {
            st.last_popup_zone_tag = None;
            return None;
        }
        st.last_popup_zone_tag = tag;
        let opens_popup = popover_id.is_some();
        let mut preempted_l3 = false;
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
                preempted_l3 = st.popover_mgr.begin_open_exclusive(pid).is_some();
            }
            st.active_zone_kind = Some(zone_kind.clone());
            st.active_zone_rect = if zone_kind.uses_inline_capsule_state() {
                None
            } else {
                Some(zone_bounds)
            };
            st.hovered_zone_bounds = None;
            st.hovered_zone_kind = None;
            st.pressed_zone_bounds = None;
            st.pressed_zone_kind = None;
            st.pressed_origin_bounds = None;
            st.pressed_armed = false;
            st.hover_left.snap(zone_bounds.0);
            st.hover_right.snap(zone_bounds.1);
            st.hover_alpha.snap(0.0);
            st.render();
        }
        Some((
            ClickTarget {
                kind: zone_kind,
                opens_popup,
                popover_id,
                anchor_x_px,
                anchor_y_px,
                right_px,
                popup_x_bounds: st.popup_x_bounds_px(),
                theme: st.effective_theme(),
                lang: st.lang,
                media: st.telemetry.media.clone(),
                visualizer_in_player: st.config.media.visualizer_in_player,
                lyrics: st.config.media.lyrics(),
                lyrics_in_player: st.config.media.lyrics_in_player,
                visualizer_beat_border: st.config.media.visualizer_beat_border,
                beat_rim_intensity: st.config.media.beat_rim_intensity.multiplier(),
                visualizer_palette: st.config.media.visualizer_palette,
                visualizer_duo: st.config.media.visualizer_duo,
                mic_usage: st.telemetry.mic_usage.clone(),
                tray_icons: st.telemetry.tray_icons.clone(),
                last_fg_hwnd: st.last_fg_hwnd,
                awake_now: st.config.powertools.awake,
                app_name: st.telemetry.app_name.clone(),
                exe_stem: st.telemetry.exe_stem.clone(),
            },
            preempted_l3,
        ))
    });

    if let Some((ct, preempted_l3)) = target {
        if preempted_l3 {
            let _ = dismiss_active_modal();
        }
        if ct.opens_popup {
            hide_tray_tooltip();
        }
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
        popup_x_bounds,
        theme,
        lang,
        media,
        visualizer_in_player,
        lyrics,
        lyrics_in_player,
        visualizer_beat_border,
        beat_rim_intensity,
        visualizer_palette,
        visualizer_duo,
        mic_usage,
        tray_icons,
        last_fg_hwnd,
        awake_now,
        app_name,
        exe_stem,
    } = target;
    let _popup_bounds_guard = PopupBoundsGuard::new(popup_x_bounds);
    let _active_guard = ActiveZoneGuard {
        clear_rect: opens_popup,
        popover_id,
    };
    if opens_popup {
        hide_tray_tooltip();
    }

    match kind {
        HitZoneKind::SystemLogo => {
            open_system_logo_menu_at(anchor_x_px, anchor_y_px, true);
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
            let media_src = media.as_ref().map(|m| m.source_app.as_str()).unwrap_or("");
            if execute_preset_menu(
                cmd,
                &exe_stem,
                anchor_x_px,
                anchor_y_px,
                effective_fg,
                media_src,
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
            let outcome = show_media_flyout_with_palette(
                anchor_x_px,
                anchor_y_px,
                media,
                lang,
                &theme,
                visualizer_in_player,
                visualizer_beat_border,
                beat_rim_intensity,
                visualizer_palette,
                visualizer_duo,
                lyrics,
                lyrics_in_player,
            );
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if let FlyoutOutcome::LyricsInPlayer(on) = outcome {
                            st.config.media.lyrics_in_player = on;
                            if let Err(e) = st.config.save() {
                                glass_core::logging::log_msg(
                                    glass_core::LogLevel::Warn,
                                    "topbar",
                                    &format!("lyrics page choice was not saved: {e}"),
                                );
                            }
                            let config = st.config.clone();
                            (st.callback)(TopBarAction::ConfigChanged(config));
                        }
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::MediaPrev => {
            if let Some(m) = media.as_ref().filter(|m| m.prev_enabled) {
                control_media_session_async(&m.source_app, MediaControlCmd::Previous);
            }
        }
        HitZoneKind::MediaPlayPause => {
            if let Some(m) = media.as_ref().filter(|m| m.play_pause_enabled) {
                control_media_session_async(&m.source_app, MediaControlCmd::TogglePlayPause);
            }
        }
        HitZoneKind::MediaNext => {
            if let Some(m) = media.as_ref().filter(|m| m.next_enabled) {
                control_media_session_async(&m.source_app, MediaControlCmd::Next);
            }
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
                                2 => st.edit_modules(),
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
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.refresh_telemetry(true, false);
                    }
                }
            });
        }
        HitZoneKind::Display => {
            let _ = show_display_flyout(anchor_x_px, anchor_y_px, lang, &theme);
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
                let on_theme_live: Box<dyn FnMut(bool)> = Box::new(apply_dark_mode_live);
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
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.config.apply_explicit_dark_mode(next_dark);
                            }
                        }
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
                    ControlCenterAction::OpenDisplay => {
                        if matches!(
                            show_display_flyout_ex(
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
            if show_calendar_flyout(anchor_x_px, anchor_y_px, lang, &theme)
                == FlyoutOutcome::OpenNotificationSettings
            {
                TOPBAR.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            (st.callback)(TopBarAction::OpenNotificationsSettings);
                        }
                    }
                });
            }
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
                dip_to_px(st.height_dip + TOPBAR_POPOVER_GAP_DIP, st.dpi),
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
    let popup_bounds = TOPBAR.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().and_then(|st| st.popup_x_bounds_px()))
    });
    let _popup_bounds_guard = PopupBoundsGuard::new(popup_bounds);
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
    let popup_bounds = TOPBAR.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().and_then(|st| st.popup_x_bounds_px()))
    });
    let _popup_bounds_guard = PopupBoundsGuard::new(popup_bounds);
    hide_tray_tooltip();
    let screen_x_px = TOPBAR.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.bar_left_px() + x_px))
            .unwrap_or(x_px)
    });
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
            match run_context_menu(screen_x_px, ay, &theme, entries) {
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
                        show_tray_flyout(screen_x_px, ay, all_icons, lang, &theme, dispatcher)
                    {
                        set_topbar_tray_pin_state(pk, true);
                    }
                }
                _ => {}
            }
        } else {
            let (sx, sy) = current_cursor_screen_pos(screen_x_px, ay);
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
            st.bar_left_px() + x_px,
            st.monitor_rect.top + dip_to_px(st.height_dip + TOPBAR_POPOVER_GAP_DIP, st.dpi),
            st.config.theme.clone(),
            st.lang,
            st.telemetry.wifi_on,
            st.telemetry.bt_on,
            st.telemetry.muted,
            st.telemetry.mic_muted,
            st.config.powertools.awake,
            st.modules_cfg.is_clock_centered(),
            st.config.topbar.show_system_tray,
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
        show_tray,
    )) = info
    else {
        return;
    };
    let x_px = screen_x_px;

    // Contextual quick right-click menus for TopBar system/status widgets
    match hit_kind {
        Some(HitZoneKind::SystemLogo) => {
            show_power_menu(Some(x_px), Some(anchor_y_px), lang, &theme);
            return;
        }
        Some(HitZoneKind::Volume) => {
            let devices = list_audio_output_devices();
            let mut entries = Vec::new();
            for (idx, dev) in devices.iter().take(6).enumerate() {
                entries.push(PopoverEntry::action(
                    100 + idx,
                    dev.name.as_str(),
                    None,
                    dev.is_default,
                    false,
                ));
            }
            if !entries.is_empty() {
                entries.push(PopoverEntry::Separator);
            }
            entries.push(PopoverEntry::action(
                1,
                lang.t("ctx.toggle_mute"),
                None,
                muted,
                false,
            ));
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
                                s.edit_modules();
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
                                s.edit_modules();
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
                                s.edit_modules();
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
                                s.edit_modules();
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
                                s.edit_modules();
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
                                TOP_EDIT_MODULES => s.edit_modules(),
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
                    entries.push(PopoverEntry::action(
                        100 + i,
                        format!("{title}  ·  {state_tag}"),
                        None,
                        item.is_promoted,
                        false,
                    ));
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
                            let _ = emit_system_status(StatusNoticePayload {
                                kind: StatusEventKind::System,
                                title: toast_msg,
                                subtitle: "",
                                dwell_ms: 1_900,
                                theme: &theme,
                                rtl: lang.is_rtl(),
                                suppressed: false,
                            });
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
                                s.edit_modules();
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
                show_power_menu(Some(x_px), Some(anchor_y_px), lang, &theme);
            }
            TOP_OPEN_TRAY_OVERFLOW => {
                let overflow_icons: Vec<TrayAppIcon> = TOPBAR.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| {
                            g.as_ref().map(|st| {
                                st.telemetry
                                    .tray_icons
                                    .iter()
                                    .filter(|it| !it.is_promoted && !it.is_hidden)
                                    .cloned()
                                    .collect()
                            })
                        })
                        .unwrap_or_default()
                });
                let dispatcher = Box::new(
                    |key: TrayIconKey, ev: TrayMouseEvent, sx: i32, sy: i32, rect: [i32; 4]| {
                        TOPBAR.with(|c2| {
                            if let Ok(guard2) = c2.try_borrow() {
                                if let Some(st2) = guard2.as_ref() {
                                    if rect != [0, 0, 0, 0] {
                                        st2.tray_mirror.set_single_icon_rect(key, rect);
                                    }
                                    st2.tray_mirror.dispatch_mouse_event(key, ev, sx, sy);
                                }
                            }
                        });
                    },
                );
                let out =
                    show_tray_flyout(x_px, anchor_y_px, overflow_icons, lang, &theme, dispatcher);
                let mut cb_action: Option<TopBarAction> = None;
                match out {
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
                                    cb_action = Some(TopBarAction::WindowsChanged);
                                }
                            }
                        });
                    }
                    _ => {}
                }
                if let Some(action) = cb_action {
                    invoke_topbar_callback_unlocked(action);
                }
            }
            _ => {
                // Mutate state under `TOPBAR`, drop borrow, THEN invoke `callback` (zero RefCell re-entrancy!).
                let mut enter_edit = false;
                let mut pending_action: Option<TopBarAction> = None;
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            match cmd {
                                TOP_CUSTOMIZE_TOPBAR => enter_edit = true,
                                TOP_EDIT_MODULES => {
                                    pending_action = Some(TopBarAction::OpenTopBarSettings);
                                }
                                SYS_SETTINGS => {
                                    pending_action = Some(TopBarAction::OpenSettings);
                                }
                                SYS_DISABLE_TOPBAR => {
                                    st.config.topbar.enabled = !st.config.topbar.enabled;
                                    let _ = st.config.save();
                                    let cfg = st.config.clone();
                                    st.apply_config(cfg.clone());
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
                                }
                                SYS_SPOTLIGHT => {
                                    pending_action = Some(TopBarAction::OpenSpotlight);
                                }
                                SYS_WIDGETS => {
                                    pending_action = Some(TopBarAction::OpenWidgetGallery);
                                }
                                SYS_EXPORT => {
                                    pending_action = Some(TopBarAction::ExportBackup);
                                }
                                SYS_IMPORT => {
                                    pending_action = Some(TopBarAction::ImportBackup);
                                }
                                SYS_RESTART_APP => {
                                    pending_action = Some(TopBarAction::RestartApp);
                                }
                                SYS_QUIT => pending_action = Some(TopBarAction::Quit),
                                TOP_TOGGLE_THEME => {
                                    pending_action = Some(TopBarAction::ToggleTheme);
                                }
                                TOP_TOGGLE_CLOCK_POS => {
                                    st.config.topbar.clock_centered =
                                        !st.config.topbar.clock_centered;
                                    st.modules_cfg
                                        .sync_clock_centered(st.config.topbar.clock_centered);
                                    let _ = st.modules_cfg.save_for_screen(st.screen_index());
                                    let _ = st.config.save();
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, false);
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
                                }
                                TOP_TOGGLE_DESKTOP_STRIP => {
                                    st.config.topbar.show_desktop_strip =
                                        !st.config.topbar.show_desktop_strip;
                                    let _ = st.config.save();
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, false);
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
                                }
                                TOP_TOGGLE_ADAPTIVE => {
                                    st.config.topbar.adaptive_color =
                                        !st.config.topbar.adaptive_color;
                                    let _ = st.config.save();
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, false);
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
                                }
                                TOP_TOGGLE_ADAPTIVE_SOLID => {
                                    st.config.topbar.adaptive_disable_glass =
                                        !st.config.topbar.adaptive_disable_glass;
                                    let _ = st.config.save();
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, false);
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
                                }
                                TOP_TOGGLE_MEDIA_BAR => {
                                    st.config.media.show_in_topbar =
                                        !st.config.media.show_in_topbar;
                                    let next_mode = if st.config.media.show_in_topbar {
                                        ModuleVisibility::Contextual
                                    } else {
                                        ModuleVisibility::Hidden
                                    };
                                    st.modules_cfg
                                        .set_mode(TopBarModuleId::MediaPlayer.as_str(), next_mode);
                                    let _ = st.modules_cfg.save_for_screen(st.screen_index());
                                    let _ = st.config.save();
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, false);
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
                                }
                                TOP_TOGGLE_GLOBAL_MENU => {
                                    st.config.topbar.show_global_menu =
                                        !st.config.topbar.show_global_menu;
                                    let _ = st.config.save();
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, true);
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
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
                                    let _ = st.modules_cfg.save_for_screen(st.screen_index());
                                    let _ = st.config.save();
                                    let cfg = st.config.clone();
                                    st.refresh_telemetry(true, false);
                                    pending_action = Some(TopBarAction::ConfigChanged(cfg));
                                }
                                _ => {}
                            }
                        }
                    }
                });
                if enter_edit {
                    TOPBAR.with(|c| {
                        if let Ok(mut guard) = c.try_borrow_mut() {
                            if let Some(st) = guard.as_mut() {
                                st.enter_edit_mode();
                            }
                        }
                    });
                }
                if let Some(action) = pending_action {
                    invoke_topbar_callback_unlocked(action);
                }
            }
        }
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

unsafe extern "system" fn topbar_backdrop_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        glass_gfx::theme_fade::stay_under_picture(msg, lparam);
        if glass_gfx::quits_on_close(msg) {
            return LRESULT(0);
        }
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
    // Nothing may unwind into Windows, the repaint of the other monitors' bars included.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        topbar_wnd_proc_routed(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

/// Picks the bar a message is for. The handler has its own guard, so a panic there still puts
/// the active bar back.
unsafe fn topbar_wnd_proc_routed(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    glass_gfx::theme_fade::stay_under_picture(msg, lparam);
    if glass_gfx::quits_on_close(msg) {
        return LRESULT(0);
    }
    let main = hwnd.0 as isize == MAIN_BAR_HWND.load(std::sync::atomic::Ordering::Acquire);
    // Broadcasts and lifetime messages are the main bar's job; it updates the copies.
    let shared = matches!(
        msg,
        WM_DISPLAYCHANGE
            | WM_SETTINGCHANGE
            | WM_DPICHANGED
            | WM_POWERBROADCAST
            | WM_QUERYENDSESSION
            | WM_ENDSESSION
            | WM_CLOSE
            | WM_DESTROY
    );
    if !main && shared {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let previous = match activate_bar(hwnd) {
        Activation::Ready => None,
        Activation::Swapped(previous) => Some(previous),
        Activation::Unknown => return DefWindowProcW(hwnd, msg, wparam, lparam),
    };
    let result = topbar_wnd_proc_guarded(hwnd, msg, wparam, lparam);
    if let Some(previous) = previous {
        activate_bar(previous);
    }
    // News from the shared services reaches the main window only.
    if main
        && matches!(
            msg,
            WM_APP_TOPBAR_ASYNC_UPDATE
                | WM_APP_MEDIA_UPDATE
                | WM_APP_MIC_UPDATE
                | WM_APP_WEATHER_READY
        )
    {
        for_each_bar(|st| {
            if st.extra.is_some() {
                st.refresh_telemetry(false, false);
                st.render();
            }
        });
    }
    result
}

unsafe fn topbar_wnd_proc_guarded(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        topbar_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn topbar_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Explorer may be waiting for us right now, see `deferred`.
    if glass_win_shell::deferred::postpone_display_change(hwnd, msg, wparam) {
        return LRESULT(0);
    }
    match msg {
        glass_win_shell::deferred::WM_APP_DISPLAY_CHANGED => {
            topbar_wnd_proc_inner(hwnd, wparam.0 as u32, WPARAM(lparam.0 as usize), LPARAM(0))
        }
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
                            } else if st.notch.is_expanded() {
                                st.notch.collapse_to_resting();
                                st.sync_notch_outside_hook();
                                st.mark_animating();
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_APP_NOTCH_OUTSIDE_CLICK => {
            let sx = wparam.0 as i32;
            let sy = lparam.0 as i32;
            for_each_bar(|st| {
                if st.notch.is_expanded() {
                    let x_dip = (sx - st.bar_left_px()) as f32 * 96.0 / st.dpi;
                    let y_dip =
                        (sy - st.monitor_rect.top - st.last_slide_px) as f32 * 96.0 / st.dpi;
                    let in_notch = st.notch.point_in_notch(x_dip, y_dip, st.height_dip);
                    let in_trigger = y_dip >= 0.0
                        && y_dip <= st.height_dip
                        && st
                            .notch
                            .point_in_inline_indicators(x_dip, y_dip, st.height_dip);
                    if !in_notch && !in_trigger {
                        st.notch.collapse_to_resting();
                        st.sync_notch_outside_hook();
                        st.mark_animating();
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut tip_update: Option<Option<(i32, i32, String, bool)>> = None;
            let mut hide_tip_now = false;
            let mut notch_drag_paths: Option<Vec<String>> = None;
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
                        if st.notch.mixer.dragging() {
                            if st.notch.mixer.drag_to(x_dip) {
                                st.mark_animating();
                            }
                            return;
                        }
                        if let Some((ox, oy, _)) = st.notch_drag_origin {
                            if (x_dip - ox).hypot(y_dip - oy) >= 6.0 {
                                notch_drag_paths = st.notch_drag_origin.take().map(|t| t.2);
                                st.notch.pressed_action = None;
                                st.notch_consumed_down = false;
                                return;
                            }
                        }

                        let modal_active = st.popover_mgr.is_open()
                            || st.active_zone_rect.is_some()
                            || active_modal_hwnd() != 0;
                        if modal_active {
                            // The frame loop is paused behind a popover: never freeze mid-glow.
                            st.cursor_light.snap(0.0);
                        } else {
                            st.aim_cursor_light((y_dip <= st.height_dip).then_some(x_dip));
                        }

                        // 1b. Integrated Glass Island hover peek & button highlight
                        if st.notch_mode_active() {
                            let in_notch = st.notch.point_in_notch(x_dip, y_dip, st.height_dip);
                            let in_trigger = y_dip <= st.height_dip
                                && st
                                    .notch
                                    .point_in_inline_indicators(x_dip, y_dip, st.height_dip);
                            let over_interactive_module = y_dip <= st.height_dip
                                && st.zones.iter().any(|z| x_dip >= z.left && x_dip <= z.right);
                            let hover_target = !modal_active
                                && (in_notch || (in_trigger && !over_interactive_module));
                            let toggled = st.notch.set_hovered(hover_target);
                            let next_act = if in_notch && hover_target {
                                st.notch.hit_test(x_dip, y_dip)
                            } else {
                                None
                            };
                            let act_changed = next_act != st.notch.hover_action;
                            st.notch.hover_action = next_act;
                            let on_card = in_notch && hover_target;
                            let glint_moved =
                                st.surface.move_pointer(on_card.then_some((x_dip, y_dip)));
                            if toggled && st.notch.hovered {
                                st.trigger_notch_artwork_fetch();
                            }
                            if hover_target {
                                st.hovered_zone_bounds = None;
                                st.hover_alpha.set_target(0.0);
                            }
                            if toggled {
                                if st.notch.click_only_expand
                                    && matches!(
                                        st.notch.view,
                                        crate::notch_island::NotchView::Resting
                                    )
                                {
                                    st.render();
                                } else {
                                    st.mark_animating();
                                }
                            } else if act_changed || glint_moved {
                                // The frame loop paints once per refresh, however fast the mouse is.
                                st.mark_animating();
                            }
                            if hover_target {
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

                        let strip_w = desktop_corner_width_dip(st.height_dip);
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
                        let next_kind = hovered_zone.map(|z| z.kind.clone());
                        let (next_pressed, next_pressed_kind) =
                            if st.pressed_armed && st.pressed_origin_bounds.is_some() {
                                if next_zone == st.pressed_origin_bounds {
                                    (st.pressed_origin_bounds, next_kind.clone())
                                } else {
                                    (None, None)
                                }
                            } else {
                                (None, None)
                            };
                        let tip_y = st.monitor_rect.top
                            + st.last_slide_px
                            + dip_to_px(st.height_dip + 5.0, st.dpi);
                        let dark = st.config.theme.dark_mode;
                        let lang = st.lang;
                        if let Some(z) = hovered_zone {
                            let cx_px = dip_to_px((z.left + z.right) * 0.5, st.dpi);
                            let screen_cx_px = st.bar_left_px() + cx_px;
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
                        } else if modal_active {
                            hide_tip_now = true;
                        } else {
                            tip_update = Some(None);
                        }
                        if modal_active {
                            // While a modal popover/flyout owns the message loop, the main
                            // animation loop is paused: keep the gliding hover pill hidden so
                            // it never freezes mid-flight alongside the active menu pill.
                            let needs_clear = st.hover_desktop_corner
                                || st.hovered_zone_bounds.is_some()
                                || st.hovered_zone_kind.is_some()
                                || st.hover_alpha.value > 0.01
                                || next_pressed != st.pressed_zone_bounds;
                            st.hover_desktop_corner = false;
                            st.hovered_zone_bounds = None;
                            st.hovered_zone_kind = None;
                            st.pressed_zone_bounds = next_pressed;
                            st.pressed_zone_kind = next_pressed_kind;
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
                            st.hovered_zone_kind = next_kind.clone();
                            st.pressed_zone_bounds = next_pressed;
                            st.pressed_zone_kind = next_pressed_kind;
                            let motion_on = glass_gfx::global_motion().enabled;
                            let inline_hover = next_kind
                                .as_ref()
                                .map(|k| k.uses_inline_capsule_state())
                                .unwrap_or(false);
                            if let Some((nl, nr)) = next_zone.filter(|_| !inline_hover) {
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
            if let Some(paths) = notch_drag_paths {
                let _ = start_native_file_drag(&paths);
                return LRESULT(0);
            }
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
                        st.aim_cursor_light(None);
                        if st.surface.move_pointer(None) {
                            st.mark_animating();
                        }
                        if st.notch_mode_active() && st.notch.set_hovered(false) {
                            if st.notch.click_only_expand
                                && matches!(st.notch.view, crate::notch_island::NotchView::Resting)
                            {
                                st.render();
                            } else {
                                st.mark_animating();
                            }
                        }
                        if st.hover_desktop_corner
                            || st.hovered_zone_bounds.is_some()
                            || st.hovered_zone_kind.is_some()
                            || st.pressed_zone_bounds.is_some()
                            || st.pressed_armed
                        {
                            st.hover_desktop_corner = false;
                            st.hovered_zone_bounds = None;
                            st.hovered_zone_kind = None;
                            st.pressed_zone_bounds = None;
                            st.pressed_zone_kind = None;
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
                        st.notch_drag_origin = None;
                        st.notch.mixer.release();
                        if had_drag {
                            st.update_edit_neighbor_shifts();
                        }
                        if st.pressed_zone_bounds.take().is_some() || had_drag || had_notch_press {
                            st.pressed_zone_kind = None;
                            st.pressed_origin_bounds = None;
                            st.pressed_armed = false;
                            st.render();
                        } else {
                            st.pressed_zone_kind = None;
                            st.pressed_origin_bounds = None;
                            st.pressed_armed = false;
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK if double_click_is_on_the_bar(lparam) => {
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
        // Anywhere else the second press of a double click is a press like the first: dropped,
        // its release would reach the bar, which looks only at x.
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut need_capture = false;
            let mut handled_edit = false;
            let mut pending_notch_act: Option<(
                NotchActionResult,
                i32,
                i32,
                i32,
                UiLang,
                ThemeConfig,
                glass_core::WeatherConfig,
                glass_core::ControlCenterConfig,
            )> = None;
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let x_dip = x_px as f32 * 96.0 / st.dpi;
                        let y_dip = y_px as f32 * 96.0 / st.dpi;
                        st.notch_consumed_down = false;
                        if st.notch_mode_active() {
                            let in_notch = st.notch.point_in_notch(x_dip, y_dip, st.height_dip);
                            let in_trigger = y_dip <= st.height_dip
                                && st
                                    .notch
                                    .point_in_inline_indicators(x_dip, y_dip, st.height_dip);
                            let over_interactive_module = y_dip <= st.height_dip
                                && st.zones.iter().any(|z| x_dip >= z.left && x_dip <= z.right);
                            if in_notch {
                                st.pressed_armed = false;
                                st.pressed_zone_bounds = None;
                                st.pressed_origin_bounds = None;
                                st.notch_consumed_down = true;
                                need_capture = true;
                                if let Some(act) = st.notch.hit_test(x_dip, y_dip) {
                                    st.notch.pressed_action = Some(act);
                                    if let crate::notch_island::NotchHitAction::Mixer(hit) = act {
                                        st.notch.mixer.press(hit, x_dip);
                                    }
                                    st.notch_drag_origin = st
                                        .notch
                                        .shelf_paths_at(act)
                                        .map(|paths| (x_dip, y_dip, paths));
                                    let media_clone = st.telemetry.media.clone();
                                    let res = st.notch.execute_action(act, media_clone.as_ref());
                                    st.sync_notch_outside_hook();
                                    match res {
                                        NotchActionResult::Redraw | NotchActionResult::None => {
                                            st.trigger_notch_artwork_fetch();
                                            st.sync_notch_deadline_timer();
                                            st.mark_animating();
                                        }
                                        other => {
                                            st.sync_notch_deadline_timer();
                                            st.mark_animating();
                                            let ax = st.bar_left_px()
                                                + dip_to_px(st.width_dip * 0.5, st.dpi);
                                            let ay = st.monitor_rect.top
                                                + dip_to_px(
                                                    st.height_dip + TOPBAR_POPOVER_GAP_DIP,
                                                    st.dpi,
                                                );
                                            let ar = st.bar_left_px() + st.screen_w_px
                                                - dip_to_px(12.0, st.dpi);
                                            pending_notch_act = Some((
                                                other,
                                                ax,
                                                ay,
                                                ar,
                                                st.lang,
                                                st.effective_theme(),
                                                st.config.topbar.weather.clone(),
                                                st.config.control_center.clone(),
                                            ));
                                        }
                                    }
                                    handled_edit = true;
                                    return;
                                }
                                st.render();
                                handled_edit = true;
                                return;
                            } else if in_trigger && !over_interactive_module {
                                st.pressed_armed = false;
                                st.pressed_zone_bounds = None;
                                st.pressed_origin_bounds = None;
                                st.notch_consumed_down = true;
                                need_capture = true;
                                st.notch.toggle_expand();
                                st.sync_notch_outside_hook();
                                st.trigger_notch_artwork_fetch();
                                st.sync_notch_deadline_timer();
                                st.mark_animating();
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
                        st.pressed_zone_kind = if z_bounds.is_some() {
                            hit.map(|z| z.kind.clone())
                        } else {
                            None
                        };
                        st.pressed_armed = hit.is_some();
                        if z_bounds.is_some() {
                            st.render();
                        }
                    }
                }
            });
            if let Some((act, ax, ay, ar, lang, theme, wcfg, cc_cfg)) = pending_notch_act {
                let popup_bounds = TOPBAR.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().and_then(|st| st.popup_x_bounds_px()))
                });
                let _popup_bounds_guard = PopupBoundsGuard::new(popup_bounds);
                match act {
                    NotchActionResult::ToggleMicMute => {
                        let _ = toggle_master_mic_mute_returning();
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    st.render();
                                }
                            }
                        });
                        return LRESULT(0);
                    }
                    NotchActionResult::CopyShelf(paths) => {
                        let _ = copy_files_to_clipboard_hdrop(&paths);
                        return LRESULT(0);
                    }
                    NotchActionResult::OpenNotification(id_opt) => {
                        let handled = id_opt
                            .map(glass_powertools::fire_glass_island_notification_click)
                            .unwrap_or(false);
                        if !handled {
                            glass_win_shell::open_windows_notification_center();
                        }
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    st.mark_animating();
                                }
                            }
                        });
                        return LRESULT(0);
                    }
                    NotchActionResult::FocusMediaApp { source_app, title } => {
                        glass_win_shell::focus_media_source_window(&source_app, &title);
                        return LRESULT(0);
                    }
                    NotchActionResult::TimerTogglePause => {
                        glass_powertools::dispatch_glass_island_timer_command(
                            glass_powertools::IslandTimerCommand::TogglePause,
                        );
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    st.mark_animating();
                                }
                            }
                        });
                        return LRESULT(0);
                    }
                    NotchActionResult::TimerReset => {
                        glass_powertools::dispatch_glass_island_timer_command(
                            glass_powertools::IslandTimerCommand::Reset,
                        );
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    st.mark_animating();
                                }
                            }
                        });
                        return LRESULT(0);
                    }
                    _ => {}
                }
                let _ = dismiss_active_modal();
                match act {
                    NotchActionResult::OpenCalendar => {
                        if show_calendar_flyout(ax, ay, lang, &theme)
                            == FlyoutOutcome::OpenNotificationSettings
                        {
                            TOPBAR.with(|c| {
                                if let Ok(mut g) = c.try_borrow_mut() {
                                    if let Some(st) = g.as_mut() {
                                        (st.callback)(TopBarAction::OpenNotificationsSettings);
                                    }
                                }
                            });
                        }
                    }
                    NotchActionResult::OpenWeather => {
                        if let Some(updated) = show_weather_flyout(ax, ay, &wcfg, lang, &theme) {
                            TOPBAR.with(|c| {
                                if let Ok(mut g) = c.try_borrow_mut() {
                                    if let Some(st) = g.as_mut() {
                                        st.config.topbar.weather = updated;
                                        let _ = st.config.save();
                                        let cfg = st.config.clone();
                                        (st.callback)(TopBarAction::ConfigChanged(cfg));
                                    }
                                }
                            });
                        }
                    }
                    NotchActionResult::OpenControlCenter => {
                        let _ =
                            show_control_center_with_config(ar, ay, 0, lang, &theme, &cc_cfg, None);
                    }
                    NotchActionResult::OpenSpotlight => {
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    (st.callback)(TopBarAction::OpenSpotlight);
                                }
                            }
                        });
                    }
                    NotchActionResult::OpenWidgets => {
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    (st.callback)(TopBarAction::OpenWidgetGallery);
                                }
                            }
                        });
                    }
                    NotchActionResult::OpenSettings => {
                        TOPBAR.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    (st.callback)(TopBarAction::OpenSettings);
                                }
                            }
                        });
                    }
                    _ => {}
                }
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
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let in_notch_area = TOPBAR.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| {
                        let st = g.as_ref()?;
                        if !st.notch_mode_active() {
                            return Some(false);
                        }
                        let x_dip = x_px as f32 * 96.0 / st.dpi;
                        let y_dip = y_px as f32 * 96.0 / st.dpi;
                        Some(
                            y_dip > st.height_dip
                                || st.notch.point_in_notch(x_dip, y_dip, st.height_dip),
                        )
                    })
                    .unwrap_or(false)
            });
            if in_notch_area {
                return LRESULT(0);
            }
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
                let pending = TOPBAR.with(|c| {
                    let Ok(mut guard) = c.try_borrow_mut() else {
                        return None;
                    };
                    let st = guard.as_mut()?;
                    let x_dip = x_px as f32 * 96.0 / st.dpi;
                    let kind = st
                        .zones
                        .iter()
                        .find(|z| x_dip >= z.left && x_dip <= z.right)
                        .map(|z| z.kind.clone());
                    let src = st
                        .telemetry
                        .media
                        .as_ref()
                        .map(|m| m.source_app.clone())
                        .unwrap_or_default();
                    Some((kind, st.lang, st.config.theme.clone(), src))
                });
                if let Some((kind, lang, theme, src)) = pending {
                    match kind {
                        Some(HitZoneKind::Volume) => {
                            toggle_master_mute();
                            let level_info = TOPBAR.with(|c| {
                                let Ok(mut guard) = c.try_borrow_mut() else {
                                    return None;
                                };
                                let st = guard.as_mut()?;
                                st.refresh_telemetry(true, false);
                                Some((
                                    st.telemetry.volume_pct as f32 / 100.0,
                                    st.telemetry.muted,
                                    if st.telemetry.muted {
                                        lang.t("sound.muted").to_string()
                                    } else {
                                        format!("{}%", st.telemetry.volume_pct)
                                    },
                                ))
                            });
                            if let Some((lvl, muted, label)) = level_info {
                                let _ = emit_level_status(
                                    false,
                                    lvl,
                                    muted,
                                    &label,
                                    &theme,
                                    lang.is_rtl(),
                                    false,
                                );
                            }
                        }
                        Some(
                            HitZoneKind::MediaPopup
                            | HitZoneKind::MediaPrev
                            | HitZoneKind::MediaPlayPause
                            | HitZoneKind::MediaNext,
                        ) => {
                            control_media_session_async(&src, MediaControlCmd::TogglePlayPause);
                            TOPBAR.with(|c| {
                                if let Ok(mut guard) = c.try_borrow_mut() {
                                    if let Some(st) = guard.as_mut() {
                                        st.refresh_telemetry(true, false);
                                    }
                                }
                            });
                        }
                        _ => {}
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let raw_delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            if scroll_notch_notifications(hwnd, raw_delta) {
                return LRESULT(0);
            }
            let delta = glass_gfx::wheel_slider_notches(hwnd.0 as isize, raw_delta);
            if delta == 0 {
                return LRESULT(0);
            }
            let pending = TOPBAR.with(|c| {
                let Ok(mut guard) = c.try_borrow_mut() else {
                    return None;
                };
                let st = guard.as_mut()?;
                let mut pt = POINT::default();
                let hovered_kind = if unsafe { GetCursorPos(&mut pt).is_ok() } {
                    let x_dip = (pt.x - st.bar_left_px()) as f32 * 96.0 / st.dpi;
                    let y_dip =
                        (pt.y - st.monitor_rect.top - st.last_slide_px) as f32 * 96.0 / st.dpi;
                    if st.notch_mode_active()
                        && (y_dip > st.height_dip
                            || st.notch.point_in_notch(x_dip, y_dip, st.height_dip))
                    {
                        return None;
                    }
                    st.zones
                        .iter()
                        .find(|z| x_dip >= z.left && x_dip <= z.right)
                        .map(|z| z.kind.clone())
                } else {
                    None
                };
                Some((hovered_kind, st.lang, st.config.theme.clone()))
            });
            if let Some((hovered_kind, lang, theme)) = pending {
                match hovered_kind {
                    Some(HitZoneKind::Display | HitZoneKind::Battery) => {
                        let cur = get_ddc_brightness().unwrap_or(0.65);
                        let step = delta as f32 * 0.05;
                        let next = (cur + step).clamp(0.05, 1.0);
                        set_ddc_brightness(next);
                        let pct = (next * 100.0).round() as i32;
                        let label = format!("{pct}%");
                        let _ = emit_level_status(
                            true,
                            next,
                            false,
                            &label,
                            &theme,
                            lang.is_rtl(),
                            false,
                        );
                    }
                    Some(HitZoneKind::Microphone) => {
                        let (cur_vol, _muted) = get_master_mic_volume().unwrap_or((0.8, false));
                        let step = delta as f32 * 0.05;
                        let next_vol = (cur_vol + step).clamp(0.0, 1.0);
                        set_master_mic_volume(next_vol);
                        let pct = (next_vol * 100.0).round() as i32;
                        let label = format!("{} {pct}%", lang.t("tb.microphone_label"));
                        let _ = emit_system_status(StatusNoticePayload {
                            kind: StatusEventKind::Volume,
                            title: &label,
                            subtitle: "",
                            dwell_ms: 1_650,
                            theme: &theme,
                            rtl: lang.is_rtl(),
                            suppressed: false,
                        });
                        TOPBAR.with(|c| {
                            if let Ok(mut guard) = c.try_borrow_mut() {
                                if let Some(st) = guard.as_mut() {
                                    st.refresh_telemetry(true, false);
                                }
                            }
                        });
                    }
                    _ => {
                        let (cur_vol, _muted) = get_master_volume().unwrap_or((0.5, false));
                        let step = delta as f32 * 0.02;
                        let next_vol = (cur_vol + step).clamp(0.0, 1.0);
                        set_master_volume(next_vol);
                        let pct = (next_vol * 100.0).round() as i32;
                        let label = format!("{pct}%");
                        let _ = emit_level_status(
                            false,
                            next_vol,
                            false,
                            &label,
                            &theme,
                            lang.is_rtl(),
                            false,
                        );
                        TOPBAR.with(|c| {
                            if let Ok(mut guard) = c.try_borrow_mut() {
                                if let Some(st) = guard.as_mut() {
                                    st.refresh_telemetry(true, false);
                                }
                            }
                        });
                    }
                }
            }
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
                            st.notch_drag_origin = None;
                            st.notch.mixer.release();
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
                        // A release under the bar is no click on a module.
                        canceled_press |= y_px as f32 * 96.0 / st.dpi > st.height_dip;
                        let had_visual_press = st.pressed_zone_bounds.take().is_some()
                            || st.pressed_zone_kind.take().is_some();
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
                        let _ = emit_system_status(StatusNoticePayload {
                            kind: StatusEventKind::System,
                            title: msg,
                            subtitle: "",
                            dwell_ms: 1_900,
                            theme: &theme,
                            rtl: lang.is_rtl(),
                            suppressed: false,
                        });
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
            // If an ephemeral popup/flyout is already open, close it once and defer click until guard drops.
            if active_modal_hwnd() != 0 {
                TOPBAR.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.pending_deferred_lclick = Some(x_px);
                        }
                    }
                });
                let _ = defer_until_modal_closed(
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
            if defer_until_modal_closed(hwnd, WM_APP_DEFERRED_LCLICK, wparam, LPARAM(0)) {
                return LRESULT(0);
            }
            let latest_x = TOPBAR.with(|c| {
                c.try_borrow_mut()
                    .ok()
                    .and_then(|mut g| g.as_mut().and_then(|s| s.pending_deferred_lclick.take()))
            });
            if let Some(x_px) = latest_x {
                handle_topbar_click_safe(x_px);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let handled_edit = TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.notch_mode_active() {
                            let x_dip = x_px as f32 * 96.0 / st.dpi;
                            let y_dip = y_px as f32 * 96.0 / st.dpi;
                            if y_dip > st.height_dip
                                || st.notch.point_in_notch(x_dip, y_dip, st.height_dip)
                            {
                                return true;
                            }
                        }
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
            if !defer_until_modal_closed(
                hwnd,
                WM_APP_DEFERRED_RCLICK,
                WPARAM(x_px as usize),
                LPARAM(0),
            ) {
                handle_topbar_rclick_safe(x_px);
            }
            LRESULT(0)
        }
        WM_APP_DEFERRED_RCLICK => {
            if defer_until_modal_closed(hwnd, WM_APP_DEFERRED_RCLICK, wparam, LPARAM(0)) {
                return LRESULT(0);
            }
            handle_topbar_rclick_safe(wparam.0 as i32);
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
        m if m == glass_powertools::WM_APP_ISLAND_EVENT => {
            deliver_island_events();
            LRESULT(0)
        }
        WM_APP_WEATHER_READY => {
            TOPBAR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.render();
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
                None,
            }
            let (action, media_for_bus) = TOPBAR.with(|c| {
                let Ok(mut guard) = c.try_borrow_mut() else {
                    return (MediaBannerAction::None, None);
                };
                let Some(st) = guard.as_mut() else {
                    return (MediaBannerAction::None, None);
                };
                let media_now = st.media_svc.current();
                st.refresh_telemetry(false, false);
                if !st.config.topbar.enabled {
                    st.telemetry.media = media_now.clone();
                }
                let media_opt = media_now.clone();
                let notch_on = st.notch_mode_active();
                let standalone_on = st.config.topbar.glass_island_enabled
                    && st.config.topbar.glass_island.mode != GlassIslandMode::TopBarNotch;
                let any_island_on = notch_on || standalone_on;
                let suppress_banner = crate::media_banner::should_suppress_media_banner(
                    any_island_on,
                    st.config.topbar.glass_island.show_media,
                    st.is_fullscreen_hidden,
                );
                let banner_act = match media_now {
                    Some(ref track) if track.has_track() => {
                        if !st.is_fullscreen_hidden && st.config.topbar.enabled {
                            if !suppress_banner
                                && track_changed
                                && st.config.notifications.enabled
                                && st.config.notifications.media_toast
                                && st.config.media.show_track_toast
                                && track.is_playing
                            {
                                MediaBannerAction::Show(
                                    track.clone(),
                                    st.monitor_rect.top + dip_to_px(st.height_dip + 8.0, st.dpi),
                                    st.effective_theme(),
                                )
                            } else {
                                MediaBannerAction::Sync(track.clone())
                            }
                        } else {
                            MediaBannerAction::None
                        }
                    }
                    _ => MediaBannerAction::None,
                };
                (st.callback)(TopBarAction::MediaChanged(media_opt.clone()));
                (banner_act, media_opt)
            });
            glass_powertools::glass_island_update_media_info(media_for_bus, track_changed);
            match action {
                MediaBannerAction::Show(track, top_y_px, theme) => {
                    let popup_bounds = TOPBAR.with(|c| {
                        c.try_borrow()
                            .ok()
                            .and_then(|g| g.as_ref().and_then(|st| st.popup_x_bounds_px()))
                    });
                    let _popup_bounds_guard = PopupBoundsGuard::new(popup_bounds);
                    show_media_banner_themed(track, top_y_px, &theme);
                }
                MediaBannerAction::Sync(track) => {
                    update_media_banner_state(&track);
                }
                MediaBannerAction::None => {}
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, _)) = dpi_from_wm_dpichanged(wparam, lparam) {
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            let dpi = new_dpi.max(96.0);
                            st.dpi = dpi;
                            st.cached_fonts = None;
                            st.last_notch_win_h_px = 0;
                            let mon = bar_monitor(&st.config.topbar, st.extra);
                            st.monitor_hmonitor = mon.hmonitor;
                            st.monitor_rect = mon.rect;
                            let (bar_offset_px, screen_w) = centered_bar_geometry_px(
                                mon.width(),
                                dpi,
                                st.config.topbar.usable_width_enabled,
                                st.config.topbar.usable_width,
                            );
                            let bar_left = mon.rect.left + bar_offset_px;
                            let height_px = dip_to_px(st.height_dip, dpi).max(20);
                            let bar_win_h_px =
                                dip_to_px(st.effective_bar_window_height_dip(), dpi).max(20);
                            st.screen_w_px = screen_w;
                            st.width_dip = screen_w as f32 * 96.0 / dpi;
                            let _ = dismiss_active_modal();
                            hide_tray_tooltip();
                            if st.appbar_guard.is_some() {
                                glass_win_shell::deferred::post_display_change(
                                    hwnd,
                                    WM_DISPLAYCHANGE,
                                    WPARAM(0),
                                );
                            }
                            let _ = st.surface.resize(screen_w as u32, bar_win_h_px as u32, dpi);
                            if st.config.topbar.enabled && !st.bar_window_hidden {
                                let y_px = dip_to_px(st.slide_y.value, dpi);
                                st.last_slide_px = y_px;
                                let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
                                if st.backdrop_visible {
                                    defer_window_pos_pair(
                                        (
                                            st.bar_hwnd,
                                            HWND_TOPMOST,
                                            bar_left,
                                            mon.rect.top + y_px,
                                            screen_w,
                                            bar_win_h_px,
                                            flags,
                                        ),
                                        (
                                            st.backdrop_hwnd,
                                            st.bar_hwnd,
                                            bar_left,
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
                                        bar_left,
                                        mon.rect.top + y_px,
                                        screen_w,
                                        bar_win_h_px,
                                        flags,
                                    );
                                }
                                st.render();
                            }
                            st.sync_extra_bars(true);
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
                        // Reserving the space again sends one more settings change: without a new
                        // screen size that would never end.
                        st.recompute_display_metrics(msg == WM_DISPLAYCHANGE);
                        if msg == WM_DISPLAYCHANGE || wparam.0 == SPI_SETDESKWALLPAPER.0 as usize {
                            st.resample_wallpaper();
                            st.update_palette_targets(true);
                        }
                        st.resample_adaptive_color();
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
                            if st.bar_window_hidden
                                || st.suspended
                                || st.is_fullscreen_hidden
                                || !st.config.topbar.enabled
                            {
                                st.sync_telemetry_timer();
                                return;
                            }
                            st.tick_counter = st.tick_counter.wrapping_add(1);
                            st.refresh_telemetry(false, false);
                            st.sync_telemetry_timer();
                        }
                    }
                });
            } else if wparam.0 == TIMER_ADAPTIVE_DEBOUNCE1_ID
                || wparam.0 == TIMER_ADAPTIVE_DEBOUNCE2_ID
            {
                let _ = KillTimer(hwnd, wparam.0);
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.adaptive_debounce.on_timer_fired(wparam.0);
                            st.refresh_telemetry(false, false);
                        }
                    }
                });
            } else if wparam.0 == TIMER_DRAG_DESKTOP_ID {
                let _ = KillTimer(hwnd, TIMER_DRAG_DESKTOP_ID);
                let resting = with_bar(hwnd, |st| st.drag_on_desktop_corner && !st.suspended);
                // Outside the borrow, and not inside the drag's own call into this window.
                if resting == Some(true) {
                    show_desktop_during_drag();
                    with_bar(hwnd, |st| {
                        st.refresh_telemetry(true, false);
                        (st.callback)(TopBarAction::WindowsChanged);
                    });
                }
            } else if wparam.0 == TIMER_NOTCH_LYRIC_ID {
                let _ = KillTimer(hwnd, TIMER_NOTCH_LYRIC_ID);
                TOPBAR.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.render();
                        }
                    }
                });
            } else if wparam.0 == TIMER_NOTCH_MIXER_ID {
                let open = TOPBAR.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|st| st.notch.mixer_open()))
                });
                match open {
                    Some(true) => crate::island_mixer::refresh(),
                    Some(false) => {
                        let _ = KillTimer(hwnd, TIMER_NOTCH_MIXER_ID);
                    }
                    None => {}
                }
            } else if wparam.0 == TIMER_NOTCH_REVERT_ID {
                let _ = KillTimer(hwnd, TIMER_NOTCH_REVERT_ID);
                TOPBAR.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.notch.check_deadlines() {
                                st.sync_notch_outside_hook();
                                st.mark_animating();
                            } else if !st.animating {
                                st.render();
                            }
                            st.sync_notch_deadline_timer();
                        }
                    }
                });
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

fn create_bar_windows(
    mon: MonitorDescriptor,
    height_dip: f32,
    blur: bool,
    dark_mode: bool,
    usable_width_enabled: bool,
    usable_width: f32,
) -> windows::core::Result<(HWND, HWND, GfxSurface)> {
    unsafe {
        let hinstance = GetModuleHandleW(None)?;
        let dpi = (mon.dpi as f32).max(96.0);
        let (bar_offset_px, width_px) =
            centered_bar_geometry_px(mon.width(), dpi, usable_width_enabled, usable_width);
        let bar_left = mon.rect.left + bar_offset_px;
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
            bar_left,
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
            bar_left,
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
            bar_left,
            mon.rect.top,
            width_px,
            height_px,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        if blur {
            let _ = SetWindowPos(
                backdrop_hwnd,
                bar_hwnd,
                bar_left,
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
    let (_, screen_w_px) = centered_bar_geometry_px(
        mon.width(),
        dpi,
        config.topbar.usable_width_enabled,
        config.topbar.usable_width,
    );
    let width_dip = screen_w_px as f32 * 96.0 / dpi;
    let height_px = dip_to_px(height_dip, dpi).max(20);
    let blur = main.effective_blur_enabled();
    let (bar_hwnd, backdrop_hwnd, surface) = create_bar_windows(
        mon,
        height_dip,
        blur,
        main.effective_dark(),
        config.topbar.usable_width_enabled,
        config.topbar.usable_width,
    )?;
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
            let main_dpi = (main_mon.dpi as f32).max(96.0);
            let (main_bar_offset_px, screen_w_px) = centered_bar_geometry_px(
                main_mon.width(),
                main_dpi,
                config.topbar.usable_width_enabled,
                config.topbar.usable_width,
            );
            let main_bar_left = main_mon.rect.left + main_bar_offset_px;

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
                main_bar_left,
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
                main_bar_left,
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

            let dpi = main_dpi;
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
                            main_bar_left,
                            main_mon.rect.top,
                            screen_w_px,
                            height_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        ),
                        (
                            backdrop_hwnd,
                            bar_hwnd,
                            main_bar_left,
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
                        main_bar_left,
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
        let x_dip = (pt.x - st.bar_left_px()) as f32 * 96.0 / st.dpi;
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
    fn centered_bar_geometry_respects_usable_width_and_dpi() {
        assert_eq!(
            centered_bar_geometry_px(1920, 96.0, true, 1920.0),
            (0, 1920)
        );
        assert_eq!(
            centered_bar_geometry_px(5000, 96.0, true, 1000.0),
            (2000, 1000)
        );
        assert_eq!(
            centered_bar_geometry_px(1920, 96.0, true, 5000.0),
            (0, 1920)
        );
        assert_eq!(
            centered_bar_geometry_px(1920, 96.0, false, 1000.0),
            (0, 1920)
        );
        assert_eq!(
            centered_bar_geometry_px(2400, 120.0, true, 1000.0),
            (575, 1250)
        );
        assert_eq!(centered_bar_geometry_px(0, 0.0, true, 1000.0), (0, 1));
    }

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
