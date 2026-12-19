#![windows_subsystem = "windows"]

use glass_core::backup::{create_backup_zip, restore_backup, BackupCategory};
use glass_core::diagnostics::export_diagnostics_zip;
use glass_core::footprint::{collect_system_footprint_full, save_manifest};
use glass_core::logging::{log_msg, set_log_level};
use glass_core::meta::{build_bug_report_url, APP_NAME, APP_VERSION, GITHUB_FEATURE_REQUEST_URL};
use glass_core::paths::{self, PathInitOptions};
use glass_core::updater::UpdateCheckResult;
use glass_core::{
    AppConfig, ConfigChangeSet, EventThrottle, LogLevel, PerformanceProfile, PinnedApp,
    PowerToolsConfig, ThemeConfig, UiLang,
};
use glass_dock::{DockAction, DockController};
use glass_launchpad::{show_launchpad_themed, LaunchpadOutcome};
use glass_powertools::{
    apply_glass_island_config, apply_layout_indicator_config, destroy_glass_island,
    destroy_layout_indicator, destroy_notification_banners, destroy_quick_look,
    destroy_spaces_snap, dispatch_hotkey_with_config, forget_centered_window,
    glass_island_set_fullscreen_hidden, glass_island_show_notification, glass_island_show_toast,
    handle_quick_look_ready, handle_quick_look_space_trigger, is_center_window_enabled,
    maybe_auto_center_window, schedule_layout_check, set_glass_island_notification_callback,
    set_glass_island_top_clearance, set_layout_indicator_fullscreen_hidden,
    set_notification_banner_callbacks, set_notification_banner_fullscreen_hidden,
    show_hud_toast_themed, show_notification_banner, show_spaces_grid_editor,
    show_update_toast_themed, spaces_snap_on_drag_end, spaces_snap_on_drag_start,
    sync_spaces_snap_config, update_notification_banner_style, LayoutIndicatorConfig,
    PowerToolsManager, SpacesEditorOutcome, WM_APP_POWERTOOL_HOTKEY, WM_APP_QUICK_LOOK_READY,
    WM_APP_QUICK_LOOK_SPACE,
};
use glass_settings_ui::{
    set_discovered_update, show_about_window_themed, show_settings_window_with_apply,
    SettingsOutcome, SettingsTab,
};
use glass_spotlight::{
    close_spotlight_if_open, is_spotlight_open, show_spotlight_themed, SpotlightOutcome,
};
use glass_topbar::{TopBarAction, TopBarController};
use glass_widgets::{WidgetsAction, WidgetsController};
use glass_win_shell::{
    apply_staged_update_cli_with_options, check_for_updates_sync, clean_uninstall,
    cleanup_recovery_state_for_current_process, detect_os_lang, diagnose_autostart_status,
    emergency_restore_shell, enforce_taskbar_hidden, enforce_taskbar_hidden_for_hwnd,
    force_restore_taskbar, get_battery_status_full, get_system_high_contrast_colors,
    get_system_specs, get_windows_build_number, handle_end_session_window_msg,
    is_autostart_enabled, is_energy_saver_effective, is_foreground_fullscreen,
    is_high_contrast_enabled, is_os_reduced_motion_enabled, is_real_explorer_taskbar_hwnd,
    is_taskbar_hidden, is_windows_dark_theme_enabled, is_windows_transparency_enabled,
    launch_staged_updater, open_url_in_browser, open_windows_notification_center,
    parse_acdc_power_source_broadcast, parse_display_state_broadcast, parse_energy_saver_broadcast,
    parse_wts_session_change, pick_export_zip_path, pick_import_backup_path,
    prewarm_installed_apps_async, restore_all_hidden_tray_windows, restore_all_monitor_work_areas,
    reveal_file_in_explorer, run_watchdog_loop, set_process_eco_qos, set_tray_maint_interval_ms,
    should_enable_eco_qos, shutdown_audio_thread_locals, spawn_watchdog_for_current_process,
    wait_for_explorer_shell_ready, AutostartStatus, DisplayPowerState, NotificationBridgeService,
    OcclusionMode, PerMonitorOcclusionEngine, PowerSettingNotifyGuard, PowerSourceState,
    SessionLockEvent, SessionNotifyGuard, WindowsOcclusionProbe, MIN_SUPPORTED_WINDOWS_BUILD,
};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;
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
    RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_NOREPEAT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    FindWindowW, GetClassNameW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    KillTimer, MessageBoxW, PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SetTimer, TranslateMessage, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_CREATE,
    EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW,
    EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZESTART, HMENU, IDYES,
    MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO, MSG, OBJID_WINDOW, PM_REMOVE,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_CLOSE, WM_ENDSESSION, WM_HOTKEY, WM_NULL,
    WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_QUIT, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_TIMER,
    WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

const HOTKEY_SPOTLIGHT_ID: i32 = 9001;
const TIMER_STARTUP_MEM_TRIM_ID: usize = 9002;
const TIMER_LIGHT_SWITCH_ID: usize = 9003;
const TIMER_OCCLUSION_DEBOUNCE_ID: usize = 9004;
static OCCLUSION_TIMER_ARMED: AtomicBool = AtomicBool::new(false);
static NOTIF_BRIDGE_ACTIVE: AtomicBool = AtomicBool::new(false);
const WM_APP_NOTIF_BRIDGE_UPDATE: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 245;
const _: () = assert!(
    WM_APP_NOTIF_BRIDGE_UPDATE != WM_APP_QUICK_LOOK_SPACE
        && WM_APP_NOTIF_BRIDGE_UPDATE != WM_APP_QUICK_LOOK_READY
        && WM_APP_QUICK_LOOK_SPACE != WM_APP_POWERTOOL_HOTKEY
        && WM_APP_QUICK_LOOK_SPACE != WM_APP_QUICK_LOOK_READY
);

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
    DismissBridgedNotification(u32),
    OpenLaunchpad,
    OpenSpotlight,
    OpenWidgetGallery,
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
    ToggleTheme,
    ExportBackup,
    ImportBackup,
    CleanUninstall { already_confirmed: bool },
    ApplyConfig(AppConfig),
    ApplyWidgetsDelta(glass_core::WidgetsConfig, Option<glass_core::WeatherConfig>),
    SyncSystemSettings,
    SessionLockChanged(bool),
    DisplayStateChanged(DisplayPowerState),
    PowerSourceChanged(PowerSourceState),
    EnergySaverChanged(bool),
    TrimIdleMemory,
    RestartApp,
    Quit,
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
static STARTUP_UPDATE_TOAST: Mutex<Option<glass_core::updater::ReleaseInfo>> = Mutex::new(None);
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
    CMD_QUEUE.with(|q| {
        if let Ok(mut guard) = q.try_borrow_mut() {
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
        win_event_callback_inner(
            hook,
            event,
            hwnd,
            id_object,
            id_child,
            event_thread,
            event_time,
        );
    }));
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
    ) {
        if id_object != OBJID_WINDOW.0 || id_child != 0 || hwnd.0.is_null() {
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
                && NOTIF_BRIDGE_ACTIVE.load(Ordering::Relaxed)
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
            let now = now_millis();
            let prev = LAST_LOC_EVENT_MS.load(Ordering::Relaxed);
            if now.saturating_sub(prev) < 50 {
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
            if hwnd != GetForegroundWindow() {
                return;
            }
            let now = now_millis();
            let prev = LAST_LOC_EVENT_MS.load(Ordering::Relaxed);
            if now.saturating_sub(prev) < 55 {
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
}

fn init_portable_paths_from_args(args: &[String]) {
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
        if let Ok(env_dir) = std::env::var("GLASSSHELL_DATA_DIR") {
            if !env_dir.trim().is_empty() {
                custom_data_dir = Some(PathBuf::from(env_dir.trim()));
            }
        }
    }
    let _ = paths::init_paths(PathInitOptions {
        force_portable,
        custom_data_dir,
        allow_appdata_fallback: false,
    });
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
        ) {
            log_msg(
                LogLevel::Error,
                "updater",
                &format!("Update failed & rolled back: {e}"),
            );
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
        let _report = clean_uninstall(delete_exe);
        unsafe {
            MessageBoxW(
                HWND::default(),
                w!("GlassShell has been cleanly uninstalled.\nWindows Taskbar, Work Area, verified GlassShell Registry keys, and GlassShell data files have been restored/removed."),
                w!("GlassShell Clean Uninstall"),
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
        }
        return (true, None);
    }

    if args.len() >= 3 && args[1] == "--import" {
        let src = Path::new(&args[2]);
        let cur = AppConfig::load_or_create();
        if let Err(e) = restore_backup(&cur, src, BackupCategory::All) {
            eprintln!("Import failed: {e}");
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
    if let Some(dest) = pick_export_zip_path(owner, "GlassShell-diagnostics.zip") {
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
                    queue_bg_toast("Diagnostics ZIP exported".into());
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

fn sync_live_powertools_state(cfg: &AppConfig) {
    let lang = detect_os_lang(&cfg.general.language);
    LIVE_PT_STATE.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = (cfg.powertools.clone(), cfg.theme.clone(), lang);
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
    let a11y_forces_opaque = is_high_contrast_enabled() || !is_windows_transparency_enabled();
    t.blur_enabled = !a11y_forces_opaque && cfg.effective_blur(is_energy_saver_effective());
    t
}

fn sync_notification_bridge(
    cfg: &AppConfig,
    notif_bridge: &mut Option<NotificationBridgeService>,
    session_hwnd: HWND,
    island_active: bool,
) {
    let want_bridge = cfg.notifications.enabled && cfg.notifications.windows_bridge_enabled;
    if want_bridge && notif_bridge.is_none() {
        *notif_bridge = NotificationBridgeService::start_if_available(
            session_hwnd.0 as isize,
            WM_APP_NOTIF_BRIDGE_UPDATE,
        );
    } else if !want_bridge {
        *notif_bridge = None;
        destroy_notification_banners();
    }
    NOTIF_BRIDGE_ACTIVE.store(notif_bridge.is_some(), Ordering::Release);
    if !cfg.notifications.show_windows_banners || island_active {
        destroy_notification_banners();
    }
}

fn apply_shell_config_diff(
    current: &mut AppConfig,
    next: AppConfig,
    diff: &ConfigChangeSet,
    powertools: &mut PowerToolsManager,
    dock: &DockController,
    topbar: &Option<TopBarController>,
    widgets: &Option<WidgetsController>,
    notif_bridge: &mut Option<NotificationBridgeService>,
    session_hwnd: HWND,
) {
    if !diff.any() {
        return;
    }
    let prev_awake = current.powertools.awake;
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
            show_hud_toast_themed(msg, &eff_theme);
        }
        if current.powertools.light_switch {
            if let Some(desired_dark) = powertools.check_light_switch(current.theme.dark_mode) {
                current.theme.dark_mode = desired_dark;
                current.theme.mode = Some(if desired_dark {
                    glass_core::ThemeMode::Dark
                } else {
                    glass_core::ThemeMode::Light
                });
                let _ = current.save();
                light_switch_changed_theme = true;
            }
        }
    }
    sync_live_powertools_state(current);
    if diff.affects_dock() || light_switch_changed_theme {
        dock.apply_config(current.clone());
    }
    if diff.affects_topbar() || light_switch_changed_theme {
        if let Some(ref tb) = topbar {
            tb.apply_config(current.clone());
        }
    }
    if diff.affects_widgets() || light_switch_changed_theme {
        if let Some(ref w) = widgets {
            w.apply_config(current.clone());
        }
    }
    let lang = detect_os_lang(&current.general.language);
    let island_active =
        current.topbar.enabled && current.topbar.glass_island_enabled && topbar.is_some();
    let eff_theme = effective_theme_for(current);
    if diff.notifications || diff.topbar {
        sync_notification_bridge(current, notif_bridge, session_hwnd, island_active);
    }
    if diff.theme
        || diff.notifications
        || diff.general
        || diff.battery
        || diff.performance
        || light_switch_changed_theme
    {
        update_notification_banner_style(
            current.notifications.banner_position,
            &eff_theme,
            lang.is_rtl(),
        );
        sync_spaces_snap_config(&glass_core::SpacesStore::load(), &eff_theme, lang);
    }
    set_glass_island_top_clearance(
        if current.topbar.enabled && !current.topbar.reserve_work_area {
            current.topbar.height
        } else {
            0.0
        },
    );
    apply_glass_island_config(
        island_active,
        &eff_theme,
        lang.is_rtl(),
        current.topbar.clock_24h,
    );
    apply_layout_indicator_config(LayoutIndicatorConfig {
        flash_enabled: current.notifications.layout_flash_enabled,
        show_over_fullscreen: current.notifications.layout_always_on_top,
        hide_fullscreen: current.notifications.layout_hide_fullscreen,
        glass_island_enabled: island_active,
        banner_position: current.notifications.banner_position,
        theme: eff_theme,
        rtl: lang.is_rtl(),
    });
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
            Some(Self {
                hwnd,
                session_notify,
                display_notify,
                acdc_notify,
                energy_saver_notify,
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

impl Drop for SessionWindowGuard {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            // Unregister WTS and power setting notifications before destroying the listener HWND.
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
        WM_WTSSESSION_CHANGE => {
            if let Some(ev) = parse_wts_session_change(wparam.0) {
                push_cmd(ShellCommand::SessionLockChanged(
                    ev == SessionLockEvent::Locked,
                ));
                wake_main_loop();
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
            push_cmd(ShellCommand::SyncSystemSettings);
            wake_main_loop();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_POWERBROADCAST => {
            if let Some(state) = parse_display_state_broadcast(wparam.0, lparam.0) {
                push_cmd(ShellCommand::DisplayStateChanged(state));
            } else if let Some(src) = parse_acdc_power_source_broadcast(wparam.0, lparam.0) {
                push_cmd(ShellCommand::PowerSourceChanged(src));
            } else if let Some(saver) = parse_energy_saver_broadcast(wparam.0, lparam.0) {
                push_cmd(ShellCommand::EnergySaverChanged(saver));
            }
            push_cmd(ShellCommand::SyncSystemSettings);
            wake_main_loop();
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_HOTKEY => {
            let hk_id = wparam.0 as i32;
            if hk_id == HOTKEY_SPOTLIGHT_ID {
                if is_spotlight_open() {
                    let _ = close_spotlight_if_open();
                } else {
                    push_cmd(ShellCommand::OpenSpotlight);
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
            push_cmd(ShellCommand::NotificationsUpdated);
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
    destroy_spaces_snap();
    destroy_layout_indicator();
    destroy_glass_island();
    destroy_notification_banners();
    glass_win_shell::audio_viz_shutdown();
    glass_win_shell::clear_win_shell_caches();
    glass_gfx::shutdown_shared_gfx();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "--watchdog" {
        if let Ok(pid) = args[2].parse::<u32>() {
            run_watchdog_loop(pid);
        }
        return;
    }

    init_portable_paths_from_args(&args);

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

    // Panic guard: ALWAYS restore hidden tray windows, Windows Taskbar, and all monitor WorkAreas
    // FIRST — each isolated in its own catch_unwind — BEFORE any file logging or default hook.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        emergency_restore_shell();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            log_msg(LogLevel::Error, "panic", &format!("{info}"));
        }));
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            default_hook(info);
        }));
    }));

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = OleInitialize(None);
    }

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
                    shutdown_audio_thread_locals();
                    OleUninitialize();
                    return;
                }
                SingleInstanceMutexGuard(h)
            }
            Err(_) => {
                shutdown_audio_thread_locals();
                OleUninitialize();
                return;
            }
        }
    };

    let session_window = SessionWindowGuard::create();

    let (mut config, is_first_run) = AppConfig::load_or_create_with_status();
    if is_first_run {
        let os_dark_init = is_windows_dark_theme_enabled();
        let _ = config.theme.sync_system_dark_mode(os_dark_init);
        let input = glass_win_shell::detect_device_preset_input();
        let default_sel = glass_core::FirstRunPresetSelection::from_device(&input);
        let lang = detect_os_lang(&config.general.language);
        let chosen =
            glass_settings_ui::show_first_run_setup(&config.theme, lang, &input, &default_sel)
                .unwrap_or(default_sel);
        let mut mods = glass_core::TopBarModulesConfig::load_or_create();
        glass_core::apply_first_run_preset(&mut config, &mut mods, &chosen, &input);
        config.general.last_seen_whats_new_version = APP_VERSION.to_string();
        let _ = mods.save_atomic();
        let _ = config.save();
    } else if glass_core::should_show_whats_new_popup(
        is_first_run,
        &config.general.last_seen_whats_new_version,
        APP_VERSION,
    ) {
        let os_dark_init = is_windows_dark_theme_enabled();
        let _ = config.theme.sync_system_dark_mode(os_dark_init);
        let lang = detect_os_lang(&config.general.language);
        let jump_tab = glass_settings_ui::show_whats_new_modal(&config.theme, lang);
        config.general.last_seen_whats_new_version = APP_VERSION.to_string();
        let _ = config.save();
        if let Some(tab) = jump_tab {
            push_cmd(ShellCommand::OpenSettingsTab(tab));
        }
    }
    set_log_level(if config.privacy.diagnostic_mode {
        LogLevel::Debug
    } else {
        config.privacy.log_level
    });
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

    // Pre-warm application index (disk cache + background scan) so Launchpad & Spotlight open instantly
    prewarm_installed_apps_async();

    // Launch external zero-CPU watchdog process
    if config.general.enable_watchdog {
        spawn_watchdog_for_current_process();
    }

    if let Some(ver) = post_update_ver {
        if config.notifications.enabled {
            show_hud_toast_themed(&format!("GlassShell updated to v{ver}"), &config.theme);
        }
    }

    let dock = match DockController::create(
        config.clone(),
        Box::new(|act| match act {
            DockAction::OpenLaunchpad => push_cmd(ShellCommand::OpenLaunchpad),
            DockAction::OpenSpotlight => push_cmd(ShellCommand::OpenSpotlight),
            DockAction::OpenSettings => push_cmd(ShellCommand::OpenSettings),
            DockAction::OpenDockSettings => {
                push_cmd(ShellCommand::OpenSettingsTab(SettingsTab::Dock))
            }
            DockAction::OpenWidgetGallery => push_cmd(ShellCommand::OpenWidgetGallery),
            DockAction::ExportBackup => push_cmd(ShellCommand::ExportBackup),
            DockAction::ImportBackup => push_cmd(ShellCommand::ImportBackup),
            DockAction::RestartApp => push_cmd(ShellCommand::RestartApp),
            DockAction::ConfigChanged(cfg) => push_cmd(ShellCommand::ApplyConfig(cfg)),
            DockAction::TopBarRefresh => push_cmd(ShellCommand::RefreshTopBar),
            DockAction::Quit => push_cmd(ShellCommand::Quit),
        }),
    ) {
        Ok(d) => d,
        Err(_) => {
            drop(session_window);
            emergency_restore_shell();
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
    sync_live_powertools_state(&config);
    sync_light_switch_timer(session_hwnd, config.powertools.light_switch);
    if config.powertools.light_switch {
        push_cmd(ShellCommand::CheckLightSwitch);
    }
    MAIN_WAKE_HWND.store(dock.hwnd.0 as isize, Ordering::SeqCst);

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
            TopBarAction::OpenSpotlight => push_cmd(ShellCommand::OpenSpotlight),
            TopBarAction::OpenWidgetGallery => push_cmd(ShellCommand::OpenWidgetGallery),
            TopBarAction::ToggleTheme => push_cmd(ShellCommand::ToggleTheme),
            TopBarAction::ExportBackup => push_cmd(ShellCommand::ExportBackup),
            TopBarAction::ImportBackup => push_cmd(ShellCommand::ImportBackup),
            TopBarAction::RestartApp => push_cmd(ShellCommand::RestartApp),
            TopBarAction::ConfigChanged(cfg) => push_cmd(ShellCommand::ApplyConfig(cfg)),
            TopBarAction::WindowsChanged => push_cmd(ShellCommand::RefreshWindows),
            TopBarAction::Quit => push_cmd(ShellCommand::Quit),
        }),
    )
    .ok();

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
                    }
                }));
            }
        }),
    )
    .ok();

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
    set_notification_banner_callbacks(
        Box::new(|_| open_windows_notification_center()),
        Box::new(|id| {
            push_cmd(ShellCommand::DismissBridgedNotification(id));
            wake_main_loop();
        }),
    );
    {
        let lang = detect_os_lang(&config.general.language);
        let island_active =
            config.topbar.enabled && config.topbar.glass_island_enabled && topbar.is_some();
        let eff_theme = effective_theme_for(&config);
        set_glass_island_top_clearance(
            if config.topbar.enabled && !config.topbar.reserve_work_area {
                config.topbar.height
            } else {
                0.0
            },
        );
        apply_glass_island_config(
            island_active,
            &eff_theme,
            lang.is_rtl(),
            config.topbar.clock_24h,
        );
        set_glass_island_notification_callback(Some(Box::new(|_| {
            open_windows_notification_center()
        })));
        apply_layout_indicator_config(LayoutIndicatorConfig {
            flash_enabled: config.notifications.layout_flash_enabled,
            show_over_fullscreen: config.notifications.layout_always_on_top,
            hide_fullscreen: config.notifications.layout_hide_fullscreen,
            glass_island_enabled: island_active,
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

    // One-shot post-startup GPU & working-set trim once initial shaders, fonts, and icons settle
    // (kills itself immediately on fire -> zero permanent idle timers).
    if let Some(ref sw) = session_window {
        unsafe {
            let _ = SetTimer(sw.hwnd, TIMER_STARTUP_MEM_TRIM_ID, 6_000, None);
        }
    }

    // Non-blocking background update check on startup with polite network retry after boot
    if config.updates.updates_enabled && config.updates.auto_check {
        let upd_cfg = config.updates.clone();
        std::thread::spawn(move || {
            for delay_secs in [4u64, 20, 60] {
                std::thread::sleep(std::time::Duration::from_secs(delay_secs));
                match check_for_updates_sync(&upd_cfg) {
                    UpdateCheckResult::UpdateAvailable(rel) => {
                        set_discovered_update(Some(rel.clone()));
                        if let Ok(mut g) = STARTUP_UPDATE_TOAST.lock() {
                            *g = Some(rel);
                        }
                        wake_main_loop();
                        return;
                    }
                    UpdateCheckResult::OfflineOrError(_) => continue,
                    UpdateCheckResult::UpToDate { .. }
                    | UpdateCheckResult::Skipped(_)
                    | UpdateCheckResult::Disabled => return,
                }
            }
        });
    }

    let mut restart_requested = false;
    let mut pending_staged_update: Option<glass_win_shell::StagedUpdate> = None;

    unsafe {
        let _ = RegisterHotKey(
            session_hwnd,
            HOTKEY_SPOTLIGHT_ID,
            MOD_ALT | MOD_NOREPEAT,
            VK_SPACE.0 as u32,
        );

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

        let mut msg = MSG::default();
        let mut quit_requested = false;
        let mut session_locked = false;
        let mut display_off = false;
        let (mut on_battery, mut battery_saver) = get_battery_status_full()
            .map(|(_, charging, saver)| (!charging, saver))
            .unwrap_or((false, false));
        let mut last_eco_qos: Option<bool> = None;

        loop {
            if let Ok(mut g) = STARTUP_UPDATE_TOAST.try_lock() {
                if let Some(rel) = g.take() {
                    if config.notifications.enabled && config.notifications.update_notifications {
                        let lang = detect_os_lang(&config.general.language);
                        let eff_theme = effective_theme_for(&config);
                        let title =
                            format!("{APP_NAME} v{} — {}", rel.version, lang.t("upd.available"));
                        show_update_toast_themed(
                            &title,
                            lang.t("upd.view_update"),
                            &eff_theme,
                            lang.is_rtl(),
                            Box::new(|| {
                                push_cmd(ShellCommand::OpenSettingsTab(SettingsTab::UpdatesAbout));
                                wake_main_loop();
                            }),
                        );
                    }
                }
            }
            let bg_toasts: Vec<String> = PENDING_BG_TOASTS
                .try_lock()
                .map(|mut g| std::mem::take(&mut *g))
                .unwrap_or_default();
            if !bg_toasts.is_empty() && config.notifications.enabled {
                let eff_theme = effective_theme_for(&config);
                for toast_txt in bg_toasts {
                    show_hud_toast_themed(&toast_txt, &eff_theme);
                }
            }

            while let Some(cmd) = CMD_QUEUE.with(|q| q.borrow_mut().pop_front()) {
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
                        let occ =
                            occlusion_engine.evaluate_now(OcclusionMode::FullscreenOnly, false);
                        if let Some(ref w) = widgets {
                            w.set_occlusion_state(
                                &occ.paused_monitors,
                                &occ.paused_hmonitors,
                                occ.pause_all,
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
                        glass_island_set_fullscreen_hidden(fs);
                        set_layout_indicator_fullscreen_hidden(fs);
                        set_notification_banner_fullscreen_hidden(fs);
                        if FOREGROUND_CHANGED_FLAG.swap(false, Ordering::AcqRel) {
                            schedule_layout_check();
                        }
                        if let Some(desired_dark) =
                            powertools.check_light_switch(config.theme.dark_mode)
                        {
                            let mut next_cfg = config.clone();
                            next_cfg.theme.dark_mode = desired_dark;
                            next_cfg.theme.mode = Some(if desired_dark {
                                glass_core::ThemeMode::Dark
                            } else {
                                glass_core::ThemeMode::Light
                            });
                            let _ = next_cfg.save();
                            let diff = config.diff(&next_cfg);
                            apply_shell_config_diff(
                                &mut config,
                                next_cfg,
                                &diff,
                                &mut powertools,
                                &dock,
                                &topbar,
                                &widgets,
                                &mut notif_bridge,
                                session_hwnd,
                            );
                        }
                    }
                    ShellCommand::CheckWindowBounds => {
                        if session_locked || display_off {
                            continue;
                        }
                        dock.check_window_bounds();
                        if let Some(ref tb) = topbar {
                            tb.refresh_foreground();
                        }
                        let fs = is_foreground_fullscreen();
                        let occ =
                            occlusion_engine.evaluate_now(OcclusionMode::FullscreenOnly, false);
                        if let Some(ref w) = widgets {
                            w.set_occlusion_state(
                                &occ.paused_monitors,
                                &occ.paused_hmonitors,
                                occ.pause_all,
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
                        glass_island_set_fullscreen_hidden(fs);
                        set_layout_indicator_fullscreen_hidden(fs);
                        set_notification_banner_fullscreen_hidden(fs);
                    }
                    ShellCommand::RefreshTopBar => {
                        if let Some(ref tb) = topbar {
                            tb.refresh_foreground();
                        }
                    }
                    ShellCommand::ExternalMinimizeStart(hwnd) => {
                        if config.dock.show_minimized_windows {
                            dock.on_external_minimize_start(hwnd);
                        }
                    }
                    ShellCommand::OpenLaunchpad => {
                        if config.general.launchpad_enabled {
                            let pinned: Vec<String> = config
                                .dock
                                .pinned_apps
                                .iter()
                                .filter(|p| !p.is_separator())
                                .map(|p| p.path.clone())
                                .collect();
                            let lang = detect_os_lang(&config.general.language);
                            let res = show_launchpad_themed(
                                &pinned,
                                &config.general.launchpad_pinned_apps,
                                lang,
                                &config.theme,
                            );
                            if let Some(lp_pins) = res.updated_launchpad_pins {
                                config.general.launchpad_pinned_apps = lp_pins;
                                let _ = config.save();
                            }
                            match res.dock_action {
                                LaunchpadOutcome::PinToDock { name, path } => {
                                    let resolved = glass_win_shell::resolve_dropped_path(&path);
                                    let (pin_name, pin_path, pin_args, pin_icon) =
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
                                            )
                                        } else {
                                            (name, path, String::new(), None)
                                        };
                                    let candidate = PinnedApp {
                                        name: pin_name,
                                        path: pin_path,
                                        args: pin_args,
                                        icon_path: pin_icon,
                                    };
                                    let cand_key =
                                        glass_dock::model::pinned_identity_key(&candidate);
                                    let exists = !cand_key.is_empty()
                                        && config.dock.pinned_apps.iter().any(|p| {
                                            !p.is_separator()
                                                && glass_dock::model::pinned_identity_key(p)
                                                    == cand_key
                                        });
                                    if !exists {
                                        config.dock.pinned_apps.push(candidate);
                                        let _ = config.save();
                                        dock.apply_config(config.clone());
                                    }
                                }
                                LaunchpadOutcome::UnpinFromDock { path } => {
                                    let resolved_key = glass_win_shell::resolve_dropped_path(&path)
                                        .map(|item| {
                                            glass_dock::model::pinned_identity_key(&PinnedApp {
                                                name: item.name,
                                                path: item.path,
                                                args: item.args,
                                                icon_path: item.icon_path,
                                            })
                                        });
                                    let raw_key =
                                        glass_dock::model::pinned_identity_key(&PinnedApp {
                                            name: String::new(),
                                            path: path.clone(),
                                            args: String::new(),
                                            icon_path: None,
                                        });
                                    config.dock.pinned_apps.retain(|p| {
                                        if p.is_separator() {
                                            return true;
                                        }
                                        let pk = glass_dock::model::pinned_identity_key(p);
                                        let matches_raw = !raw_key.is_empty() && pk == raw_key;
                                        let matches_resolved = resolved_key
                                            .as_deref()
                                            .map(|rk| !rk.is_empty() && pk == rk)
                                            .unwrap_or(false);
                                        !p.path.eq_ignore_ascii_case(&path)
                                            && !matches_raw
                                            && !matches_resolved
                                    });
                                    let _ = config.save();
                                    dock.apply_config(config.clone());
                                }
                                LaunchpadOutcome::None => {}
                            }
                        }
                    }
                    ShellCommand::OpenSpotlight => {
                        if config.general.spotlight_enabled {
                            let lang = detect_os_lang(&config.general.language);
                            match show_spotlight_themed(&config.theme, lang) {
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
                                let island_active = config.topbar.enabled
                                    && config.topbar.glass_island_enabled
                                    && topbar.is_some();
                                let suppress =
                                    config.notifications.show_windows_banners || island_active;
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
                            let fs = is_foreground_fullscreen();
                            if !fs
                                && config.notifications.enabled
                                && config.notifications.show_windows_banners
                            {
                                let lang = detect_os_lang(&config.general.language);
                                let eff_theme = effective_theme_for(&config);
                                let island_active = config.topbar.enabled
                                    && config.topbar.glass_island_enabled
                                    && topbar.is_some();
                                for n in arrived {
                                    if island_active {
                                        glass_island_show_notification(
                                            n.id,
                                            &n.app_name,
                                            &n.title,
                                            &n.body,
                                            &eff_theme,
                                            lang.is_rtl(),
                                        );
                                    } else {
                                        show_notification_banner(
                                            n.id,
                                            &n.app_name,
                                            &n.title,
                                            &n.body,
                                            config.notifications.banner_position,
                                            &eff_theme,
                                            lang.is_rtl(),
                                        );
                                    }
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
                    ShellCommand::ShowTimerToast(msg) => {
                        if config.notifications.enabled {
                            let eff_theme = effective_theme_for(&config);
                            let island_active = config.topbar.enabled
                                && config.topbar.glass_island_enabled
                                && topbar.is_some();
                            if island_active {
                                let lang = detect_os_lang(&config.general.language);
                                glass_island_show_toast(&msg, &eff_theme, lang.is_rtl());
                            } else {
                                show_hud_toast_themed(&msg, &eff_theme);
                            }
                        }
                    }
                    ShellCommand::PowerToolHotkey(hk_id) => {
                        let _ = powertools.handle_hotkey_themed(
                            hk_id,
                            &config.theme,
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
                        if let Some(desired_dark) =
                            powertools.check_light_switch(config.theme.dark_mode)
                        {
                            let mut next_cfg = config.clone();
                            next_cfg.theme.dark_mode = desired_dark;
                            next_cfg.theme.mode = Some(if desired_dark {
                                glass_core::ThemeMode::Dark
                            } else {
                                glass_core::ThemeMode::Light
                            });
                            let _ = next_cfg.save();
                            let diff = config.diff(&next_cfg);
                            apply_shell_config_diff(
                                &mut config,
                                next_cfg,
                                &diff,
                                &mut powertools,
                                &dock,
                                &topbar,
                                &widgets,
                                &mut notif_bridge,
                                session_hwnd,
                            );
                        }
                    }
                    ShellCommand::OpenAbout => {
                        let lang = detect_os_lang(&config.general.language);
                        show_about_window_themed(&config.theme, lang);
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
                                    &widgets,
                                    &mut notif_bridge,
                                    session_hwnd,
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
                                    &widgets,
                                    &mut notif_bridge,
                                    session_hwnd,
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
                                    &widgets,
                                    &mut notif_bridge,
                                    session_hwnd,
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
                                    &widgets,
                                    &mut notif_bridge,
                                    session_hwnd,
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
                                    &widgets,
                                    &mut notif_bridge,
                                    session_hwnd,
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
                                            show_hud_toast_themed(
                                                lang.t("spaces.template_saved"),
                                                &eff_theme,
                                            );
                                        }
                                    }
                                    SpacesEditorOutcome::SaveAsNew { name, zones } => {
                                        if store.try_add_template(name, zones).is_some() {
                                            let _ = store.save_atomic();
                                            show_hud_toast_themed(
                                                lang.t("spaces.template_saved"),
                                                &eff_theme,
                                            );
                                        } else {
                                            show_hud_toast_themed(
                                                lang.t("spaces.templates_limit"),
                                                &eff_theme,
                                            );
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
                    ShellCommand::ReportBug => {
                        let storage_mode = paths::current_paths().mode_label().to_string();
                        std::thread::spawn(move || {
                            let specs = get_system_specs();
                            let os_summary = format!("{} {}", specs.os_name, specs.os_build);
                            let url = build_bug_report_url(os_summary.trim(), &storage_mode);
                            open_url_in_browser(&url);
                        });
                    }
                    ShellCommand::RequestFeature => {
                        open_url_in_browser(GITHUB_FEATURE_REQUEST_URL);
                    }
                    ShellCommand::ToggleTheme => {
                        let next_dark = !config.theme.dark_mode;
                        let mut next_cfg = config.clone();
                        next_cfg.theme.dark_mode = next_dark;
                        next_cfg.theme.mode = Some(if next_dark {
                            glass_core::ThemeMode::Dark
                        } else {
                            glass_core::ThemeMode::Light
                        });
                        let _ = next_cfg.save();
                        let diff = config.diff(&next_cfg);
                        apply_shell_config_diff(
                            &mut config,
                            next_cfg,
                            &diff,
                            &mut powertools,
                            &dock,
                            &topbar,
                            &widgets,
                            &mut notif_bridge,
                            session_hwnd,
                        );
                    }
                    ShellCommand::ExportBackup => {
                        let default_name = format!("GlassShell-v{APP_VERSION}-backup.zip");
                        if let Some(dest) = pick_export_zip_path(dock.hwnd, &default_name) {
                            let cfg_clone = config.clone();
                            std::thread::spawn(move || {
                                match create_backup_zip(&cfg_clone, &dest, "manual-export") {
                                    Ok(()) => queue_bg_toast("Backup ZIP exported".into()),
                                    Err(e) => log_msg(LogLevel::Error, "backup", &e),
                                }
                            });
                        }
                    }
                    ShellCommand::ImportBackup => {
                        if let Some(src) = pick_import_backup_path(dock.hwnd) {
                            if let Ok((loaded, _)) =
                                restore_backup(&config, &src, BackupCategory::All)
                            {
                                let diff = config.diff(&loaded);
                                apply_shell_config_diff(
                                    &mut config,
                                    loaded,
                                    &diff,
                                    &mut powertools,
                                    &dock,
                                    &topbar,
                                    &widgets,
                                    &mut notif_bridge,
                                    session_hwnd,
                                );
                            }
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
                            &widgets,
                            &mut notif_bridge,
                            session_hwnd,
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
                            &widgets,
                            &mut notif_bridge,
                            session_hwnd,
                        );
                    }
                    ShellCommand::SyncSystemSettings => {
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
                            let island_active = config.topbar.enabled
                                && config.topbar.glass_island_enabled
                                && topbar.is_some();
                            if a11y_changed {
                                dock.apply_config(config.clone());
                                if let Some(ref tb) = topbar {
                                    tb.apply_config(config.clone());
                                }
                            }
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
                            apply_layout_indicator_config(LayoutIndicatorConfig {
                                flash_enabled: config.notifications.layout_flash_enabled,
                                show_over_fullscreen: config.notifications.layout_always_on_top,
                                hide_fullscreen: config.notifications.layout_hide_fullscreen,
                                glass_island_enabled: island_active,
                                banner_position: config.notifications.banner_position,
                                theme: eff_theme,
                                rtl: lang.is_rtl(),
                            });
                            if let Some(ref w) = widgets {
                                w.apply_config(config.clone());
                            }
                        }
                    }
                    ShellCommand::SessionLockChanged(locked) => {
                        let was_paused = session_locked || display_off;
                        session_locked = locked;
                        let now_paused = session_locked || display_off;
                        if was_paused && !now_paused {
                            push_cmd(ShellCommand::RefreshWindows);
                            push_cmd(ShellCommand::SyncSystemSettings);
                        }
                    }
                    ShellCommand::DisplayStateChanged(state) => {
                        let was_paused = session_locked || display_off;
                        display_off = state == DisplayPowerState::Off;
                        let now_paused = session_locked || display_off;
                        if was_paused && !now_paused {
                            push_cmd(ShellCommand::RefreshWindows);
                            push_cmd(ShellCommand::SyncSystemSettings);
                        }
                    }
                    ShellCommand::PowerSourceChanged(src) => {
                        on_battery = src == PowerSourceState::Battery;
                    }
                    ShellCommand::EnergySaverChanged(saver) => {
                        battery_saver = saver;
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

            let power_paused = session_locked || display_off;
            let topbar_anim =
                !power_paused && topbar.as_ref().map(|tb| tb.is_animating()).unwrap_or(false);
            let dock_anim = !power_paused && dock.is_animating();
            let is_anim = dock_anim || topbar_anim;
            let want_eco = should_enable_eco_qos(
                session_locked,
                display_off,
                on_battery,
                battery_saver,
                is_anim,
            );
            if last_eco_qos != Some(want_eco) {
                let _ = set_process_eco_qos(want_eco);
                last_eco_qos = Some(want_eco);
            }
            if is_anim {
                while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        quit_requested = true;
                        break;
                    }
                    if msg.message == WM_SETTINGCHANGE || msg.message == WM_SYSCOLORCHANGE {
                        push_cmd(ShellCommand::SyncSystemSettings);
                    } else if msg.message == WM_HOTKEY {
                        let hk_id = msg.wParam.0 as i32;
                        if hk_id == HOTKEY_SPOTLIGHT_ID {
                            push_cmd(ShellCommand::OpenSpotlight);
                            continue;
                        }
                        if powertools.handle_hotkey_themed(
                            hk_id,
                            &config.theme,
                            detect_os_lang(&config.general.language),
                        ) {
                            continue;
                        }
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                if quit_requested {
                    break;
                }
                if dock.is_animating() {
                    dock.step_frame();
                }
                if let Some(ref tb) = topbar {
                    if tb.is_animating() {
                        tb.step_frame();
                    }
                }
                let still_anim = !power_paused
                    && (dock.is_animating()
                        || topbar.as_ref().map(|tb| tb.is_animating()).unwrap_or(false));
                if still_anim {
                    glass_gfx::wait_for_vblank_or_fallback();
                }
            } else {
                let ret = GetMessageW(&mut msg, HWND::default(), 0, 0);
                if ret.0 <= 0 {
                    break;
                }
                if msg.message == WM_SETTINGCHANGE || msg.message == WM_SYSCOLORCHANGE {
                    push_cmd(ShellCommand::SyncSystemSettings);
                } else if msg.message == WM_HOTKEY {
                    let hk_id = msg.wParam.0 as i32;
                    if hk_id == HOTKEY_SPOTLIGHT_ID {
                        push_cmd(ShellCommand::OpenSpotlight);
                        continue;
                    }
                    if powertools.handle_hotkey_themed(
                        hk_id,
                        &config.theme,
                        detect_os_lang(&config.general.language),
                    ) {
                        continue;
                    }
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        let _ = UnregisterHotKey(session_hwnd, HOTKEY_SPOTLIGHT_ID);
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
    }

    MAIN_WAKE_HWND.store(0, Ordering::SeqCst);
    drop(notif_bridge);
    drop(powertools);
    drop(widgets);
    drop(topbar);
    drop(dock);
    drop(session_window);
    restore_all_hidden_tray_windows();
    force_restore_taskbar();
    restore_all_monitor_work_areas();
    cleanup_recovery_state_for_current_process();

    unsafe {
        shutdown_ui_caches_and_gfx();
        shutdown_audio_thread_locals();
        OleUninitialize();
    }

    // Release single-instance mutex ONLY after complete UI/GPU/COM/taskbar/WorkArea teardown.
    drop(single_instance_guard);

    if let Some(staged) = pending_staged_update {
        if let Err(e) = launch_staged_updater(&staged) {
            log_msg(
                LogLevel::Error,
                "updater",
                &format!("Failed to launch updater: {e}"),
            );
        }
        return;
    }

    if restart_requested {
        if let Ok(exe) = std::env::current_exe() {
            let cur_pid = unsafe { GetCurrentProcessId() }.to_string();
            let _ = std::process::Command::new(exe)
                .args(["--wait-pid", &cur_pid])
                .spawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glass_core::ThemeMode;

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
}
