#![windows_subsystem = "windows"]

#[cfg(debug_assertions)]
mod modal_demo;

use glass_core::backup::{create_backup_zip, restore_backup, BackupCategory};
use glass_core::diagnostics::export_diagnostics_zip;
use glass_core::footprint::{collect_system_footprint_full, save_manifest};
use glass_core::logging::{log_msg, log_once, set_log_level};
use glass_core::meta::{build_bug_report_url, APP_NAME, APP_VERSION, GITHUB_FEATURE_REQUEST_URL};
use glass_core::paths::{self, PathInitOptions};
use glass_core::updater::{should_prompt_startup_update, UpdateCheckResult};
use glass_core::WinKeyTarget;
use glass_core::{
    bt_battery_key, hid_battery_key, low_battery_due, probe_cadence, record_battery, ProbeCadence,
    ProbeContext, PODS_SCAN_WINDOW,
};
use glass_core::{
    AppConfig, ConfigChangeSet, EventThrottle, GlassIslandMode, LogLevel, PerformanceProfile,
    PinnedApp, PowerToolsConfig, ThemeConfig, UiLang,
};
use glass_dock::{
    apply_dock_config_global, dock_needs_every_frame_global, is_dock_animating_global,
    step_dock_frame_global, DockAction, DockController,
};
use glass_launchpad::{close_launchpad_if_open, show_launchpad_themed, LaunchpadOutcome};
use glass_powertools::{
    apply_glass_island_config, apply_layout_indicator_config, clear_app_notification_banners,
    destroy_alt_tab_switcher, destroy_glass_island, destroy_layout_indicator,
    destroy_notification_banners, destroy_quick_look, destroy_spaces_snap, destroy_win_key_hook,
    dispatch_hotkey_with_config, emit_bluetooth_status, emit_level_status, emit_power_status,
    emit_system_status, emit_system_status_with_tone, forget_centered_window,
    glass_island_set_fullscreen_hidden, glass_island_show_notification,
    handle_banner_display_change, handle_banner_session_lock, handle_quick_look_ready,
    handle_quick_look_space_trigger, is_center_window_enabled, is_overlays_animating,
    maybe_auto_center_window, reinstall_input_hooks, reset_alt_tab_pending_open,
    schedule_layout_check, set_alt_tab_fullscreen_suppressed, set_glass_island_bt_devices_snapshot,
    set_glass_island_config_snapshot, set_glass_island_dock_clearance,
    set_glass_island_notification_callback, set_glass_island_standalone_active,
    set_glass_island_top_clearance, set_glass_island_transfer_snapshot, set_layout_change_callback,
    set_layout_indicator_fullscreen_hidden, set_notification_banner_callbacks,
    set_notification_banner_click_info_callback, set_notification_banner_fullscreen_hidden,
    set_notification_routing_config, set_overlay_wake_hwnd, set_win_key_fullscreen_suppressed,
    set_win_key_menu_enabled, set_win_key_session_locked, set_win_p_enabled, show_alt_tab_switcher,
    show_notification_banner_ex, show_spaces_grid_editor, show_update_offer_toast_themed,
    show_update_toast_themed, shutdown_input_hooks, spaces_snap_on_drag_end,
    spaces_snap_on_drag_start, step_overlays_frame, sync_spaces_snap_config,
    update_notification_banner_style, BannerPayload, IslandBluetoothCard, IslandPowerCard,
    IslandTransferSnapshot, LayoutIndicatorConfig, PowerToolsManager, SemanticBadgeTone,
    SpacesEditorOutcome, StatusEventKind, StatusNoticePayload, WM_APP_ALT_TAB_OPEN,
    WM_APP_ISLAND_EVENT, WM_APP_LAYOUT_OBSTACLES, WM_APP_POWERTOOL_HOTKEY, WM_APP_QUICK_LOOK_READY,
    WM_APP_QUICK_LOOK_SPACE, WM_APP_WIN_KEY_MENU, WM_APP_WIN_P,
};
use glass_settings_ui::{
    set_auto_start_update_download, set_cached_update_check, set_test_notification_handler,
    show_about_window_themed, show_settings_window_with_apply, SettingsOutcome, SettingsTab,
};
use glass_spotlight::{
    close_spotlight_if_open, close_start_if_open, is_spotlight_open, show_spotlight_themed,
    show_start, start_menu_monitor_rect, SpotlightOutcome, StartOutcome,
};
use glass_topbar::{
    apply_standalone_island_config_global, is_logo_menu_open,
    is_standalone_island_animating_global, is_topbar_animating_global,
    is_topbar_overlays_animating_global, open_system_logo_menu, refresh_topbar_wallpaper_global,
    step_standalone_island_frame_global, step_topbar_frame_global,
    step_topbar_overlays_frame_global, StandaloneIslandAction, StandaloneIslandController,
    TopBarAction, TopBarController,
};
use glass_widgets::{
    apply_widgets_config_global, is_widgets_animating_global, refresh_widgets_wallpaper_global,
    step_widgets_frame_global, widgets_need_every_frame_global, WidgetsAction, WidgetsController,
};
use glass_win_shell::{
    apply_staged_update_cli_with_options, check_for_updates_startup_sync, clean_uninstall,
    cleanup_recovery_state_for_current_process, connected_pods_product_ids, detect_os_lang,
    diagnose_autostart_status, dongle_mice, emergency_restore_shell, enforce_taskbar_hidden,
    enforce_taskbar_hidden_for_hwnd, force_restore_taskbar, fresh_pods_battery, gamepads,
    get_battery_info, get_battery_status_full, get_cached_bt_devices, get_connected_wifi_ssid,
    get_system_high_contrast_colors, get_system_specs, get_windows_build_number,
    handle_end_session_window_msg, is_any_foreground_fullscreen, is_applying_managed_work_area,
    is_autostart_enabled, is_energy_saver_effective, is_focus_dnd_active, is_foreground_fullscreen,
    is_high_contrast_enabled, is_monitor_fullscreen, is_monitor_in_fullscreen_game,
    is_os_reduced_motion_enabled, is_proximity_model, is_real_explorer_taskbar_hwnd,
    is_taskbar_hidden, is_windows_dark_theme_enabled, is_windows_transparency_enabled,
    launch_staged_updater, list_bluetooth_devices, on_worn_change, open_notification_target,
    open_url_in_browser, open_windows_notification_center, parse_acdc_power_source_broadcast,
    parse_display_state_broadcast, parse_energy_saver_broadcast,
    parse_monitor_brightness_broadcast, parse_wts_session_change, pick_export_zip_path,
    pick_import_backup_path, pods_worn, press_volume_key, prewarm_installed_apps_async,
    recover_stale_sessions, refresh_cached_pods, refresh_dongle_mice, refresh_gamepads,
    restore_all_hidden_tray_windows, restore_all_monitor_work_areas, reveal_file_in_explorer,
    run_watchdog_loop, set_autostart, set_mic_monitor_suspended, set_pods_wanted,
    set_process_eco_qos, set_tray_maint_interval_ms, set_tray_reader_suspended,
    should_emit_wifi_connect_notice, should_enable_eco_qos, should_suppress_local_brightness,
    shutdown_audio_thread_locals, shutdown_ear_pause, signal_clean_exit_event, spawn_relaunch,
    spawn_watchdog_for_current_process, stop_ear_pause, stop_pods_watch,
    sync_managed_monitor_work_areas, take_latest_hardware_volume, wait_for_explorer_shell_ready,
    watch_pods, without_listed, AutostartStatus, BtConnectionState, BtDeviceInfo, BtDeviceType,
    DisplayPowerState, DongleMouse, FileTransferMonitor, Gamepad, HardwareAudioMonitor,
    NativeTransferInfo, NativeTransferKind, NetworkStatusNotifyGuard, NotificationBridgeService,
    NotificationCategory, OcclusionMode, PerMonitorOcclusionEngine, PowerSettingNotifyGuard,
    PowerSourceState, SessionLockEvent, SessionNotifyGuard, SystemToggleWatcher, ToggleChange,
    VolumeKey, WindowsOcclusionProbe, MIN_SUPPORTED_WINDOWS_BUILD,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WAIT_OBJECT_0,
    WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcessId, OpenProcess, ReleaseMutex, TerminateProcess,
    WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_NOREPEAT, VK_SPACE,
    VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    FindWindowW, GetClassNameW, GetForegroundWindow, GetMessageW, GetQueueStatus,
    GetWindowThreadProcessId, KillTimer, MessageBoxW, PostMessageW, PostQuitMessage,
    RegisterClassExW, RegisterWindowMessageW, SetTimer, TranslateMessage, EVENT_OBJECT_CLOAKED,
    EVENT_OBJECT_CREATE, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE,
    EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND,
    EVENT_SYSTEM_MOVESIZESTART, HMENU, IDYES, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO,
    MSG, OBJID_WINDOW, QS_ALLINPUT, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APPCOMMAND,
    WM_CLOSE, WM_CONTEXTMENU, WM_ENDSESSION, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEWHEEL, WM_NULL, WM_POINTERDOWN, WM_POWERBROADCAST,
    WM_QUERYENDSESSION, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE,
    WM_SYSKEYDOWN, WM_TIMECHANGE, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_POPUP,
};

const HOTKEY_SPOTLIGHT_ID: i32 = 9001;
/// Hotkey id, key code, what it does, and the same as a command for Windows.
const VOLUME_HOTKEYS: [(i32, u16, VolumeKey, u32); 3] = [
    (
        9101,
        VK_VOLUME_UP.0,
        VolumeKey::Up,
        windows::Win32::System::SystemServices::APPCOMMAND_VOLUME_UP.0,
    ),
    (
        9102,
        VK_VOLUME_DOWN.0,
        VolumeKey::Down,
        windows::Win32::System::SystemServices::APPCOMMAND_VOLUME_DOWN.0,
    ),
    (
        9103,
        VK_VOLUME_MUTE.0,
        VolumeKey::Mute,
        windows::Win32::System::SystemServices::APPCOMMAND_VOLUME_MUTE.0,
    ),
];
const TIMER_STARTUP_MEM_TRIM_ID: usize = 9002;
const TIMER_LIGHT_SWITCH_ID: usize = 9003;
const TIMER_OCCLUSION_DEBOUNCE_ID: usize = 9004;
const TIMER_BT_PROBE_ID: usize = 9005;
const TIMER_WIFI_PROBE_ID: usize = 9006;
const TIMER_WALLPAPER_SLIDESHOW_ID: usize = 9007;
const WM_DEVICECHANGE: u32 = 0x0219;
const WM_DISPLAYCHANGE: u32 = 0x007E;
const WM_DWMCOLORIZATIONCOLORCHANGED: u32 = 0x0320;
const DBT_DEVNODES_CHANGED: usize = 0x0007;
const DBT_DEVICEARRIVAL: usize = 0x8000;
const DBT_DEVICEREMOVECOMPLETE: usize = 0x8004;
const PBT_APMPOWERSTATUSCHANGE: usize = 0x000A;
static OCCLUSION_TIMER_ARMED: AtomicBool = AtomicBool::new(false);
static NOTIF_BRIDGE_ACTIVE: AtomicBool = AtomicBool::new(false);
static TRANSFERS_MONITOR_ACTIVE: AtomicBool = AtomicBool::new(false);
static BT_PROBE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static PENDING_BT_DEVICES: Mutex<Option<Vec<BtDeviceInfo>>> = Mutex::new(None);
/// Set by the earphone broadcast watcher when a battery reading changes.
static PODS_BATTERY_DIRTY: AtomicBool = AtomicBool::new(false);
/// Set by the mouse receiver probe when a charge reading changes.
static DONGLE_MICE_DIRTY: AtomicBool = AtomicBool::new(false);
static DONGLE_PROBE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
/// A supported mouse receiver is plugged in.
static DONGLE_PRESENT: AtomicBool = AtomicBool::new(false);
const DONGLE_RETRIES: u32 = 6;
const DONGLE_RETRY_AFTER: std::time::Duration = std::time::Duration::from_secs(5);
const TIMER_DONGLE_POLL_ID: usize = 9008;
const TIMER_PODS_SCAN_ID: usize = 9009;
const TIMER_PODS_STOP_ID: usize = 9010;
static WIFI_PROBE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
static PENDING_WIFI_SSID: Mutex<Option<Option<String>>> = Mutex::new(None);
static WALLPAPER_APPLY_SEED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
static PENDING_WALLPAPER_APPLIED: Mutex<Option<(Option<String>, Option<[u8; 3]>)>> =
    Mutex::new(None);
const WM_APP_NOTIF_BRIDGE_UPDATE: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 245;
const WM_APP_NETWORK_STATUS_CHANGED: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 246;
const WM_APP_SYSTEM_TOGGLES: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 249;
const WM_APP_WALLPAPER_APPLIED: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 260;
const WM_APP_HARDWARE_VOLUME: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 261;
const WM_APP_BACKDROP_SETTLED: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 262;
const WM_APP_WALLPAPER_CHANGING: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 263;
const WM_APP_THEME_BEHIND_POPUP: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 264;
const _: () = {
    let msgs = [
        WM_APP_NOTIF_BRIDGE_UPDATE,
        WM_APP_NETWORK_STATUS_CHANGED,
        WM_APP_SYSTEM_TOGGLES,
        WM_APP_WIN_P,
        WM_APP_WALLPAPER_APPLIED,
        WM_APP_HARDWARE_VOLUME,
        WM_APP_BACKDROP_SETTLED,
        WM_APP_WALLPAPER_CHANGING,
        WM_APP_THEME_BEHIND_POPUP,
        WM_APP_QUICK_LOOK_SPACE,
        WM_APP_QUICK_LOOK_READY,
        WM_APP_POWERTOOL_HOTKEY,
        WM_APP_WIN_KEY_MENU,
        WM_APP_ISLAND_EVENT,
        WM_APP_LAYOUT_OBSTACLES,
        WM_APP_ALT_TAB_OPEN,
        glass_gfx::WM_APP_GFX_DEVICE_LOST,
    ];
    let mut i = 0;
    while i < msgs.len() {
        let mut j = i + 1;
        while j < msgs.len() {
            assert!(msgs[i] != msgs[j]);
            j += 1;
        }
        i += 1;
    }
};

#[derive(Debug, Clone)]
enum ShellCommand {
    RefreshWindows,
    CheckWindowBounds,
    RefreshTopBar,
    ExternalMinimizeStart(isize),
    WindowDragStart(isize),
    WindowDragEnd(isize),
    InspectToastHwnd(isize),
    AutoCenterCandidate(isize),
    ForgetCenteredWindow(isize),
    NotificationsUpdated,
    SystemTogglesChanged,
    OpenProjectionMenu,
    DismissBridgedNotification(u32),
    OpenLaunchpad,
    /// `by_key`: with the hotkey, so it appears at once.
    OpenSpotlight {
        by_key: bool,
    },
    OpenAltTab {
        reverse: bool,
        sticky: bool,
    },
    OpenWidgetGallery,
    ToggleSystemLogoMenu,
    /// A lone `Win` tap: opens whatever the settings say it opens.
    WinKeyTap,
    OpenStart,
    OpenControlCenter,
    OpenCalendarFlyout,
    SwitchIslandMode(GlassIslandMode),
    ToggleTopBarEnabled,
    MediaChanged(Option<glass_win_shell::MediaTrackInfo>),
    ShowTimerToast(String),
    PowerToolHotkey(i32),
    QuickLookSpace(isize),
    QuickLookReady,
    CheckLightSwitch,
    OpenAbout,
    OpenSettings,
    OpenSettingsTab(SettingsTab),
    ExportDiagnostics,
    ReportBug,
    RequestFeature,
    RetrySaveConfig,
    ToggleTheme,
    NextWallpaper,
    ToggleWallpaperBlur,
    SlideshowTick,
    WallpaperApplied,
    /// The picture on the desktop changed, by us or by the user in Windows.
    /// A theme fade or a wallpaper fade is over.
    BackdropSettled,
    ExportBackup,
    ImportBackup,
    CleanUninstall {
        already_confirmed: bool,
    },
    ApplyConfig(AppConfig),
    ApplyWidgetsDelta(glass_core::WidgetsConfig, Option<glass_core::WeatherConfig>),
    SyncSystemSettings,
    ClockChanged,
    DisplayChanged,
    GraphicsDeviceLost,
    DwmColorizationChanged,
    RefreshTopBarAdaptive,
    RefreshTopBarStatus,
    SessionLockChanged(bool),
    DisplayStateChanged(DisplayPowerState),
    PowerSourceChanged(PowerSourceState),
    PowerStatusChanged,
    WakeTransferMonitor,
    ProbeBluetoothDevices,
    ProbeDongleMice,
    DongleMiceReady,
    ScanPods,
    BluetoothDevicesReady(Vec<BtDeviceInfo>),
    ProbeWifiStatus,
    WifiStatusReady(Option<String>),
    EnergySaverChanged(bool),
    HardwareVolumeChanged,
    HardwareBrightnessChanged(u8),
    TrimIdleMemory,
    RestartApp,
    Quit,
}

/// Drops EcoQoS ahead of a surface the user just asked for, so its window, blur and first frame
/// are not built on throttled cores. The per-iteration pass restores it once idle.
fn boost_for_user_ui(
    last_eco_qos: &mut Option<bool>,
    session_locked: bool,
    display_off: bool,
    on_battery: bool,
    battery_saver: bool,
) {
    let stays_throttled =
        should_enable_eco_qos(session_locked, display_off, on_battery, battery_saver, true);
    if !stays_throttled && *last_eco_qos != Some(false) {
        let _ = set_process_eco_qos(false);
        *last_eco_qos = Some(false);
    }
}

/// Commands that put a surface on screen because the user asked for one.
fn command_opens_ui(cmd: &ShellCommand) -> bool {
    matches!(
        cmd,
        ShellCommand::OpenLaunchpad
            | ShellCommand::OpenSpotlight { .. }
            | ShellCommand::OpenAltTab { .. }
            | ShellCommand::OpenWidgetGallery
            | ShellCommand::ToggleSystemLogoMenu
            | ShellCommand::WinKeyTap
            | ShellCommand::OpenStart
            | ShellCommand::OpenControlCenter
            | ShellCommand::OpenCalendarFlyout
            | ShellCommand::PowerToolHotkey(_)
            | ShellCommand::QuickLookSpace(_)
            | ShellCommand::QuickLookReady
            | ShellCommand::OpenAbout
            | ShellCommand::OpenSettings
            | ShellCommand::OpenSettingsTab(_)
    )
}

/// Messages after which a flyout or overlay may open straight from a window procedure.
fn message_may_open_ui(msg: u32) -> bool {
    matches!(
        msg,
        WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_RBUTTONDOWN
            | WM_RBUTTONUP
            | WM_MBUTTONDOWN
            | WM_MBUTTONUP
            | WM_KEYDOWN
            | WM_SYSKEYDOWN
            | WM_HOTKEY
            | WM_MOUSEWHEEL
            | WM_POINTERDOWN
            | WM_CONTEXTMENU
    ) || msg == WM_APP_ALT_TAB_OPEN
        || msg == WM_APP_WIN_KEY_MENU
        || msg == WM_APP_WIN_P
}

/// "Feature: On / Off" status pill for a system switch. `name` is a localization key, or a brand
/// name that `t` returns unchanged.
fn show_switch_notice(config: &AppConfig, kind: StatusEventKind, name: &'static str, on: bool) {
    let lang = detect_os_lang(&config.general.language);
    let eff_theme = effective_theme_for(config);
    let suppressed = is_focus_dnd_active()
        || is_monitor_in_fullscreen_game(glass_gfx::monitor_from_cursor().rect);
    let title = match name {
        "Wi-Fi" | "Bluetooth" => name,
        key => lang.t(key),
    };
    let tone = if on {
        SemanticBadgeTone::Accent
    } else {
        SemanticBadgeTone::Neutral
    };
    let _ = emit_system_status_with_tone(
        StatusNoticePayload {
            kind,
            title,
            subtitle: lang.t(if on { "common.on" } else { "common.off" }),
            dwell_ms: 2_200,
            theme: &eff_theme,
            rtl: lang.is_rtl(),
            suppressed,
        },
        Some(tone),
    );
}

/// Tells once that the settings could not be written, with a button that tries again. During a game
/// or Do Not Disturb the message waits.
fn show_save_failure_if_any(config: &AppConfig) {
    if !AppConfig::save_failure_notice_due()
        || !config.notifications.enabled
        || is_focus_dnd_active()
        || is_monitor_in_fullscreen_game(glass_gfx::monitor_from_cursor().rect)
        || !AppConfig::take_save_failure_notice()
    {
        return;
    }
    let lang = detect_os_lang(&config.general.language);
    show_update_toast_themed(
        lang.t("set.save_failed"),
        lang.t("common.retry"),
        &effective_theme_for(config),
        lang.is_rtl(),
        Box::new(|| {
            push_cmd(ShellCommand::RetrySaveConfig);
            wake_main_loop();
        }),
    );
}

/// Computes a live system theme update without mutating `current` first, ensuring
/// `AppConfig::diff` always observes the theme change when Windows switches Dark <-> Light.
fn compute_live_theme_update(
    current: &AppConfig,
    os_dark: bool,
) -> Option<(AppConfig, glass_core::ConfigChangeSet)> {
    let mut updated = current.clone();
    if !updated.theme.sync_system_dark_mode(os_dark) {
        return None;
    }
    let diff = current.diff(&updated);
    Some((updated, diff))
}

thread_local! {
    static CMD_QUEUE: RefCell<VecDeque<ShellCommand>> = const { RefCell::new(VecDeque::new()) };
}

static LAST_LOC_EVENT_MS: AtomicU64 = AtomicU64::new(0);
static FOREGROUND_CHANGED_FLAG: AtomicBool = AtomicBool::new(false);
static OBJ_LIFECYCLE_THROTTLE: EventThrottle = EventThrottle::new(100);
static TOAST_LOC_THROTTLE: EventThrottle = EventThrottle::new(90);
static NAMECHANGE_THROTTLE: EventThrottle = EventThrottle::new(38);
static BG_POWER_PAUSED: AtomicBool = AtomicBool::new(false);
static IN_FULLSCREEN_GAME: AtomicBool = AtomicBool::new(false);
static DEFERRED_GAME_REFRESH: AtomicBool = AtomicBool::new(false);

/// Waits for the display frame that carries the next 60 fps visualizer snapshot. Input is handled
/// meanwhile without drawing, so a moving mouse does not raise the frame rate; the wait ends early
/// only when `busy` reports a queued command or real motion. Returns `true` on `WM_QUIT`.
fn wait_for_visualizer_frame(busy: impl Fn() -> bool) -> bool {
    let started = std::time::Instant::now();
    loop {
        glass_gfx::wait_for_vblank_or_fallback();
        // SAFETY: reads this thread's own message queue state.
        let input_waiting = unsafe { GetQueueStatus(QS_ALLINPUT) } >> 16 != 0;
        if input_waiting {
            // SAFETY: called on the UI thread that owns the queue, outside any state borrow.
            if unsafe { glass_gfx::pump_messages_coalescing_mouse(64, || false) } {
                return true;
            }
            if busy() {
                return false;
            }
        }
        if glass_win_shell::audio_viz_frame_due()
            || started.elapsed() >= std::time::Duration::from_millis(25)
        {
            return false;
        }
    }
}

fn bg_shell_is_animating() -> bool {
    if BG_POWER_PAUSED.load(Ordering::Acquire) {
        return false;
    }
    is_dock_animating_global()
        || is_topbar_animating_global()
        || is_standalone_island_animating_global()
        || is_widgets_animating_global()
        || is_overlays_animating()
        || is_topbar_overlays_animating_global()
}

thread_local! {
    static DOCK_VIZ: DockVizGate = const { DockVizGate(std::cell::Cell::new(0)) };
}

/// Tells when the music pulse gives the Dock something new to draw. It compares with the snapshot
/// the Dock itself drew: the bar, an island or a preview may take the new one first, and then
/// "is a new one due" stays `false` for the Dock frame after frame.
struct DockVizGate(std::cell::Cell<u64>);

impl DockVizGate {
    fn due(&self, new_one_due: bool, newest: u64) -> bool {
        new_one_due || self.0.get() != newest
    }

    fn drew(&self, newest: u64) {
        self.0.set(newest);
    }
}

fn dock_frame_due() -> bool {
    DOCK_VIZ.with(|gate| {
        gate.due(
            glass_win_shell::audio_viz_frame_due(),
            glass_win_shell::audio_viz_snapshot_id(),
        )
    }) || dock_needs_every_frame_global()
}

fn dock_frame_drawn() {
    DOCK_VIZ.with(|gate| gate.drew(glass_win_shell::audio_viz_snapshot_id()));
}

fn bg_shell_step_once() -> bool {
    if BG_POWER_PAUSED.load(Ordering::Acquire) {
        return false;
    }
    let mut still = false;
    if is_dock_animating_global() {
        still |= if dock_frame_due() {
            let more = step_dock_frame_global();
            dock_frame_drawn();
            more
        } else {
            true
        };
    }
    if is_topbar_animating_global() {
        still |= step_topbar_frame_global();
    }
    if is_standalone_island_animating_global() {
        still |= step_standalone_island_frame_global();
    }
    if is_widgets_animating_global() {
        still |= step_widgets_frame_global();
    }
    if is_overlays_animating() {
        still |= step_overlays_frame();
    }
    if is_topbar_overlays_animating_global() {
        still |= step_topbar_overlays_frame_global();
    }
    still
}
enum LegacyChoice {
    Nothing,
    Declined,
    Imported(std::path::PathBuf),
    Kept(std::path::PathBuf),
}

/// Offers to move the old `%APPDATA%` data into the portable folder, and moves it on a yes.
fn offer_legacy_migration(config: &AppConfig) -> LegacyChoice {
    let cur_paths = paths::current_paths();
    if !cur_paths.is_portable() {
        return LegacyChoice::Nothing;
    }
    let Some((legacy_dir, legacy_bytes)) =
        paths::has_migratable_legacy_appdata(&cur_paths.data_dir)
    else {
        return LegacyChoice::Nothing;
    };
    let lang = detect_os_lang(&config.general.language);
    let eff_theme = effective_theme_for(config);
    if !glass_settings_ui::show_legacy_migration_sheet(legacy_bytes, lang, &eff_theme) {
        return LegacyChoice::Declined;
    }
    match paths::migrate_and_cleanup_legacy_appdata(&legacy_dir, &cur_paths.data_dir) {
        Ok(rep) => {
            log_msg(
                LogLevel::Info,
                "migration",
                &format!(
                    "Migrated {} legacy file(s) ({} bytes verified); kept_conflicts={}; legacy_removed={}",
                    rep.copied_files,
                    rep.verified_bytes,
                    rep.kept_conflicts,
                    rep.removed_legacy_dir
                ),
            );
            if rep.imported_config {
                LegacyChoice::Imported(legacy_dir)
            } else {
                LegacyChoice::Kept(legacy_dir)
            }
        }
        Err(e) => {
            log_msg(
                LogLevel::Warn,
                "migration",
                &format!("Legacy AppData migration aborted safely: {e}"),
            );
            LegacyChoice::Nothing
        }
    }
}

fn apply_legacy_choice(config: &mut AppConfig, choice: LegacyChoice) {
    match choice {
        LegacyChoice::Nothing => return,
        LegacyChoice::Declined => {}
        LegacyChoice::Imported(dir) | LegacyChoice::Kept(dir) => {
            config.rebase_paths(&dir, &paths::current_paths().data_dir);
        }
    }
    config.general.legacy_appdata_prompt_dismissed = true;
    if let Err(e) = config.save() {
        log_msg(
            LogLevel::Error,
            "migration",
            &format!("Config not saved after migration prompt: {e}"),
        );
    }
}

static STARTUP_UPDATE_TOAST: Mutex<Option<glass_core::updater::ReleaseInfo>> = Mutex::new(None);
static DISMISSED_UPDATE_VERSION: Mutex<Option<String>> = Mutex::new(None);
static MAIN_WAKE_HWND: AtomicIsize = AtomicIsize::new(0);
static WM_OPEN_SETTINGS_IPC: AtomicU32 = AtomicU32::new(0);
static PENDING_BG_TOASTS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn open_settings_ipc_msg() -> u32 {
    let cached = WM_OPEN_SETTINGS_IPC.load(Ordering::Relaxed);
    if cached != 0 {
        return cached;
    }
    // SAFETY: Static null-terminated UTF-16 message name passed to `RegisterWindowMessageW`.
    let msg = unsafe { RegisterWindowMessageW(w!("GlassShell.OpenSettings.v1")) };
    if msg != 0 {
        WM_OPEN_SETTINGS_IPC.store(msg, Ordering::Relaxed);
    }
    msg
}

fn wake_main_loop() {
    let raw = MAIN_WAKE_HWND.load(Ordering::SeqCst);
    if raw != 0 {
        unsafe {
            let _ = PostMessageW(HWND(raw as *mut _), WM_NULL, WPARAM(0), LPARAM(0));
        }
    }
}

fn queue_bg_toast(msg: String) {
    if let Ok(mut g) = PENDING_BG_TOASTS.lock() {
        g.push(msg);
    }
    wake_main_loop();
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn push_cmd(cmd: ShellCommand) {
    // Settings can sit behind other windows: a second request brings it back instead of queueing
    // another copy for later.
    if IN_SETTINGS_MODAL.load(Ordering::Acquire) {
        let shown = match cmd {
            ShellCommand::OpenSettingsTab(tab) => {
                glass_settings_ui::show_tab_in_open_settings(tab)
                    || glass_settings_ui::focus_open_settings()
            }
            ShellCommand::OpenSettings => glass_settings_ui::focus_open_settings(),
            _ => false,
        };
        if shown {
            return;
        }
    }
    CMD_QUEUE.with(|q| {
        if let Ok(mut guard) = q.try_borrow_mut() {
            // Each one replaces the whole config, so only the last of them counts.
            if matches!(cmd, ShellCommand::ApplyConfig(_)) {
                guard.retain(|queued| !matches!(queued, ShellCommand::ApplyConfig(_)));
            }
            guard.push_back(cmd);
        }
    });
}

unsafe extern "system" fn win_event_callback(
    hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    event_thread: u32,
    event_time: u32,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        let queued = queued_cmd_count();
        win_event_callback_inner(
            hook,
            event,
            hwnd,
            id_object,
            id_child,
            event_thread,
            event_time,
        );
        // Out-of-context hooks run inside `GetMessageW` without making it return, so a queued
        // command would wait for some unrelated message and the shell would show the old window.
        if queued_cmd_count() > queued {
            wake_main_loop();
        }
    }));
}

fn queued_cmd_count() -> usize {
    CMD_QUEUE.with(|q| q.try_borrow().map_or(0, |q| q.len()))
}

unsafe fn win_event_callback_inner(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if matches!(
        event,
        EVENT_OBJECT_CREATE
            | EVENT_OBJECT_DESTROY
            | EVENT_OBJECT_SHOW
            | EVENT_OBJECT_HIDE
            | EVENT_OBJECT_CLOAKED
            | EVENT_OBJECT_UNCLOAKED
            | EVENT_OBJECT_LOCATIONCHANGE
            | EVENT_OBJECT_NAMECHANGE
    ) {
        if id_object != OBJID_WINDOW.0 || id_child != 0 || hwnd.0.is_null() {
            return;
        }
        if event == EVENT_OBJECT_NAMECHANGE {
            if hwnd != GetForegroundWindow() || !NAMECHANGE_THROTTLE.allow(now_millis()) {
                return;
            }
            CMD_QUEUE.with(|q| {
                if let Ok(mut q) = q.try_borrow_mut() {
                    if !matches!(q.back(), Some(ShellCommand::RefreshTopBarAdaptive))
                        && q.len() < 64
                    {
                        q.push_back(ShellCommand::RefreshTopBarAdaptive);
                    }
                }
            });
            return;
        }
        if matches!(
            event,
            EVENT_OBJECT_SHOW | EVENT_OBJECT_CREATE | EVENT_OBJECT_LOCATIONCHANGE
        ) && is_taskbar_hidden()
            && is_real_explorer_taskbar_hwnd(hwnd)
        {
            enforce_taskbar_hidden_for_hwnd(hwnd);
            return;
        }
        if IN_FULLSCREEN_GAME.load(Ordering::Relaxed) {
            if event == EVENT_OBJECT_DESTROY
                || (matches!(
                    event,
                    EVENT_OBJECT_LOCATIONCHANGE | EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED
                ) && hwnd == GetForegroundWindow())
            {
                // Allow foreground game exit / resize / hide / destroy events (including Force Quit
                // after a modal dialog took foreground) through immediately.
            } else {
                DEFERRED_GAME_REFRESH.store(true, Ordering::Relaxed);
                return;
            }
        }
        if event == EVENT_OBJECT_DESTROY && is_center_window_enabled() {
            CMD_QUEUE.with(|q| {
                if let Ok(mut q) = q.try_borrow_mut() {
                    if q.len() < 64 {
                        q.push_back(ShellCommand::ForgetCenteredWindow(hwnd.0 as isize));
                    }
                }
            });
        }
        if matches!(event, EVENT_OBJECT_CREATE | EVENT_OBJECT_DESTROY)
            && !OBJ_LIFECYCLE_THROTTLE.allow(now_millis())
        {
            return;
        }
        if matches!(
            event,
            EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED | EVENT_OBJECT_UNCLOAKED
        ) {
            if matches!(event, EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED)
                && is_center_window_enabled()
            {
                CMD_QUEUE.with(|q| {
                    if let Ok(mut q) = q.try_borrow_mut() {
                        if q.len() < 64 {
                            q.push_back(ShellCommand::AutoCenterCandidate(hwnd.0 as isize));
                        }
                    }
                });
            }
            if matches!(event, EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED)
                && (NOTIF_BRIDGE_ACTIVE.load(Ordering::Relaxed)
                    || glass_win_shell::is_self_triggered_power_toast_active())
            {
                let mut cls_buf = [0u16; 64];
                let n = GetClassNameW(hwnd, &mut cls_buf);
                if n == 26
                    && String::from_utf16_lossy(&cls_buf[..n as usize])
                        == "Windows.UI.Core.CoreWindow"
                {
                    CMD_QUEUE.with(|q| {
                        if let Ok(mut q) = q.try_borrow_mut() {
                            if q.len() < 64 {
                                q.push_back(ShellCommand::InspectToastHwnd(hwnd.0 as isize));
                            }
                        }
                    });
                }
            }
            if TRANSFERS_MONITOR_ACTIVE.load(Ordering::Relaxed)
                && matches!(
                    event,
                    EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE | EVENT_OBJECT_UNCLOAKED
                )
            {
                let mut cls_buf = [0u16; 64];
                let n = GetClassNameW(hwnd, &mut cls_buf);
                if n == 21
                    && String::from_utf16_lossy(&cls_buf[..n as usize]) == "OperationStatusWindow"
                {
                    CMD_QUEUE.with(|q| {
                        if let Ok(mut q) = q.try_borrow_mut() {
                            if !matches!(q.back(), Some(ShellCommand::WakeTransferMonitor))
                                && q.len() < 64
                            {
                                q.push_back(ShellCommand::WakeTransferMonitor);
                            }
                        }
                    });
                }
            }
            let now = now_millis();
            let prev = LAST_LOC_EVENT_MS.load(Ordering::Relaxed);
            if now.saturating_sub(prev) < 35 {
                return;
            }
            LAST_LOC_EVENT_MS.store(now, Ordering::Relaxed);
            CMD_QUEUE.with(|q| {
                if let Ok(mut q) = q.try_borrow_mut() {
                    if !matches!(
                        q.back(),
                        Some(ShellCommand::CheckWindowBounds | ShellCommand::RefreshWindows)
                    ) {
                        q.push_back(ShellCommand::CheckWindowBounds);
                    }
                }
            });
            return;
        }
        if event == EVENT_OBJECT_LOCATIONCHANGE {
            // Reused Win11 `ShellExperienceHost` `CoreWindow` toasts slide in via LOCATIONCHANGE
            // without taking foreground focus (`WS_EX_NOACTIVATE`).
            if (NOTIF_BRIDGE_ACTIVE.load(Ordering::Relaxed)
                || glass_win_shell::is_self_triggered_power_toast_active())
                && TOAST_LOC_THROTTLE.allow(now_millis())
            {
                let mut cls_buf = [0u16; 64];
                let n = GetClassNameW(hwnd, &mut cls_buf);
                if n == 26
                    && String::from_utf16_lossy(&cls_buf[..n as usize])
                        == "Windows.UI.Core.CoreWindow"
                {
                    CMD_QUEUE.with(|q| {
                        if let Ok(mut q) = q.try_borrow_mut() {
                            if q.len() < 64 {
                                q.push_back(ShellCommand::InspectToastHwnd(hwnd.0 as isize));
                            }
                        }
                    });
                }
            }
            if hwnd != GetForegroundWindow() {
                return;
            }
            let now = now_millis();
            let prev = LAST_LOC_EVENT_MS.load(Ordering::Relaxed);
            if now.saturating_sub(prev) < 35 {
                return;
            }
            LAST_LOC_EVENT_MS.store(now, Ordering::Relaxed);
            CMD_QUEUE.with(|q| {
                if let Ok(mut q) = q.try_borrow_mut() {
                    if !matches!(
                        q.back(),
                        Some(ShellCommand::CheckWindowBounds | ShellCommand::RefreshWindows)
                    ) {
                        q.push_back(ShellCommand::CheckWindowBounds);
                    }
                }
            });
            return;
        }
    }

    if event == EVENT_SYSTEM_MOVESIZESTART {
        if id_object == OBJID_WINDOW.0 && id_child == 0 && !hwnd.0.is_null() {
            CMD_QUEUE.with(|q| {
                if let Ok(mut q) = q.try_borrow_mut() {
                    q.push_back(ShellCommand::WindowDragStart(hwnd.0 as isize));
                }
            });
        }
        return;
    }

    if event == EVENT_SYSTEM_FOREGROUND {
        FOREGROUND_CHANGED_FLAG.store(true, Ordering::Release);
    }

    CMD_QUEUE.with(|q| {
        if let Ok(mut q) = q.try_borrow_mut() {
            if event == EVENT_SYSTEM_MINIMIZESTART && !hwnd.0.is_null() {
                q.push_back(ShellCommand::ExternalMinimizeStart(hwnd.0 as isize));
            }
            if event == EVENT_SYSTEM_MOVESIZEEND && !hwnd.0.is_null() {
                q.push_back(ShellCommand::WindowDragEnd(hwnd.0 as isize));
            }
            if !q.iter().any(|c| matches!(c, ShellCommand::RefreshWindows)) {
                q.push_back(ShellCommand::RefreshWindows);
            }
        }
    });
    // The queue waits until Settings closes; the Dock must not.
    if IN_SETTINGS_MODAL.load(Ordering::Acquire) && !BG_POWER_PAUSED.load(Ordering::Acquire) {
        glass_win_shell::notify_window_list_changed();
    }
}

fn init_portable_paths_from_args(args: &[String]) {
    let env_dir = std::env::var("GLASSSHELL_DATA_DIR").ok();
    let _ = paths::init_paths(path_options_from_args(args, env_dir.as_deref()));
}

fn path_options_from_args(args: &[String], env_dir: Option<&str>) -> PathInitOptions {
    let mut force_portable = false;
    let mut custom_data_dir = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--portable" => force_portable = true,
            "--data-dir" if i + 1 < args.len() => {
                custom_data_dir = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    if custom_data_dir.is_none() {
        if let Some(env_dir) = env_dir {
            if !env_dir.trim().is_empty() {
                custom_data_dir = Some(PathBuf::from(env_dir.trim()));
            }
        }
    }
    PathInitOptions {
        force_portable,
        custom_data_dir,
        allow_appdata_fallback: false,
        store_data_dir: glass_win_shell::package::packaged_data_root(),
    }
}

/// Storage flags the old shell passed to the update helper, to hand on to the updated shell.
fn paths_storage_args(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--portable" => out.push(arg.clone()),
            "--data-dir" => {
                if let Some(dir) = it.next() {
                    out.extend([arg.clone(), dir.clone()]);
                }
            }
            _ => {}
        }
    }
    out
}

fn handle_cli_args(args: &[String]) -> (bool, Option<String>) {
    let mut post_update_ver: Option<String> = None;

    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("{APP_NAME} v{APP_VERSION}");
        return (true, None);
    }

    if args.iter().any(|a| a == "--check-portable") {
        let p = paths::ensure_portable_dirs().unwrap_or_else(|_| paths::current_paths());
        let cfg = AppConfig::load_or_create();
        let manifest = collect_system_footprint_full(
            is_autostart_enabled(),
            glass_win_shell::has_app_registry_key(),
            glass_win_shell::is_desktop_context_menu_enabled(),
            None,
        );
        let _ = save_manifest(&manifest);
        println!("APP={APP_NAME} v{APP_VERSION}");
        println!("MODE={}", p.mode_label());
        println!("PORTABLE={}", p.is_portable());
        println!("MARKER_PRESENT={}", p.marker_present);
        println!("READONLY={}", p.portable_dir_readonly);
        println!("EXE_DIR={}", p.exe_dir.display());
        println!("DATA_DIR={}", p.data_dir.display());
        println!("CONFIG_PATH={}", AppConfig::config_path().display());
        println!("SCHEMA_VERSION={}", cfg.schema_version);
        println!("MANIFEST_ENTRIES={}", manifest.entries.len());
        return (true, None);
    }

    if args.len() >= 3 && args[1] == "--wait-pid" {
        if let Ok(pid) = args[2].parse::<u32>() {
            unsafe {
                if let Ok(hproc) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
                    let _ = WaitForSingleObject(hproc, 4000);
                    let _ = CloseHandle(hproc);
                }
            }
        }
        return (false, None);
    }

    if args.len() >= 3 && args[1] == "--watchdog" {
        if let Ok(pid) = args[2].parse::<u32>() {
            run_watchdog_loop(pid);
        }
        return (true, None);
    }

    if args.len() >= 7 && args[1] == "--apply-update" {
        let pid = args[2].parse::<u32>().unwrap_or(0);
        let target_dir = Path::new(&args[3]);
        let staged_dir = Path::new(&args[4]);
        let rollback_dir = Path::new(&args[5]);
        let new_ver = &args[6];
        let relaunch = !args.iter().any(|a| a == "--no-restart");
        if let Err(e) = apply_staged_update_cli_with_options(
            pid,
            target_dir,
            staged_dir,
            rollback_dir,
            new_ver,
            relaunch,
            &paths_storage_args(&args[7..]),
        ) {
            log_msg(LogLevel::Error, "updater", &format!("Update failed: {e}"));
        }
        return (true, None);
    }

    if args.len() >= 3 && args[1] == "--post-update" {
        post_update_ver = Some(args[2].clone());
    }

    if args.len() >= 2 && (args[1] == "--uninstall" || args[1] == "--uninstall-self") {
        unsafe {
            if let Ok(running) = FindWindowW(w!("GlassShellDock"), PCWSTR::null()) {
                if !running.0.is_null() {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(running, Some(&mut pid));
                    let _ = PostMessageW(running, WM_CLOSE, WPARAM(0), LPARAM(0));
                    if pid != 0 && pid != std::process::id() {
                        if let Ok(hproc) =
                            OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid)
                        {
                            if WaitForSingleObject(hproc, 2000) != WAIT_OBJECT_0 {
                                let _ = TerminateProcess(hproc, 0);
                                let _ = WaitForSingleObject(hproc, 1000);
                            }
                            let _ = CloseHandle(hproc);
                        }
                    }
                }
            }
        }
        let delete_exe = args[1] == "--uninstall-self";
        // Read before the uninstall removes the config.
        let lang = detect_os_lang(&AppConfig::load_or_create().general.language);
        let to_wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let msg_w = to_wide(lang.t("app.uninstalled_msg"));
        let title_w = to_wide(lang.t("app.clean_uninstall_title"));
        let _report = clean_uninstall(delete_exe);
        unsafe {
            MessageBoxW(
                HWND::default(),
                PCWSTR(msg_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                MB_OK | MB_ICONINFORMATION,
            );
        }
        return (true, None);
    }

    if args.len() >= 3 && args[1] == "--export" {
        let cfg = AppConfig::load_or_create();
        let dest = Path::new(&args[2]);
        let res = if dest
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("zip"))
            .unwrap_or(false)
        {
            create_backup_zip(&cfg, dest, "cli-export")
        } else {
            cfg.export_to_path(dest)
        };
        if let Err(e) = res {
            eprintln!("Export failed: {e}");
            std::process::exit(1);
        }
        return (true, None);
    }

    if args.len() >= 3 && args[1] == "--import" {
        let src = Path::new(&args[2]);
        let cur = AppConfig::load_or_create();
        if let Err(e) = restore_backup(&cur, src, BackupCategory::All) {
            eprintln!("Import failed: {e}");
            std::process::exit(1);
        }
        return (true, None);
    }

    if args.len() >= 3 && args[1] == "--diagnostics" {
        let cfg = AppConfig::load_or_create();
        let specs = get_system_specs();
        let specs_txt = format!(
            "OS: {} {}\nCPU: {}\nRAM: {}\nGPU: {}\n",
            specs.os_name,
            specs.os_build,
            specs.processor,
            specs.memory,
            specs.graphics.join("; ")
        );
        if let Err(e) = export_diagnostics_zip(
            &cfg,
            &specs_txt,
            is_autostart_enabled(),
            Path::new(&args[2]),
        ) {
            eprintln!("Diagnostics export failed: {e}");
        }
        return (true, None);
    }

    (false, post_update_ver)
}

fn export_diagnostics_interactive(cfg: &AppConfig, owner: HWND) {
    let lang = detect_os_lang(&cfg.general.language);
    let title = lang.t("spot.cmd_diagnostics").to_string();
    if let Some(dest) = pick_export_zip_path(owner, "GlassShell-diagnostics.zip", &title) {
        let cfg_clone = cfg.clone();
        std::thread::spawn(move || {
            let specs = get_system_specs();
            let specs_txt = format!(
                "OS: {} {}\nCPU: {}\nRAM: {}\nGPU: {}\n",
                specs.os_name,
                specs.os_build,
                specs.processor,
                specs.memory,
                specs.graphics.join("; ")
            );
            match export_diagnostics_zip(&cfg_clone, &specs_txt, is_autostart_enabled(), &dest) {
                Ok(()) => {
                    reveal_file_in_explorer(&dest);
                    queue_bg_toast(lang.t("sheet.diag_title").into());
                }
                Err(e) => log_msg(LogLevel::Error, "diagnostics", &e),
            }
        });
    }
}

fn sync_performance_runtime(cfg: &AppConfig) {
    let budget = cfg.performance.memory_budget();
    let d2d_max_tex_bytes: u64 = match cfg.performance.profile {
        PerformanceProfile::LowResource => 8 * 1024 * 1024,
        PerformanceProfile::Balanced => 16 * 1024 * 1024,
        PerformanceProfile::HighQuality => 32 * 1024 * 1024,
    };
    set_tray_maint_interval_ms(cfg.performance.profile.tray_maint_interval_ms());
    glass_gfx::set_default_hardware_acceleration(cfg.performance.hardware_acceleration);
    glass_gfx::set_d2d_max_texture_memory(d2d_max_tex_bytes);
    glass_launchpad::set_launchpad_memory_budget(budget);
    glass_spotlight::set_spotlight_memory_budget(budget);
    glass_win_shell::set_media_memory_limits(
        budget.media_artwork_max_px,
        budget.media_max_cached_sessions,
    );
    let os_reduced_motion = is_os_reduced_motion_enabled();
    glass_gfx::set_global_motion(&cfg.animations, os_reduced_motion);
    glass_win_shell::set_haptics_enabled(cfg.general.haptics_enabled && !os_reduced_motion);
    let _ = sync_global_accessibility();
}

thread_local! {
    static LIVE_PT_STATE: RefCell<(PowerToolsConfig, ThemeConfig, UiLang)> = RefCell::new((
        PowerToolsConfig::default(),
        ThemeConfig::default(),
        UiLang::En,
    ));
}
static IN_SETTINGS_MODAL: AtomicBool = AtomicBool::new(false);
static WIN_MENU_TOGGLE_QUEUED: AtomicBool = AtomicBool::new(false);

fn open_bug_report() {
    let storage_mode = paths::current_paths().mode_label().to_string();
    std::thread::spawn(move || {
        let specs = get_system_specs();
        let os_summary = format!("{} {}", specs.os_name, specs.os_build);
        let url = build_bug_report_url(os_summary.trim(), &storage_mode);
        open_url_in_browser(&url);
    });
}

fn show_next_wallpaper(cfg: &AppConfig, session_hwnd: HWND) {
    let mut wallpaper = cfg.wallpaper.clone();
    // The picture of a change that is still running is not in the config yet.
    if let Some((Some(path), _)) = PENDING_WALLPAPER_APPLIED
        .lock()
        .ok()
        .and_then(|g| g.clone())
    {
        wallpaper.active_wallpaper = path;
    }
    let cands = glass_win_shell::list_slideshow_candidates(&wallpaper);
    let seed = WALLPAPER_APPLY_SEED.fetch_add(1, Ordering::Relaxed);
    if let Some(next) = glass_win_shell::SlideshowScheduler::pick_next(
        &cands,
        &wallpaper.active_wallpaper,
        wallpaper.slideshow_shuffle,
        seed,
    ) {
        spawn_bg_wallpaper_apply(
            next,
            wallpaper.fit,
            wallpaper.dim_pct,
            wallpaper.blur_pct,
            wallpaper.auto_accent_from_wallpaper,
            session_hwnd.0 as isize,
        );
    }
}

fn toggled_wallpaper_blur(cfg: &AppConfig) -> u8 {
    if cfg.wallpaper.blur_pct > 0 {
        0
    } else {
        45
    }
}

/// Puts the current picture on the desktop again with the dim and blur of `cfg`.
fn reapply_wallpaper_effects(cfg: &AppConfig, session_hwnd: HWND) {
    let mut path = cfg.wallpaper.active_wallpaper.trim().to_string();
    if path.is_empty() {
        path = glass_win_shell::get_current_windows_wallpaper()
            .wallpaper_path
            .trim()
            .to_string();
    }
    if !path.is_empty() {
        spawn_bg_wallpaper_apply(
            std::path::PathBuf::from(path),
            cfg.wallpaper.fit,
            cfg.wallpaper.dim_pct,
            cfg.wallpaper.blur_pct,
            false,
            session_hwnd.0 as isize,
        );
    }
}

/// `Alt+Space` while Settings is open. The command queue is not served there, so Spotlight runs
/// inside the message loop of Settings, and so does what was picked in it.
fn open_spotlight_over_settings() {
    let state = LIVE_PT_STATE.with(|cell| cell.try_borrow().ok().map(|g| (g.1.clone(), g.2)));
    let Some((theme, lang)) = state else {
        return;
    };
    let show_tab = |tab| {
        if !glass_settings_ui::show_tab_in_open_settings(tab) {
            push_cmd(ShellCommand::OpenSettingsTab(tab));
        }
    };
    match show_spotlight_themed(&theme, lang, true) {
        SpotlightOutcome::None => {}
        SpotlightOutcome::OpenSettings => {
            glass_settings_ui::focus_open_settings();
        }
        SpotlightOutcome::OpenUpdates => show_tab(SettingsTab::UpdatesAbout),
        SpotlightOutcome::OpenBackup
        | SpotlightOutcome::ExportBackup
        | SpotlightOutcome::ImportBackup => show_tab(SettingsTab::BackupRestore),
        SpotlightOutcome::OpenFootprint | SpotlightOutcome::CleanUninstall => {
            show_tab(SettingsTab::FootprintCleanup);
        }
        SpotlightOutcome::ExportDiagnostics => push_cmd(ShellCommand::ExportDiagnostics),
        SpotlightOutcome::ReportBug => open_bug_report(),
        SpotlightOutcome::RequestFeature => {
            open_url_in_browser(GITHUB_FEATURE_REQUEST_URL);
        }
        SpotlightOutcome::ToggleTheme => {
            if let Some(cfg) = glass_settings_ui::open_settings_config() {
                let dark = !cfg.theme.dark_mode;
                glass_settings_ui::change_open_settings_config(move |c| {
                    c.apply_explicit_dark_mode(dark)
                });
            }
        }
        SpotlightOutcome::NextWallpaper => {
            if let Some(cfg) = glass_settings_ui::open_settings_config() {
                show_next_wallpaper(&cfg, session_hwnd_from_guard());
            }
        }
        SpotlightOutcome::ToggleWallpaperBlur => {
            if let Some(cfg) = glass_settings_ui::open_settings_config() {
                let blur = toggled_wallpaper_blur(&cfg);
                glass_settings_ui::change_open_settings_config(move |c| {
                    c.wallpaper.blur_pct = blur
                });
                if let Some(cfg) = glass_settings_ui::open_settings_config() {
                    reapply_wallpaper_effects(&cfg, session_hwnd_from_guard());
                }
            }
        }
    }
}

fn sync_live_powertools_state(cfg: &AppConfig) {
    let lang = detect_os_lang(&cfg.general.language);
    LIVE_PT_STATE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = (cfg.powertools.clone(), effective_theme_for(cfg), lang);
        }
    });
}

fn dispatch_live_powertool_hotkey_guarded(hk_id: i32) {
    static IN_LIVE_PT_DISPATCH: AtomicBool = AtomicBool::new(false);
    if IN_LIVE_PT_DISPATCH.swap(true, Ordering::SeqCst) {
        return;
    }
    struct LivePtGuard;
    impl Drop for LivePtGuard {
        fn drop(&mut self) {
            IN_LIVE_PT_DISPATCH.store(false, Ordering::SeqCst);
        }
    }
    let _guard = LivePtGuard;
    dispatch_live_powertool_hotkey(hk_id);
}

fn dispatch_live_powertool_hotkey(hk_id: i32) {
    let snapshot = LIVE_PT_STATE.with(|cell| cell.try_borrow().ok().map(|g| g.clone()));
    if let Some((pt_cfg, theme, lang)) = snapshot {
        let _ = dispatch_hotkey_with_config(hk_id, &pt_cfg, &theme, lang);
    }
}

/// Opens the switcher from inside the message loop of Settings or another persistent window,
/// where the command queue is not served.
fn open_alt_tab_over_modal(reverse: bool, sticky: bool) {
    let snapshot = LIVE_PT_STATE.with(|cell| cell.try_borrow().ok().map(|g| g.clone()));
    match snapshot {
        Some((pt_cfg, theme, lang)) if pt_cfg.alt_tab_switcher => {
            show_alt_tab_switcher(&theme, lang, reverse, sticky);
        }
        _ => reset_alt_tab_pending_open(),
    }
}

fn sync_global_accessibility() -> bool {
    let high_contrast = is_high_contrast_enabled();
    let reduced_transparency = !is_windows_transparency_enabled();
    let hc_palette = if high_contrast {
        let p = get_system_high_contrast_colors();
        Some(glass_gfx::HighContrastPalette {
            window_bg: p.window_bg,
            window_text: p.window_text,
            highlight_bg: p.highlight_bg,
            highlight_text: p.highlight_text,
            btn_face: p.btn_face,
            btn_text: p.btn_text,
            gray_text: p.gray_text,
            hotlight: p.hotlight,
        })
    } else {
        None
    };
    glass_gfx::set_global_accessibility(glass_gfx::SystemAccessibilityPrefs {
        high_contrast,
        reduced_transparency,
        hc_palette,
    })
}

fn effective_theme_for(cfg: &AppConfig) -> ThemeConfig {
    let mut t = cfg.theme.clone();
    let high_contrast = is_high_contrast_enabled();
    let transparency = is_windows_transparency_enabled();
    let energy_saver = is_energy_saver_effective();
    let a11y_forces_opaque = high_contrast || !transparency;
    t.blur_enabled = !a11y_forces_opaque && cfg.effective_blur(energy_saver);
    log_once(
        LogLevel::Info,
        "blur",
        &format!(
            "effective blur={} (config={} windows_transparency={transparency} \
             high_contrast={high_contrast} energy_saver={energy_saver} os_build={})",
            t.blur_enabled,
            cfg.theme.blur_enabled,
            get_windows_build_number(),
        ),
    );
    t
}

/// The one rule for both halves of a bridged toast: whether GlassShell will draw its own banner.
/// The native popup may be hidden only when this is `true`, or the notification is never seen.
fn will_show_app_banner(
    cfg: &glass_core::NotificationConfig,
    dnd: bool,
    banner_monitor_fullscreen: bool,
    foreground_fullscreen: bool,
) -> bool {
    cfg.enabled
        && cfg.show_windows_banners
        && !dnd
        // The banner host hides itself over a fullscreen game whatever `game_silence` says.
        && !banner_monitor_fullscreen
        && !(cfg.game_silence && foreground_fullscreen)
}

fn sync_notification_bridge(
    cfg: &AppConfig,
    notif_bridge: &mut Option<NotificationBridgeService>,
    session_hwnd: HWND,
    _island_active: bool,
) {
    let want_bridge = cfg.notifications.enabled && cfg.notifications.windows_bridge_enabled;
    if want_bridge && notif_bridge.is_none() {
        *notif_bridge = NotificationBridgeService::start_if_available(
            session_hwnd.0 as isize,
            WM_APP_NOTIF_BRIDGE_UPDATE,
        );
    } else if !want_bridge {
        *notif_bridge = None;
        clear_app_notification_banners();
    }
    NOTIF_BRIDGE_ACTIVE.store(notif_bridge.is_some(), Ordering::Release);
    // Channel 2 (App & OS notifications) ALWAYS routes to the top-right Glass Banner stack
    // when enabled, so native toast suppression follows `show_windows_banners` cleanly.
    if let Some(ref bridge) = notif_bridge {
        bridge.set_suppress_native(cfg.notifications.show_windows_banners);
    }
    if !cfg.notifications.enabled {
        destroy_notification_banners();
    } else if !cfg.notifications.show_windows_banners {
        clear_app_notification_banners();
    }
}

fn glass_island_effective_active(
    cfg: &AppConfig,
    topbar_present: bool,
    standalone_present: bool,
) -> bool {
    cfg.topbar.glass_island_enabled
        && match cfg.topbar.glass_island.mode {
            GlassIslandMode::TopBarNotch => cfg.topbar.enabled && topbar_present,
            GlassIslandMode::StandaloneTop | GlassIslandMode::StandaloneBottom => {
                standalone_present
            }
        }
}

fn create_standalone_island(cfg: &AppConfig) -> Option<StandaloneIslandController> {
    StandaloneIslandController::create(
        cfg.clone(),
        Box::new(|act| match act {
            StandaloneIslandAction::OpenSettings => push_cmd(ShellCommand::OpenSettings),
            StandaloneIslandAction::OpenSpotlight => {
                push_cmd(ShellCommand::OpenSpotlight { by_key: false })
            }
            StandaloneIslandAction::OpenControlCenter => push_cmd(ShellCommand::OpenControlCenter),
            StandaloneIslandAction::OpenWidgets => push_cmd(ShellCommand::OpenWidgetGallery),
            StandaloneIslandAction::OpenSystemMenu => push_cmd(ShellCommand::ToggleSystemLogoMenu),
            StandaloneIslandAction::OpenCalendar => push_cmd(ShellCommand::OpenCalendarFlyout),
            StandaloneIslandAction::SwitchIslandMode(mode) => {
                push_cmd(ShellCommand::SwitchIslandMode(mode))
            }
            StandaloneIslandAction::ToggleTopBar => push_cmd(ShellCommand::ToggleTopBarEnabled),
            StandaloneIslandAction::NotificationClick(id) => {
                if let Some(n) = glass_win_shell::latest_notifications_snapshot()
                    .into_iter()
                    .find(|n| n.id == id)
                {
                    let _ = open_notification_target(
                        &n.app_name,
                        &n.aumid,
                        &n.title,
                        &n.body,
                        n.launch_arg.as_deref(),
                    );
                } else {
                    open_windows_notification_center();
                }
            }
        }),
    )
    .map_err(|e| log_create_error("Island", &e))
    .ok()
}

/// A part of the shell that cannot be created is left out, and the log says which one and why.
fn log_create_error(part: &str, error: &dyn std::fmt::Debug) {
    log_msg(
        LogLevel::Error,
        "startup",
        &format!("{part} was not created: {error:?}"),
    );
}

fn sync_standalone_island(
    slot: &mut Option<StandaloneIslandController>,
    cfg: &AppConfig,
    power_paused: bool,
) {
    let want_standalone = cfg.topbar.glass_island_enabled
        && cfg.topbar.glass_island.mode != GlassIslandMode::TopBarNotch;
    if want_standalone {
        if let Some(ref isl) = slot {
            isl.apply_config(cfg.clone());
            isl.set_suspended(power_paused);
        } else {
            let created = create_standalone_island(cfg);
            if let Some(ref isl) = created {
                isl.set_suspended(power_paused);
            }
            *slot = created;
        }
    } else {
        *slot = None;
    }
    set_glass_island_config_snapshot(cfg.topbar.glass_island.clone());
    set_glass_island_standalone_active(slot.is_some());
}

/// Holds Alt+Space only while Spotlight is enabled, so other apps can use it otherwise.
fn sync_spotlight_hotkey(enabled: bool, session_hwnd: HWND) {
    static REGISTERED: AtomicBool = AtomicBool::new(false);
    if enabled == REGISTERED.load(Ordering::Relaxed) {
        return;
    }
    let result = unsafe {
        if enabled {
            RegisterHotKey(
                session_hwnd,
                HOTKEY_SPOTLIGHT_ID,
                MOD_ALT | MOD_NOREPEAT,
                VK_SPACE.0 as u32,
            )
        } else {
            UnregisterHotKey(session_hwnd, HOTKEY_SPOTLIGHT_ID)
        }
    };
    match result {
        Ok(()) => REGISTERED.store(enabled, Ordering::Relaxed),
        Err(e) => log_msg(
            LogLevel::Warn,
            "hotkey",
            &format!("Alt+Space for Spotlight (enable={enabled}) failed: {e}"),
        ),
    }
}

/// Holds the volume keys while our volume card is on. Windows then does not see them and does not
/// put its own volume window next to the card. With the notifications off, or after a crash, the
/// keys belong to Windows again: nothing has to be restored.
fn sync_volume_hotkeys(enabled: bool, session_hwnd: HWND) {
    static REGISTERED: AtomicBool = AtomicBool::new(false);
    if session_hwnd.0.is_null() || enabled == REGISTERED.swap(enabled, Ordering::Relaxed) {
        return;
    }
    for (id, vk, key, _) in VOLUME_HOTKEYS {
        // A held key repeats, but mute must not flip back and forth.
        let modifiers = if key == VolumeKey::Mute {
            MOD_NOREPEAT
        } else {
            HOT_KEY_MODIFIERS(0)
        };
        // SAFETY: a hotkey of this thread's own window.
        let result = unsafe {
            if enabled {
                RegisterHotKey(session_hwnd, id, modifiers, u32::from(vk))
            } else {
                UnregisterHotKey(session_hwnd, id)
            }
        };
        if let Err(e) = result {
            log_msg(
                LogLevel::Warn,
                "hotkey",
                &format!("Volume key {vk:#x} (enable={enabled}): {e}. Windows shows its own card"),
            );
        }
    }
}

/// `true` if the key was ours. The card is shown right here: an open popup or Settings holds the
/// command queue.
fn handle_volume_hotkey(id: i32, session_hwnd: HWND) -> bool {
    let Some((_, _, key, command)) = VOLUME_HOTKEYS.into_iter().find(|hk| hk.0 == id) else {
        return false;
    };
    let changed = (!volume_card_is_suppressed())
        .then(|| press_volume_key(key))
        .flatten();
    if let Some((pct, muted)) = changed {
        let state = LIVE_PT_STATE.with(|cell| cell.try_borrow().ok().map(|g| (g.1.clone(), g.2)));
        if let Some((theme, lang)) = state {
            show_volume_card(pct, muted, &theme, lang, false);
        }
        push_cmd(ShellCommand::RefreshTopBarStatus);
        wake_main_loop();
    } else {
        // No card from us (a game, Do Not Disturb, no device): Windows does it with its own.
        // SAFETY: the default handling of a command sent to this window.
        unsafe {
            DefWindowProcW(
                session_hwnd,
                WM_APPCOMMAND,
                WPARAM(session_hwnd.0 as usize),
                LPARAM((command << 16) as isize),
            );
        }
    }
    true
}

fn volume_card_is_suppressed() -> bool {
    BG_POWER_PAUSED.load(Ordering::Acquire)
        || is_focus_dnd_active()
        || is_monitor_in_fullscreen_game(glass_gfx::monitor_from_cursor().rect)
}

fn show_volume_card(pct: u8, muted: bool, theme: &ThemeConfig, lang: UiLang, suppressed: bool) {
    let label = if muted {
        lang.t("sound.muted").to_string()
    } else {
        format!("{pct}%")
    };
    let _ = emit_level_status(
        false,
        (f32::from(pct) / 100.0).clamp(0.0, 1.0),
        muted,
        &label,
        theme,
        lang.is_rtl(),
        suppressed,
    );
}

/// Asks the session window to quit the whole shell.
fn ask_session_to_quit() -> bool {
    let session = session_hwnd_from_guard();
    // SAFETY: posts to a window of this thread.
    !session.0.is_null() && unsafe { PostMessageW(session, WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok()
}

fn monitors_without_fullscreen_app() -> Vec<windows::Win32::Foundation::RECT> {
    glass_win_shell::enumerate_monitors()
        .iter()
        .map(|m| m.rect)
        .filter(|rect| !is_monitor_fullscreen(*rect))
        .collect()
}

fn backdrop_settled_notice(session_hwnd: HWND) -> glass_gfx::theme_fade::FadeNotify {
    glass_gfx::theme_fade::FadeNotify {
        hwnd: session_hwnd.0 as isize,
        message: WM_APP_BACKDROP_SETTLED,
    }
}

fn follow_wallpaper_change(session_hwnd: HWND) {
    glass_gfx::wallpaper_follow::follow(
        monitors_without_fullscreen_app(),
        backdrop_settled_notice(session_hwnd),
    );
}

/// Starts the cross-fade between themes. Monitors with a fullscreen app are left alone: a still
/// picture must not freeze a film or a game.
fn cover_screen_for_theme_change() -> bool {
    glass_gfx::theme_fade::begin(
        monitors_without_fullscreen_app(),
        backdrop_settled_notice(session_hwnd_from_guard()),
    )
}

thread_local! {
    /// Dark or light: what the Dock, the widgets and the wallpaper show now. `None` until the
    /// first change; the config is right then.
    static THEME_ON_SCREEN: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
    static THEME_BEHIND_POPUP: RefCell<Option<Box<AppConfig>>> = const { RefCell::new(None) };
}

/// Notes the theme that goes on screen. `true` if it is another one than before.
fn theme_flips_on_screen(dark: bool, config_was_dark: bool) -> bool {
    THEME_ON_SCREEN
        .replace(Some(dark))
        .unwrap_or(config_was_dark)
        != dark
}

/// A theme picked in an open popup. The command queue waits until the popup closes, so everything
/// behind it is repainted from the message loop of the popup. The queued command then finds the
/// theme on screen already and does the rest.
fn show_theme_behind_popup(cfg: &AppConfig) {
    if glass_gfx::active_modal_hwnd() == 0 {
        return;
    }
    THEME_BEHIND_POPUP.with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut() {
            *slot = Some(Box::new(cfg.clone()));
        }
    });
    // Posted: the bar that calls this is still borrowed.
    // SAFETY: posts to a window of this thread.
    let posted = unsafe {
        PostMessageW(
            session_hwnd_from_guard(),
            WM_APP_THEME_BEHIND_POPUP,
            WPARAM(0),
            LPARAM(0),
        )
    };
    if let Err(e) = posted {
        log_msg(LogLevel::Warn, "theme", &format!("behind the popup: {e}"));
        glass_gfx::theme_fade::release();
    }
}

fn repaint_theme_behind_popup(session_hwnd: HWND) {
    let next =
        THEME_BEHIND_POPUP.with(|slot| slot.try_borrow_mut().ok().and_then(|mut s| s.take()));
    let Some(cfg) = next else {
        return;
    };
    let was_dark = LIVE_PT_STATE.with(|c| {
        c.try_borrow()
            .map_or(cfg.theme.dark_mode, |g| g.1.dark_mode)
    });
    if !theme_flips_on_screen(cfg.theme.dark_mode, was_dark) {
        glass_gfx::theme_fade::release();
        return;
    }
    sync_live_powertools_state(&cfg);
    apply_dock_config_global((*cfg).clone());
    apply_standalone_island_config_global((*cfg).clone());
    apply_widgets_config_global((*cfg).clone());
    if !apply_day_night_wallpaper(&cfg, session_hwnd) {
        glass_gfx::theme_fade::release();
    }
}

/// Starts the wallpaper of the current theme when a day and night pair is set. The new picture
/// arrives later and lets the cover dissolve then.
fn apply_day_night_wallpaper(cfg: &AppConfig, session_hwnd: HWND) -> bool {
    if cfg.wallpaper.mode != glass_core::WallpaperMode::Picture {
        return false;
    }
    let Some(target) = cfg.wallpaper.resolve_day_night_path(cfg.theme.dark_mode) else {
        return false;
    };
    spawn_bg_wallpaper_apply(
        std::path::PathBuf::from(target),
        cfg.wallpaper.fit,
        cfg.wallpaper.dim_pct,
        cfg.wallpaper.blur_pct,
        cfg.wallpaper.auto_accent_from_wallpaper,
        session_hwnd.0 as isize,
    );
    true
}

/// The desktop picture is changing: glass, bars and widgets follow it.
fn desktop_picture_changed(session_hwnd: HWND) {
    follow_wallpaper_change(session_hwnd);
    refresh_topbar_wallpaper_global(false);
    refresh_widgets_wallpaper_global();
    glass_gfx::theme_fade::release();
}

/// A fade is over. What was read during it can be out of date: colours sampled from the screen, and
/// the wallpaper file, which Windows names late.
fn backdrop_settled() {
    glass_win_shell::clear_top_color_cache();
    refresh_topbar_wallpaper_global(true);
    refresh_widgets_wallpaper_global();
}

/// Milliseconds of the last picture change that we started and already followed.
static OWN_PICTURE_CHANGE_MS: AtomicU64 = AtomicU64::new(0);

fn is_echo_of_own_picture_change(now_ms: u64, own_ms: u64) -> bool {
    own_ms != 0 && now_ms.saturating_sub(own_ms) < glass_gfx::WALLPAPER_FOLLOW_MS as u64
}

/// The Dock, the TopBar and the widgets each keep a copy of the whole config and send that whole
/// copy back when the user changes something in them. So every change goes to all of them, also a
/// change that one of them does not show: a stale copy undoes it (a pin lost from the Dock).
fn sync_config_copies(
    cfg: &AppConfig,
    dock: &DockController,
    topbar: &Option<TopBarController>,
    widgets: &Option<WidgetsController>,
) {
    dock.apply_config(cfg.clone());
    if let Some(tb) = topbar {
        tb.apply_config(cfg.clone());
    }
    if let Some(w) = widgets {
        w.apply_config(cfg.clone());
    }
}

fn apply_shell_config_diff(
    current: &mut AppConfig,
    next: AppConfig,
    diff: &ConfigChangeSet,
    powertools: &mut PowerToolsManager,
    dock: &DockController,
    topbar: &Option<TopBarController>,
    standalone_island: &mut Option<StandaloneIslandController>,
    widgets: &Option<WidgetsController>,
    notif_bridge: &mut Option<NotificationBridgeService>,
    session_hwnd: HWND,
    power_paused: bool,
) {
    if !diff.any() {
        return;
    }
    let prev_awake = current.powertools.awake;
    let prev_dark = current.theme.dark_mode;
    *current = next;
    let mut light_switch_changed_theme = false;

    if diff.privacy {
        set_log_level(if current.privacy.diagnostic_mode {
            LogLevel::Debug
        } else {
            current.privacy.log_level
        });
    }
    if diff.performance {
        sync_performance_runtime(current);
    }
    if diff.animations {
        glass_gfx::set_global_motion(&current.animations, is_os_reduced_motion_enabled());
    }
    if diff.general || diff.animations {
        glass_win_shell::set_haptics_enabled(
            current.general.haptics_enabled && !is_os_reduced_motion_enabled(),
        );
    }
    if diff.general {
        set_win_key_menu_enabled(current.general.win_key_opens_menu, session_hwnd.0 as isize);
        sync_spotlight_hotkey(current.general.spotlight_enabled, session_hwnd);
    }
    if diff.notifications {
        sync_volume_hotkeys(current.notifications.enabled, session_hwnd);
    }
    if diff.topbar {
        set_win_p_enabled(current.topbar.enabled, session_hwnd.0 as isize);
    }
    if diff.powertools {
        powertools.apply_config(current.powertools.clone());
        sync_light_switch_timer(session_hwnd_from_guard(), current.powertools.light_switch);
        let lang = detect_os_lang(&current.general.language);
        if current.powertools.awake != prev_awake && current.notifications.enabled {
            let msg = if current.powertools.awake {
                lang.t("pt.awake_on")
            } else {
                lang.t("pt.awake_off")
            };
            let eff_theme = effective_theme_for(current);
            let _ = emit_system_status(StatusNoticePayload {
                kind: StatusEventKind::Power,
                title: msg,
                subtitle: "",
                dwell_ms: 2_200,
                theme: &eff_theme,
                rtl: lang.is_rtl(),
                suppressed: false,
            });
        }
        if current.powertools.light_switch
            && current.theme.resolved_mode() == glass_core::ThemeMode::Schedule
        {
            if let Some(desired_dark) = powertools.check_light_switch(current.theme.dark_mode) {
                if current.apply_light_switch_if_scheduled(desired_dark) {
                    let _ = current.save();
                    light_switch_changed_theme = true;
                }
            }
        }
    }
    sync_live_powertools_state(current);
    let theme_flips = theme_flips_on_screen(current.theme.dark_mode, prev_dark);
    if theme_flips && !power_paused {
        cover_screen_for_theme_change();
    }
    // The new wallpaper arrives later and lets the picture go then.
    let mut wallpaper_pending = false;
    sync_config_copies(current, dock, topbar, widgets);
    sync_standalone_island(standalone_island, current, power_paused);
    if diff.wallpaper || theme_flips || light_switch_changed_theme {
        sync_wallpaper_slideshow_timer(session_hwnd, current);
        if diff.wallpaper {
            glass_win_shell::clear_top_color_cache();
            if let Some(ref tb) = topbar {
                tb.refresh_adaptive_color();
            }
        }
        // Dynamic Day / Night wallpaper pair switching (event-driven, zero polling).
        if theme_flips || light_switch_changed_theme {
            wallpaper_pending = apply_day_night_wallpaper(current, session_hwnd);
        }
    }
    if theme_flips && !wallpaper_pending {
        glass_gfx::theme_fade::release();
    }
    let lang = detect_os_lang(&current.general.language);
    let island_active =
        glass_island_effective_active(current, topbar.is_some(), standalone_island.is_some());
    let eff_theme = effective_theme_for(current);
    set_notification_routing_config(
        current.notifications.enabled,
        current.notifications.show_windows_banners,
        current.notifications.banner_position,
        &eff_theme,
        lang.is_rtl(),
        lang,
    );
    if diff.notifications || diff.topbar || diff.affects_glass_island() {
        sync_notification_bridge(current, notif_bridge, session_hwnd, island_active);
    }
    if diff.theme
        || diff.notifications
        || diff.general
        || diff.battery
        || diff.performance
        || diff.powertools
        || light_switch_changed_theme
    {
        update_notification_banner_style(
            current.notifications.banner_position,
            &eff_theme,
            lang.is_rtl(),
        );
        sync_spaces_snap_config(&glass_core::SpacesStore::load(), &eff_theme, lang);
    }
    if diff.dock || diff.topbar || diff.affects_glass_island() {
        set_glass_island_top_clearance(
            if current.topbar.enabled && !current.topbar.reserve_work_area {
                current.topbar.height
            } else {
                0.0
            },
        );
        set_glass_island_dock_clearance(dock.current_bottom_clearance_dip());
    }
    if diff.affects_glass_island()
        || diff.notifications
        || diff.theme
        || diff.general
        || diff.battery
        || diff.performance
        || light_switch_changed_theme
    {
        apply_glass_island_config(
            island_active,
            &eff_theme,
            lang.is_rtl(),
            current.topbar.clock_24h,
        );
        set_layout_change_callback(Some(Box::new(|| {
            push_cmd(ShellCommand::RefreshTopBarStatus);
            wake_main_loop();
        })));
        apply_layout_indicator_config(LayoutIndicatorConfig {
            flash_enabled: current.notifications.layout_flash_enabled,
            switch_assist: current.general.layout_switch_assist,
            show_over_fullscreen: current.notifications.layout_always_on_top,
            hide_fullscreen: current.notifications.layout_hide_fullscreen,
            glass_island_enabled: island_active && current.topbar.glass_island.show_layout_flash,
            banner_position: current.notifications.banner_position,
            theme: eff_theme,
            rtl: lang.is_rtl(),
        });
    }
}

struct SingleInstanceMutexGuard(HANDLE);

impl Drop for SingleInstanceMutexGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = ReleaseMutex(self.0);
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Invisible top-level window (never `HWND_MESSAGE`) that receives Windows `WM_QUERYENDSESSION`,
/// `WM_ENDSESSION`, `WM_POWERBROADCAST`, and `WM_WTSSESSION_CHANGE` broadcasts even if no other
/// shell window is currently focused.
struct SessionWindowGuard {
    hwnd: HWND,
    session_notify: Option<SessionNotifyGuard>,
    display_notify: Option<PowerSettingNotifyGuard>,
    acdc_notify: Option<PowerSettingNotifyGuard>,
    energy_saver_notify: Option<PowerSettingNotifyGuard>,
    brightness_notify: Option<PowerSettingNotifyGuard>,
    network_notify: Option<NetworkStatusNotifyGuard>,
}

impl SessionWindowGuard {
    fn create() -> Option<Self> {
        unsafe {
            let hinstance = GetModuleHandleW(None).ok()?;
            let cls = w!("GlassShellSessionListener");
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(session_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: cls,
                ..Default::default()
            };
            let _ = RegisterClassExW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                cls,
                w!("GlassShell Session"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            )
            .ok()?;
            let session_notify = SessionNotifyGuard::register(hwnd);
            let display_notify = PowerSettingNotifyGuard::register_display_state(hwnd);
            let acdc_notify = PowerSettingNotifyGuard::register_acdc_power_source(hwnd);
            let energy_saver_notify = PowerSettingNotifyGuard::register_energy_saver(hwnd);
            let brightness_notify = PowerSettingNotifyGuard::register_monitor_brightness(hwnd);
            let network_notify =
                NetworkStatusNotifyGuard::register(hwnd.0 as isize, WM_APP_NETWORK_STATUS_CHANGED);
            Some(Self {
                hwnd,
                session_notify,
                display_notify,
                acdc_notify,
                energy_saver_notify,
                brightness_notify,
                network_notify,
            })
        }
    }
}

static SESSION_HWND: AtomicIsize = AtomicIsize::new(0);

fn session_hwnd_from_guard() -> HWND {
    let raw = SESSION_HWND.load(Ordering::Acquire);
    if raw == 0 {
        HWND::default()
    } else {
        HWND(raw as *mut _)
    }
}

fn sync_light_switch_timer(hwnd: HWND, enabled: bool) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        if enabled {
            let _ = SetTimer(hwnd, TIMER_LIGHT_SWITCH_ID, 60_000, None);
        } else {
            let _ = KillTimer(hwnd, TIMER_LIGHT_SWITCH_ID);
        }
    }
}

fn sync_wallpaper_slideshow_timer(hwnd: HWND, cfg: &AppConfig) {
    if hwnd.0.is_null() {
        return;
    }
    let bat = glass_win_shell::get_battery_status_full();
    let should_run = glass_win_shell::SlideshowScheduler::should_run_now(
        cfg.wallpaper.mode,
        cfg.wallpaper.slideshow_pause_on_battery,
        bat,
    );
    unsafe {
        if should_run {
            let ms = glass_win_shell::SlideshowScheduler::interval_ms(
                cfg.wallpaper.slideshow_interval_mins,
            );
            let _ = SetTimer(hwnd, TIMER_WALLPAPER_SLIDESHOW_ID, ms, None);
        } else {
            let _ = KillTimer(hwnd, TIMER_WALLPAPER_SLIDESHOW_ID);
        }
    }
}

fn spawn_bg_wallpaper_apply(
    src: std::path::PathBuf,
    fit: glass_core::WallpaperFit,
    dim_pct: u8,
    blur_pct: u8,
    auto_accent: bool,
    notify_hwnd: isize,
) {
    let _ = std::thread::Builder::new()
        .name("glass-wp-bg".into())
        .spawn(move || {
            let Ok(eff_path) =
                glass_win_shell::prepare_wallpaper_for_apply(&src, dim_pct, blur_pct)
            else {
                return;
            };
            // The surfaces change together with the picture, not after it.
            glass_win_shell::wallpaper::expect_wallpaper(&eff_path);
            let changing = unsafe {
                windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                    HWND(notify_hwnd as *mut _),
                    WM_APP_WALLPAPER_CHANGING,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
            if let Err(e) = changing {
                log_msg(
                    LogLevel::Warn,
                    "wallpaper",
                    &format!("cannot tell the shell: {e}"),
                );
            }
            if glass_win_shell::apply_wallpaper_picture(&eff_path, None, fit).is_ok() {
                let accent = if auto_accent {
                    glass_win_shell::extract_accent_from_wallpaper_file(&src).map(|(rgb, _)| rgb)
                } else {
                    None
                };
                if let Ok(mut g) = PENDING_WALLPAPER_APPLIED.lock() {
                    *g = Some((Some(src.to_string_lossy().to_string()), accent));
                }
                if notify_hwnd != 0 {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                            HWND(notify_hwnd as *mut _),
                            WM_APP_WALLPAPER_APPLIED,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
        });
}

impl Drop for SessionWindowGuard {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            // Unregister WTS, network, and power setting notifications before destroying the listener HWND.
            drop(self.network_notify.take());
            drop(self.brightness_notify.take());
            drop(self.energy_saver_notify.take());
            drop(self.acdc_notify.take());
            drop(self.display_notify.take());
            drop(self.session_notify.take());
            SESSION_HWND.store(0, Ordering::Release);
            OCCLUSION_TIMER_ARMED.store(false, Ordering::Release);
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_STARTUP_MEM_TRIM_ID);
                let _ = KillTimer(self.hwnd, TIMER_LIGHT_SWITCH_ID);
                let _ = KillTimer(self.hwnd, TIMER_OCCLUSION_DEBOUNCE_ID);
                let _ = KillTimer(self.hwnd, TIMER_BT_PROBE_ID);
                let _ = KillTimer(self.hwnd, TIMER_WIFI_PROBE_ID);
                let _ = KillTimer(self.hwnd, TIMER_WALLPAPER_SLIDESHOW_ID);
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}

unsafe extern "system" fn session_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match msg {
        WM_QUERYENDSESSION | WM_ENDSESSION => {
            LRESULT(handle_end_session_window_msg(msg, wparam.0).unwrap_or(0))
        }
        // `taskkill` without `/F` asks nicely. The default answer would destroy only this window and
        // leave the shell running without hotkeys and system events.
        WM_CLOSE => {
            log_msg(LogLevel::Info, "session", "Asked to close, quitting");
            push_cmd(ShellCommand::Quit);
            glass_gfx::dismiss_active_modal();
            wake_main_loop();
            LRESULT(0)
        }
        WM_WTSSESSION_CHANGE => {
            if let Some(ev) = parse_wts_session_change(wparam.0) {
                push_cmd(ShellCommand::SessionLockChanged(
                    ev == SessionLockEvent::Locked,
                ));
                wake_main_loop();
            }
            LRESULT(0)
        }
        WM_TIMECHANGE => {
            push_cmd(ShellCommand::ClockChanged);
            wake_main_loop();
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            if !is_applying_managed_work_area() {
                let picture = windows::Win32::UI::WindowsAndMessaging::SPI_SETDESKWALLPAPER;
                if msg == WM_SETTINGCHANGE && wparam.0 == picture.0 as usize {
                    let own = OWN_PICTURE_CHANGE_MS.load(Ordering::Relaxed);
                    if !is_echo_of_own_picture_change(now_millis(), own) {
                        OWN_PICTURE_CHANGE_MS.store(now_millis(), Ordering::Relaxed);
                        // Posted: a broadcast can arrive while a surface is busy, and the change
                        // would be lost for it.
                        let posted =
                            PostMessageW(hwnd, WM_APP_WALLPAPER_CHANGING, WPARAM(0), LPARAM(0));
                        if let Err(e) = posted {
                            log_msg(LogLevel::Warn, "wallpaper", &format!("not followed: {e}"));
                        }
                    }
                    return LRESULT(0);
                }
                push_cmd(ShellCommand::SyncSystemSettings);
                wake_main_loop();
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            push_cmd(ShellCommand::GraphicsDeviceLost);
            wake_main_loop();
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            push_cmd(ShellCommand::DisplayChanged);
            wake_main_loop();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DWMCOLORIZATIONCOLORCHANGED => {
            push_cmd(ShellCommand::DwmColorizationChanged);
            wake_main_loop();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_POWERBROADCAST => {
            if let Some(pct) = parse_monitor_brightness_broadcast(wparam.0, lparam.0) {
                push_cmd(ShellCommand::HardwareBrightnessChanged(pct));
                wake_main_loop();
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            if let Some(state) = parse_display_state_broadcast(wparam.0, lparam.0) {
                push_cmd(ShellCommand::DisplayStateChanged(state));
            } else if let Some(src) = parse_acdc_power_source_broadcast(wparam.0, lparam.0) {
                push_cmd(ShellCommand::PowerSourceChanged(src));
            } else if let Some(saver) = parse_energy_saver_broadcast(wparam.0, lparam.0) {
                push_cmd(ShellCommand::EnergySaverChanged(saver));
            } else if wparam.0 == PBT_APMPOWERSTATUSCHANGE {
                push_cmd(ShellCommand::PowerStatusChanged);
            }
            push_cmd(ShellCommand::SyncSystemSettings);
            wake_main_loop();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DEVICECHANGE => {
            if matches!(
                wparam.0,
                DBT_DEVNODES_CHANGED | DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE
            ) {
                let _ = SetTimer(hwnd, TIMER_BT_PROBE_ID, 750, None);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_HOTKEY => {
            let hk_id = wparam.0 as i32;
            if handle_volume_hotkey(hk_id, hwnd) {
                return LRESULT(0);
            }
            if hk_id == HOTKEY_SPOTLIGHT_ID {
                if is_spotlight_open() {
                    let _ = close_spotlight_if_open();
                } else if IN_SETTINGS_MODAL.load(Ordering::Acquire) {
                    open_spotlight_over_settings();
                } else {
                    push_cmd(ShellCommand::OpenSpotlight { by_key: true });
                    wake_main_loop();
                }
            } else if IN_SETTINGS_MODAL.load(Ordering::Acquire) {
                dispatch_live_powertool_hotkey_guarded(hk_id);
            } else {
                push_cmd(ShellCommand::PowerToolHotkey(hk_id));
                wake_main_loop();
            }
            LRESULT(0)
        }
        m if m == WM_APP_NOTIF_BRIDGE_UPDATE => {
            // Direct call: the command queue is not drained while the center's popover is open.
            glass_topbar::flyouts::refresh_open_calendar_flyout();
            glass_topbar::refresh_island_notifications();
            push_cmd(ShellCommand::NotificationsUpdated);
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_NETWORK_STATUS_CHANGED => {
            let _ = SetTimer(hwnd, TIMER_WIFI_PROBE_ID, 600, None);
            LRESULT(0)
        }
        m if m == WM_APP_THEME_BEHIND_POPUP => {
            repaint_theme_behind_popup(hwnd);
            LRESULT(0)
        }
        m if m == WM_APP_WALLPAPER_APPLIED => {
            // Not from the queue: an open popup would hold the picture on screen.
            glass_gfx::theme_fade::release();
            push_cmd(ShellCommand::WallpaperApplied);
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_WALLPAPER_CHANGING => {
            OWN_PICTURE_CHANGE_MS.store(now_millis(), Ordering::Relaxed);
            desktop_picture_changed(hwnd);
            LRESULT(0)
        }
        m if m == WM_APP_BACKDROP_SETTLED => {
            // The cover goes first, the wallpaper a moment later: repainting everything between
            // the two costs a frame in the middle of the fade.
            if glass_gfx::wallpaper_follow::is_running() {
                return LRESULT(0);
            }
            backdrop_settled();
            push_cmd(ShellCommand::BackdropSettled);
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_HARDWARE_VOLUME => {
            push_cmd(ShellCommand::HardwareVolumeChanged);
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_POWERTOOL_HOTKEY => {
            let hk_id = wparam.0 as i32;
            if IN_SETTINGS_MODAL.load(Ordering::Acquire) {
                dispatch_live_powertool_hotkey_guarded(hk_id);
            } else {
                push_cmd(ShellCommand::PowerToolHotkey(hk_id));
                wake_main_loop();
            }
            LRESULT(0)
        }
        m if m == WM_APP_QUICK_LOOK_SPACE => {
            push_cmd(ShellCommand::QuickLookSpace(wparam.0 as isize));
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_QUICK_LOOK_READY => {
            push_cmd(ShellCommand::QuickLookReady);
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_ALT_TAB_OPEN => {
            let (reverse, sticky) = ((wparam.0 & 1) != 0, (wparam.0 & 2) != 0);
            // Settings and other persistent windows stay open under the switcher.
            if glass_gfx::persistent_modal_open() {
                open_alt_tab_over_modal(reverse, sticky);
                return LRESULT(0);
            }
            // Flyouts, menus and overlays close now instead of holding the switcher in their queue.
            if glass_gfx::defer_until_popups_dismissed(hwnd, msg, wparam, lparam) {
                return LRESULT(0);
            }
            push_cmd(ShellCommand::OpenAltTab { reverse, sticky });
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_SYSTEM_TOGGLES => {
            push_cmd(ShellCommand::SystemTogglesChanged);
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_WIN_P => {
            if IN_SETTINGS_MODAL.load(Ordering::Acquire) {
                return LRESULT(0);
            }
            if is_spotlight_open() {
                let _ = close_spotlight_if_open();
            }
            // A second `Win+P` closes the popover.
            if glass_gfx::active_modal_hwnd() != 0 {
                let _ = glass_gfx::dismiss_active_modal();
                return LRESULT(0);
            }
            push_cmd(ShellCommand::OpenProjectionMenu);
            wake_main_loop();
            LRESULT(0)
        }
        m if m == WM_APP_WIN_KEY_MENU => {
            if is_logo_menu_open() {
                let _ = glass_gfx::dismiss_active_modal();
                return LRESULT(0);
            }
            if IN_SETTINGS_MODAL.load(Ordering::Acquire) {
                return LRESULT(0);
            }
            if is_spotlight_open() {
                let _ = close_spotlight_if_open();
                return LRESULT(0);
            }
            if close_start_if_open() || close_launchpad_if_open() {
                return LRESULT(0);
            }
            if glass_gfx::active_modal_hwnd() != 0 {
                let _ = glass_gfx::defer_until_modal_closed(
                    hwnd,
                    WM_APP_WIN_KEY_MENU,
                    WPARAM(0),
                    LPARAM(0),
                );
                return LRESULT(0);
            }
            if !WIN_MENU_TOGGLE_QUEUED.swap(true, Ordering::AcqRel) {
                push_cmd(ShellCommand::WinKeyTap);
                wake_main_loop();
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_STARTUP_MEM_TRIM_ID => {
            let _ = KillTimer(hwnd, TIMER_STARTUP_MEM_TRIM_ID);
            push_cmd(ShellCommand::TrimIdleMemory);
            wake_main_loop();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_LIGHT_SWITCH_ID => {
            push_cmd(ShellCommand::CheckLightSwitch);
            wake_main_loop();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_OCCLUSION_DEBOUNCE_ID => {
            let _ = KillTimer(hwnd, TIMER_OCCLUSION_DEBOUNCE_ID);
            OCCLUSION_TIMER_ARMED.store(false, Ordering::Release);
            push_cmd(ShellCommand::CheckWindowBounds);
            wake_main_loop();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_DONGLE_POLL_ID => {
            push_cmd(ShellCommand::ProbeDongleMice);
            wake_main_loop();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_PODS_SCAN_ID => {
            push_cmd(ShellCommand::ScanPods);
            wake_main_loop();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_PODS_STOP_ID => {
            let _ = KillTimer(hwnd, TIMER_PODS_STOP_ID);
            record_pods_history();
            // Ear detection keeps listening between the battery windows.
            if !EAR_WATCH.load(Ordering::Acquire) {
                stop_pods_watch();
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_BT_PROBE_ID => {
            let _ = KillTimer(hwnd, TIMER_BT_PROBE_ID);
            push_cmd(ShellCommand::ProbeBluetoothDevices);
            push_cmd(ShellCommand::ProbeDongleMice);
            wake_main_loop();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_WIFI_PROBE_ID => {
            let _ = KillTimer(hwnd, TIMER_WIFI_PROBE_ID);
            push_cmd(ShellCommand::ProbeWifiStatus);
            wake_main_loop();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == TIMER_WALLPAPER_SLIDESHOW_ID => {
            push_cmd(ShellCommand::SlideshowTick);
            wake_main_loop();
            LRESULT(0)
        }
        _ => {
            let ipc = open_settings_ipc_msg();
            if ipc != 0 && msg == ipc {
                push_cmd(ShellCommand::OpenSettings);
                wake_main_loop();
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

fn sync_file_transfer_monitor(
    slot: &mut Option<FileTransferMonitor>,
    cfg: &AppConfig,
    island_active: bool,
) {
    let want = island_active && cfg.topbar.glass_island.show_transfers;
    if want && slot.is_none() {
        let cb: glass_win_shell::TransferCallback = Arc::new(|info: Option<NativeTransferInfo>| {
            let snap = info.map(|t| {
                let detail = if t.completed {
                    "100%".to_string()
                } else if !t.subtitle.is_empty() {
                    t.subtitle
                } else if let Some(p) = t.percent {
                    format!("{p}%")
                } else {
                    String::new()
                };
                IslandTransferSnapshot {
                    label: t.title,
                    percent: t.percent.map(|p| p as f32 / 100.0),
                    detail,
                    is_download: matches!(t.kind, NativeTransferKind::Download),
                    completed: t.completed,
                }
            });
            set_glass_island_transfer_snapshot(snap);
        });
        *slot = FileTransferMonitor::start(cb);
        TRANSFERS_MONITOR_ACTIVE.store(slot.is_some(), Ordering::Release);
    } else if !want && slot.is_some() {
        TRANSFERS_MONITOR_ACTIVE.store(false, Ordering::Release);
        drop(slot.take());
        set_glass_island_transfer_snapshot(None);
    }
}

fn shutdown_ui_caches_and_gfx() {
    glass_launchpad::destroy_launchpad();
    glass_spotlight::destroy_spotlight();
    glass_topbar::destroy_media_banner();
    glass_topbar::destroy_tray_tooltip();
    glass_topbar::clear_control_center_caches();
    glass_topbar::clear_flyout_caches();
    glass_widgets::shutdown_widgets_caches();
    glass_powertools::destroy_hud_toast();
    destroy_quick_look();
    destroy_alt_tab_switcher();
    destroy_spaces_snap();
    destroy_layout_indicator();
    destroy_glass_island();
    destroy_notification_banners();
    glass_win_shell::audio_viz_shutdown();
    glass_win_shell::clear_win_shell_caches();
    glass_gfx::shutdown_shared_gfx();
}

/// 101 is the exit code Rust itself uses for a panicking main thread.
fn terminate_after_panic() {
    emergency_restore_shell();
    // SAFETY: the pseudo handle of the current process is always valid.
    if let Err(e) = unsafe {
        windows::Win32::System::Threading::TerminateProcess(
            windows::Win32::System::Threading::GetCurrentProcess(),
            101,
        )
    } {
        glass_core::logging::log_msg(
            glass_core::config::LogLevel::Error,
            "panic",
            &format!("TerminateProcess failed: {e}"),
        );
    }
}

/// Runs the closure only if its scope is left by a panic unwinding through it.
struct RestoreOnUnwind<F: FnMut()>(F);

impl<F: FnMut()> Drop for RestoreOnUnwind<F> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            (self.0)();
        }
    }
}

/// Panics Rust raises right before aborting (no unwinding, so no `Drop` will run).
fn is_abort_panic(message: &str) -> bool {
    message.contains("panic in a function that cannot unwind")
        || message.contains("panic in a destructor during cleanup")
}

/// Set while the scan stays on for ear detection.
static EAR_WATCH: AtomicBool = AtomicBool::new(false);

/// Stores the charge of the earphones heard in the latest scan window.
fn record_pods_history() {
    for d in get_cached_bt_devices().unwrap_or_default() {
        if d.state != BtConnectionState::Connected {
            continue;
        }
        let Some(pods) = d.apple_pid.and_then(fresh_pods_battery) else {
            continue;
        };
        if let Some(pct) = pods.headline_pct() {
            let charging = [pods.single, pods.left, pods.right]
                .into_iter()
                .flatten()
                .any(|p| p.charging);
            record_battery(&bt_battery_key(d.address), pct, charging);
        }
    }
}

/// Stores what Windows just enumerated. Earphones read over the air are stored per scan instead.
fn record_bt_history(devices: &[BtDeviceInfo]) {
    for d in devices {
        // Never mix sources: what Windows says about AirPods is not what they say themselves.
        if d.state != BtConnectionState::Connected || d.apple_pid.is_some_and(is_proximity_model) {
            continue;
        }
        if let Some(pct) = d.battery_pct {
            record_battery(&bt_battery_key(d.address), pct, false);
        }
    }
}

/// Gamepads that Bluetooth does not already list with a percentage.
fn unlisted_gamepads(devices: &[BtDeviceInfo]) -> Vec<Gamepad> {
    let listed: Vec<u8> = devices
        .iter()
        .filter(|d| {
            d.state == BtConnectionState::Connected && d.device_type == BtDeviceType::Gamepad
        })
        .filter_map(|d| d.battery_pct)
        .collect();
    without_listed(gamepads(), &listed)
}

/// XInput gives a level, not a number: it goes into the name, and no percentage is shown.
fn gamepad_card(pad: &Gamepad, lang: UiLang) -> IslandBluetoothCard {
    IslandBluetoothCard {
        name: format!(
            "{} · {}",
            lang.t("bt.gamepad"),
            lang.t(pad.level.label_key())
        ),
        battery_pct: None,
        connected: true,
        is_audio: false,
        pods: None,
        glyph: glass_core::DeviceGlyph::Gamepad,
    }
}

/// Listens for earphone broadcasts; readings wake the main loop.
fn watch_earphones(product_ids: &[u16]) {
    let on_change: std::sync::Arc<dyn Fn() + Send + Sync> = std::sync::Arc::new(|| {
        PODS_BATTERY_DIRTY.store(true, Ordering::Release);
        wake_main_loop();
    });
    if let Err(e) = watch_pods(product_ids, on_change) {
        log_msg(
            LogLevel::Warn,
            "bluetooth",
            &format!("Earphone battery watcher failed: {e}"),
        );
    }
}

/// One short scan window; without a timer to end it, it does not start.
fn start_pods_scan(product_ids: &[u16], session: Option<HWND>) {
    let Some(hwnd) = session else { return };
    let window_ms = PODS_SCAN_WINDOW.as_millis() as u32;
    // SAFETY: the session window lives on this thread for the whole main loop.
    if unsafe { SetTimer(hwnd, TIMER_PODS_STOP_ID, window_ms, None) } != 0 {
        watch_earphones(product_ids);
    }
}

/// Arms only the timers that have something to read; none while probing is paused.
fn arm_battery_timers(hwnd: HWND, cadence: Option<ProbeCadence>, mouse: bool, pods: bool) {
    let timers = [
        (
            TIMER_DONGLE_POLL_ID,
            cadence.filter(|_| mouse).map(|c| c.mouse),
        ),
        (TIMER_PODS_SCAN_ID, cadence.filter(|_| pods).map(|c| c.pods)),
    ];
    for (id, every) in timers {
        // SAFETY: plain timer calls on a window owned by this thread.
        unsafe {
            match every {
                Some(every) => {
                    if SetTimer(hwnd, id, every.as_millis() as u32, None) == 0 {
                        log_msg(LogLevel::Warn, "power", "Battery poll timer failed");
                    }
                }
                // Fails harmlessly when the timer was not armed.
                None => {
                    let _ = KillTimer(hwnd, id);
                }
            }
        }
    }
}

fn mouse_card(mouse: &DongleMouse) -> IslandBluetoothCard {
    IslandBluetoothCard {
        name: mouse.name.clone(),
        battery_pct: Some(mouse.pct),
        connected: true,
        is_audio: false,
        pods: None,
        glyph: glass_core::DeviceGlyph::Mouse,
    }
}

/// Bluetooth devices first, then mice on their own receivers, then XInput gamepads.
fn publish_device_cards(devices: &[BtDeviceInfo], lang: UiLang) {
    let mut cards: Vec<IslandBluetoothCard> = devices
        .iter()
        .map(|d| IslandBluetoothCard {
            name: d.display_name(),
            battery_pct: d.battery_pct,
            connected: d.state == BtConnectionState::Connected,
            pods: d.pods,
            glyph: d.glyph(),
            is_audio: matches!(
                d.device_type,
                BtDeviceType::Audio | BtDeviceType::Headphones | BtDeviceType::Speaker
            ),
        })
        .collect();
    cards.extend(dongle_mice().iter().map(mouse_card));
    cards.extend(
        unlisted_gamepads(devices)
            .iter()
            .map(|p| gamepad_card(p, lang)),
    );
    set_glass_island_bt_devices_snapshot(cards);
}

fn main() {
    // Declared first, so it runs after every RAII local has been dropped while unwinding.
    // Ending the process here skips the TLS destructors, where releasing D3D/D2D raises
    // DXGI 0x87A and masks the panic.
    let _exit_on_panic = RestoreOnUnwind(terminate_after_panic);
    let args: Vec<String> = std::env::args().collect();
    // Paths first: the watchdog must look for the recovery file in the same data dir.
    init_portable_paths_from_args(&args);

    if args.len() >= 3 && args[1] == "--watchdog" {
        if let Ok(pid) = args[2].parse::<u32>() {
            run_watchdog_loop(pid);
        }
        return;
    }

    let (should_exit, post_update_ver) = handle_cli_args(&args);
    if should_exit {
        return;
    }

    let os_build = get_windows_build_number();
    if os_build > 0 && os_build < MIN_SUPPORTED_WINDOWS_BUILD {
        unsafe {
            MessageBoxW(
                HWND::default(),
                w!("GlassShell requires Windows 10 (version 1809 / Build 17763 or newer) or Windows 11 (64-bit).\n\nWindows 7, Windows 8/8.1, and older Windows 10 builds are not supported."),
                w!("GlassShell — Unsupported Windows Version"),
                MB_OK | MB_ICONWARNING,
            );
        }
        return;
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    #[cfg(debug_assertions)]
    if args.len() >= 3 && args[1] == "--modal-demo" {
        // SAFETY: dialogs need OLE on this thread; the process ends right after.
        unsafe {
            let _ = OleInitialize(None);
        }
        modal_demo::run(&args[2]);
        return;
    }

    // Acquire the single-instance mutex BEFORE installing the taskbar-restoring panic hook or
    // initializing OLE so a crashing 2nd instance can never disturb the primary instance's taskbar.
    let open_settings_on_launch = args.iter().any(|a| a == "--open-settings");
    let single_instance_guard = unsafe {
        match CreateMutexW(None, true, w!("Local\\GlassShellSingleInstanceMutex")) {
            Ok(h) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    if open_settings_on_launch {
                        if let Ok(existing) =
                            FindWindowW(w!("GlassShellSessionListener"), w!("GlassShell Session"))
                        {
                            if !existing.0.is_null() {
                                let mut pid = 0u32;
                                GetWindowThreadProcessId(existing, Some(&mut pid));
                                if pid != 0 {
                                    let _ = AllowSetForegroundWindow(pid);
                                }
                                let ipc = open_settings_ipc_msg();
                                if ipc != 0 {
                                    let _ = PostMessageW(existing, ipc, WPARAM(0), LPARAM(0));
                                }
                            }
                        }
                    }
                    let _ = CloseHandle(h);
                    return;
                }
                SingleInstanceMutexGuard(h)
            }
            Err(_) => {
                return;
            }
        }
    };

    // Panic guard. The hook runs for every panic, including ones `catch_unwind` swallows while the
    // shell keeps running, so it restores the shell only when the process is about to abort.
    // A panic that unwinds out of `main` is handled by the guard below; kills by the watchdog.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if is_abort_panic(&info.to_string()) {
            emergency_restore_shell();
        }
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            log_msg(LogLevel::Error, "panic", &format!("{info}"));
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            default_hook(info);
        }));
    }));
    let _restore_on_fatal_panic = RestoreOnUnwind(emergency_restore_shell);

    unsafe {
        let _ = OleInitialize(None);
    }
    glass_gfx::register_eyedropper_fn(glass_powertools::pick_screen_color_rgb_themed);

    let session_window = SessionWindowGuard::create();

    let skip_legacy_prompt = args.iter().any(|a| a == "--no-legacy-prompt");
    let early_choice = (!skip_legacy_prompt && !AppConfig::config_path().exists()).then(|| {
        let _ = paths::ensure_portable_dirs();
        let mut defaults = AppConfig::default();
        let _ = defaults
            .theme
            .sync_system_dark_mode(is_windows_dark_theme_enabled());
        offer_legacy_migration(&defaults)
    });
    let legacy_prompted = !matches!(early_choice, None | Some(LegacyChoice::Nothing));
    let (mut config, is_first_run) = AppConfig::load_or_create_with_status();
    // An imported config belongs to someone who has used GlassShell before.
    let is_first_run = is_first_run && !matches!(early_choice, Some(LegacyChoice::Imported(_)));
    if let Some(choice) = early_choice {
        apply_legacy_choice(&mut config, choice);
    }
    let _ = sync_global_accessibility();
    sync_performance_runtime(&config);
    if is_first_run {
        let os_dark_init = is_windows_dark_theme_enabled();
        let _ = config.theme.sync_system_dark_mode(os_dark_init);
        config.topbar.clock_24h = glass_win_shell::region_uses_24h();
        let input = glass_win_shell::detect_device_preset_input();
        let default_sel = glass_core::FirstRunPresetSelection::from_device(&input);
        let lang = detect_os_lang(&config.general.language);
        let eff_theme = effective_theme_for(&config);
        let answer =
            glass_settings_ui::show_first_run_setup(&eff_theme, lang, &input, &default_sel);
        // The Store wants consent before the desktop changes, so closing the window means "no".
        // Nothing has been changed yet; the window comes again at the next start.
        if answer.is_none() && glass_win_shell::package::is_packaged() {
            if let Err(e) = std::fs::remove_file(AppConfig::config_path()) {
                log_msg(
                    LogLevel::Warn,
                    "startup",
                    &format!("Setup was closed, but the new config stays: {e}"),
                );
            }
            drop(session_window);
            shutdown_ui_caches_and_gfx();
            shutdown_audio_thread_locals();
            unsafe { OleUninitialize() };
            drop(single_instance_guard);
            return;
        }
        // Closing the window is not consent to start with Windows.
        let chosen = answer.unwrap_or(glass_core::FirstRunPresetSelection {
            autostart: false,
            ..default_sel
        });
        let mut mods = glass_core::TopBarModulesConfig::load_or_create();
        glass_core::apply_first_run_preset(&mut config, &mut mods, &chosen, &input);
        if chosen.autostart {
            if let Err(e) = set_autostart(true) {
                config.general.autostart = false;
                log_msg(
                    LogLevel::Warn,
                    "autostart",
                    &format!("First run could not enable autostart: {e}"),
                );
            }
        }
        config.general.last_seen_whats_new_version = APP_VERSION.to_string();
        let _ = mods.save_atomic();
        let _ = config.save();
        sync_performance_runtime(&config);
    } else if glass_core::should_show_whats_new_popup(
        is_first_run,
        &config.general.last_seen_whats_new_version,
        APP_VERSION,
    ) {
        let os_dark_init = is_windows_dark_theme_enabled();
        let _ = config.theme.sync_system_dark_mode(os_dark_init);
        let lang = detect_os_lang(&config.general.language);
        let eff_theme = effective_theme_for(&config);
        let jump_tab = glass_settings_ui::show_whats_new_modal(&eff_theme, lang);
        config.general.last_seen_whats_new_version = APP_VERSION.to_string();
        let _ = config.save();
        if let Some(tab) = jump_tab {
            push_cmd(ShellCommand::OpenSettingsTab(tab));
        }
    }
    if let Some(pos) = args.iter().position(|a| a == "--open-settings-tab") {
        if let Some(tab_id) = args.get(pos + 1) {
            push_cmd(ShellCommand::OpenSettingsTab(
                glass_settings_ui::tab_from_id(tab_id),
            ));
        }
    }
    if !legacy_prompted && !config.general.legacy_appdata_prompt_dismissed && !skip_legacy_prompt {
        let choice = offer_legacy_migration(&config);
        apply_legacy_choice(&mut config, choice);
    }
    set_log_level(if config.privacy.diagnostic_mode {
        LogLevel::Debug
    } else {
        config.privacy.log_level
    });
    // Record why blur is on or off now that the configured log level applies.
    let _ = effective_theme_for(&config);
    log_msg(
        LogLevel::Info,
        "startup",
        &format!(
            "Starting {APP_NAME} v{APP_VERSION} in {} mode",
            paths::current_paths().mode_label()
        ),
    );

    // Sync ThemeMode::System with current Windows theme
    let os_dark = is_windows_dark_theme_enabled();
    if config.theme.sync_system_dark_mode(os_dark) {
        let _ = config.save();
    }

    for entry in glass_win_shell::repair_dead_startup_entries() {
        log_msg(
            LogLevel::Info,
            entry,
            "The entry started a copy that no longer exists. It starts this one now.",
        );
    }

    // Refresh System Footprint manifest (never mutate saved config.animations.reduced_motion from OS state)
    let autostart_status = diagnose_autostart_status();
    match &autostart_status {
        AutostartStatus::DisabledByTaskManager => log_msg(
            LogLevel::Warn,
            "autostart",
            "HKCU\\Run entry exists, but Windows StartupApproved\\Run has disabled it in Task Manager.",
        ),
        AutostartStatus::PathMissing(p) => log_msg(
            LogLevel::Warn,
            "autostart",
            &format!("HKCU\\Run entry points to missing executable: {p}"),
        ),
        AutostartStatus::PathMismatch {
            registered,
            current,
        } => log_msg(
            LogLevel::Warn,
            "autostart",
            &format!(
                "HKCU\\Run entry points to a different copy ({registered}) than current exe ({current}). Re-toggle Autostart in Settings to update it."
            ),
        ),
        _ => {}
    }
    if let Some(command) = glass_win_shell::desktop_context_menu_other_copy() {
        log_msg(
            LogLevel::Warn,
            "desktop_menu",
            &format!(
                "The desktop menu entry starts a different copy ({command}). Turn it on in Settings to use this one."
            ),
        );
    }
    let manifest = collect_system_footprint_full(
        autostart_status == AutostartStatus::Enabled,
        glass_win_shell::has_app_registry_key(),
        glass_win_shell::is_desktop_context_menu_enabled(),
        None,
    );
    let _ = save_manifest(&manifest);

    // Sync performance budgets, hardware acceleration, and tray maintenance interval
    sync_performance_runtime(&config);

    // Wait for Explorer's real Shell_TrayWnd before creating our tray proxy, AppBar, or hiding taskbar.
    // Returns immediately (<0.1 ms) when Explorer is already up; prevents logon startup race conditions.
    let is_autostart_launch = args.iter().any(|a| a == "--autostart");
    let wait_ms = if is_autostart_launch { 15_000 } else { 4_000 };
    if !wait_for_explorer_shell_ready(wait_ms) {
        log_msg(
            LogLevel::Warn,
            "startup",
            &format!(
                "Explorer Shell_TrayWnd not detected within {wait_ms} ms; continuing startup."
            ),
        );
    }

    // A run that died together with its watchdog left the Windows taskbar changed. Undo that before
    // this run saves the current state as the user's own.
    recover_stale_sessions();

    // Pre-warm application index (disk cache + background scan) so Launchpad & Spotlight open instantly
    prewarm_installed_apps_async();

    // Launch external zero-CPU watchdog process
    if config.general.enable_watchdog {
        spawn_watchdog_for_current_process();
    }

    let dock = match DockController::create(
        config.clone(),
        Box::new(|act| match act {
            // Start runs its own loop inside the main one, so closing it can't wait in the queue.
            DockAction::ToggleStart => {
                if !close_start_if_open() {
                    push_cmd(ShellCommand::OpenStart);
                    wake_main_loop();
                }
            }
            DockAction::OpenLaunchpad => push_cmd(ShellCommand::OpenLaunchpad),
            DockAction::OpenSpotlight => push_cmd(ShellCommand::OpenSpotlight { by_key: false }),
            DockAction::OpenSettings => push_cmd(ShellCommand::OpenSettings),
            DockAction::OpenDockSettings => {
                push_cmd(ShellCommand::OpenSettingsTab(SettingsTab::Dock))
            }
            DockAction::OpenWidgetGallery => push_cmd(ShellCommand::OpenWidgetGallery),
            DockAction::ExportBackup => push_cmd(ShellCommand::ExportBackup),
            DockAction::ImportBackup => push_cmd(ShellCommand::ImportBackup),
            DockAction::RestartApp => push_cmd(ShellCommand::RestartApp),
            DockAction::ConfigChanged(cfg) => {
                // An open Settings window saves its own copy, and it never edits the pins itself.
                if glass_settings_ui::open_settings_config()
                    .is_some_and(|open| open.dock.pinned_apps != cfg.dock.pinned_apps)
                {
                    let pins = cfg.dock.pinned_apps.clone();
                    glass_settings_ui::change_open_settings_config(move |c| {
                        c.dock.pinned_apps = pins.clone();
                    });
                }
                push_cmd(ShellCommand::ApplyConfig(cfg));
            }
            DockAction::TopBarRefresh => push_cmd(ShellCommand::RefreshTopBar),
            DockAction::WindowsChanged => push_cmd(ShellCommand::RefreshWindows),
            DockAction::Quit => push_cmd(ShellCommand::Quit),
        }),
    ) {
        Ok(d) => d,
        Err(e) => {
            log_create_error("Dock (GlassShell closes)", &e);
            drop(session_window);
            emergency_restore_shell();
            signal_clean_exit_event(unsafe { GetCurrentProcessId() });
            cleanup_recovery_state_for_current_process();
            shutdown_ui_caches_and_gfx();
            shutdown_audio_thread_locals();
            unsafe { OleUninitialize() };
            drop(single_instance_guard);
            return;
        }
    };

    let session_hwnd = session_window.as_ref().map(|s| s.hwnd).unwrap_or_default();
    SESSION_HWND.store(session_hwnd.0 as isize, Ordering::Release);

    let mut powertools = PowerToolsManager::new_with_hwnd(session_hwnd, config.powertools.clone());
    set_win_key_menu_enabled(config.general.win_key_opens_menu, session_hwnd.0 as isize);
    set_win_p_enabled(config.topbar.enabled, session_hwnd.0 as isize);
    let toggle_watcher = SystemToggleWatcher::start(session_hwnd.0 as isize, WM_APP_SYSTEM_TOGGLES);
    if toggle_watcher.is_none() {
        log_msg(LogLevel::Warn, "toggles", "watcher did not start");
    }
    sync_live_powertools_state(&config);
    sync_light_switch_timer(
        session_hwnd,
        config.powertools.light_switch
            && config.theme.resolved_mode() == glass_core::ThemeMode::Schedule,
    );
    sync_wallpaper_slideshow_timer(session_hwnd, &config);
    if config.powertools.light_switch
        && config.theme.resolved_mode() == glass_core::ThemeMode::Schedule
    {
        push_cmd(ShellCommand::CheckLightSwitch);
    }
    MAIN_WAKE_HWND.store(dock.hwnd.0 as isize, Ordering::SeqCst);
    set_overlay_wake_hwnd(dock.hwnd.0 as isize);

    let topbar = TopBarController::create(
        config.clone(),
        Box::new(|act| match act {
            TopBarAction::OpenAbout => push_cmd(ShellCommand::OpenAbout),
            TopBarAction::OpenSettings => push_cmd(ShellCommand::OpenSettings),
            TopBarAction::OpenTopBarSettings => {
                push_cmd(ShellCommand::OpenSettingsTab(SettingsTab::TopBar))
            }
            TopBarAction::OpenBatterySettings => {
                push_cmd(ShellCommand::OpenSettingsTab(SettingsTab::Battery))
            }
            TopBarAction::OpenNotificationsSettings => push_cmd(ShellCommand::OpenSettingsTab(
                SettingsTab::NotificationsPrivacy,
            )),
            TopBarAction::OpenSpotlight => push_cmd(ShellCommand::OpenSpotlight { by_key: false }),
            TopBarAction::OpenWidgetGallery => push_cmd(ShellCommand::OpenWidgetGallery),
            TopBarAction::ToggleTheme => push_cmd(ShellCommand::ToggleTheme),
            TopBarAction::ExportBackup => push_cmd(ShellCommand::ExportBackup),
            TopBarAction::ImportBackup => push_cmd(ShellCommand::ImportBackup),
            TopBarAction::RestartApp => push_cmd(ShellCommand::RestartApp),
            TopBarAction::ConfigChanged(cfg) => {
                show_theme_behind_popup(&cfg);
                push_cmd(ShellCommand::ApplyConfig(cfg));
            }
            TopBarAction::WindowsChanged => push_cmd(ShellCommand::RefreshWindows),
            TopBarAction::MediaChanged(track) => push_cmd(ShellCommand::MediaChanged(track)),
            TopBarAction::Quit => push_cmd(ShellCommand::Quit),
        }),
    )
    .map_err(|e| log_create_error("TopBar", &e))
    .ok();

    let mut standalone_island: Option<StandaloneIslandController> = None;
    sync_standalone_island(&mut standalone_island, &config, false);
    let mut file_transfer_monitor: Option<FileTransferMonitor> = None;

    let widgets = WidgetsController::create(
        config.clone(),
        Box::new(|act| match act {
            WidgetsAction::ConfigChanged(widgets_cfg, weather_opt) => {
                push_cmd(ShellCommand::ApplyWidgetsDelta(widgets_cfg, weather_opt));
            }
            WidgetsAction::TimerFinished(msg) => push_cmd(ShellCommand::ShowTimerToast(msg)),
            WidgetsAction::TimerSnapshot(snap) => {
                glass_powertools::set_glass_island_timer_snapshot(snap.map(|t| {
                    glass_powertools::IslandTimerSnapshot {
                        is_stopwatch: t.is_stopwatch,
                        running: t.running,
                        finished: t.finished,
                        display_secs: t.display_secs,
                        total_secs: t.total_secs,
                        focus: None,
                    }
                }));
            }
        }),
    )
    .map_err(|e| log_create_error("Widgets", &e))
    .ok();
    glass_powertools::set_focus_waker(wake_main_loop);
    glass_powertools::set_glass_island_timer_command_callback(Box::new(|cmd| {
        let toggle_pause = matches!(cmd, glass_powertools::IslandTimerCommand::TogglePause);
        glass_widgets::control_active_widget_timer(toggle_pause);
    }));

    let mut notif_bridge: Option<NotificationBridgeService> =
        if config.notifications.enabled && config.notifications.windows_bridge_enabled {
            NotificationBridgeService::start_if_available(
                session_hwnd.0 as isize,
                WM_APP_NOTIF_BRIDGE_UPDATE,
            )
        } else {
            None
        };
    NOTIF_BRIDGE_ACTIVE.store(notif_bridge.is_some(), Ordering::Release);
    let open_notif_by_id = |id: u32| {
        if let Some(n) = glass_win_shell::latest_notifications_snapshot()
            .into_iter()
            .find(|n| n.id == id)
        {
            let _ = open_notification_target(
                &n.app_name,
                &n.aumid,
                &n.title,
                &n.body,
                n.launch_arg.as_deref(),
            );
        } else {
            open_windows_notification_center();
        }
    };
    set_notification_banner_click_info_callback(Box::new(|info| {
        let _ = open_notification_target(
            &info.app_name,
            &info.aumid,
            &info.title,
            &info.body,
            info.launch_arg.as_deref(),
        );
    }));
    set_notification_banner_callbacks(
        Box::new(open_notif_by_id),
        Box::new(|id| {
            push_cmd(ShellCommand::DismissBridgedNotification(id));
            wake_main_loop();
        }),
    );
    set_test_notification_handler(|n, cfg, lang| {
        let eff_theme = effective_theme_for(cfg);
        show_notification_banner_ex(BannerPayload {
            id: n.id,
            app_name: &n.app_name,
            aumid: &n.aumid,
            launch_arg: n.launch_arg.as_deref(),
            category: n.category,
            title: &n.title,
            body: &n.body,
            thumbnail_rgba: n.thumbnail_rgba.clone(),
            position: cfg.notifications.banner_position,
            theme: &eff_theme,
            rtl: lang.is_rtl(),
            lang,
        });
        glass_win_shell::play_windows_notification_sound(
            cfg.notifications.sounds_enabled,
            false,
            false,
        );
    });
    {
        let lang = detect_os_lang(&config.general.language);
        let island_active =
            glass_island_effective_active(&config, topbar.is_some(), standalone_island.is_some());
        let eff_theme = effective_theme_for(&config);
        set_notification_routing_config(
            config.notifications.enabled,
            config.notifications.show_windows_banners,
            config.notifications.banner_position,
            &eff_theme,
            lang.is_rtl(),
            lang,
        );
        set_glass_island_top_clearance(
            if config.topbar.enabled && !config.topbar.reserve_work_area {
                config.topbar.height
            } else {
                0.0
            },
        );
        set_glass_island_dock_clearance(dock.current_bottom_clearance_dip());
        apply_glass_island_config(
            island_active,
            &eff_theme,
            lang.is_rtl(),
            config.topbar.clock_24h,
        );
        if let Some(ref bridge) = notif_bridge {
            bridge.set_suppress_native(config.notifications.show_windows_banners);
        }
        set_glass_island_notification_callback(Some(Box::new(|id| {
            if let Some(n) = glass_win_shell::latest_notifications_snapshot()
                .into_iter()
                .find(|n| n.id == id)
            {
                let _ = open_notification_target(
                    &n.app_name,
                    &n.aumid,
                    &n.title,
                    &n.body,
                    n.launch_arg.as_deref(),
                );
            } else {
                open_windows_notification_center();
            }
        })));
        if let Some(ver) = post_update_ver {
            if config.notifications.enabled {
                let _ = emit_system_status(StatusNoticePayload {
                    kind: StatusEventKind::System,
                    title: lang.t("app.updated_title"),
                    subtitle: &format!("v{ver}"),
                    dwell_ms: 3_000,
                    theme: &eff_theme,
                    rtl: lang.is_rtl(),
                    suppressed: false,
                });
            }
        }
        set_layout_change_callback(Some(Box::new(|| {
            push_cmd(ShellCommand::RefreshTopBarStatus);
            wake_main_loop();
        })));
        apply_layout_indicator_config(LayoutIndicatorConfig {
            flash_enabled: config.notifications.layout_flash_enabled,
            switch_assist: config.general.layout_switch_assist,
            show_over_fullscreen: config.notifications.layout_always_on_top,
            hide_fullscreen: config.notifications.layout_hide_fullscreen,
            glass_island_enabled: island_active && config.topbar.glass_island.show_layout_flash,
            banner_position: config.notifications.banner_position,
            theme: eff_theme.clone(),
            rtl: lang.is_rtl(),
        });
        sync_spaces_snap_config(&glass_core::SpacesStore::load(), &eff_theme, lang);
    }

    enforce_taskbar_hidden();

    if open_settings_on_launch {
        push_cmd(ShellCommand::OpenSettings);
    }

    // Per-Monitor Occlusion Engine with 500ms engage / 0ms instant resume debounce & VRAM trim gate.
    let mut occlusion_engine: PerMonitorOcclusionEngine<WindowsOcclusionProbe> =
        PerMonitorOcclusionEngine::new_windows();

    // Event-driven CoreAudio volume/mute + default-device-change listener (0% idle CPU, zero polling).
    let hw_audio_monitor = if !session_hwnd.0.is_null() {
        HardwareAudioMonitor::start(session_hwnd.0 as isize, WM_APP_HARDWARE_VOLUME)
    } else {
        None
    };

    // One-shot post-startup GPU & working-set trim once initial shaders, fonts, and icons settle
    // (kills itself immediately on fire -> zero permanent idle timers).
    if let Some(ref sw) = session_window {
        unsafe {
            let _ = SetTimer(sw.hwnd, TIMER_STARTUP_MEM_TRIM_ID, 3_500, None);
        }
    }

    // Background update check ~3s after launch, then daily (short timeouts, silent on
    // error/up-to-date). The settings are re-read each round, so the switches apply live.
    // The Store updates its own package.
    let update_loop = move || {
        let mut offered: Option<String> = None;
        let mut delays = vec![3u64, 20, 60].into_iter();
        loop {
            let delay_secs = delays.next().unwrap_or(24 * 60 * 60);
            std::thread::sleep(std::time::Duration::from_secs(delay_secs));
            let Ok(cfg) = AppConfig::load_from_path(&AppConfig::config_path()) else {
                continue;
            };
            if !cfg.updates.updates_enabled || !cfg.updates.auto_check {
                delays = Vec::new().into_iter();
                continue;
            }
            let res = check_for_updates_startup_sync(&cfg.updates);
            if matches!(res, UpdateCheckResult::OfflineOrError(_)) {
                continue;
            }
            delays = Vec::new().into_iter();
            set_cached_update_check(Some(res.clone()));
            let dismissed = DISMISSED_UPDATE_VERSION.lock().ok().and_then(|g| g.clone());
            if let Some(rel) = should_prompt_startup_update(&res, dismissed.as_deref()) {
                let version = rel.version.to_string();
                if offered.as_deref() == Some(version.as_str()) {
                    continue;
                }
                offered = Some(version);
                if let Ok(mut g) = STARTUP_UPDATE_TOAST.lock() {
                    *g = Some(rel.clone());
                }
                wake_main_loop();
            }
        }
    };
    if !glass_win_shell::package::is_packaged() {
        if let Err(e) = std::thread::Builder::new()
            .name("glass-update-check".into())
            .spawn(update_loop)
        {
            log_msg(LogLevel::Error, "updates", &format!("no check thread: {e}"));
        }
    }

    let mut restart_requested = false;
    let mut pending_staged_update: Option<glass_win_shell::StagedUpdate> = None;

    unsafe {
        sync_spotlight_hotkey(config.general.spotlight_enabled, session_hwnd);
        sync_volume_hotkeys(config.notifications.enabled, session_hwnd);

        let hook_fg = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(win_event_callback),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let hook_min = SetWinEventHook(
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZEEND,
            None,
            Some(win_event_callback),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let hook_obj = SetWinEventHook(
            EVENT_OBJECT_CREATE,
            EVENT_OBJECT_DESTROY,
            None,
            Some(win_event_callback),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let hook_show = SetWinEventHook(
            EVENT_OBJECT_SHOW,
            EVENT_OBJECT_HIDE,
            None,
            Some(win_event_callback),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let hook_cloak = SetWinEventHook(
            EVENT_OBJECT_CLOAKED,
            EVENT_OBJECT_UNCLOAKED,
            None,
            Some(win_event_callback),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let hook_loc = SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            None,
            Some(win_event_callback),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let hook_move = SetWinEventHook(
            EVENT_SYSTEM_MOVESIZESTART,
            EVENT_SYSTEM_MOVESIZEEND,
            None,
            Some(win_event_callback),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let hook_name = SetWinEventHook(
            EVENT_OBJECT_NAMECHANGE,
            EVENT_OBJECT_NAMECHANGE,
            None,
            Some(win_event_callback),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        for (name, hook) in [
            ("foreground", hook_fg),
            ("minimize", hook_min),
            ("create and destroy", hook_obj),
            ("show and hide", hook_show),
            ("cloak", hook_cloak),
            ("location", hook_loc),
            ("move and size", hook_move),
            ("name", hook_name),
        ] {
            if hook.is_invalid() {
                log_msg(
                    LogLevel::Error,
                    "winevent",
                    &format!("The \"{name}\" window event hook was not installed"),
                );
            }
        }
        glass_gfx::register_bg_shell_tick(bg_shell_is_animating, bg_shell_step_once);
        glass_gfx::theme_fade::register_cover(cover_screen_for_theme_change);
        glass_gfx::register_shell_close(ask_session_to_quit);

        let mut msg = MSG::default();
        let mut quit_requested = false;
        let mut session_locked = false;
        let mut display_off = false;
        let (mut on_battery, mut battery_saver) = get_battery_status_full()
            .map(|(_, charging, saver)| (!charging, saver))
            .unwrap_or((false, false));
        let mut last_eco_qos: Option<bool> = None;
        let mut last_dock_clearance_dip = dock.current_bottom_clearance_dip();
        let mut last_main_trace_at: Option<std::time::Instant> = None;
        let mut prev_bt_devices: HashMap<u64, BtDeviceInfo> = HashMap::new();
        let mut bt_seeded = false;
        let mut prev_wifi_ssid: Option<String> = None;
        let mut wifi_seeded = false;
        let mut hw_brightness_seeded = false;
        let mut last_hw_brightness_pct: Option<u8> = None;
        let mut last_power_card_state: Option<(bool, u8)> =
            get_battery_info().map(|(pct, ac)| (ac, pct));
        let init_isl_active =
            glass_island_effective_active(&config, topbar.is_some(), standalone_island.is_some());
        sync_file_transfer_monitor(&mut file_transfer_monitor, &config, init_isl_active);
        push_cmd(ShellCommand::ProbeBluetoothDevices);
        push_cmd(ShellCommand::ProbeWifiStatus);
        push_cmd(ShellCommand::ProbeDongleMice);
        let mut announced_mice: HashSet<(u16, u16)> = HashSet::new();
        let mut low_warned: HashSet<u64> = HashSet::new();
        let mut pods_ids: Vec<u16> = Vec::new();
        // What the battery timers were last armed for.
        let mut armed: Option<(Option<ProbeCadence>, bool, bool)> = None;
        // Earphones the ear detection scan listens to, and how many buds were in ears.
        let mut ear_ids: Vec<u16> = Vec::new();
        let mut last_worn: Option<u8> = None;
        // Gamepad alerts that wait for the Bluetooth list to know the pad.
        let mut pads_wait = false;
        let mut names_shown = glass_core::device_names_generation();

        loop {
            if let Ok(mut g) = PENDING_BT_DEVICES.try_lock() {
                if let Some(devs) = g.take() {
                    record_bt_history(&devs);
                    push_cmd(ShellCommand::BluetoothDevicesReady(devs));
                }
            }
            if names_shown != glass_core::device_names_generation() {
                names_shown = glass_core::device_names_generation();
                if let Some(devs) = get_cached_bt_devices() {
                    publish_device_cards(&devs, detect_os_lang(&config.general.language));
                }
                if let Some(ref w) = widgets {
                    w.refresh_batteries();
                }
            }
            let cadence = probe_cadence(ProbeContext {
                fullscreen_game: IN_FULLSCREEN_GAME.load(Ordering::Acquire),
                session_locked,
                display_off,
                on_battery,
                energy_saver: battery_saver,
            });
            let want = (
                cadence,
                DONGLE_PRESENT.load(Ordering::Acquire),
                !pods_ids.is_empty(),
            );
            if armed != Some(want) {
                let resumed = armed.is_some_and(|(c, ..)| c.is_none()) && cadence.is_some();
                armed = Some(want);
                if let Some(sw) = session_window.as_ref() {
                    arm_battery_timers(sw.hwnd, want.0, want.1, want.2);
                }
                if cadence.is_none() {
                    stop_pods_watch();
                } else if resumed {
                    // Catch up, and show warnings that had to wait.
                    push_cmd(ShellCommand::ProbeBluetoothDevices);
                    push_cmd(ShellCommand::ProbeDongleMice);
                    push_cmd(ShellCommand::DongleMiceReady);
                    push_cmd(ShellCommand::ScanPods);
                }
            }
            // Ear detection needs the scan all the time, not in battery windows. A game, a lock
            // and a dark screen still keep the radio off.
            let ear_want = config.notifications.pause_on_ear_removal
                && !pods_ids.is_empty()
                && cadence.is_some();
            EAR_WATCH.store(ear_want, Ordering::Release);
            if ear_want {
                if ear_ids != pods_ids {
                    ear_ids = pods_ids.clone();
                    watch_earphones(&pods_ids);
                }
            } else if !ear_ids.is_empty() {
                ear_ids.clear();
                last_worn = None;
                stop_ear_pause();
                stop_pods_watch();
            }
            if DONGLE_MICE_DIRTY.swap(false, Ordering::AcqRel) {
                push_cmd(ShellCommand::DongleMiceReady);
            }
            if PODS_BATTERY_DIRTY.swap(false, Ordering::AcqRel) {
                if ear_want {
                    let worn = pods_ids.iter().find_map(|&id| Some((id, pods_worn(id)?)));
                    if let Some((id, now)) = worn {
                        if let Some(before) = last_worn.filter(|&b| b != now) {
                            let name = get_cached_bt_devices()
                                .unwrap_or_default()
                                .into_iter()
                                .find(|d| d.apple_pid == Some(id))
                                .map(|d| d.name)
                                .unwrap_or_default();
                            on_worn_change(before, now, &name);
                        }
                        last_worn = Some(now);
                    }
                }
                if let Some(devs) = refresh_cached_pods() {
                    push_cmd(ShellCommand::BluetoothDevicesReady(devs));
                }
            }
            if let Ok(mut g) = PENDING_WIFI_SSID.try_lock() {
                if let Some(ssid) = g.take() {
                    push_cmd(ShellCommand::WifiStatusReady(ssid));
                }
            }
            if !session_locked && !display_off {
                show_save_failure_if_any(&config);
            }
            if let Ok(mut g) = STARTUP_UPDATE_TOAST.try_lock() {
                if let Some(rel) = g.take() {
                    if config.notifications.enabled && config.notifications.update_notifications {
                        let dismissed_now =
                            DISMISSED_UPDATE_VERSION.lock().ok().and_then(|d| d.clone());
                        let rel_ver = rel.version.to_string();
                        if dismissed_now.as_deref() != Some(rel_ver.as_str()) {
                            let lang = detect_os_lang(&config.general.language);
                            let eff_theme = effective_theme_for(&config);
                            let title = format!(
                                "{APP_NAME} v{} - {}",
                                rel.version,
                                lang.t("upd.available")
                            );
                            let dismiss_ver = rel_ver;
                            show_update_offer_toast_themed(
                                &title,
                                lang.t("upd.offer_note"),
                                lang.t("upd.update_now"),
                                lang.t("upd.later"),
                                &eff_theme,
                                lang.is_rtl(),
                                Box::new(|| {
                                    set_auto_start_update_download(true);
                                    push_cmd(ShellCommand::OpenSettingsTab(
                                        SettingsTab::UpdatesAbout,
                                    ));
                                    wake_main_loop();
                                }),
                                Box::new(move || {
                                    if let Ok(mut d) = DISMISSED_UPDATE_VERSION.lock() {
                                        *d = Some(dismiss_ver);
                                    }
                                }),
                            );
                        }
                    }
                }
            }
            let bg_toasts: Vec<String> = PENDING_BG_TOASTS
                .try_lock()
                .map(|mut g| std::mem::take(&mut *g))
                .unwrap_or_default();
            if !bg_toasts.is_empty() && config.notifications.enabled {
                let eff_theme = effective_theme_for(&config);
                let lang = detect_os_lang(&config.general.language);
                for toast_txt in bg_toasts {
                    let _ = emit_system_status(StatusNoticePayload {
                        kind: StatusEventKind::System,
                        title: &toast_txt,
                        subtitle: "",
                        dwell_ms: 2_600,
                        theme: &eff_theme,
                        rtl: lang.is_rtl(),
                        suppressed: false,
                    });
                }
            }

            if let Some(key) = glass_powertools::take_focus_notice() {
                let lang = detect_os_lang(&config.general.language);
                push_cmd(ShellCommand::ShowTimerToast(lang.t(key).to_string()));
            }
            while let Some(cmd) = CMD_QUEUE.with(|q| q.borrow_mut().pop_front()) {
                if command_opens_ui(&cmd) {
                    boost_for_user_ui(
                        &mut last_eco_qos,
                        session_locked,
                        display_off,
                        on_battery,
                        battery_saver || IN_FULLSCREEN_GAME.load(Ordering::Acquire),
                    );
                }
                match cmd {
                    ShellCommand::WindowDragStart(h) => {
                        if !session_locked
                            && !display_off
                            && !IN_SETTINGS_MODAL.load(Ordering::Acquire)
                        {
                            spaces_snap_on_drag_start(h);
                        }
                    }
                    ShellCommand::WindowDragEnd(h) => {
                        spaces_snap_on_drag_end(h);
                    }
                    ShellCommand::RefreshWindows => {
                        if session_locked || display_off {
                            continue;
                        }
                        dock.refresh_windows();
                        if let Some(ref tb) = topbar {
                            tb.refresh_foreground();
                        }
                        let fs = is_foreground_fullscreen();
                        let any_fs = is_any_foreground_fullscreen();
                        let occ =
                            occlusion_engine.evaluate_now(OcclusionMode::FullscreenOnly, false);
                        let occ_pause_all = occ.pause_all;
                        let was_game_hib = IN_FULLSCREEN_GAME.swap(occ_pause_all, Ordering::AcqRel);
                        set_tray_reader_suspended(session_locked || display_off || occ_pause_all);
                        set_mic_monitor_suspended(session_locked || display_off || occ_pause_all);
                        if was_game_hib
                            && !occ_pause_all
                            && DEFERRED_GAME_REFRESH.swap(false, Ordering::AcqRel)
                        {
                            dock.refresh_windows();
                            if let Some(ref tb) = topbar {
                                tb.refresh_foreground();
                            }
                        }
                        if let Some(ref w) = widgets {
                            w.set_occlusion_state(
                                &occ.paused_monitors,
                                &occ.paused_hmonitors,
                                occ_pause_all,
                            );
                        }
                        if occlusion_engine.has_pending_confirmation() {
                            if !session_hwnd.0.is_null()
                                && !OCCLUSION_TIMER_ARMED.swap(true, Ordering::AcqRel)
                            {
                                // SAFETY: One-shot 520ms confirmation timer killed on fire (0% idle CPU).
                                let _ =
                                    SetTimer(session_hwnd, TIMER_OCCLUSION_DEBOUNCE_ID, 520, None);
                            }
                        } else if OCCLUSION_TIMER_ARMED.swap(false, Ordering::AcqRel)
                            && !session_hwnd.0.is_null()
                        {
                            // SAFETY: Cancels pending one-shot debounce timer on instant 0ms resume.
                            let _ = KillTimer(session_hwnd, TIMER_OCCLUSION_DEBOUNCE_ID);
                        }
                        if occlusion_engine.take_should_trim_vram() {
                            glass_gfx::trim_gpu_memory();
                        }
                        glass_island_set_fullscreen_hidden(any_fs);
                        if let Some(ref isl) = standalone_island {
                            let isl_fs = is_monitor_fullscreen(
                                glass_gfx::monitor_from_window(isl.hwnd).rect,
                            );
                            isl.set_fullscreen_hidden(isl_fs);
                        }
                        set_win_key_fullscreen_suppressed(any_fs);
                        set_alt_tab_fullscreen_suppressed(session_locked || display_off);
                        let cursor_mon_rect = glass_gfx::monitor_from_cursor().rect;
                        let cursor_mon_fs = is_monitor_in_fullscreen_game(cursor_mon_rect);
                        set_layout_indicator_fullscreen_hidden(cursor_mon_fs || fs);
                        set_notification_banner_fullscreen_hidden(cursor_mon_fs);
                        glass_win_shell::audio_viz_set_game_silence(occ_pause_all);
                        if FOREGROUND_CHANGED_FLAG.swap(false, Ordering::AcqRel) {
                            schedule_layout_check();
                        }
                        if config.powertools.light_switch
                            && config.theme.resolved_mode() == glass_core::ThemeMode::Schedule
                        {
                            if let Some(desired_dark) =
                                powertools.check_light_switch(config.theme.dark_mode)
                            {
                                let mut next_cfg = config.clone();
                                if next_cfg.apply_light_switch_if_scheduled(desired_dark) {
                                    let _ = next_cfg.save();
                                    let diff = config.diff(&next_cfg);
                                    apply_shell_config_diff(
                                        &mut config,
                                        next_cfg,
                                        &diff,
                                        &mut powertools,
                                        &dock,
                                        &topbar,
                                        &mut standalone_island,
                                        &widgets,
                                        &mut notif_bridge,
                                        session_hwnd,
                                        session_locked || display_off,
                                    );
                                }
                            }
                        }
                        let cur_clearance = dock.current_bottom_clearance_dip();
                        if (cur_clearance - last_dock_clearance_dip).abs() > 0.5 {
                            last_dock_clearance_dip = cur_clearance;
                            set_glass_island_dock_clearance(cur_clearance);
                        }
                    }
                    ShellCommand::CheckWindowBounds => {
                        if session_locked || display_off {
                            continue;
                        }
                        dock.check_window_bounds();
                        if let Some(ref tb) = topbar {
                            tb.refresh_adaptive_only();
                        }
                        let fs = is_foreground_fullscreen();
                        let any_fs = is_any_foreground_fullscreen();
                        let occ =
                            occlusion_engine.evaluate_now(OcclusionMode::FullscreenOnly, false);
                        let occ_pause_all = occ.pause_all;
                        let was_game_hib = IN_FULLSCREEN_GAME.swap(occ_pause_all, Ordering::AcqRel);
                        set_tray_reader_suspended(session_locked || display_off || occ_pause_all);
                        set_mic_monitor_suspended(session_locked || display_off || occ_pause_all);
                        if was_game_hib
                            && !occ_pause_all
                            && DEFERRED_GAME_REFRESH.swap(false, Ordering::AcqRel)
                        {
                            dock.refresh_windows();
                            if let Some(ref tb) = topbar {
                                tb.refresh_foreground();
                            }
                        }
                        if let Some(ref w) = widgets {
                            w.set_occlusion_state(
                                &occ.paused_monitors,
                                &occ.paused_hmonitors,
                                occ_pause_all,
                            );
                        }
                        if occlusion_engine.has_pending_confirmation() {
                            if !session_hwnd.0.is_null()
                                && !OCCLUSION_TIMER_ARMED.swap(true, Ordering::AcqRel)
                            {
                                // SAFETY: One-shot 520ms confirmation timer killed on fire (0% idle CPU).
                                let _ =
                                    SetTimer(session_hwnd, TIMER_OCCLUSION_DEBOUNCE_ID, 520, None);
                            }
                        } else if OCCLUSION_TIMER_ARMED.swap(false, Ordering::AcqRel)
                            && !session_hwnd.0.is_null()
                        {
                            // SAFETY: Cancels pending one-shot debounce timer on instant 0ms resume.
                            let _ = KillTimer(session_hwnd, TIMER_OCCLUSION_DEBOUNCE_ID);
                        }
                        if occlusion_engine.take_should_trim_vram() {
                            glass_gfx::trim_gpu_memory();
                        }
                        glass_island_set_fullscreen_hidden(any_fs);
                        if let Some(ref isl) = standalone_island {
                            let isl_fs = is_monitor_fullscreen(
                                glass_gfx::monitor_from_window(isl.hwnd).rect,
                            );
                            isl.set_fullscreen_hidden(isl_fs);
                        }
                        set_win_key_fullscreen_suppressed(any_fs);
                        set_alt_tab_fullscreen_suppressed(session_locked || display_off);
                        let cursor_mon_rect = glass_gfx::monitor_from_cursor().rect;
                        let cursor_mon_fs = is_monitor_in_fullscreen_game(cursor_mon_rect);
                        set_layout_indicator_fullscreen_hidden(cursor_mon_fs || fs);
                        set_notification_banner_fullscreen_hidden(cursor_mon_fs);
                        glass_win_shell::audio_viz_set_game_silence(occ_pause_all);
                        let cur_clearance = dock.current_bottom_clearance_dip();
                        if (cur_clearance - last_dock_clearance_dip).abs() > 0.5 {
                            last_dock_clearance_dip = cur_clearance;
                            set_glass_island_dock_clearance(cur_clearance);
                        }
                    }
                    ShellCommand::RefreshTopBar => {
                        if let Some(ref tb) = topbar {
                            tb.refresh_foreground();
                        }
                    }
                    ShellCommand::ExternalMinimizeStart(hwnd) => {
                        dock.on_external_minimize_start(hwnd);
                    }
                    ShellCommand::OpenLaunchpad => {
                        if config.general.launchpad_enabled {
                            let pinned = glass_dock::model::collect_dock_pinned_launchpad_keys(
                                &config.dock.pinned_apps,
                            );
                            let lang = detect_os_lang(&config.general.language);
                            let eff_theme = effective_theme_for(&config);
                            let res =
                                show_launchpad_themed(&pinned, &config.general, lang, &eff_theme);
                            let launchpad_changed = res.updated_launchpad_pins.is_some()
                                || res.updated_hidden.is_some()
                                || res.launched.is_some()
                                || !matches!(res.dock_action, LaunchpadOutcome::None);
                            if res.updated_hidden.is_some() || res.launched.is_some() {
                                if let Some(hidden) = res.updated_hidden {
                                    config.general.launchpad_hidden = hidden;
                                }
                                if let Some(name) = res.launched {
                                    *config.general.launchpad_launches.entry(name).or_default() +=
                                        1;
                                }
                                if let Err(e) = config.save() {
                                    log_msg(
                                        LogLevel::Error,
                                        "launchpad",
                                        &format!("Cannot save: {e}"),
                                    );
                                }
                            }
                            if let Some(lp_pins) = res.updated_launchpad_pins {
                                config.general.launchpad_pinned_apps = lp_pins;
                                let _ = config.save();
                            }
                            match res.dock_action {
                                LaunchpadOutcome::PinToDock { name, path } => {
                                    let resolved = glass_win_shell::resolve_dropped_path(&path);
                                    let (pin_name, pin_path, pin_args, pin_icon, pin_aumid) =
                                        if let Some(item) = resolved {
                                            (
                                                if name.trim().is_empty() {
                                                    item.name
                                                } else {
                                                    name
                                                },
                                                item.path,
                                                item.args,
                                                item.icon_path,
                                                item.aumid,
                                            )
                                        } else {
                                            (name, path, String::new(), None, None)
                                        };
                                    let candidate = PinnedApp {
                                        name: pin_name,
                                        path: pin_path,
                                        args: pin_args,
                                        icon_path: pin_icon,
                                        aumid: pin_aumid,
                                    };
                                    if let Some(existing) =
                                        config.dock.pinned_apps.iter_mut().find(|p| {
                                            glass_dock::model::pinned_entries_match(p, &candidate)
                                        })
                                    {
                                        let mut upgraded = false;
                                        if existing.aumid.is_none() && candidate.aumid.is_some() {
                                            existing.aumid = candidate.aumid;
                                            upgraded = true;
                                        }
                                        if existing.icon_path.is_none()
                                            && candidate.icon_path.is_some()
                                        {
                                            existing.icon_path = candidate.icon_path;
                                            upgraded = true;
                                        }
                                        if upgraded {
                                            let _ = config.save();
                                        }
                                    } else if !glass_dock::model::pinned_identity_key(&candidate)
                                        .is_empty()
                                    {
                                        config.dock.pinned_apps.push(candidate);
                                        let _ = config.save();
                                    }
                                }
                                LaunchpadOutcome::UnpinFromDock { path } => {
                                    let resolved_probe =
                                        glass_win_shell::resolve_dropped_path(&path).map(|item| {
                                            PinnedApp {
                                                name: item.name,
                                                path: item.path,
                                                args: item.args,
                                                icon_path: item.icon_path,
                                                aumid: item.aumid,
                                            }
                                        });
                                    let raw_probe = PinnedApp {
                                        name: String::new(),
                                        path: path.clone(),
                                        args: String::new(),
                                        icon_path: None,
                                        aumid: None,
                                    };
                                    config.dock.pinned_apps.retain(|p| {
                                        if p.is_separator() {
                                            return true;
                                        }
                                        let matches_raw =
                                            glass_dock::model::pinned_entries_match(p, &raw_probe);
                                        let matches_resolved =
                                            resolved_probe.as_ref().is_some_and(|rp| {
                                                glass_dock::model::pinned_entries_match(p, rp)
                                            });
                                        let matches_icon_lnk = p
                                            .icon_path
                                            .as_deref()
                                            .is_some_and(|ic| ic.eq_ignore_ascii_case(&path));
                                        !p.path.eq_ignore_ascii_case(&path)
                                            && !matches_icon_lnk
                                            && !matches_raw
                                            && !matches_resolved
                                    });
                                    let _ = config.save();
                                }
                                LaunchpadOutcome::None => {}
                            }
                            if launchpad_changed {
                                sync_config_copies(&config, &dock, &topbar, &widgets);
                            }
                        }
                    }
                    ShellCommand::OpenSpotlight { by_key } => {
                        if config.general.spotlight_enabled {
                            let lang = detect_os_lang(&config.general.language);
                            let eff_theme = effective_theme_for(&config);
                            match show_spotlight_themed(&eff_theme, lang, by_key) {
                                SpotlightOutcome::OpenSettings => {
                                    push_cmd(ShellCommand::OpenSettings)
                                }
                                SpotlightOutcome::OpenUpdates => push_cmd(
                                    ShellCommand::OpenSettingsTab(SettingsTab::UpdatesAbout),
                                ),
                                SpotlightOutcome::OpenBackup => push_cmd(
                                    ShellCommand::OpenSettingsTab(SettingsTab::BackupRestore),
                                ),
                                SpotlightOutcome::OpenFootprint => push_cmd(
                                    ShellCommand::OpenSettingsTab(SettingsTab::FootprintCleanup),
                                ),
                                SpotlightOutcome::ExportDiagnostics => {
                                    push_cmd(ShellCommand::ExportDiagnostics)
                                }
                                SpotlightOutcome::ReportBug => push_cmd(ShellCommand::ReportBug),
                                SpotlightOutcome::RequestFeature => {
                                    push_cmd(ShellCommand::RequestFeature)
                                }
                                SpotlightOutcome::ToggleTheme => {
                                    push_cmd(ShellCommand::ToggleTheme)
                                }
                                SpotlightOutcome::NextWallpaper => {
                                    push_cmd(ShellCommand::NextWallpaper)
                                }
                                SpotlightOutcome::ToggleWallpaperBlur => {
                                    push_cmd(ShellCommand::ToggleWallpaperBlur)
                                }
                                SpotlightOutcome::ExportBackup => {
                                    push_cmd(ShellCommand::ExportBackup)
                                }
                                SpotlightOutcome::ImportBackup => {
                                    push_cmd(ShellCommand::ImportBackup)
                                }
                                SpotlightOutcome::CleanUninstall => {
                                    push_cmd(ShellCommand::CleanUninstall {
                                        already_confirmed: false,
                                    })
                                }
                                SpotlightOutcome::None => {}
                            }
                        }
                    }
                    ShellCommand::AutoCenterCandidate(raw) => {
                        if !session_locked && !display_off && config.powertools.center_window {
                            maybe_auto_center_window(HWND(raw as *mut _));
                        }
                    }
                    ShellCommand::ForgetCenteredWindow(raw) => {
                        forget_centered_window(raw);
                    }
                    ShellCommand::InspectToastHwnd(h) => {
                        if !session_locked && !display_off && config.notifications.enabled {
                            if let Some(ref bridge) = notif_bridge {
                                let suppress = will_show_app_banner(
                                    &config.notifications,
                                    is_focus_dnd_active(),
                                    is_monitor_in_fullscreen_game(
                                        glass_gfx::monitor_from_cursor().rect,
                                    ),
                                    is_foreground_fullscreen(),
                                );
                                bridge.inspect_candidate_toast_hwnd(h, suppress);
                            }
                        }
                    }
                    ShellCommand::NotificationsUpdated => {
                        if let Some(ref w) = widgets {
                            w.refresh_notifications();
                        }
                        if let Some(ref bridge) = notif_bridge {
                            let arrived = bridge.drain_new_notifications();
                            let target_mon = glass_gfx::monitor_from_cursor();
                            let mon_fs = is_monitor_in_fullscreen_game(target_mon.rect);
                            let fg_fs = is_foreground_fullscreen();
                            let dnd = is_focus_dnd_active();
                            let game_silenced =
                                config.notifications.game_silence && (mon_fs || fg_fs);
                            let island_active = glass_island_effective_active(
                                &config,
                                topbar.is_some(),
                                standalone_island.is_some(),
                            );
                            let island_showing_media = island_active
                                && config.topbar.glass_island.show_media
                                && glass_powertools::latest_glass_island_media()
                                    .map(|m| m.is_playing)
                                    .unwrap_or(false);
                            // Channel 2 (App & OS notifications) ALWAYS routes to the top-right
                            // Glass Banner stack (never stolen by Glass Island or bottom-center),
                            // while staying silenced during Focus/DND or Game Silence.
                            if !arrived.is_empty() {
                                log_msg(
                                    LogLevel::Info,
                                    "toast",
                                    &format!(
                                        "app got {}: dnd={dnd} monitor_fullscreen={mon_fs} foreground_fullscreen={fg_fs}",
                                        arrived.len()
                                    ),
                                );
                            }
                            if will_show_app_banner(&config.notifications, dnd, mon_fs, fg_fs) {
                                let lang = detect_os_lang(&config.general.language);
                                let eff_theme = effective_theme_for(&config);
                                let mut surfaced_any = false;
                                // With the Island on screen it is the one place for notifications.
                                let island_takes_notes =
                                    config.topbar.glass_island.show_notifications
                                        && glass_island_effective_active(
                                            &config,
                                            topbar.is_some(),
                                            standalone_island.is_some(),
                                        );
                                for n in arrived {
                                    // Toasts with buttons or a text box stay native; a banner
                                    // next to them would be a duplicate without the actions.
                                    if n.needs_native {
                                        continue;
                                    }
                                    // Suppress duplicate track-change banners when Glass Island actively displays media.
                                    if island_showing_media
                                        && n.category == NotificationCategory::MediaPlayer
                                    {
                                        continue;
                                    }
                                    if island_takes_notes {
                                        glass_island_show_notification(
                                            n.id,
                                            &n.app_name,
                                            &n.title,
                                            &n.body,
                                            &eff_theme,
                                            lang.is_rtl(),
                                        );
                                        surfaced_any = true;
                                        continue;
                                    }
                                    show_notification_banner_ex(BannerPayload {
                                        id: n.id,
                                        app_name: &n.app_name,
                                        aumid: &n.aumid,
                                        launch_arg: n.launch_arg.as_deref(),
                                        category: n.category,
                                        title: &n.title,
                                        body: &n.body,
                                        thumbnail_rgba: n.thumbnail_rgba,
                                        position: config.notifications.banner_position,
                                        theme: &eff_theme,
                                        rtl: lang.is_rtl(),
                                        lang,
                                    });
                                    surfaced_any = true;
                                }
                                if surfaced_any {
                                    // Single chime per batch when sounds are ON and DND/Game Silence are OFF.
                                    glass_win_shell::play_windows_notification_sound(
                                        config.notifications.sounds_enabled,
                                        dnd,
                                        game_silenced,
                                    );
                                }
                            }
                        }
                    }
                    ShellCommand::DismissBridgedNotification(id) => {
                        if let Some(ref bridge) = notif_bridge {
                            bridge.dismiss(id);
                        }
                    }
                    ShellCommand::OpenWidgetGallery => {
                        if let Some(ref w) = widgets {
                            w.open_gallery();
                        }
                    }
                    ShellCommand::WinKeyTap => {
                        WIN_MENU_TOGGLE_QUEUED.store(false, Ordering::Release);
                        push_cmd(match config.general.win_key_target {
                            WinKeyTarget::Menu => ShellCommand::ToggleSystemLogoMenu,
                            WinKeyTarget::Launchpad if config.general.launchpad_enabled => {
                                ShellCommand::OpenLaunchpad
                            }
                            WinKeyTarget::Launchpad | WinKeyTarget::Start => {
                                ShellCommand::OpenStart
                            }
                        });
                        wake_main_loop();
                    }
                    ShellCommand::OpenStart => {
                        if !IN_SETTINGS_MODAL.load(Ordering::Acquire) && !is_spotlight_open() {
                            if glass_gfx::active_modal_hwnd() != 0 {
                                let _ = glass_gfx::dismiss_active_modal();
                            }
                            let lang = detect_os_lang(&config.general.language);
                            let eff_theme = effective_theme_for(&config);
                            let fallback_pins = config
                                .general
                                .launchpad_pinned_apps
                                .iter()
                                .cloned()
                                .chain(config.dock.pinned_apps.iter().map(|p| p.path.clone()))
                                .collect();
                            let keep_dock = config.start_menu.always_show_dock;
                            if keep_dock {
                                glass_gfx::set_start_menu_keep_dock_visible(true);
                                glass_dock::window::sync_start_menu_dock_override();
                            }
                            let res = show_start(
                                &eff_theme,
                                lang,
                                &config.general.start_pinned_apps,
                                fallback_pins,
                                &config.start_menu,
                                glass_topbar::show_power_menu,
                                // Only the screen with the Dock has to leave room for it.
                                if glass_dock::window::dock_monitor_rect(&config.dock)
                                    == start_menu_monitor_rect(&config.start_menu)
                                {
                                    glass_dock::window::compute_dock_bottom_clearance_dip(
                                        &config.dock,
                                        false,
                                        false,
                                    )
                                } else {
                                    0.0
                                },
                            );
                            if keep_dock {
                                glass_gfx::set_start_menu_keep_dock_visible(false);
                                glass_dock::window::sync_start_menu_dock_override();
                            }
                            if let Some((width, height)) = res.updated_size {
                                config.start_menu.width = width;
                                config.start_menu.height = height;
                                if let Err(e) = config.save() {
                                    log_msg(
                                        LogLevel::Error,
                                        "start",
                                        &format!("Cannot save Start Menu size: {e}"),
                                    );
                                }
                                sync_config_copies(&config, &dock, &topbar, &widgets);
                            }
                            if res.outcome == StartOutcome::OpenSettings {
                                push_cmd(ShellCommand::OpenSettings);
                            }
                            wake_main_loop();
                        }
                    }
                    ShellCommand::ToggleSystemLogoMenu => {
                        WIN_MENU_TOGGLE_QUEUED.store(false, Ordering::Release);
                        if is_logo_menu_open() {
                            let _ = glass_gfx::dismiss_active_modal();
                        } else if !IN_SETTINGS_MODAL.load(Ordering::Acquire) && !is_spotlight_open()
                        {
                            if glass_gfx::active_modal_hwnd() != 0 {
                                let _ = glass_gfx::dismiss_active_modal();
                            }
                            if let Some(ref tb) = topbar {
                                tb.open_system_logo_menu();
                            } else {
                                open_system_logo_menu();
                            }
                        }
                    }
                    ShellCommand::OpenControlCenter => {
                        let lang = detect_os_lang(&config.general.language);
                        let eff_theme = effective_theme_for(&config);
                        let mon = glass_gfx::monitor_from_cursor();
                        let s = mon.dpi / 96.0;
                        let anchor_r = mon.work_rect.left
                            + (mon.work_rect.right - mon.work_rect.left) / 2
                            + (172.0 * s).round() as i32;
                        let bar_bottom = match config.topbar.glass_island.mode {
                            GlassIslandMode::StandaloneBottom => {
                                mon.work_rect.bottom - (56.0 * s).round() as i32
                            }
                            _ => mon.work_rect.top + (44.0 * s).round() as i32,
                        };
                        let outcome = glass_topbar::control_center::show_control_center(
                            anchor_r, bar_bottom, lang, &eff_theme,
                        );
                        if let Some(dark) = outcome.theme_changed {
                            let mut next_cfg = config.clone();
                            next_cfg.apply_explicit_dark_mode(dark);
                            let _ = next_cfg.save();
                            let diff = config.diff(&next_cfg);
                            apply_shell_config_diff(
                                &mut config,
                                next_cfg,
                                &diff,
                                &mut powertools,
                                &dock,
                                &topbar,
                                &mut standalone_island,
                                &widgets,
                                &mut notif_bridge,
                                session_hwnd,
                                session_locked || display_off,
                            );
                        }
                        if let Some(cc_cfg) = outcome.control_center_changed {
                            let mut next_cfg = config.clone();
                            next_cfg.control_center = cc_cfg;
                            let _ = next_cfg.save();
                            let diff = config.diff(&next_cfg);
                            apply_shell_config_diff(
                                &mut config,
                                next_cfg,
                                &diff,
                                &mut powertools,
                                &dock,
                                &topbar,
                                &mut standalone_island,
                                &widgets,
                                &mut notif_bridge,
                                session_hwnd,
                                session_locked || display_off,
                            );
                        }
                        if let Some(awake) = outcome.awake_changed {
                            let mut next_cfg = config.clone();
                            next_cfg.powertools.awake = awake;
                            let _ = next_cfg.save();
                            let diff = config.diff(&next_cfg);
                            apply_shell_config_diff(
                                &mut config,
                                next_cfg,
                                &diff,
                                &mut powertools,
                                &dock,
                                &topbar,
                                &mut standalone_island,
                                &widgets,
                                &mut notif_bridge,
                                session_hwnd,
                                session_locked || display_off,
                            );
                        }
                        match outcome.action {
                            glass_topbar::control_center::ControlCenterAction::ToggleTheme => {
                                push_cmd(ShellCommand::ToggleTheme);
                            }
                            glass_topbar::control_center::ControlCenterAction::OpenSettings => {
                                push_cmd(ShellCommand::OpenSettings);
                            }
                            glass_topbar::control_center::ControlCenterAction::OpenWidgetGallery => {
                                push_cmd(ShellCommand::OpenWidgetGallery);
                            }
                            glass_topbar::control_center::ControlCenterAction::OpenPowerMenu => {
                                glass_topbar::show_power_menu(None, None, lang, &eff_theme);
                            }
                            _ => {}
                        }
                    }
                    ShellCommand::OpenCalendarFlyout => {
                        let lang = detect_os_lang(&config.general.language);
                        let eff_theme = effective_theme_for(&config);
                        let mon = glass_gfx::monitor_from_cursor();
                        let s = mon.dpi / 96.0;
                        let anchor_x =
                            mon.work_rect.left + (mon.work_rect.right - mon.work_rect.left) / 2;
                        let top_px = match config.topbar.glass_island.mode {
                            GlassIslandMode::StandaloneBottom => (mon.work_rect.bottom
                                - (412.0 * s).round() as i32)
                                .max(mon.work_rect.top + 8),
                            _ => mon.work_rect.top + (44.0 * s).round() as i32,
                        };
                        if glass_topbar::flyouts::show_calendar_flyout(
                            anchor_x, top_px, lang, &eff_theme,
                        ) == glass_topbar::flyouts::FlyoutOutcome::OpenNotificationSettings
                        {
                            push_cmd(ShellCommand::OpenSettingsTab(
                                SettingsTab::NotificationsPrivacy,
                            ));
                        }
                    }
                    ShellCommand::OpenAltTab { reverse, sticky } => {
                        if config.powertools.alt_tab_switcher
                            && !session_locked
                            && !display_off
                            && !IN_SETTINGS_MODAL.load(Ordering::Acquire)
                        {
                            let lang = detect_os_lang(&config.general.language);
                            let eff_theme = effective_theme_for(&config);
                            show_alt_tab_switcher(&eff_theme, lang, reverse, sticky);
                        } else {
                            reset_alt_tab_pending_open();
                        }
                    }
                    ShellCommand::SwitchIslandMode(mode) => {
                        let mut next_cfg = config.clone();
                        next_cfg.topbar.glass_island.mode = mode;
                        let _ = next_cfg.save();
                        let diff = config.diff(&next_cfg);
                        apply_shell_config_diff(
                            &mut config,
                            next_cfg,
                            &diff,
                            &mut powertools,
                            &dock,
                            &topbar,
                            &mut standalone_island,
                            &widgets,
                            &mut notif_bridge,
                            session_hwnd,
                            session_locked || display_off,
                        );
                    }
                    ShellCommand::ToggleTopBarEnabled => {
                        let mut next_cfg = config.clone();
                        next_cfg.topbar.enabled = !next_cfg.topbar.enabled;
                        let _ = next_cfg.save();
                        let diff = config.diff(&next_cfg);
                        apply_shell_config_diff(
                            &mut config,
                            next_cfg,
                            &diff,
                            &mut powertools,
                            &dock,
                            &topbar,
                            &mut standalone_island,
                            &widgets,
                            &mut notif_bridge,
                            session_hwnd,
                            session_locked || display_off,
                        );
                    }
                    ShellCommand::MediaChanged(track) => {
                        let is_playing = track
                            .as_ref()
                            .map(|t| t.has_track() && t.is_playing)
                            .unwrap_or(false);
                        dock.set_media_playing(is_playing);
                        if let Some(ref w) = widgets {
                            w.update_media(track);
                        }
                    }
                    ShellCommand::ShowTimerToast(msg) => {
                        if config.notifications.enabled {
                            let eff_theme = effective_theme_for(&config);
                            let lang = detect_os_lang(&config.general.language);
                            let _ = emit_system_status(StatusNoticePayload {
                                kind: StatusEventKind::Timer,
                                title: &msg,
                                subtitle: "",
                                dwell_ms: 3_000,
                                theme: &eff_theme,
                                rtl: lang.is_rtl(),
                                suppressed: is_monitor_in_fullscreen_game(
                                    glass_gfx::monitor_from_cursor().rect,
                                ),
                            });
                        }
                    }
                    ShellCommand::PowerToolHotkey(hk_id) => {
                        let eff_theme = effective_theme_for(&config);
                        let _ = powertools.handle_hotkey_themed(
                            hk_id,
                            &eff_theme,
                            detect_os_lang(&config.general.language),
                        );
                    }
                    ShellCommand::QuickLookSpace(fg_raw) => {
                        if !session_locked && !display_off {
                            handle_quick_look_space_trigger(fg_raw, session_hwnd);
                        }
                    }
                    ShellCommand::QuickLookReady => {
                        if !session_locked && !display_off {
                            let lang = detect_os_lang(&config.general.language);
                            let eff_theme = effective_theme_for(&config);
                            handle_quick_look_ready(&eff_theme, lang);
                        }
                    }
                    ShellCommand::CheckLightSwitch => {
                        if session_locked || display_off {
                            continue;
                        }
                        if config.powertools.light_switch
                            && config.theme.resolved_mode() == glass_core::ThemeMode::Schedule
                        {
                            if let Some(desired_dark) =
                                powertools.check_light_switch(config.theme.dark_mode)
                            {
                                let mut next_cfg = config.clone();
                                if next_cfg.apply_light_switch_if_scheduled(desired_dark) {
                                    let _ = next_cfg.save();
                                    let diff = config.diff(&next_cfg);
                                    apply_shell_config_diff(
                                        &mut config,
                                        next_cfg,
                                        &diff,
                                        &mut powertools,
                                        &dock,
                                        &topbar,
                                        &mut standalone_island,
                                        &widgets,
                                        &mut notif_bridge,
                                        session_hwnd,
                                        session_locked || display_off,
                                    );
                                }
                            }
                        }
                    }
                    ShellCommand::OpenAbout => {
                        let lang = detect_os_lang(&config.general.language);
                        let eff_theme = effective_theme_for(&config);
                        show_about_window_themed(&eff_theme, lang);
                    }
                    ShellCommand::OpenSettings => {
                        push_cmd(ShellCommand::OpenSettingsTab(SettingsTab::General));
                    }
                    ShellCommand::OpenSettingsTab(tab) => {
                        struct SettingsModalFlag;
                        impl Drop for SettingsModalFlag {
                            fn drop(&mut self) {
                                IN_SETTINGS_MODAL.store(false, Ordering::Release);
                            }
                        }
                        IN_SETTINGS_MODAL.store(true, Ordering::Release);
                        let _settings_modal_guard = SettingsModalFlag;
                        let outcome = show_settings_window_with_apply(
                            config.clone(),
                            tab,
                            |applied_cfg, diff| {
                                apply_shell_config_diff(
                                    &mut config,
                                    applied_cfg.clone(),
                                    diff,
                                    &mut powertools,
                                    &dock,
                                    &topbar,
                                    &mut standalone_island,
                                    &widgets,
                                    &mut notif_bridge,
                                    session_hwnd,
                                    session_locked || display_off,
                                );
                            },
                        );
                        drop(_settings_modal_guard);
                        match outcome {
                            SettingsOutcome::Closed(updated) => {
                                let remaining = config.diff(&updated);
                                apply_shell_config_diff(
                                    &mut config,
                                    updated,
                                    &remaining,
                                    &mut powertools,
                                    &dock,
                                    &topbar,
                                    &mut standalone_island,
                                    &widgets,
                                    &mut notif_bridge,
                                    session_hwnd,
                                    session_locked || display_off,
                                );
                                let lang = detect_os_lang(&config.general.language);
                                let eff_theme = effective_theme_for(&config);
                                sync_spaces_snap_config(
                                    &glass_core::SpacesStore::load(),
                                    &eff_theme,
                                    lang,
                                );
                            }
                            SettingsOutcome::EnterTopBarEditMode(updated) => {
                                let remaining = config.diff(&updated);
                                apply_shell_config_diff(
                                    &mut config,
                                    updated,
                                    &remaining,
                                    &mut powertools,
                                    &dock,
                                    &topbar,
                                    &mut standalone_island,
                                    &widgets,
                                    &mut notif_bridge,
                                    session_hwnd,
                                    session_locked || display_off,
                                );
                                let lang = detect_os_lang(&config.general.language);
                                let eff_theme = effective_theme_for(&config);
                                sync_spaces_snap_config(
                                    &glass_core::SpacesStore::load(),
                                    &eff_theme,
                                    lang,
                                );
                                if let Some(ref tb) = topbar {
                                    tb.enter_edit_mode();
                                }
                            }
                            SettingsOutcome::OpenWidgetGallery(updated) => {
                                let remaining = config.diff(&updated);
                                apply_shell_config_diff(
                                    &mut config,
                                    updated,
                                    &remaining,
                                    &mut powertools,
                                    &dock,
                                    &topbar,
                                    &mut standalone_island,
                                    &widgets,
                                    &mut notif_bridge,
                                    session_hwnd,
                                    session_locked || display_off,
                                );
                                let lang = detect_os_lang(&config.general.language);
                                let eff_theme = effective_theme_for(&config);
                                sync_spaces_snap_config(
                                    &glass_core::SpacesStore::load(),
                                    &eff_theme,
                                    lang,
                                );
                                if let Some(ref w) = widgets {
                                    w.open_gallery();
                                }
                            }
                            SettingsOutcome::OpenSpacesEditor {
                                config: updated,
                                template_id,
                            } => {
                                let remaining = config.diff(&updated);
                                apply_shell_config_diff(
                                    &mut config,
                                    updated,
                                    &remaining,
                                    &mut powertools,
                                    &dock,
                                    &topbar,
                                    &mut standalone_island,
                                    &widgets,
                                    &mut notif_bridge,
                                    session_hwnd,
                                    session_locked || display_off,
                                );
                                let lang = detect_os_lang(&config.general.language);
                                let eff_theme = effective_theme_for(&config);
                                let mut store = glass_core::SpacesStore::load();
                                let editing = template_id.and_then(|id| {
                                    store
                                        .templates
                                        .iter()
                                        .find(|t| t.id == id)
                                        .map(|t| (t.id, t.name.clone(), t.zones.clone()))
                                });
                                match show_spaces_grid_editor(&eff_theme, lang, editing) {
                                    SpacesEditorOutcome::ReplaceTemplate { id, name, zones } => {
                                        if store.replace_template(id, name, zones) {
                                            let _ = store.set_active_snap_template(id);
                                            let _ = store.save_atomic();
                                            let _ = emit_system_status(StatusNoticePayload {
                                                kind: StatusEventKind::WindowAction,
                                                title: lang.t("spaces.template_saved"),
                                                subtitle: "",
                                                dwell_ms: 2_000,
                                                theme: &eff_theme,
                                                rtl: lang.is_rtl(),
                                                suppressed: false,
                                            });
                                        }
                                    }
                                    SpacesEditorOutcome::SaveAsNew { name, zones } => {
                                        if store.try_add_template(name, zones).is_some() {
                                            let _ = store.save_atomic();
                                            let _ = emit_system_status(StatusNoticePayload {
                                                kind: StatusEventKind::WindowAction,
                                                title: lang.t("spaces.template_saved"),
                                                subtitle: "",
                                                dwell_ms: 2_000,
                                                theme: &eff_theme,
                                                rtl: lang.is_rtl(),
                                                suppressed: false,
                                            });
                                        } else {
                                            let _ = emit_system_status(StatusNoticePayload {
                                                kind: StatusEventKind::WindowAction,
                                                title: lang.t("spaces.templates_limit"),
                                                subtitle: "",
                                                dwell_ms: 2_400,
                                                theme: &eff_theme,
                                                rtl: lang.is_rtl(),
                                                suppressed: false,
                                            });
                                        }
                                    }
                                    SpacesEditorOutcome::Cancelled => {}
                                }
                                sync_spaces_snap_config(&store, &eff_theme, lang);
                                push_cmd(ShellCommand::OpenSettingsTab(SettingsTab::Spaces));
                            }
                            SettingsOutcome::CleanUninstall { .. } => {
                                push_cmd(ShellCommand::CleanUninstall {
                                    already_confirmed: true,
                                });
                            }
                            SettingsOutcome::InstallStagedUpdate(staged) => {
                                pending_staged_update = Some(staged);
                                quit_requested = true;
                                PostQuitMessage(0);
                            }
                        }
                    }
                    ShellCommand::ExportDiagnostics => {
                        export_diagnostics_interactive(&config, dock.hwnd);
                    }
                    ShellCommand::ReportBug => open_bug_report(),
                    ShellCommand::RetrySaveConfig => {
                        // `save` logs a failure and brings the message back.
                        let _ = AppConfig::retry_unsaved();
                    }
                    ShellCommand::RequestFeature => {
                        open_url_in_browser(GITHUB_FEATURE_REQUEST_URL);
                    }
                    ShellCommand::ToggleTheme => {
                        let next_dark = !config.theme.dark_mode;
                        let mut next_cfg = config.clone();
                        next_cfg.apply_explicit_dark_mode(next_dark);
                        let _ = next_cfg.save();
                        let diff = config.diff(&next_cfg);
                        apply_shell_config_diff(
                            &mut config,
                            next_cfg,
                            &diff,
                            &mut powertools,
                            &dock,
                            &topbar,
                            &mut standalone_island,
                            &widgets,
                            &mut notif_bridge,
                            session_hwnd,
                            session_locked || display_off,
                        );
                    }
                    ShellCommand::NextWallpaper | ShellCommand::SlideshowTick => {
                        show_next_wallpaper(&config, session_hwnd);
                    }
                    ShellCommand::ToggleWallpaperBlur => {
                        let mut next_cfg = config.clone();
                        next_cfg.wallpaper.blur_pct = toggled_wallpaper_blur(&config);
                        let _ = next_cfg.save();
                        let diff = config.diff(&next_cfg);
                        apply_shell_config_diff(
                            &mut config,
                            next_cfg,
                            &diff,
                            &mut powertools,
                            &dock,
                            &topbar,
                            &mut standalone_island,
                            &widgets,
                            &mut notif_bridge,
                            session_hwnd,
                            session_locked || display_off,
                        );
                        reapply_wallpaper_effects(&config, session_hwnd);
                    }
                    // The new path goes into the config after the fade. Applying a config repaints
                    // every surface, and that was a visible jump in the middle of it.
                    ShellCommand::BackdropSettled | ShellCommand::WallpaperApplied => {
                        if glass_gfx::wallpaper_follow::is_running() {
                            continue;
                        }
                        if let Some((applied_path, extracted_accent)) = PENDING_WALLPAPER_APPLIED
                            .lock()
                            .ok()
                            .and_then(|mut g| g.take())
                        {
                            let mut next_cfg = config.clone();
                            let mut changed = false;
                            if let Some(p) = applied_path {
                                if next_cfg.wallpaper.active_wallpaper != p {
                                    next_cfg.wallpaper.active_wallpaper = p;
                                    changed = true;
                                }
                            }
                            if let Some(rgb) = extracted_accent {
                                next_cfg.theme.accent_color = [
                                    rgb[0] as f32 / 255.0,
                                    rgb[1] as f32 / 255.0,
                                    rgb[2] as f32 / 255.0,
                                    1.0,
                                ];
                                next_cfg.theme.push_recent_accent(rgb);
                                changed = true;
                            }
                            if changed {
                                let _ = next_cfg.save();
                                let diff = config.diff(&next_cfg);
                                apply_shell_config_diff(
                                    &mut config,
                                    next_cfg,
                                    &diff,
                                    &mut powertools,
                                    &dock,
                                    &topbar,
                                    &mut standalone_island,
                                    &widgets,
                                    &mut notif_bridge,
                                    session_hwnd,
                                    session_locked || display_off,
                                );
                            } else {
                                glass_win_shell::clear_top_color_cache();
                                if let Some(ref tb) = topbar {
                                    tb.refresh_adaptive_color();
                                }
                            }
                        }
                    }
                    ShellCommand::ExportBackup => {
                        let lang = detect_os_lang(&config.general.language);
                        let default_name = format!("GlassShell-v{APP_VERSION}-backup.zip");
                        if let Some(dest) = pick_export_zip_path(
                            dock.hwnd,
                            &default_name,
                            lang.t("spot.cmd_export_backup"),
                        ) {
                            let cfg_clone = config.clone();
                            std::thread::spawn(move || {
                                match create_backup_zip(&cfg_clone, &dest, "manual-export") {
                                    Ok(()) => queue_bg_toast(lang.t("set.backup_exported").into()),
                                    Err(e) => log_msg(LogLevel::Error, "backup", &e),
                                }
                            });
                        }
                    }
                    ShellCommand::ImportBackup => {
                        let lang = detect_os_lang(&config.general.language);
                        if let Some(src) =
                            pick_import_backup_path(dock.hwnd, lang.t("spot.cmd_import_backup"))
                        {
                            let restored = restore_backup(&config, &src, BackupCategory::All);
                            if let Err(e) = &restored {
                                log_msg(
                                    LogLevel::Error,
                                    "backup",
                                    &format!("Backup import failed: {e}"),
                                );
                                let lang = detect_os_lang(&config.general.language);
                                queue_bg_toast(format!(
                                    "{}: {e}",
                                    lang.t("spot.cmd_import_backup")
                                ));
                            }
                            if let Ok((loaded, _)) = restored {
                                let mut diff = config.diff(&loaded);
                                // These also cover the module order and Spaces files.
                                diff.topbar_modules = true;
                                diff.powertools = true;
                                apply_shell_config_diff(
                                    &mut config,
                                    loaded,
                                    &diff,
                                    &mut powertools,
                                    &dock,
                                    &topbar,
                                    &mut standalone_island,
                                    &widgets,
                                    &mut notif_bridge,
                                    session_hwnd,
                                    session_locked || display_off,
                                );
                            }
                        }
                    }
                    // Windows removes the package. The shell gives the taskbar back and closes first:
                    // Windows would end the process, and its watchdog, without that.
                    ShellCommand::CleanUninstall { .. }
                        if glass_win_shell::package::is_packaged() =>
                    {
                        let lang = detect_os_lang(&config.general.language);
                        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
                        let msg_w = wide(lang.t("store.uninstall_prompt"));
                        let title_w = wide("GlassShell");
                        if MessageBoxW(
                            dock.hwnd,
                            PCWSTR(msg_w.as_ptr()),
                            PCWSTR(title_w.as_ptr()),
                            MB_YESNO | MB_ICONWARNING,
                        ) == IDYES
                        {
                            glass_win_shell::package::open_installed_apps();
                            push_cmd(ShellCommand::Quit);
                        }
                    }
                    ShellCommand::CleanUninstall { already_confirmed } => {
                        let lang = detect_os_lang(&config.general.language);
                        let title_w: Vec<u16> = lang
                            .t("app.clean_uninstall_title")
                            .encode_utf16()
                            .chain(Some(0))
                            .collect();
                        let confirmed = if already_confirmed {
                            true
                        } else {
                            let msg_w: Vec<u16> = lang
                                .t("app.clean_uninstall_prompt")
                                .encode_utf16()
                                .chain(Some(0))
                                .collect();
                            MessageBoxW(
                                dock.hwnd,
                                PCWSTR(msg_w.as_ptr()),
                                PCWSTR(title_w.as_ptr()),
                                MB_YESNO | MB_ICONWARNING,
                            ) == IDYES
                        };
                        if confirmed {
                            let del_msg_w: Vec<u16> = lang
                                .t("app.delete_exe_prompt")
                                .encode_utf16()
                                .chain(Some(0))
                                .collect();
                            let del_exe = MessageBoxW(
                                dock.hwnd,
                                PCWSTR(del_msg_w.as_ptr()),
                                PCWSTR(title_w.as_ptr()),
                                MB_YESNO | MB_ICONWARNING,
                            ) == IDYES;
                            restore_all_hidden_tray_windows();
                            glass_win_shell::restore_all_display_gamma_ramps();
                            let _ = clean_uninstall(del_exe);
                            quit_requested = true;
                            PostQuitMessage(0);
                        }
                    }
                    ShellCommand::ApplyConfig(updated) => {
                        let diff = config.diff(&updated);
                        apply_shell_config_diff(
                            &mut config,
                            updated,
                            &diff,
                            &mut powertools,
                            &dock,
                            &topbar,
                            &mut standalone_island,
                            &widgets,
                            &mut notif_bridge,
                            session_hwnd,
                            session_locked || display_off,
                        );
                    }
                    ShellCommand::ApplyWidgetsDelta(widgets_cfg, weather_opt) => {
                        let mut updated = config.clone();
                        updated.widgets = widgets_cfg;
                        if let Some(w_cfg) = weather_opt {
                            updated.topbar.weather = w_cfg;
                        }
                        let _ = updated.save();
                        let diff = config.diff(&updated);
                        apply_shell_config_diff(
                            &mut config,
                            updated,
                            &diff,
                            &mut powertools,
                            &dock,
                            &topbar,
                            &mut standalone_island,
                            &widgets,
                            &mut notif_bridge,
                            session_hwnd,
                            session_locked || display_off,
                        );
                    }
                    ShellCommand::SyncSystemSettings => {
                        // A new time zone is announced as a changed setting.
                        push_cmd(ShellCommand::ClockChanged);
                        sync_managed_monitor_work_areas();
                        let os_reduced_motion = is_os_reduced_motion_enabled();
                        glass_gfx::set_global_motion(&config.animations, os_reduced_motion);
                        glass_win_shell::set_haptics_enabled(
                            config.general.haptics_enabled && !os_reduced_motion,
                        );
                        let a11y_changed = sync_global_accessibility();
                        let os_dark = is_windows_dark_theme_enabled();
                        if let Some((updated, _diff)) = compute_live_theme_update(&config, os_dark)
                        {
                            push_cmd(ShellCommand::ApplyConfig(updated));
                        } else {
                            let lang = detect_os_lang(&config.general.language);
                            let eff_theme = effective_theme_for(&config);
                            let island_active = glass_island_effective_active(
                                &config,
                                topbar.is_some(),
                                standalone_island.is_some(),
                            );
                            if a11y_changed {
                                dock.apply_config(config.clone());
                                if let Some(ref tb) = topbar {
                                    tb.apply_config(config.clone());
                                }
                                if let Some(ref isl) = standalone_island {
                                    isl.apply_config(config.clone());
                                }
                            }
                            set_notification_routing_config(
                                config.notifications.enabled,
                                config.notifications.show_windows_banners,
                                config.notifications.banner_position,
                                &eff_theme,
                                lang.is_rtl(),
                                lang,
                            );
                            update_notification_banner_style(
                                config.notifications.banner_position,
                                &eff_theme,
                                lang.is_rtl(),
                            );
                            apply_glass_island_config(
                                island_active,
                                &eff_theme,
                                lang.is_rtl(),
                                config.topbar.clock_24h,
                            );
                            set_layout_change_callback(Some(Box::new(|| {
                                push_cmd(ShellCommand::RefreshTopBarStatus);
                                wake_main_loop();
                            })));
                            apply_layout_indicator_config(LayoutIndicatorConfig {
                                flash_enabled: config.notifications.layout_flash_enabled,
                                switch_assist: config.general.layout_switch_assist,
                                show_over_fullscreen: config.notifications.layout_always_on_top,
                                hide_fullscreen: config.notifications.layout_hide_fullscreen,
                                glass_island_enabled: island_active
                                    && config.topbar.glass_island.show_layout_flash,
                                banner_position: config.notifications.banner_position,
                                theme: eff_theme,
                                rtl: lang.is_rtl(),
                            });
                            if let Some(ref w) = widgets {
                                w.apply_config(config.clone());
                            }
                            if let Some(ref tb) = topbar {
                                tb.refresh_adaptive_color();
                            }
                        }
                    }
                    ShellCommand::ClockChanged => {
                        if let Some(ref w) = widgets {
                            w.clock_changed();
                        }
                    }
                    ShellCommand::GraphicsDeviceLost => {
                        if let Some(ref tb) = topbar {
                            tb.handle_device_lost();
                        }
                        dock.handle_device_lost();
                        if let Some(ref w) = widgets {
                            w.handle_display_change();
                        }
                        if let Some(ref isl) = standalone_island {
                            isl.apply_config(config.clone());
                        }
                    }
                    ShellCommand::DisplayChanged => {
                        // A driver reset often shows up only as a display change.
                        glass_gfx::check_shared_device();
                        glass_powertools::invalidate_brightness_cache();
                        handle_banner_display_change();
                        if let Some(ref tb) = topbar {
                            tb.handle_display_change();
                        }
                        dock.refresh_windows();
                        sync_managed_monitor_work_areas();
                        if let Some(ref w) = widgets {
                            w.handle_display_change();
                        }
                        if let Some(ref isl) = standalone_island {
                            isl.apply_config(config.clone());
                        }
                    }
                    ShellCommand::DwmColorizationChanged => {
                        if let Some(ref tb) = topbar {
                            tb.refresh_adaptive_color();
                        }
                        push_cmd(ShellCommand::SyncSystemSettings);
                    }
                    ShellCommand::RefreshTopBarAdaptive => {
                        if !session_locked && !display_off {
                            if let Some(ref tb) = topbar {
                                tb.refresh_adaptive_only();
                            }
                        }
                    }
                    ShellCommand::RefreshTopBarStatus => {
                        if !session_locked && !display_off {
                            if let Some(ref tb) = topbar {
                                tb.refresh_status_telemetry();
                            }
                        }
                    }
                    ShellCommand::SessionLockChanged(locked) => {
                        let was_paused = session_locked || display_off;
                        session_locked = locked;
                        let now_paused = session_locked || display_off;
                        BG_POWER_PAUSED.store(now_paused, Ordering::Release);
                        if was_paused != now_paused {
                            handle_banner_session_lock(now_paused);
                            if let Some(ref w) = widgets {
                                w.set_power_paused(now_paused);
                            }
                            if let Some(ref tb) = topbar {
                                tb.set_suspended(now_paused);
                            }
                            if let Some(ref isl) = standalone_island {
                                isl.set_suspended(now_paused);
                            }
                            let game_hib = IN_FULLSCREEN_GAME.load(Ordering::Acquire);
                            set_tray_reader_suspended(now_paused || game_hib);
                            set_mic_monitor_suspended(now_paused || game_hib);
                            set_win_key_session_locked(now_paused);
                            set_alt_tab_fullscreen_suppressed(now_paused);
                        }
                        if was_paused && !now_paused {
                            reinstall_input_hooks();
                            push_cmd(ShellCommand::RefreshWindows);
                            push_cmd(ShellCommand::SyncSystemSettings);
                        }
                    }
                    ShellCommand::DisplayStateChanged(state) => {
                        let was_paused = session_locked || display_off;
                        display_off = state == DisplayPowerState::Off;
                        let now_paused = session_locked || display_off;
                        BG_POWER_PAUSED.store(now_paused, Ordering::Release);
                        if was_paused != now_paused {
                            handle_banner_session_lock(now_paused);
                            if let Some(ref w) = widgets {
                                w.set_power_paused(now_paused);
                            }
                            if let Some(ref tb) = topbar {
                                tb.set_suspended(now_paused);
                            }
                            if let Some(ref isl) = standalone_island {
                                isl.set_suspended(now_paused);
                            }
                            let game_hib = IN_FULLSCREEN_GAME.load(Ordering::Acquire);
                            set_tray_reader_suspended(now_paused || game_hib);
                            set_mic_monitor_suspended(now_paused || game_hib);
                            set_win_key_session_locked(now_paused);
                            set_alt_tab_fullscreen_suppressed(now_paused);
                        }
                        if was_paused && !now_paused {
                            reinstall_input_hooks();
                            push_cmd(ShellCommand::RefreshWindows);
                            push_cmd(ShellCommand::SyncSystemSettings);
                        }
                    }
                    ShellCommand::PowerSourceChanged(src) => {
                        on_battery = src == PowerSourceState::Battery;
                        push_cmd(ShellCommand::PowerStatusChanged);
                    }
                    ShellCommand::PowerStatusChanged => {
                        sync_wallpaper_slideshow_timer(session_hwnd, &config);
                        if let Some(ref tb) = topbar {
                            tb.refresh_status_telemetry();
                        }
                        if let Some((pct, ac_online)) = get_battery_info() {
                            let prev = last_power_card_state.replace((ac_online, pct));
                            let ac_changed = prev.map(|(pa, _)| pa != ac_online).unwrap_or(false);
                            // With a TopBar, the bar itself sends the low battery warning.
                            let crossed_low = (topbar.is_none() || !config.topbar.enabled)
                                && config.battery.crossed_low_battery(ac_online, pct, prev);
                            if (ac_changed || crossed_low) && config.notifications.battery_alerts {
                                let suppressed = is_focus_dnd_active()
                                    || is_monitor_in_fullscreen_game(
                                        glass_gfx::monitor_from_cursor().rect,
                                    );
                                let lang = detect_os_lang(&config.general.language);
                                let eff_theme = effective_theme_for(&config);
                                let title = if ac_online {
                                    lang.t("bat.charging_ac")
                                } else if crossed_low {
                                    lang.t("tb.low_battery")
                                } else {
                                    lang.t("bat.on_battery")
                                };
                                let subtitle = format!("{pct}%");
                                let _ = emit_power_status(
                                    IslandPowerCard {
                                        ac_online,
                                        charging: ac_online && pct < 100,
                                        battery_pct: pct,
                                        energy_saver: battery_saver,
                                    },
                                    title,
                                    &subtitle,
                                    &eff_theme,
                                    lang.is_rtl(),
                                    suppressed,
                                );
                            }
                        }
                    }
                    ShellCommand::WakeTransferMonitor => {
                        if let Some(ref m) = file_transfer_monitor {
                            m.wake_explorer_check();
                        }
                    }
                    ShellCommand::ProbeBluetoothDevices => {
                        if !BT_PROBE_IN_FLIGHT.swap(true, Ordering::AcqRel) {
                            let _ = std::thread::Builder::new()
                                .name("glass-bt-probe".into())
                                .spawn(|| {
                                    struct Guard;
                                    impl Drop for Guard {
                                        fn drop(&mut self) {
                                            BT_PROBE_IN_FLIGHT.store(false, Ordering::Release);
                                        }
                                    }
                                    let _g = Guard;
                                    let devs = list_bluetooth_devices(false);
                                    if let Ok(mut slot) = PENDING_BT_DEVICES.lock() {
                                        *slot = Some(devs);
                                    }
                                    wake_main_loop();
                                });
                        }
                    }
                    ShellCommand::ScanPods => {
                        let paused = armed.is_some_and(|(c, ..)| c.is_none());
                        if !paused && !pods_ids.is_empty() {
                            start_pods_scan(&pods_ids, session_window.as_ref().map(|sw| sw.hwnd));
                        }
                    }
                    ShellCommand::ProbeDongleMice => {
                        let paused = armed.is_some_and(|(c, ..)| c.is_none());
                        if !paused && !DONGLE_PROBE_IN_FLIGHT.swap(true, Ordering::AcqRel) {
                            let spawned = std::thread::Builder::new()
                                .name("glass-mouse-probe".into())
                                .spawn(|| {
                                    // A mouse asleep at startup or plug-in gets a few early retries.
                                    for attempt in 0..DONGLE_RETRIES {
                                        let pass = refresh_dongle_mice();
                                        for m in &pass.fresh {
                                            record_battery(
                                                &hid_battery_key(m.vendor_id, m.product_id),
                                                m.pct,
                                                m.charging,
                                            );
                                        }
                                        // Gamepads share the poll: same cost rules, same pauses.
                                        let pads_changed = refresh_gamepads();
                                        let present = pass.present || !gamepads().is_empty();
                                        DONGLE_PRESENT.store(present, Ordering::Release);
                                        if present {
                                            // Lets the loop arm the poll timer.
                                            wake_main_loop();
                                        }
                                        if pass.changed || pads_changed {
                                            DONGLE_MICE_DIRTY.store(true, Ordering::Release);
                                            wake_main_loop();
                                        }
                                        if !pass.silent
                                            || attempt + 1 == DONGLE_RETRIES
                                            || IN_FULLSCREEN_GAME.load(Ordering::Acquire)
                                        {
                                            break;
                                        }
                                        std::thread::sleep(DONGLE_RETRY_AFTER);
                                    }
                                    DONGLE_PROBE_IN_FLIGHT.store(false, Ordering::Release);
                                });
                            if spawned.is_err() {
                                DONGLE_PROBE_IN_FLIGHT.store(false, Ordering::Release);
                            }
                        }
                    }
                    ShellCommand::DongleMiceReady => {
                        let bt: Vec<BtDeviceInfo> = prev_bt_devices.values().cloned().collect();
                        let lang = detect_os_lang(&config.general.language);
                        publish_device_cards(&bt, lang);
                        if let Some(ref w) = widgets {
                            w.refresh_batteries();
                        }
                        let mice = dongle_mice();
                        for mouse in &mice {
                            log_msg(
                                LogLevel::Info,
                                "mouse",
                                &format!("{} {}%", mouse.name, mouse.pct),
                            );
                        }
                        let suppressed = is_focus_dnd_active()
                            || is_monitor_in_fullscreen_game(glass_gfx::monitor_from_cursor().rect);
                        let can_show = config.notifications.enabled && !suppressed;
                        for mouse in &mice {
                            let id = (mouse.vendor_id, mouse.product_id);
                            let key = (1u64 << 63)
                                | (u64::from(mouse.vendor_id) << 16)
                                | u64::from(mouse.product_id);
                            let went_low = low_battery_due(
                                &mut low_warned,
                                key,
                                mouse.pct,
                                mouse.charging,
                                can_show,
                            );
                            let new = announced_mice.insert(id);
                            if !can_show || !(new || went_low) {
                                continue;
                            }
                            let lang = detect_os_lang(&config.general.language);
                            let _ = emit_bluetooth_status(
                                mouse_card(mouse),
                                lang.t(if went_low {
                                    "bt.low_battery"
                                } else {
                                    "bt.connected"
                                }),
                                &effective_theme_for(&config),
                                lang.is_rtl(),
                                false,
                            );
                        }
                        announced_mice
                            .retain(|id| mice.iter().any(|m| (m.vendor_id, m.product_id) == *id));
                        // A pad just plugged in is not in the Bluetooth list yet: alerts wait.
                        pads_wait = BT_PROBE_IN_FLIGHT.load(Ordering::Acquire)
                            || PENDING_BT_DEVICES.lock().is_ok_and(|g| g.is_some());
                        let pads = if pads_wait {
                            Vec::new()
                        } else {
                            unlisted_gamepads(&bt)
                        };
                        for pad in pads {
                            let went_low = low_battery_due(
                                &mut low_warned,
                                (1u64 << 62) | u64::from(pad.slot),
                                pad.level.ring_pct(),
                                false,
                                can_show,
                            );
                            if went_low && can_show {
                                let _ = emit_bluetooth_status(
                                    gamepad_card(&pad, lang),
                                    lang.t("bt.low_battery"),
                                    &effective_theme_for(&config),
                                    lang.is_rtl(),
                                    false,
                                );
                            }
                        }
                    }
                    ShellCommand::BluetoothDevicesReady(devs) => {
                        if std::mem::take(&mut pads_wait) {
                            push_cmd(ShellCommand::DongleMiceReady);
                        }
                        let connected_pods = connected_pods_product_ids(&devs);
                        if connected_pods != pods_ids {
                            pods_ids = connected_pods;
                            let paused = armed.is_some_and(|(c, ..)| c.is_none());
                            if pods_ids.is_empty() || paused {
                                // The ear detection block above resets itself on the next turn.
                                set_pods_wanted(&pods_ids);
                                stop_pods_watch();
                            } else {
                                push_cmd(ShellCommand::ScanPods);
                            }
                        }
                        publish_device_cards(&devs, detect_os_lang(&config.general.language));
                        let suppressed = is_focus_dnd_active()
                            || is_monitor_in_fullscreen_game(glass_gfx::monitor_from_cursor().rect);
                        if bt_seeded && config.notifications.enabled && !suppressed {
                            let lang = detect_os_lang(&config.general.language);
                            let eff_theme = effective_theme_for(&config);
                            let isl_on = glass_island_effective_active(
                                &config,
                                topbar.is_some(),
                                standalone_island.is_some(),
                            );
                            for d in &devs {
                                let connected_now = d.state == BtConnectionState::Connected;
                                let is_audio = matches!(
                                    d.device_type,
                                    BtDeviceType::Audio
                                        | BtDeviceType::Headphones
                                        | BtDeviceType::Speaker
                                );
                                let conn_changed = match prev_bt_devices.get(&d.address) {
                                    Some(old) => {
                                        let was_conn = old.state == BtConnectionState::Connected;
                                        was_conn != connected_now
                                    }
                                    None => connected_now,
                                };
                                let batt_changed =
                                    prev_bt_devices.get(&d.address).is_some_and(|old| {
                                        is_audio
                                            && connected_now
                                            && old.battery_pct != d.battery_pct
                                    });
                                // Earphone charge arrives a moment after the connection.
                                let prev_pct = prev_bt_devices
                                    .get(&d.address)
                                    .filter(|o| o.state == BtConnectionState::Connected)
                                    .and_then(|o| o.battery_pct);
                                let first_pods_reading =
                                    d.pods.is_some() && connected_now && prev_pct.is_none();
                                let went_low = connected_now
                                    && d.battery_pct.is_some_and(|pct| {
                                        low_battery_due(
                                            &mut low_warned,
                                            d.address,
                                            pct,
                                            false,
                                            true,
                                        )
                                    });
                                if conn_changed
                                    || first_pods_reading
                                    || went_low
                                    || (batt_changed
                                        && isl_on
                                        && config.topbar.glass_island.show_devices)
                                {
                                    let status_lbl = if went_low {
                                        lang.t("bt.low_battery")
                                    } else if connected_now {
                                        let t = lang.t("bt.connected");
                                        if t.trim().is_empty() {
                                            "Connected"
                                        } else {
                                            t
                                        }
                                    } else {
                                        let t = lang.t("bt.disconnected");
                                        if t.trim().is_empty() {
                                            "Disconnected"
                                        } else {
                                            t
                                        }
                                    };
                                    let shown = d.display_name();
                                    let resolved_name = if !shown.trim().is_empty() {
                                        shown.trim().to_string()
                                    } else if let Some(old_name) = prev_bt_devices
                                        .get(&d.address)
                                        .map(|o| o.name.trim())
                                        .filter(|s| !s.is_empty())
                                    {
                                        old_name.to_string()
                                    } else {
                                        "Bluetooth".to_string()
                                    };
                                    let _ = emit_bluetooth_status(
                                        IslandBluetoothCard {
                                            name: resolved_name,
                                            battery_pct: d.battery_pct,
                                            pods: d.pods,
                                            glyph: d.glyph(),
                                            connected: connected_now,
                                            is_audio,
                                        },
                                        status_lbl,
                                        &eff_theme,
                                        lang.is_rtl(),
                                        false,
                                    );
                                }
                            }
                            // Also detect previously connected devices that vanished from enumeration on disconnect.
                            for (addr, old) in &prev_bt_devices {
                                if old.state == BtConnectionState::Connected
                                    && !devs.iter().any(|d| d.address == *addr)
                                {
                                    let is_audio = matches!(
                                        old.device_type,
                                        BtDeviceType::Audio
                                            | BtDeviceType::Headphones
                                            | BtDeviceType::Speaker
                                    );
                                    let shown = old.display_name();
                                    let resolved_name = if !shown.trim().is_empty() {
                                        shown.trim().to_string()
                                    } else {
                                        "Bluetooth".to_string()
                                    };
                                    let status_lbl = {
                                        let t = lang.t("bt.disconnected");
                                        if t.trim().is_empty() {
                                            "Disconnected"
                                        } else {
                                            t
                                        }
                                    };
                                    let _ = emit_bluetooth_status(
                                        IslandBluetoothCard {
                                            name: resolved_name,
                                            battery_pct: None,
                                            pods: None,
                                            glyph: old.glyph(),
                                            connected: false,
                                            is_audio,
                                        },
                                        status_lbl,
                                        &eff_theme,
                                        lang.is_rtl(),
                                        false,
                                    );
                                }
                            }
                        }
                        prev_bt_devices = devs.into_iter().map(|d| (d.address, d)).collect();
                        if let Some(ref w) = widgets {
                            w.refresh_batteries();
                        }
                        bt_seeded = true;
                        if let Some(ref tb) = topbar {
                            tb.refresh_status_telemetry();
                        }
                    }
                    ShellCommand::ProbeWifiStatus => {
                        if !WIFI_PROBE_IN_FLIGHT.swap(true, Ordering::AcqRel) {
                            let _ = std::thread::Builder::new()
                                .name("glass-wifi-probe".into())
                                .spawn(|| {
                                    struct Guard;
                                    impl Drop for Guard {
                                        fn drop(&mut self) {
                                            WIFI_PROBE_IN_FLIGHT.store(false, Ordering::Release);
                                        }
                                    }
                                    let _g = Guard;
                                    let ssid = get_connected_wifi_ssid();
                                    if let Ok(mut slot) = PENDING_WIFI_SSID.lock() {
                                        *slot = Some(ssid);
                                    }
                                    wake_main_loop();
                                });
                        }
                    }
                    ShellCommand::WifiStatusReady(ssid_opt) => {
                        if wifi_seeded {
                            if let Some(ref ssid) = ssid_opt {
                                if prev_wifi_ssid.as_deref() != Some(ssid.as_str()) {
                                    let suppressed = is_focus_dnd_active()
                                        || is_monitor_in_fullscreen_game(
                                            glass_gfx::monitor_from_cursor().rect,
                                        );
                                    if config.notifications.enabled
                                        && !suppressed
                                        && should_emit_wifi_connect_notice(ssid)
                                    {
                                        let lang = detect_os_lang(&config.general.language);
                                        let eff_theme = effective_theme_for(&config);
                                        let _ = emit_system_status(StatusNoticePayload {
                                            kind: StatusEventKind::Network,
                                            title: ssid,
                                            subtitle: lang.t("wifi.connected_to"),
                                            dwell_ms: 2_600,
                                            theme: &eff_theme,
                                            rtl: lang.is_rtl(),
                                            suppressed: false,
                                        });
                                    }
                                }
                            }
                        }
                        prev_wifi_ssid = ssid_opt;
                        wifi_seeded = true;
                        if let Some(ref tb) = topbar {
                            tb.refresh_status_telemetry();
                        }
                    }
                    ShellCommand::OpenProjectionMenu => {
                        if let Some(ref tb) = topbar {
                            tb.open_projection_menu();
                        }
                    }
                    ShellCommand::SystemTogglesChanged => {
                        let changes = toggle_watcher
                            .as_ref()
                            .map(SystemToggleWatcher::drain)
                            .unwrap_or_default();
                        if let Some(ref tb) = topbar {
                            tb.refresh_status_telemetry();
                        }
                        for change in changes {
                            let (kind, name, on) = match change {
                                ToggleChange::NightLight(on) => {
                                    (StatusEventKind::Brightness, "cc.night_light", on)
                                }
                                ToggleChange::Airplane(on) => {
                                    (StatusEventKind::Network, "cc.airplane_mode", on)
                                }
                                ToggleChange::Wifi(on) => (StatusEventKind::Network, "Wi-Fi", on),
                                ToggleChange::Bluetooth(on) => {
                                    (StatusEventKind::Bluetooth, "Bluetooth", on)
                                }
                            };
                            if config.notifications.enabled && !session_locked && !display_off {
                                show_switch_notice(&config, kind, name, on);
                            }
                        }
                    }
                    ShellCommand::EnergySaverChanged(saver) => {
                        if saver != battery_saver
                            && config.notifications.enabled
                            && !session_locked
                            && !display_off
                        {
                            show_switch_notice(
                                &config,
                                StatusEventKind::Power,
                                "cc.energy_saver",
                                saver,
                            );
                        }
                        battery_saver = saver;
                        sync_wallpaper_slideshow_timer(session_hwnd, &config);
                        if let Some(ref tb) = topbar {
                            tb.refresh_status_telemetry();
                        }
                    }
                    ShellCommand::HardwareVolumeChanged => {
                        if let Some((pct, muted)) = take_latest_hardware_volume() {
                            if let Some(ref tb) = topbar {
                                tb.refresh_audio_telemetry();
                            }
                            if config.notifications.enabled && !session_locked && !display_off {
                                let lang = detect_os_lang(&config.general.language);
                                let eff_theme = effective_theme_for(&config);
                                let suppressed = volume_card_is_suppressed();
                                show_volume_card(pct, muted, &eff_theme, lang, suppressed);
                            }
                        }
                    }
                    ShellCommand::HardwareBrightnessChanged(pct) => {
                        if !hw_brightness_seeded {
                            hw_brightness_seeded = true;
                            last_hw_brightness_pct = Some(pct);
                        } else if last_hw_brightness_pct != Some(pct) {
                            last_hw_brightness_pct = Some(pct);
                            if !should_suppress_local_brightness()
                                && config.notifications.enabled
                                && !session_locked
                                && !display_off
                            {
                                let suppressed = is_focus_dnd_active()
                                    || is_monitor_in_fullscreen_game(
                                        glass_gfx::monitor_from_cursor().rect,
                                    );
                                let lang = detect_os_lang(&config.general.language);
                                let eff_theme = effective_theme_for(&config);
                                let label = format!("{pct}%");
                                let _ = emit_level_status(
                                    true,
                                    (pct as f32 / 100.0).clamp(0.0, 1.0),
                                    false,
                                    &label,
                                    &eff_theme,
                                    lang.is_rtl(),
                                    suppressed,
                                );
                            }
                        }
                    }
                    ShellCommand::TrimIdleMemory => {
                        glass_gfx::trim_gpu_memory();
                        glass_gfx::trim_process_working_set();
                    }
                    ShellCommand::RestartApp => {
                        restart_requested = true;
                        quit_requested = true;
                        PostQuitMessage(0);
                    }
                    ShellCommand::Quit => {
                        quit_requested = true;
                        PostQuitMessage(0);
                    }
                }
            }

            if quit_requested {
                break;
            }
            let cur_isl_active = glass_island_effective_active(
                &config,
                topbar.is_some(),
                standalone_island.is_some(),
            );
            sync_file_transfer_monitor(&mut file_transfer_monitor, &config, cur_isl_active);

            let power_paused = session_locked || display_off;
            let any_anim =
                |tb: &Option<TopBarController>, isl: &Option<StandaloneIslandController>| -> bool {
                    !power_paused
                        && (dock.is_animating()
                            || tb.as_ref().map(|t| t.is_animating()).unwrap_or(false)
                            || isl.as_ref().map(|i| i.is_animating()).unwrap_or(false)
                            || is_widgets_animating_global()
                            || is_overlays_animating()
                            || is_topbar_overlays_animating_global())
                };
            let is_anim = any_anim(&topbar, &standalone_island);
            let game_hib = IN_FULLSCREEN_GAME.load(Ordering::Acquire);
            let want_eco = should_enable_eco_qos(
                session_locked,
                display_off,
                on_battery,
                battery_saver || game_hib,
                is_anim,
            );
            if last_eco_qos != Some(want_eco) {
                let _ = set_process_eco_qos(want_eco);
                last_eco_qos = Some(want_eco);
            }
            if is_anim {
                let quit_in_pump = glass_gfx::pump_messages_coalescing_mouse(128, || false);
                if quit_in_pump {
                    break;
                }
                let frame_start = std::time::Instant::now();
                let mut trace_tag: &'static str = "shell_frame";
                if dock.is_animating() && dock_frame_due() {
                    trace_tag = "dock";
                    dock.step_frame();
                    dock_frame_drawn();
                    let cur_clearance = dock.current_bottom_clearance_dip();
                    if (cur_clearance - last_dock_clearance_dip).abs() > 0.5 {
                        last_dock_clearance_dip = cur_clearance;
                        set_glass_island_dock_clearance(cur_clearance);
                    }
                }
                if let Some(ref tb) = topbar {
                    if tb.is_animating() {
                        if trace_tag == "shell_frame" {
                            trace_tag = "topbar";
                        }
                        tb.step_frame();
                    }
                }
                if let Some(ref isl) = standalone_island {
                    if isl.is_animating() {
                        if trace_tag == "shell_frame" {
                            trace_tag = "island";
                        }
                        isl.step_frame();
                    }
                }
                if is_widgets_animating_global() {
                    if trace_tag == "shell_frame" {
                        trace_tag = "widgets";
                    }
                    let _ = step_widgets_frame_global();
                }
                if is_overlays_animating() {
                    if trace_tag == "shell_frame" {
                        trace_tag = "banners";
                    }
                    let _ = step_overlays_frame();
                }
                if is_topbar_overlays_animating_global() {
                    if trace_tag == "shell_frame" {
                        trace_tag = "topbar_overlays";
                    }
                    let _ = step_topbar_overlays_frame_global();
                }
                if glass_gfx::perf_trace_enabled() {
                    let work_us = frame_start.elapsed().as_micros() as u64;
                    let interval_us = last_main_trace_at
                        .map(|t| frame_start.duration_since(t).as_micros() as u64)
                        .unwrap_or(0);
                    last_main_trace_at = Some(frame_start);
                    glass_gfx::perf_trace_record_frame(trace_tag, work_us, interval_us);
                }
                if any_anim(&topbar, &standalone_island) {
                    // Drain any Win32 input/pointer messages that arrived during the frame before
                    // waiting on VBlank so clicks, hovers, and swipes never starve behind DwmFlush.
                    let quit_after_frame = glass_gfx::pump_messages_coalescing_mouse(64, || false);
                    if quit_after_frame {
                        break;
                    }
                    let has_queued_cmds = CMD_QUEUE.with(|q| !q.borrow().is_empty());
                    if !has_queued_cmds && any_anim(&topbar, &standalone_island) {
                        let every_frame = || {
                            dock_needs_every_frame_global()
                                || topbar.as_ref().is_some_and(|t| t.needs_every_frame())
                                || standalone_island
                                    .as_ref()
                                    .is_some_and(|i| i.needs_every_frame())
                                || widgets_need_every_frame_global()
                                || is_overlays_animating()
                                || is_topbar_overlays_animating_global()
                        };
                        if every_frame() {
                            glass_gfx::wait_for_vblank_or_fallback();
                        } else if wait_for_visualizer_frame(|| {
                            CMD_QUEUE.with(|q| !q.borrow().is_empty()) || every_frame()
                        }) {
                            break;
                        }
                    }
                }
            } else {
                last_main_trace_at = None;
                let ret = GetMessageW(&mut msg, HWND::default(), 0, 0);
                if ret.0 <= 0 {
                    break;
                }
                // Flyouts open and run their own modal loop inside this dispatch.
                if message_may_open_ui(msg.message) {
                    boost_for_user_ui(
                        &mut last_eco_qos,
                        session_locked,
                        display_off,
                        on_battery,
                        battery_saver || IN_FULLSCREEN_GAME.load(Ordering::Acquire),
                    );
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        sync_spotlight_hotkey(false, session_hwnd);
        sync_volume_hotkeys(false, session_hwnd);
        if !hook_fg.is_invalid() {
            let _ = UnhookWinEvent(hook_fg);
        }
        if !hook_min.is_invalid() {
            let _ = UnhookWinEvent(hook_min);
        }
        if !hook_obj.is_invalid() {
            let _ = UnhookWinEvent(hook_obj);
        }
        if !hook_show.is_invalid() {
            let _ = UnhookWinEvent(hook_show);
        }
        if !hook_cloak.is_invalid() {
            let _ = UnhookWinEvent(hook_cloak);
        }
        if !hook_loc.is_invalid() {
            let _ = UnhookWinEvent(hook_loc);
        }
        if !hook_move.is_invalid() {
            let _ = UnhookWinEvent(hook_move);
        }
        if !hook_name.is_invalid() {
            let _ = UnhookWinEvent(hook_name);
        }
    }

    // The last chance for changes that could not be written; `save` logs a failure.
    let _ = AppConfig::retry_unsaved();
    glass_gfx::perf_trace_flush_now();
    glass_gfx::clear_bg_shell_tick();

    destroy_win_key_hook();
    shutdown_input_hooks();
    set_layout_change_callback(None);
    set_overlay_wake_hwnd(0);
    MAIN_WAKE_HWND.store(0, Ordering::SeqCst);
    TRANSFERS_MONITOR_ACTIVE.store(false, Ordering::Release);
    drop(hw_audio_monitor);
    drop(file_transfer_monitor);
    drop(notif_bridge);
    drop(powertools);
    drop(widgets);
    drop(standalone_island);
    drop(topbar);
    drop(dock);
    // Its thread posts to the session window and uses WinRT: both must still be there.
    drop(toggle_watcher);
    drop(session_window);
    restore_all_hidden_tray_windows();
    glass_win_shell::restore_all_display_gamma_ramps();
    force_restore_taskbar();
    restore_all_monitor_work_areas();
    signal_clean_exit_event(unsafe { GetCurrentProcessId() });
    cleanup_recovery_state_for_current_process();

    unsafe {
        shutdown_ui_caches_and_gfx();
        stop_pods_watch();
        shutdown_ear_pause();
        shutdown_audio_thread_locals();
        OleUninitialize();
    }

    // Release single-instance mutex ONLY after complete UI/GPU/COM/taskbar/WorkArea teardown.
    drop(single_instance_guard);

    if let Some(staged) = pending_staged_update {
        match launch_staged_updater(&staged) {
            Ok(()) => return,
            Err(e) => {
                log_msg(
                    LogLevel::Error,
                    "updater",
                    &format!("Failed to launch updater: {e}"),
                );
                // Fall through: the shell must come back even without the update.
                restart_requested = true;
            }
        }
    }

    if restart_requested {
        let cur_pid = unsafe { GetCurrentProcessId() }.to_string();
        if let Err(e) = std::env::current_exe()
            .map_err(|e| e.to_string())
            .and_then(|exe| {
                let storage = paths::current_paths().storage_args();
                spawn_relaunch(&exe, &["--wait-pid", &cur_pid], &storage)
            })
        {
            log_msg(
                LogLevel::Error,
                "updater",
                &format!("Failed to restart: {e}"),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_helper_hands_on_storage_flags_only() {
        let args = ["--no-restart", "--data-dir", r"D:\My Data", "--portable"].map(String::from);
        assert_eq!(
            paths_storage_args(&args),
            ["--data-dir", r"D:\My Data", "--portable"]
        );
    }

    #[test]
    fn native_toast_is_hidden_only_when_our_banner_will_show() {
        let mut cfg = glass_core::NotificationConfig {
            enabled: true,
            show_windows_banners: true,
            game_silence: true,
            ..Default::default()
        };
        assert!(will_show_app_banner(&cfg, false, false, false));
        assert!(!will_show_app_banner(&cfg, true, false, false));
        assert!(!will_show_app_banner(&cfg, false, true, false));
        assert!(!will_show_app_banner(&cfg, false, false, true));
        cfg.game_silence = false;
        assert!(will_show_app_banner(&cfg, false, false, true));
        assert!(!will_show_app_banner(&cfg, false, true, true));
        cfg.show_windows_banners = false;
        assert!(!will_show_app_banner(&cfg, false, false, false));
    }
    use glass_core::ThemeMode;

    #[test]
    fn user_ui_requests_leave_eco_qos_background_work_does_not() {
        assert!(command_opens_ui(&ShellCommand::OpenSpotlight {
            by_key: true
        }));
        assert!(command_opens_ui(&ShellCommand::OpenAltTab {
            reverse: false,
            sticky: false
        }));
        assert!(!command_opens_ui(&ShellCommand::CheckWindowBounds));
        assert!(!command_opens_ui(&ShellCommand::NotificationsUpdated));

        assert!(message_may_open_ui(WM_LBUTTONUP));
        assert!(message_may_open_ui(WM_HOTKEY));
        assert!(message_may_open_ui(WM_APP_WIN_KEY_MENU));
        assert!(!message_may_open_ui(WM_NULL));
        assert!(!message_may_open_ui(WM_APP_HARDWARE_VOLUME));
    }

    #[test]
    fn compute_live_theme_update_produces_non_empty_diff_for_system_mode_without_mutating_current()
    {
        let mut current = AppConfig::default();
        current.theme.mode = Some(ThemeMode::System);
        current.theme.dark_mode = true;

        let (updated, diff) = compute_live_theme_update(&current, false)
            .expect("System theme should react when OS switches to Light");
        assert!(
            current.theme.dark_mode,
            "current config must remain untouched"
        );
        assert!(!updated.theme.dark_mode);
        assert!(
            diff.theme,
            "ConfigChangeSet.theme must be true so Dock & TopBar repaint"
        );
        assert!(diff.any());

        // No-op when OS theme already matches
        assert!(compute_live_theme_update(&updated, false).is_none());

        // Fixed Dark mode ignores OS Light changes
        current.theme.mode = Some(ThemeMode::Dark);
        assert!(compute_live_theme_update(&current, false).is_none());
    }

    #[test]
    fn watchdog_command_line_keeps_custom_data_dir() {
        let args: Vec<String> = [
            "glass_shell.exe",
            "--watchdog",
            "42",
            "--data-dir",
            r"D:\gs",
        ]
        .map(String::from)
        .to_vec();
        let opts = path_options_from_args(&args, Some("C:\\env"));
        assert_eq!(opts.custom_data_dir, Some(PathBuf::from(r"D:\gs")));
        let opts = path_options_from_args(&args[..3], Some(" C:\\env "));
        assert_eq!(opts.custom_data_dir, Some(PathBuf::from("C:\\env")));
    }

    #[test]
    fn the_dock_draws_every_snapshot_even_when_another_surface_takes_it_first() {
        let gate = DockVizGate(std::cell::Cell::new(0));
        let mut drawn = 0;
        for frame in 1..=60u64 {
            // The bar takes each new snapshot before the Dock asks, so nothing is ever "due".
            if gate.due(false, frame) {
                gate.drew(frame);
                drawn += 1;
            }
        }
        assert_eq!(drawn, 60);
        assert!(!gate.due(false, 60), "the same snapshot is not drawn twice");
        assert!(gate.due(true, 60));
    }

    #[test]
    fn a_theme_already_on_screen_does_not_fade_again() {
        assert!(!theme_flips_on_screen(true, true));
        // The popup shows the light theme first, then the queued config brings the same one.
        assert!(theme_flips_on_screen(false, true));
        assert!(!theme_flips_on_screen(false, true));
        assert!(theme_flips_on_screen(true, false));
    }

    #[test]
    fn only_the_last_queued_config_is_applied() {
        CMD_QUEUE.with(|q| q.borrow_mut().clear());
        let mut first = AppConfig::default();
        first.theme.dark_mode = true;
        let mut last = first.clone();
        last.theme.dark_mode = false;
        push_cmd(ShellCommand::ApplyConfig(first));
        push_cmd(ShellCommand::RefreshTopBarStatus);
        push_cmd(ShellCommand::ApplyConfig(last));
        let queued: Vec<_> = CMD_QUEUE.with(|q| q.borrow_mut().drain(..).collect());
        assert_eq!(queued.len(), 2);
        assert!(matches!(queued[0], ShellCommand::RefreshTopBarStatus));
        assert!(matches!(&queued[1], ShellCommand::ApplyConfig(c) if !c.theme.dark_mode));
    }

    #[test]
    fn windows_repeating_our_own_picture_change_is_not_a_new_one() {
        assert!(!is_echo_of_own_picture_change(5_000, 0));
        assert!(is_echo_of_own_picture_change(5_200, 5_000));
        assert!(!is_echo_of_own_picture_change(60_000, 5_000));
    }

    #[test]
    fn volume_hotkeys_have_ids_of_their_own() {
        let mut ids: Vec<i32> = VOLUME_HOTKEYS.iter().map(|hk| hk.0).collect();
        ids.push(HOTKEY_SPOTLIGHT_ID);
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), VOLUME_HOTKEYS.len() + 1);
    }

    #[test]
    fn shell_is_restored_only_for_panics_that_leave_the_guarded_scope() {
        let restores = std::cell::Cell::new(0);
        {
            let _guard = RestoreOnUnwind(|| restores.set(restores.get() + 1));
            let caught = std::panic::catch_unwind(|| panic!("caught inside the live shell"));
            assert!(caught.is_err());
        }
        assert_eq!(restores.get(), 0);

        let fatal = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = RestoreOnUnwind(|| restores.set(restores.get() + 1));
            panic!("leaves the scope");
        }));
        assert!(fatal.is_err());
        assert_eq!(restores.get(), 1);

        assert!(is_abort_panic(
            "panicked at x.rs:1:1:\npanic in a function that cannot unwind"
        ));
        assert!(!is_abort_panic(
            "panicked at x.rs:1:1:\nindex out of bounds"
        ));
    }
}
