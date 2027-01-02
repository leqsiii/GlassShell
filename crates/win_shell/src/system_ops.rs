mod audio;
mod cleanup;
mod display;
mod file_dialogs;
mod hardware;
mod keys;
mod local_date;
mod night_light;
mod power_plans;
mod quick_toggles;
mod registration;

use crate::appbar::restore_all_monitor_work_areas;
use crate::com_guard::ComApartmentGuard;
use crate::taskbar::force_restore_taskbar;
#[cfg(test)]
use audio::volume_after_key;
pub use audio::{
    cached_mic_muted, get_master_mic_volume, get_master_volume, press_volume_key,
    set_master_mic_mute, set_master_mic_volume, set_master_volume, shutdown_audio_thread_locals,
    toggle_master_mic_mute, toggle_master_mic_mute_returning, toggle_master_mute, VolumeKey,
};
#[cfg(test)]
use cleanup::remove_dir_best_effort;
#[cfg(test)]
use cleanup::{
    build_self_delete_command, is_reparse_directory_attrs, perform_safe_cleanup_internal,
    remove_dir_best_effort_inner, MAX_CLEANUP_WALK_DEPTH,
};
pub use cleanup::{
    perform_safe_cleanup, perform_safe_cleanup_with_paths, CleanupOptions, CleanupReport,
};
pub use display::{
    get_current_display_info, get_display_topology, get_primary_hdr_state, set_display_topology,
    set_primary_hdr_enabled, DisplayModeInfo, DisplayTopology,
};
pub use file_dialogs::{
    pick_executable_path, pick_export_config_path, pick_export_zip_path, pick_image_path,
    pick_import_backup_path, pick_import_config_path,
};
use glass_core::AppConfig;
pub use hardware::{
    detect_device_preset_input, detect_hardware_capabilities, get_system_high_contrast_colors,
    get_system_specs, get_windows_build_number, has_app_registry_key, is_os_reduced_motion_enabled,
    is_windows_dark_theme_enabled, is_windows_transparency_enabled,
    parse_smbios_memory_speed_and_type, set_windows_dark_theme_enabled, windows_text_scale,
    HardwareProfile, SystemHighContrastColors, SystemSpecs, MIN_SUPPORTED_WINDOWS_BUILD,
};
pub(crate) use hardware::{read_reg_dword, read_reg_string};
pub use keys::{focus_and_send_shortcut, send_ctrl_shift_vk, send_ctrl_vk};
use keys::{focus_target_root, open_input_panel, send_key_chord, send_single_vk, send_win_ctrl_vk};
pub use local_date::{
    localized_month_name, localized_short_weekdays, localized_weekday_date, region_first_weekday,
    region_uses_24h, LocalDateTime,
};
#[cfg(test)]
use night_light::identity_gamma_ramp;
pub use night_light::{
    apply_live_night_light_warmth, compose_gamma_ramp, get_night_light_strength,
    is_night_light_enabled, is_night_light_supported, kelvin_to_rgb_gain,
    night_light_kelvin_to_strength, night_light_strength_to_kelvin, parse_night_light_enabled,
    parse_night_light_kelvin_blob, patch_night_light_kelvin_blob, restore_all_display_gamma_ramps,
    set_night_light_blob, set_night_light_enabled, set_night_light_strength,
    set_night_light_strength_live, toggle_night_light, toggle_night_light_blob,
    NIGHT_LIGHT_DEFAULT_KELVIN, NIGHT_LIGHT_MAX_KELVIN, NIGHT_LIGHT_MIN_KELVIN,
};
pub(crate) use night_light::{write_display_gamma_ramps, GAMMA_RAMP_LEN};
pub use power_plans::{
    apply_battery_recommendation, evaluate_battery_recommendations, format_guid_lower,
    generate_and_open_battery_report, get_active_power_mode, get_battery_details,
    get_battery_hardware_info, get_battery_hardware_info_blocking, get_battery_health_percent,
    get_battery_health_percent_blocking, get_battery_info, get_battery_status_full,
    is_awake_enabled, is_battery_present, is_energy_saver_effective, list_power_plans,
    open_battery_saver_settings, open_battery_settings, open_control_panel_power_options,
    parse_acdc_power_source_broadcast, parse_display_state_broadcast, parse_energy_saver_broadcast,
    parse_guid_str, parse_monitor_brightness_broadcast, parse_powercfg_dc_hex, parse_powercfg_list,
    parse_wts_session_change, set_active_power_plan, set_awake_enabled,
    set_battery_saver_threshold, set_power_mode, set_process_eco_qos,
    set_screen_timeout_dc_minutes, set_sleep_timeout_dc_minutes, should_enable_eco_qos,
    toggle_energy_saver, toggle_energy_saver_detailed, BatteryDetails, BatteryHardwareInfo,
    BatteryRecommendation, DisplayPowerState, EnergySaverToggleOutcome, PowerMode, PowerPlanEntry,
    PowerSettingNotifyGuard, PowerSourceState, SessionLockEvent, SessionNotifyGuard,
    GUID_POWER_SAVING_STATUS, GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS,
};
#[cfg(test)]
use power_plans::{GUID_SCHEME_BALANCED, SCHEME_BALANCED};
pub use quick_toggles::{
    color_filters_switchable, is_airplane_mode_enabled, is_color_filters_enabled,
    is_focus_dnd_active, is_high_contrast_enabled, is_live_captions_running, is_magnifier_running,
    is_narrator_running, is_osk_running, launch_magnifier, open_accessibility_settings,
    open_airplane_mode_settings, open_camera_app, open_camera_settings, open_captions_settings,
    open_color_filters_settings, open_high_contrast_settings, open_hotspot_settings,
    open_location_privacy_settings, open_narrator_settings, toggle_color_filters,
    toggle_high_contrast, toggle_live_captions, toggle_magnifier, toggle_narrator, toggle_osk,
};
use registration::read_run_autostart_value;
#[cfg(test)]
use registration::{autostart_command_line, desktop_menu_exe};
pub use registration::{
    clean_uninstall, desktop_context_menu_other_copy, diagnose_autostart_status,
    format_desktop_context_menu_command, format_desktop_context_menu_icon, is_autostart_enabled,
    is_desktop_context_menu_enabled, is_desktop_context_menu_ours, is_owned_autostart_value,
    is_startup_approved_enabled, parse_autostart_exe_path, paths_match_exe,
    remove_all_registry_entries, repair_dead_startup_entries, set_autostart,
    set_desktop_context_menu_enabled, AutostartStatus,
};
use std::cell::RefCell;
use std::ffi::OsStr;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{s, w, GUID, PCWSTR};
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, DisplayConfigSetDeviceInfo, GetDisplayConfigBufferSizes,
    QueryDisplayConfig, DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
    DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_MODE_INFO,
    DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE, DISPLAYCONFIG_TOPOLOGY_CLONE,
    DISPLAYCONFIG_TOPOLOGY_EXTEND, DISPLAYCONFIG_TOPOLOGY_EXTERNAL, DISPLAYCONFIG_TOPOLOGY_ID,
    DISPLAYCONFIG_TOPOLOGY_INTERNAL, QDC_DATABASE_CURRENT, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{
    FreeLibrary, GlobalFree, LocalFree, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS,
    HANDLE, HLOCAL, HWND, LPARAM, NTSTATUS, POINT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplaySettingsW, GetSysColor, MonitorFromPoint, COLOR_BTNFACE, COLOR_BTNTEXT,
    COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_HOTLIGHT, COLOR_WINDOW,
    COLOR_WINDOWTEXT, DEVMODEW, ENUM_CURRENT_SETTINGS, MONITOR_DEFAULTTOPRIMARY, SYS_COLOR_INDEX,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, IMMDevice, IMMDeviceEnumerator,
    MMDeviceEnumerator, PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Power::{
    CallNtPowerInformation, GetSystemPowerStatus, IsPwrHibernateAllowed, PowerEnumerate,
    PowerGetActiveScheme, PowerReadACValueIndex, PowerReadDCValueIndex, PowerReadFriendlyName,
    PowerSetActiveScheme, PowerWriteACValueIndex, PowerWriteDCValueIndex,
    RegisterPowerSettingNotification, SetSuspendState, SetThreadExecutionState, SystemBatteryState,
    UnregisterPowerSettingNotification, ACCESS_SCHEME, ES_CONTINUOUS, ES_DISPLAY_REQUIRED,
    ES_SYSTEM_REQUIRED, HPOWERNOTIFY, SYSTEM_BATTERY_STATE, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegDeleteTreeW, RegDeleteValueW, RegFlushKey,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    KEY_READ, KEY_WRITE, REG_BINARY, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::System::Shutdown::{
    ExitWindowsEx, LockWorkStation, EWX_LOGOFF, SHUTDOWN_REASON,
};
use windows::Win32::System::SystemInformation::{
    ComputerNameDnsHostname, GetComputerNameExW, GetLocalTime, GetPhysicallyInstalledSystemMemory,
    GetSystemDirectoryW, GetSystemFirmwareTable, GetWindowsDirectoryW, GlobalMemoryStatusEx,
    FIRMWARE_TABLE_PROVIDER, MEMORYSTATUSEX,
};
use windows::Win32::System::SystemServices::{GUID_ACDC_POWER_SOURCE, GUID_CONSOLE_DISPLAY_STATE};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcess, GetCurrentThreadId, ProcessPowerThrottling,
    SetProcessInformation, CREATE_NO_WINDOW, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
    PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW, HIGHCONTRASTW_FLAGS};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyboardLayout, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD,
    KEYBDINPUT, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_A, VK_CONTROL, VK_ESCAPE,
    VK_LBUTTON, VK_LEFT, VK_LWIN, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
    VK_MENU, VK_N, VK_OEM_PERIOD, VK_P, VK_RBUTTON, VK_RETURN, VK_RIGHT, VK_RWIN, VK_S, VK_SHIFT,
    VK_SPACE,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Recent, SHEmptyRecycleBinW, SHGetKnownFolderPath, ShellExecuteW, KF_FLAG_DEFAULT,
    SHERB_NOCONFIRMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, FindWindowW, GetAncestor, GetForegroundWindow, GetTopWindow, GetWindow,
    GetWindowLongPtrW, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, PostMessageW, SendNotifyMessageW, SetWindowPos, SystemParametersInfoW,
    GA_ROOT, GWL_EXSTYLE, GW_HWNDNEXT, HWND_BROADCAST, HWND_NOTOPMOST, HWND_TOPMOST,
    SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST,
    SPI_SETHIGHCONTRAST, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNORMAL,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WM_CLOSE, WM_SETTINGCHANGE, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

const RUN_SUBKEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const STARTUP_APPROVED_RUN_SUBKEY: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
const RUN_VALUE_NAME: PCWSTR = w!("GlassShell");
const APP_REG_SUBKEY: PCWSTR = w!(r"Software\GlassShell");
const DESKTOP_CTX_SUBKEY: PCWSTR =
    w!(r"Software\Classes\DesktopBackground\Shell\GlassShellSettings");
const DESKTOP_CTX_CMD_SUBKEY: PCWSTR =
    w!(r"Software\Classes\DesktopBackground\Shell\GlassShellSettings\command");

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn resolve_windows_dir() -> PathBuf {
    unsafe {
        let mut buf = [0u16; 260];
        let len = GetWindowsDirectoryW(Some(&mut buf)) as usize;
        if len > 0 && len < buf.len() {
            return PathBuf::from(String::from_utf16_lossy(&buf[..len]));
        }
    }
    let root = std::env::var("SystemRoot")
        .or_else(|_| std::env::var("WINDIR"))
        .unwrap_or_else(|_| r"C:\Windows".to_string());
    PathBuf::from(root)
}

fn resolve_system32_dir() -> PathBuf {
    unsafe {
        let mut buf = [0u16; 260];
        let len = GetSystemDirectoryW(Some(&mut buf)) as usize;
        if len > 0 && len < buf.len() {
            return PathBuf::from(String::from_utf16_lossy(&buf[..len]));
        }
    }
    resolve_windows_dir().join("System32")
}

/// Resolves an OS binary strictly inside the dynamic Windows System32 directory to prevent CWD binary-planting hijacks.
pub fn sys32_exe(file_name: &str) -> String {
    resolve_system32_dir()
        .join(file_name)
        .to_string_lossy()
        .to_string()
}

/// Resolves an OS binary inside the dynamic `%SystemRoot%` Windows directory (e.g. `explorer.exe`).
pub fn win_root_exe(file_name: &str) -> String {
    resolve_windows_dir()
        .join(file_name)
        .to_string_lossy()
        .to_string()
}

/// Resolves Windows PowerShell 5.1 strictly inside the dynamic System32 directory.
pub fn pwsh_51_exe() -> String {
    resolve_system32_dir()
        .join(r"WindowsPowerShell\v1.0\powershell.exe")
        .to_string_lossy()
        .to_string()
}

pub(crate) fn shell_exec(verb: &str, file: &str, params: &str) {
    let v = to_wide(verb);
    let f = to_wide(file);
    let p = to_wide(params);
    unsafe {
        ShellExecuteW(
            HWND::default(),
            PCWSTR(v.as_ptr()),
            PCWSTR(f.as_ptr()),
            if params.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(p.as_ptr())
            },
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Starts emptying the Recycle Bin on its own STA thread, so the shell keeps running. Windows asks
/// first, unless the user has `confirmed` it in a dialog of the shell. Returns `false` if one is already open or the thread failed.
pub fn empty_recycle_bin(confirmed: bool) -> bool {
    let flags = if confirmed { SHERB_NOCONFIRMATION } else { 0 };
    static IN_FLIGHT: AtomicBool = AtomicBool::new(false);
    spawn_single_flight(&IN_FLIGHT, "glass-recycle-bin", move || {
        let _com = ComApartmentGuard::ensure_sta();
        // SAFETY: no owner window, null root path means all drives.
        let result = unsafe { SHEmptyRecycleBinW(HWND::default(), PCWSTR::null(), flags) };
        if let Err(e) = result {
            // Also returned for "already empty" and for a cancelled dialog.
            glass_core::logging::log_msg(
                glass_core::config::LogLevel::Warn,
                "recycle-bin",
                &format!("SHEmptyRecycleBinW: {e}"),
            );
        }
    })
}

/// Runs `job` on a new thread unless the previous one guarded by `flag` is still running.
fn spawn_single_flight(
    flag: &'static AtomicBool,
    name: &str,
    job: impl FnOnce() + Send + 'static,
) -> bool {
    struct Release(&'static AtomicBool);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.store(false, std::sync::atomic::Ordering::Release);
        }
    }
    if flag.swap(true, std::sync::atomic::Ordering::AcqRel) {
        return false;
    }
    let release = Release(flag);
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let _release = release;
            job();
        })
        .is_ok()
}

/// Complete Windows Power User (Win+X) and System Control actions matching the macOS-style Start Menu popover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinXAction {
    ProgramsAndFeatures,
    MobilityCenter,
    PowerOptions,
    EventViewer,
    System,
    DeviceManager,
    NetworkConnections,
    DiskManagement,
    ComputerManagement,
    PowerShell,
    PowerShellAdmin,
    TaskManager,
    ControlPanel,
    FileExplorer,
    Search,
    RunDialog,
    ShowDesktop,
    LockScreen,
    Sleep,
    Restart,
    Shutdown,
    WindowsSettings,
    WifiSettings,
    BluetoothSettings,
    SoundSettings,
    DisplaySettings,
}

/// Locates Windows Terminal (`wt.exe`) if installed for the current user without hardcoding paths.
pub fn find_windows_terminal_exe() -> Option<String> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")?;
    let wt_path = PathBuf::from(local_app_data)
        .join("Microsoft")
        .join("WindowsApps")
        .join("wt.exe");
    if wt_path.is_file() {
        return Some(wt_path.to_string_lossy().into_owned());
    }
    None
}

/// Returns whether a window currently carries `WS_EX_TOPMOST`.
pub fn is_window_topmost(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        (ex & WS_EX_TOPMOST.0) != 0
    }
}

/// Toggles `WS_EX_TOPMOST` on an external window using `SWP_ASYNCWINDOWPOS`.
/// Returns `Some(new_is_topmost)` if applied, or `None` if skipped (null/self HWND or failure).
pub fn toggle_window_topmost(hwnd_raw: isize) -> Option<bool> {
    if hwnd_raw == 0 {
        return None;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == std::process::id() {
            return None;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let was_top = (ex & WS_EX_TOPMOST.0) != 0;
        let target = if was_top {
            HWND_NOTOPMOST
        } else {
            HWND_TOPMOST
        };
        SetWindowPos(
            hwnd,
            target,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        )
        .ok()?;
        Some(!was_top)
    }
}

impl WinXAction {
    pub fn execute(self) {
        match self {
            Self::ProgramsAndFeatures => {
                shell_exec("open", &sys32_exe("control.exe"), "appwiz.cpl")
            }
            Self::MobilityCenter => shell_exec("open", &sys32_exe("mblctr.exe"), ""),
            Self::PowerOptions => shell_exec("open", &sys32_exe("control.exe"), "powercfg.cpl"),
            Self::EventViewer => shell_exec("open", &sys32_exe("mmc.exe"), "eventvwr.msc"),
            Self::System => shell_exec("open", "ms-settings:about", ""),
            Self::DeviceManager => shell_exec("open", &sys32_exe("mmc.exe"), "devmgmt.msc"),
            Self::NetworkConnections => shell_exec("open", &sys32_exe("control.exe"), "ncpa.cpl"),
            Self::DiskManagement => shell_exec("open", &sys32_exe("mmc.exe"), "diskmgmt.msc"),
            Self::ComputerManagement => shell_exec("open", &sys32_exe("mmc.exe"), "compmgmt.msc"),
            Self::PowerShell => {
                let term = find_windows_terminal_exe().unwrap_or_else(pwsh_51_exe);
                shell_exec("open", &term, "")
            }
            Self::PowerShellAdmin => {
                let term = find_windows_terminal_exe().unwrap_or_else(pwsh_51_exe);
                shell_exec("runas", &term, "")
            }
            Self::TaskManager => shell_exec("open", &sys32_exe("taskmgr.exe"), ""),
            Self::ControlPanel => shell_exec("open", &sys32_exe("control.exe"), ""),
            Self::FileExplorer => shell_exec("open", &win_root_exe("explorer.exe"), ""),
            Self::Search => {
                send_key_chord(VK_LWIN, VK_S);
            }
            Self::RunDialog => shell_exec(
                "open",
                &win_root_exe("explorer.exe"),
                "Shell:::{2559a1f3-21d7-11d4-bdaf-00c04f60b9f0}",
            ),
            Self::ShowDesktop => {
                let _ = crate::windows_tracker::force_toggle_show_desktop();
            }
            Self::LockScreen => unsafe {
                let _ = LockWorkStation();
            },
            Self::Sleep => {
                let _ = execute_sleep();
            }
            Self::Restart => shell_exec("open", &sys32_exe("shutdown.exe"), "/r /t 0"),
            Self::Shutdown => shell_exec("open", &sys32_exe("shutdown.exe"), "/s /t 0"),
            Self::WindowsSettings => shell_exec("open", "ms-settings:", ""),
            Self::WifiSettings => shell_exec("open", "ms-settings:network-wifi", ""),
            Self::BluetoothSettings => shell_exec("open", "ms-settings:bluetooth", ""),
            Self::SoundSettings => shell_exec("open", "ms-settings:sound", ""),
            Self::DisplaySettings => shell_exec("open", "ms-settings:display", ""),
        }
    }
}

pub fn media_play_pause() {
    send_single_vk(VK_MEDIA_PLAY_PAUSE);
}
pub fn media_next() {
    send_single_vk(VK_MEDIA_NEXT_TRACK);
}
pub fn media_prev() {
    send_single_vk(VK_MEDIA_PREV_TRACK);
}

/// Switches the active Windows keyboard layout via `Win + Space`.
pub fn switch_keyboard_layout() {
    send_key_chord(VK_LWIN, VK_SPACE);
}

/// Opens the Windows emoji panel (`Win+.`) for the window the user was working in.
pub fn open_emoji_picker() {
    open_input_panel(VK_OEM_PERIOD);
}

pub fn open_osk() {
    shell_exec("open", &sys32_exe("osk.exe"), "");
}

pub fn open_projection() {
    send_key_chord(VK_LWIN, VK_P);
}

/// Opens a folder under `%USERPROFILE%` (such as `"Downloads"`, `"Desktop"`, `"Documents"`,
/// or `"Pictures"`) in File Explorer, falling back to This PC if the subfolder does not exist.
pub fn open_user_folder(subfolder: &str) {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let trimmed = subfolder.trim();
        let target = if trimmed.is_empty() {
            PathBuf::from(profile)
        } else {
            PathBuf::from(profile).join(trimmed)
        };
        if target.exists() {
            let path_str = target.to_string_lossy().to_string();
            shell_exec("open", &win_root_exe("explorer.exe"), &path_str);
            return;
        }
    }
    WinXAction::FileExplorer.execute();
}

/// Opens the built-in Windows Snipping Tool screenshot overlay via `Win+Shift+S`.
pub fn open_snipping_tool() {
    let mut seq: Vec<INPUT> = Vec::with_capacity(6);
    let push_key = |v: &mut Vec<INPUT>, key: VIRTUAL_KEY, up: bool| {
        let scan = unsafe { MapVirtualKeyW(key.0 as u32, MAPVK_VK_TO_VSC) as u16 };
        v.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    wScan: scan,
                    dwFlags: if up {
                        KEYEVENTF_KEYUP
                    } else {
                        Default::default()
                    },
                    ..Default::default()
                },
            },
        });
    };
    push_key(&mut seq, VK_LWIN, false);
    push_key(&mut seq, VK_SHIFT, false);
    push_key(&mut seq, VK_S, false);
    push_key(&mut seq, VK_S, true);
    push_key(&mut seq, VK_SHIFT, true);
    push_key(&mut seq, VK_LWIN, true);
    unsafe {
        let _ = SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Opens Windows Clipboard History via `Win+V`.
pub fn open_clipboard_history() {
    open_input_panel(VIRTUAL_KEY(b'V' as u16));
}

/// Focuses `target_hwnd` and snaps it to the left half of the screen via `Win+Left`.
pub fn snap_window_left(target_hwnd: isize) {
    focus_target_root(target_hwnd);
    send_key_chord(VK_LWIN, VK_LEFT);
}

/// Focuses `target_hwnd` and snaps it to the right half of the screen via `Win+Right`.
pub fn snap_window_right(target_hwnd: isize) {
    focus_target_root(target_hwnd);
    send_key_chord(VK_LWIN, VK_RIGHT);
}

pub fn open_night_light() {
    shell_exec("open", "ms-settings:nightlight", "");
}

pub fn open_hdr_settings() {
    shell_exec("open", "ms-settings:display-advancedgraphics", "");
}

pub fn open_focus_assist() {
    // Windows 11 keeps "Do not disturb" on the Notifications page; `quiethours` opens Focus there.
    let page = if get_windows_build_number() >= 22_000 {
        "ms-settings:notifications"
    } else {
        "ms-settings:quiethours"
    };
    shell_exec("open", page, "");
}

pub fn open_keyboard_settings() {
    shell_exec("open", "ms-settings:typing", "");
}

pub fn open_file_location(path: &str) {
    if path.starts_with("shell:") {
        shell_exec("open", &win_root_exe("explorer.exe"), "shell:AppsFolder");
    } else {
        let arg = format!("/select,\"{path}\"");
        shell_exec("open", &win_root_exe("explorer.exe"), &arg);
    }
}

pub fn launch_app_as_admin(path: &str) {
    if path.starts_with("shell:") {
        shell_exec("open", &win_root_exe("explorer.exe"), path);
    } else {
        shell_exec("runas", path, "");
    }
}

// --- Autostart Registry Management ---

// --- Hardware / OS Capability Detection, Explorer Helpers & Safe Granular Cleanup ---

pub fn open_folder_in_explorer(path: &Path) {
    let target = if path.is_file() {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    let s = target
        .to_string_lossy()
        .replace('"', "")
        .trim_end_matches('\\')
        .to_string();
    let arg = if s.ends_with(':') {
        format!("\"{s}\\\"")
    } else {
        format!("\"{s}\"")
    };
    shell_exec("open", &win_root_exe("explorer.exe"), &arg);
}

/// Opens Windows Explorer with `path` selected (or its parent folder if `path` does not exist yet).
pub fn reveal_file_in_explorer(path: &Path) {
    if path.exists() {
        let s = path
            .to_string_lossy()
            .replace('"', "")
            .trim_end_matches('\\')
            .to_string();
        let arg = format!("/select,\"{s}\"");
        shell_exec("open", &win_root_exe("explorer.exe"), &arg);
    } else {
        open_folder_in_explorer(path.parent().unwrap_or(path));
    }
}

pub fn open_url_in_browser(url: &str) {
    if url.starts_with("https://") {
        shell_exec("open", url, "");
    }
}

// --- Native Backup Export / Import File Dialogs ---

// --- Live System Telemetry for Top Finder Bar ---

/// Returns the active 2-letter ISO-639-1 keyboard layout code (e.g. "EN", "RU", "UK", "AR", "CS").
pub fn get_keyboard_layout_code() -> String {
    unsafe {
        let fg = GetForegroundWindow();
        let tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let hkl = GetKeyboardLayout(tid);
        let lang_id = (hkl.0 as usize & 0xFFFF) as u16;
        if lang_id != 0 {
            let mut buf = [0u16; 16];
            let len = windows::Win32::Globalization::GetLocaleInfoW(
                lang_id as u32,
                windows::Win32::Globalization::LOCALE_SISO639LANGNAME,
                Some(&mut buf),
            );
            if len > 1 {
                let code = String::from_utf16_lossy(&buf[..(len as usize - 1)])
                    .trim()
                    .to_ascii_uppercase();
                if !code.is_empty() && code.len() <= 3 {
                    return code;
                }
            }
        }
        let primary = lang_id & 0x03FF;
        match primary {
            0x01 => "AR".to_string(),
            0x02 => "BG".to_string(),
            0x04 => "ZH".to_string(),
            0x05 => "CS".to_string(),
            0x07 => "DE".to_string(),
            0x08 => "EL".to_string(),
            0x09 => "EN".to_string(),
            0x0A => "ES".to_string(),
            0x0C => "FR".to_string(),
            0x0E => "HU".to_string(),
            0x10 => "IT".to_string(),
            0x11 => "JA".to_string(),
            0x12 => "KO".to_string(),
            0x13 => "NL".to_string(),
            0x15 => "PL".to_string(),
            0x16 => "PT".to_string(),
            0x19 => "RU".to_string(),
            0x1B => "SK".to_string(),
            0x1D => "SV".to_string(),
            0x1E => "TH".to_string(),
            0x1F => "TR".to_string(),
            0x22 => "UK".to_string(),
            0x2A => "VI".to_string(),
            _ => "EN".to_string(),
        }
    }
}

#[cfg(test)]
mod startup_entry_tests {
    use super::{desktop_menu_exe, format_desktop_context_menu_command};
    use std::path::Path;

    #[test]
    fn the_program_of_a_desktop_menu_command_is_found_again() {
        let exe = Path::new(r"C:\Tools\Glass Shell\glass_shell.exe");
        let command = format_desktop_context_menu_command(exe);
        assert_eq!(desktop_menu_exe(&command).as_deref(), Some(exe));
    }
}

#[cfg(test)]
mod volume_key_tests {
    use super::{volume_after_key, VolumeKey};

    #[test]
    fn volume_keys_step_like_windows() {
        assert_eq!(volume_after_key(52, false, VolumeKey::Up), (54, false));
        assert_eq!(volume_after_key(52, false, VolumeKey::Down), (50, false));
        assert_eq!(volume_after_key(53, false, VolumeKey::Up), (54, false));
        assert_eq!(volume_after_key(53, false, VolumeKey::Down), (52, false));
        assert_eq!(volume_after_key(100, false, VolumeKey::Up), (100, false));
        assert_eq!(volume_after_key(0, false, VolumeKey::Down), (0, false));
        assert_eq!(volume_after_key(40, true, VolumeKey::Up), (42, false));
        assert_eq!(volume_after_key(40, true, VolumeKey::Down), (38, true));
        assert_eq!(volume_after_key(40, false, VolumeKey::Mute), (40, true));
    }
}

pub fn is_hibernate_supported() -> bool {
    unsafe { IsPwrHibernateAllowed().as_bool() }
}

pub fn execute_sleep() -> bool {
    // SAFETY: SetSuspendState is a standard PowrProf.dll Win32 API taking three BOOLEAN flags:
    // bHibernate = false (sleep), bForce = false, bWakeupEventsDisabled = false.
    unsafe { SetSuspendState(false, false, false).as_bool() }
}

pub fn execute_hibernate() -> bool {
    if !is_hibernate_supported() {
        return false;
    }
    unsafe { SetSuspendState(true, false, false).as_bool() }
}

pub fn execute_sign_out() -> bool {
    unsafe { ExitWindowsEx(EWX_LOGOFF, SHUTDOWN_REASON(0)).is_ok() }
}

/// The Windows page where the user allows apps to read notifications.
pub fn open_notification_access_settings() {
    shell_exec("open", "ms-settings:privacy-notifications", "");
}

pub fn open_notifications_settings() {
    shell_exec("open", "ms-settings:notifications", "");
}

static NOTIFICATION_PANEL: OnceLock<fn() -> bool> = OnceLock::new();

/// Registers our own notification panel. It answers `false` when it cannot open now.
pub fn set_notification_panel(open: fn() -> bool) {
    let _ = NOTIFICATION_PANEL.set(open);
}

/// Opens the notifications: our own panel, or the one of Windows when ours has nothing to show.
/// Call on the UI thread.
pub fn open_notification_panel() {
    if !NOTIFICATION_PANEL.get().is_some_and(|open| open()) {
        open_windows_notification_center();
    }
}

pub fn open_windows_notification_center() {
    // Windows 10 opens its Action Center with Win+A and has nothing on Win+N.
    let key = if get_windows_build_number() >= 22_000 {
        VK_N
    } else {
        VK_A
    };
    send_key_chord(VK_LWIN, key);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentItem {
    pub name: String,
    pub path: String,
    /// The file or folder behind the link, empty when unknown. Windows deletes old links.
    pub target: String,
}

/// Lists recent Windows items from `FOLDERID_Recent`, sorted newest-first, skipping invalid entries.
pub fn list_recent_items(limit: usize) -> Vec<RecentItem> {
    let mut items = Vec::new();
    let recent_dir: Option<PathBuf> = unsafe {
        SHGetKnownFolderPath(&FOLDERID_Recent, KF_FLAG_DEFAULT, None)
            .ok()
            .map(|pw| {
                let s = pw.to_string().unwrap_or_default();
                CoTaskMemFree(Some(pw.0 as *const _));
                PathBuf::from(s)
            })
    };
    let Some(dir) = recent_dir else {
        return items;
    };
    let Ok(rd) = fs::read_dir(&dir) else {
        return items;
    };
    let mut candidates: Vec<(std::time::SystemTime, String, PathBuf)> = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let Some(ext) = p.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        if !ext.eq_ignore_ascii_case("lnk") {
            continue;
        }
        let stem = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if stem.is_empty() || stem.eq_ignore_ascii_case("AutomaticDestinations") {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
        candidates.push((mtime, stem, p));
    }
    candidates.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, name, path) in candidates {
        if items.len() >= limit {
            break;
        }
        let path = path.to_string_lossy().to_string();
        // Windows also puts links to app addresses here ("ms-screenclip:"). They are not files.
        let target = crate::shortcut::resolve_lnk_shortcut_full(&path).map(|link| link.target);
        if target.as_deref() != Some("") {
            let target = target.unwrap_or_default();
            items.push(RecentItem { name, path, target });
        }
    }
    items
}

pub fn open_recent_item(path: &str) {
    if !path.is_empty() && Path::new(path).exists() {
        shell_exec("open", path, "");
    }
}

/// Copies plain UTF-16 text into the Windows system clipboard cleanly.
pub fn copy_text_to_clipboard(text: &str) -> bool {
    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = wide.len() * std::mem::size_of::<u16>();
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) else {
            let _ = CloseClipboard();
            return false;
        };
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = GlobalFree(hmem);
            let _ = CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr as *mut u16, wide.len());
        let _ = GlobalUnlock(hmem);
        let ok = SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0)).is_ok();
        if !ok {
            let _ = GlobalFree(hmem);
        }
        let _ = CloseClipboard();
        ok
    }
}

/// Reads plain UTF-16 text from the Windows clipboard, bounded by `GlobalSize` and `max_chars`.
pub fn read_text_from_clipboard(max_chars: usize) -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    if max_chars == 0 {
        return Some(String::new());
    }
    // SAFETY: Balanced OpenClipboard/CloseClipboard and GlobalLock/GlobalUnlock calls;
    // reads are bounded strictly by GlobalSize(hmem) and copied into an aligned Vec<u16>.
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return None;
        }
        let result = (|| -> Option<String> {
            let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
            let hmem = windows::Win32::Foundation::HGLOBAL(handle.0);
            let byte_len = GlobalSize(hmem);
            if byte_len < 2 {
                return None;
            }
            let max_u16 = (byte_len / 2).min(max_chars.saturating_mul(2).saturating_add(1));
            let ptr = GlobalLock(hmem);
            if ptr.is_null() {
                return None;
            }
            let mut buf = vec![0u16; max_u16];
            std::ptr::copy_nonoverlapping(
                ptr as *const u8,
                buf.as_mut_ptr() as *mut u8,
                max_u16 * 2,
            );
            let _ = GlobalUnlock(hmem);
            let end = buf.iter().position(|&u| u == 0).unwrap_or(buf.len());
            let decoded = String::from_utf16_lossy(&buf[..end]);
            let trimmed: String = decoded.chars().take(max_chars).collect();
            Some(trimmed)
        })();
        let _ = CloseClipboard();
        result
    }
}

static SELF_POWER_TOAST_SUPPRESS_UNTIL_MS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);
static LAST_NOTIF_SOUND_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static NOTIF_SOUND_EPOCH: OnceLock<std::time::Instant> = OnceLock::new();

fn monotonic_ms() -> u64 {
    NOTIF_SOUND_EPOCH
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_millis() as u64
        + 1
}

/// Arms a temporary suppression window so Windows' duplicate "Energy saver is on/off"
/// native toast triggered by GlassShell's own toggle is silently dismissed.
pub fn suppress_self_triggered_power_toasts(duration_ms: u64) {
    let until = monotonic_ms().saturating_add(duration_ms);
    SELF_POWER_TOAST_SUPPRESS_UNTIL_MS.store(until, Ordering::Release);
}

/// Returns `true` while GlassShell is suppressing self-triggered native power/battery toasts.
pub fn is_self_triggered_power_toast_active() -> bool {
    let until = SELF_POWER_TOAST_SUPPRESS_UNTIL_MS.load(Ordering::Acquire);
    until > 0 && monotonic_ms() <= until
}

/// Matches Windows "Power & Battery / Energy saver" native toast payloads across locales.
pub fn is_self_triggered_power_toast(app_name: &str, title: &str, body: &str) -> bool {
    let combined = format!("{app_name}\n{title}\n{body}").to_lowercase();
    const MARKERS: &[&str] = &[
        "energy saver",
        "battery saver",
        "power & battery",
        "power and battery",
        "экономия энергии",
        "экономия заряда",
        "питание и батарея",
        "энергосбережен",
        "заощадження енергії",
        "живлення та акумулятор",
        "економія заряду",
        "energiesparmodus",
        "économie d'énergie",
        "ahorro de energía",
    ];
    MARKERS.iter().any(|m| combined.contains(m))
}

/// Plays the native Windows notification chime (`Notification.Default`) rate-limited to prevent
/// double-chimes, honoring user setting, Focus/DND, and per-monitor Game Silence.
pub fn play_windows_notification_sound(sounds_enabled: bool, is_dnd: bool, is_game_silence: bool) {
    if !sounds_enabled || is_dnd || is_game_silence {
        return;
    }
    let now = monotonic_ms();
    let prev = LAST_NOTIF_SOUND_MS.load(Ordering::Acquire);
    if prev > 0 && now.saturating_sub(prev) < 350 {
        return;
    }
    if LAST_NOTIF_SOUND_MS
        .compare_exchange(prev, now, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        // SAFETY: `PlaySoundW` accepts a static UTF-16 alias literal with `SND_ALIAS | SND_ASYNC`.
        unsafe {
            let _ = PlaySoundW(
                w!("Notification.Default"),
                None,
                SND_ALIAS | SND_ASYNC | SND_NODEFAULT,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_binaries_resolve_to_absolute_paths_preventing_cwd_hijack() {
        let cmd = sys32_exe("cmd.exe");
        let pwsh = pwsh_51_exe();
        let exp = win_root_exe("explorer.exe");
        assert!(Path::new(&cmd).is_absolute());
        assert!(cmd.to_lowercase().ends_with(r"system32\cmd.exe"));
        assert!(Path::new(&pwsh).is_absolute());
        assert!(pwsh.to_lowercase().ends_with(r"powershell.exe"));
        assert!(Path::new(&exp).is_absolute());
        assert!(exp.to_lowercase().ends_with(r"explorer.exe"));
    }

    #[test]
    fn parses_powercfg_dc_hex_across_locales() {
        let sample = "\
Power Scheme GUID: 3dc06063-8576-47a1-863e-111ce559993a  (Acer)
  Subgroup GUID: 7516b95f-f776-4464-8c53-06167f40cc99  (Display)
    Current AC Power Setting Index: 0x0000012c
    Current DC Power Setting Index: 0x000000b4
";
        assert_eq!(parse_powercfg_dc_hex(sample), Some(180));
        assert_eq!(parse_powercfg_dc_hex("no hex here"), None);
    }

    #[test]
    fn parses_powercfg_list_plans_and_active_star() {
        let sample = "\
Existing Power Schemes (* Active)
-----------------------------------
Power Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (Balanced) *
Power Scheme GUID: 3dc06063-8576-47a1-863e-111ce559993a  (Acer)
Power Scheme GUID: 8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c  (High performance)
";
        let plans = parse_powercfg_list(sample);
        assert_eq!(plans.len(), 3);
        assert_eq!(plans[0].name, "Balanced");
        assert!(plans[0].is_active);
        assert_eq!(plans[1].name, "Acer");
        assert!(!plans[1].is_active);
        assert_eq!(plans[2].guid, "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c");
    }

    #[test]
    fn night_light_gamma_ramp_identity_and_monotonic() {
        assert_eq!(kelvin_to_rgb_gain(6500), (1.0, 1.0, 1.0));
        let (rw, gw, bw) = kelvin_to_rgb_gain(2700);
        assert!((rw - 1.0).abs() < 1e-4);
        assert!(gw < 0.85 && gw > 0.45);
        assert!(bw < gw);

        let base = identity_gamma_ramp();
        assert_eq!(compose_gamma_ramp(&base, (1.0, 1.0, 1.0)), base);

        let warm = compose_gamma_ramp(&base, (rw, gw, bw));
        for (ch, chan) in warm.iter().enumerate() {
            for i in 1..256 {
                assert!(
                    chan[i] >= chan[i - 1],
                    "non-monotonic ramp at ch={ch} i={i}"
                );
            }
            assert!(chan[255] > 0);
        }
    }

    #[test]
    fn night_light_blob_roundtrip_toggles_cleanly() {
        let mut off_blob = vec![0u8; 41];
        off_blob[18] = 0x13;
        assert_eq!(parse_night_light_enabled(&off_blob), Some(false));

        let (on_blob, next_on) = toggle_night_light_blob(&off_blob).expect("toggle on");
        assert!(next_on);
        assert_eq!(on_blob.len(), 43);
        assert_eq!(on_blob[18], 0x15);
        assert_eq!(&on_blob[23..25], &[0x10, 0x00]);
        assert_eq!(parse_night_light_enabled(&on_blob), Some(true));

        let (back_off, next_off) = toggle_night_light_blob(&on_blob).expect("toggle off");
        assert!(!next_off);
        assert_eq!(back_off.len(), 41);
        assert_eq!(back_off[18], 0x13);
        assert_eq!(parse_night_light_enabled(&back_off), Some(false));
    }

    #[test]
    fn night_light_bond_blob_works_even_with_schedule_length() {
        // Real Windows 11 blob where schedule adds extra bytes so len byte at [18] is 0x21 (not 0x13/0x15)
        let mut scheduled_off = vec![
            0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0xB2, 0xAA, 0x9C, 0xC1,
            0x06, 0x2A, 0x2B, 0x0E, 0x21, 0x43, 0x42, 0x01, 0x00, 0xD0, 0x0A, 0x02, 0xC6, 0x14,
            0x00, 0x00,
        ];
        assert_eq!(parse_night_light_enabled(&scheduled_off), Some(false));

        let (on_blob, is_on) =
            toggle_night_light_blob(&scheduled_off).expect("toggle scheduled on");
        assert!(is_on);
        assert_eq!(on_blob[18], 0x23);
        assert_eq!(&on_blob[23..25], &[0x10, 0x00]);
        assert_eq!(parse_night_light_enabled(&on_blob), Some(true));

        let (off_again, is_on2) = toggle_night_light_blob(&on_blob).expect("toggle scheduled off");
        assert!(!is_on2);
        assert_eq!(off_again[18], 0x21);
        assert_eq!(parse_night_light_enabled(&off_again), Some(false));

        // Patch Kelvin in settings blob (insert + in-place update)
        let patched = patch_night_light_kelvin_blob(&scheduled_off, 2700).expect("insert kelvin");
        assert_eq!(parse_night_light_kelvin_blob(&patched), Some(2700));
        let patched2 = patch_night_light_kelvin_blob(&patched, 4200).expect("update kelvin");
        assert_eq!(parse_night_light_kelvin_blob(&patched2), Some(4200));
        assert_eq!(patched.len(), patched2.len());
        scheduled_off.clear();
    }

    #[test]
    fn parses_smbios_ddr5_memory_type_and_speed() {
        // Synthetic RSMB table with a single Type 17 Memory Device (DDR5 @ 6400 MHz)
        let mut rec = vec![0u8; 0x22];
        rec[0] = 17; // Type 17
        rec[1] = 0x22; // Length
        rec[0x0C] = 0x00;
        rec[0x0D] = 0x40; // 16384 MB (non-zero)
        rec[0x12] = 0x22; // DDR5
        rec[0x15..0x17].copy_from_slice(&6400u16.to_le_bytes());
        rec[0x20..0x22].copy_from_slice(&6400u16.to_le_bytes());
        rec.extend_from_slice(&[0, 0]); // double-null string terminator

        let mut raw = vec![0u8; 8];
        let len_bytes = (rec.len() as u32).to_le_bytes();
        raw[4..8].copy_from_slice(&len_bytes);
        raw.extend_from_slice(&rec);

        let (speed, ty) = parse_smbios_memory_speed_and_type(&raw);
        assert_eq!(speed, Some(6400));
        assert_eq!(ty, Some("DDR5"));
    }

    #[test]
    fn autostart_ownership_check_rejects_foreign_entries() {
        assert!(is_owned_autostart_value(
            r#""C:\Tools\GlassShell\glass_shell.exe""#
        ));
        assert!(is_owned_autostart_value(r"D:\Portable\GLASS_SHELL.EXE"));
        assert!(!is_owned_autostart_value(""));
        assert!(!is_owned_autostart_value(
            r#""C:\Program Files\OtherApp\other.exe""#
        ));
    }

    #[test]
    fn parses_autostart_paths_and_startup_approved_flags() {
        assert_eq!(
            parse_autostart_exe_path(r#""C:\My Tools\GlassShell\glass_shell.exe" --autostart"#),
            Some(PathBuf::from(r"C:\My Tools\GlassShell\glass_shell.exe"))
        );
        assert_eq!(
            parse_autostart_exe_path(r"D:\Portable\glass_shell.exe --autostart"),
            Some(PathBuf::from(r"D:\Portable\glass_shell.exe"))
        );
        assert_eq!(
            parse_autostart_exe_path(r"D:\Dir With Spaces\GLASS_SHELL.EXE --portable"),
            Some(PathBuf::from(r"D:\Dir With Spaces\GLASS_SHELL.EXE"))
        );
        assert_eq!(parse_autostart_exe_path("   "), None);

        assert!(is_startup_approved_enabled(&[]));
        assert!(is_startup_approved_enabled(&[0x02, 0, 0, 0]));
        assert!(is_startup_approved_enabled(&[0x06, 0, 0, 0]));
        assert!(!is_startup_approved_enabled(&[0x03, 0, 0, 0]));
        assert!(!is_startup_approved_enabled(&[0x01, 0, 0, 0]));

        assert!(paths_match_exe(
            Path::new(r"C:\Tools\GlassShell\glass_shell.exe"),
            Path::new(r"c:\tools\glassshell\GLASS_SHELL.EXE")
        ));
        assert!(!paths_match_exe(
            Path::new(r"C:\Old\glass_shell.exe"),
            Path::new(r"C:\New\glass_shell.exe")
        ));
    }

    #[test]
    fn shutdown_audio_thread_locals_is_safe_and_idempotent() {
        shutdown_audio_thread_locals();
        shutdown_audio_thread_locals();
    }

    fn make_test_resolved_paths(root: &Path) -> glass_core::paths::ResolvedPaths {
        let data_dir = root.join("Data");
        glass_core::paths::ResolvedPaths {
            mode: glass_core::paths::StorageMode::Portable {
                root: data_dir.clone(),
            },
            exe_dir: root.to_path_buf(),
            data_dir: data_dir.clone(),
            cache_dir: data_dir.join("Cache"),
            updates_dir: root.join("Updates"),
            portable_dir_readonly: false,
            marker_present: true,
        }
    }

    #[test]
    fn standard_cleanup_preserves_config_and_backups() {
        let root = std::env::temp_dir().join(format!("glass_cleanup_std_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let p = make_test_resolved_paths(&root);
        fs::create_dir_all(p.config_dir()).unwrap();
        fs::create_dir_all(p.backups_dir()).unwrap();
        fs::create_dir_all(&p.cache_dir).unwrap();
        fs::create_dir_all(p.logs_dir()).unwrap();
        fs::write(p.config_path(), "schema_version = 3\n").unwrap();
        fs::write(p.backups_dir().join("keep.zip"), b"bak").unwrap();
        fs::write(p.cache_dir.join("icon.bin"), b"123456").unwrap();
        fs::write(p.logs_dir().join("app.log"), b"logline").unwrap();

        let rep = perform_safe_cleanup_internal(
            &CleanupOptions {
                clear_cache: true,
                clear_logs: true,
                ..Default::default()
            },
            None,
            &p,
            false,
            None,
        );

        assert!(rep.failures.is_empty());
        assert!(p.config_path().exists());
        assert!(p.backups_dir().join("keep.zip").exists());
        assert!(!p.cache_dir.exists());
        assert!(!p.logs_dir().exists());
        assert!(rep.bytes_freed >= 13);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn autostart_command_line_keeps_data_dir() {
        let exe = Path::new(r"C:\My Tools\glass_shell.exe");
        assert_eq!(
            autostart_command_line(exe, &[]),
            r#""C:\My Tools\glass_shell.exe" --autostart"#
        );
        let line = autostart_command_line(exe, &["--data-dir".into(), r"D:\".into()]);
        assert_eq!(
            line,
            r#""C:\My Tools\glass_shell.exe" --autostart "--data-dir" "D:\\""#
        );
        assert_eq!(parse_autostart_exe_path(&line).as_deref(), Some(exe));
        assert!(is_owned_autostart_value(&line));
    }

    #[test]
    fn complete_cleanup_keeps_foreign_files_in_user_chosen_data_dir() {
        let base = std::env::temp_dir().join(format!("glass_cleanup_own_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let root = base.join("Documents");
        let p = glass_core::paths::ResolvedPaths {
            mode: glass_core::paths::StorageMode::CustomDataDir { root: root.clone() },
            exe_dir: base.join("exe"),
            data_dir: root.clone(),
            cache_dir: root.join("Cache"),
            updates_dir: root.join("Updates"),
            portable_dir_readonly: true,
            marker_present: false,
        };
        let ours = [
            "spaces.toml",
            "Config/config.toml",
            "Config/config.bak.toml",
            "Config/topbar_modules.json",
            "Backups/GlassShell-v1.0.0-auto-100.zip",
            "Logs/glass_shell.log",
            "Cache/wallpaper_fx/a.jpg",
            "clips/7.bin",
            "Updates/staging/glass_shell.exe",
        ];
        let foreign = [
            "thesis.docx",
            "Photos/cat.jpg",
            "Backups/family.zip",
            "Logs/diary.log",
            "Wallpapers/Custom/sea.jpg",
        ];
        for rel in ours.iter().chain(&foreign) {
            let f = root.join(rel);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, b"x").unwrap();
        }

        let rep = perform_safe_cleanup_internal(
            &CleanupOptions {
                remove_config_and_data: true,
                ..Default::default()
            },
            None,
            &p,
            false,
            None,
        );

        assert!(rep.failures.is_empty(), "failures: {:?}", rep.failures);
        for rel in ours {
            assert!(!root.join(rel).exists(), "{rel} must be removed");
        }
        for rel in foreign {
            assert!(root.join(rel).exists(), "{rel} must be kept");
        }
        assert!(!p.config_dir().exists() && !p.cache_dir.exists());
        assert!(rep.preserved_items.iter().any(|s| s.contains("kept")));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn complete_cleanup_preserves_registry_backup_outside_deleted_data_dir() {
        let root = std::env::temp_dir().join(format!("glass_cleanup_full_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let p = make_test_resolved_paths(&root);
        fs::create_dir_all(p.config_dir()).unwrap();
        fs::create_dir_all(p.backups_dir()).unwrap();
        fs::create_dir_all(&p.updates_dir).unwrap();
        fs::write(p.config_path(), "schema_version = 3\n").unwrap();
        fs::write(p.updates_dir.join("pkg.zip"), b"zipdata").unwrap();

        let rep = perform_safe_cleanup_internal(
            &CleanupOptions {
                clear_cache: true,
                clear_logs: true,
                clear_updates: true,
                remove_config_and_data: true,
                remove_verified_registry: true,
                preserve_registry_backup: true,
                ..Default::default()
            },
            None,
            &p,
            false,
            Some(r#""C:\Portable\GlassShell\glass_shell.exe""#),
        );

        assert!(rep.failures.is_empty(), "failures: {:?}", rep.failures);
        assert!(!p.data_dir.exists(), "Data directory must be removed");
        assert!(!p.updates_dir.exists(), "Updates directory must be removed");
        let reg_bak = rep
            .registry_backup_path
            .as_ref()
            .expect("Registry backup path must be returned");
        assert!(
            reg_bak.exists(),
            "Registry backup at {} must survive Data/ deletion!",
            reg_bak.display()
        );
        assert!(
            !reg_bak.starts_with(&p.data_dir),
            "Registry backup must not live inside deleted Data/"
        );
        let reg_txt = fs::read_to_string(reg_bak).unwrap();
        assert!(reg_txt.contains("Windows Registry Editor Version 5.00"));
        assert!(reg_txt.contains("glass_shell.exe"));

        // Ensure foreign autostart values are preserved instead of deleted
        let rep_foreign = perform_safe_cleanup_internal(
            &CleanupOptions {
                remove_verified_registry: true,
                ..Default::default()
            },
            None,
            &p,
            false,
            Some(r#""C:\Foreign\unrelated.exe""#),
        );
        assert!(rep_foreign.registry_removed.is_empty());
        assert!(rep_foreign
            .preserved_items
            .iter()
            .any(|s| s.contains("did not match")));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn advanced_cleanup_handles_external_data_dir_and_locked_files_gracefully() {
        use std::os::windows::fs::OpenOptionsExt;

        let exe_dir =
            std::env::temp_dir().join(format!("glass_cleanup_exe_{}", std::process::id()));
        let ext_data =
            std::env::temp_dir().join(format!("glass_cleanup_ext_{}", std::process::id()));
        let export_zip =
            std::env::temp_dir().join(format!("glass_cleanup_bak_{}.zip", std::process::id()));
        let _ = fs::remove_dir_all(&exe_dir);
        let _ = fs::remove_dir_all(&ext_data);
        let _ = fs::remove_file(&export_zip);

        fs::create_dir_all(&exe_dir).unwrap();
        let p = glass_core::paths::ResolvedPaths {
            mode: glass_core::paths::StorageMode::CustomDataDir {
                root: ext_data.clone(),
            },
            exe_dir: exe_dir.clone(),
            data_dir: ext_data.clone(),
            cache_dir: ext_data.join("Cache"),
            updates_dir: exe_dir.join("Updates"),
            portable_dir_readonly: false,
            marker_present: false,
        };
        fs::create_dir_all(p.config_dir()).unwrap();
        fs::create_dir_all(p.logs_dir()).unwrap();
        fs::create_dir_all(&p.cache_dir).unwrap();
        fs::write(p.config_path(), "schema_version = 3\n").unwrap();
        fs::write(p.cache_dir.join("apps_index.v1.tsv"), b"abcdef").unwrap();
        let unlocked_log = p.logs_dir().join("glass_shell.log.1");
        fs::write(&unlocked_log, b"old log").unwrap();
        let locked_log = p.logs_dir().join("glass_shell.log");
        fs::write(&locked_log, b"locked log").unwrap();

        for name in ["startmenu.json", "startmenu.json.123.tmp"] {
            fs::write(p.config_dir().join(name), b"{}").unwrap();
        }

        // Hold an exclusive Windows file handle (share_mode = 0) so remove_file fails gracefully
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&locked_log)
            .unwrap();

        let cfg = AppConfig::default();
        let rep = perform_safe_cleanup_internal(
            &CleanupOptions {
                remove_config_and_data: true,
                remove_verified_registry: true,
                preserve_registry_backup: true,
                export_backup_first: Some(export_zip.clone()),
                ..Default::default()
            },
            Some(&cfg),
            &p,
            false,
            Some(r#""D:\GlassShell\glass_shell.exe""#),
        );

        assert!(export_zip.exists(), "Pre-cleanup backup ZIP must exist");
        assert!(
            !p.cache_dir.exists(),
            "Unlocked Cache dir should still be removed"
        );
        assert!(
            !unlocked_log.exists(),
            "Unlocked files in Logs should still be removed"
        );
        assert!(
            !rep.failures.is_empty(),
            "Locked file failure must be reported clearly"
        );
        assert!(
            rep.registry_backup_path
                .as_ref()
                .map(|b| b.exists())
                .unwrap_or(false),
            "Registry backup must survive outside deleted external Data dir"
        );

        // The same removal again, once the file is free.
        drop(lock);
        let again = CleanupOptions {
            remove_config_and_data: true,
            ..Default::default()
        };
        let rep = perform_safe_cleanup_internal(&again, None, &p, false, None);
        assert!(rep.failures.is_empty(), "{:?}", rep.failures);
        assert!(!ext_data.exists(), "every file of GlassShell is known");

        let mut rep = CleanupReport::default();
        rep.note_registry("done", ERROR_SUCCESS);
        rep.note_registry("absent", windows::Win32::Foundation::ERROR_FILE_NOT_FOUND);
        rep.note_registry("denied", windows::Win32::Foundation::ERROR_ACCESS_DENIED);
        assert_eq!(rep.registry_removed, ["done"]);
        assert!(rep.failures.len() == 1 && rep.failures[0].starts_with("denied: "));

        let _ = fs::remove_dir_all(&exe_dir);
        let _ = fs::remove_dir_all(&ext_data);
        let _ = fs::remove_file(&export_zip);
    }

    #[test]
    fn clock_formatting_handles_12h_24h_seconds_and_date_options() {
        let dt = LocalDateTime {
            year: 2026,
            month: 12,
            month_short: "Dec",
            day: 6,
            weekday_idx: 0,
            weekday_short: "Sun",
            hour: 0,
            minute: 5,
            second: 9,
        };
        assert_eq!(
            dt.format_topbar_configured(
                glass_core::UiLang::En,
                true,
                false,
                Some(Default::default())
            ),
            "Dec 6 Sun 00:05"
        );
        assert_eq!(
            dt.format_topbar_configured(glass_core::UiLang::En, false, true, None),
            "12:05:09 AM"
        );
        assert_eq!(
            dt.format_topbar_configured(
                glass_core::UiLang::Uk,
                true,
                true,
                Some(Default::default())
            ),
            "6 гру, Нд 00:05:09"
        );

        let noon = LocalDateTime { hour: 12, ..dt };
        assert_eq!(
            noon.format_topbar_configured(glass_core::UiLang::En, false, false, None),
            "12:05 PM"
        );
    }

    #[test]
    fn parses_and_formats_power_scheme_guids_and_queries_plans() {
        let parsed = parse_guid_str("{381B4222-F694-41F0-9685-FF5BB260DF2E}").expect("valid guid");
        assert_eq!(parsed, GUID_SCHEME_BALANCED);
        assert_eq!(format_guid_lower(&parsed), SCHEME_BALANCED);
        assert!(parse_guid_str("not-a-guid").is_none());

        let plans = list_power_plans();
        assert!(
            !plans.is_empty(),
            "Native PowerEnumerate should list at least one scheme"
        );
        let details = get_battery_details();
        assert!(details.battery_saver_threshold <= 100);
    }

    #[test]
    fn quick_settings_state_probes_run_safely() {
        let _ = is_airplane_mode_enabled();
        let _ = is_color_filters_enabled();
    }

    #[test]
    fn remove_dir_best_effort_unlinks_ntfs_junction_without_deleting_target() {
        assert!(is_reparse_directory_attrs(0x0400 | 0x0010));
        assert!(!is_reparse_directory_attrs(0x0010));

        let root = std::env::temp_dir().join(format!("glass_rm_junc_{}", std::process::id()));
        let victim = root.join("cleanup_target");
        let external = root.join("external_preserve");
        let junction = victim.join("linked_external");
        let sentinel = external.join("sentinel.txt");
        let _ = fs::remove_dir(&junction);
        let _ = fs::remove_dir_all(&root);

        fs::create_dir_all(&victim).unwrap();
        fs::create_dir_all(&external).unwrap();
        fs::write(victim.join("local.tmp"), b"temp").unwrap();
        fs::write(&sentinel, b"DO_NOT_DELETE").unwrap();

        // Depth cap must stop before modifying anything
        let mut depth_freed = 0u64;
        let mut depth_failures = Vec::new();
        assert!(!remove_dir_best_effort_inner(
            &external,
            &mut depth_freed,
            &mut depth_failures,
            MAX_CLEANUP_WALK_DEPTH + 1,
        ));
        assert!(!depth_failures.is_empty());
        assert!(sentinel.exists());

        let _link_created = Command::new(sys32_exe("cmd.exe"))
            .args([
                "/C",
                "mklink",
                "/J",
                &junction.to_string_lossy(),
                &external.to_string_lossy(),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
            || std::os::windows::fs::symlink_dir(&external, &junction).is_ok();

        let mut freed = 0u64;
        let mut failures = Vec::new();
        let ok = remove_dir_best_effort(&victim, &mut freed, &mut failures);

        assert!(ok, "remove_dir_best_effort failed: {failures:?}");
        assert!(failures.is_empty());
        assert!(!victim.exists(), "cleanup target dir should be removed");
        assert!(!junction.exists(), "junction link should be removed");
        assert!(
            sentinel.exists(),
            "external sentinel file must survive intact"
        );
        assert_eq!(fs::read(&sentinel).unwrap(), b"DO_NOT_DELETE");

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn self_delete_command_avoids_cmd_interpolation_for_special_chars() {
        let hostile = Path::new(r"C:\Temp\a) & calc.exe %TEMP% ^test\glass_shell.exe");
        let cmd = build_self_delete_command(hostile, 4242);

        let prog = cmd.get_program().to_string_lossy().to_ascii_lowercase();
        assert!(prog.ends_with("powershell.exe"));
        assert!(!prog.ends_with("cmd.exe"));

        for arg in cmd.get_args() {
            let s = arg.to_string_lossy();
            assert!(
                !s.contains("calc.exe"),
                "arg must not interpolate path: {s}"
            );
            assert!(!s.contains("%TEMP%"), "arg must not interpolate path: {s}");
        }

        let env_exe = cmd
            .get_envs()
            .find(|(k, _)| *k == "GLASS_SELF_EXE")
            .and_then(|(_, v)| v)
            .map(Path::new);
        assert_eq!(env_exe, Some(hostile));
    }

    #[test]
    fn power_and_session_broadcast_parsers_and_eco_qos_policy() {
        #[repr(C)]
        struct FakeSetting {
            guid: GUID,
            len: u32,
            data: [u8; 4],
        }
        const PBT_POWERSETTINGCHANGE: usize = 0x8013;

        let disp_off = FakeSetting {
            guid: GUID_CONSOLE_DISPLAY_STATE,
            len: 4,
            data: 0u32.to_ne_bytes(),
        };
        let disp_on = FakeSetting {
            guid: GUID_CONSOLE_DISPLAY_STATE,
            len: 4,
            data: 1u32.to_ne_bytes(),
        };
        let disp_dim = FakeSetting {
            guid: GUID_CONSOLE_DISPLAY_STATE,
            len: 4,
            data: 2u32.to_ne_bytes(),
        };
        assert_eq!(
            parse_display_state_broadcast(PBT_POWERSETTINGCHANGE, &disp_off as *const _ as isize),
            Some(DisplayPowerState::Off)
        );
        assert_eq!(
            parse_display_state_broadcast(PBT_POWERSETTINGCHANGE, &disp_on as *const _ as isize),
            Some(DisplayPowerState::On)
        );
        assert_eq!(
            parse_display_state_broadcast(PBT_POWERSETTINGCHANGE, &disp_dim as *const _ as isize),
            Some(DisplayPowerState::Dimmed)
        );
        assert_eq!(
            parse_display_state_broadcast(0x0001, &disp_off as *const _ as isize),
            None
        );
        assert_eq!(
            parse_display_state_broadcast(PBT_POWERSETTINGCHANGE, 0),
            None
        );

        let ac = FakeSetting {
            guid: GUID_ACDC_POWER_SOURCE,
            len: 4,
            data: 0u32.to_ne_bytes(),
        };
        let dc = FakeSetting {
            guid: GUID_ACDC_POWER_SOURCE,
            len: 4,
            data: 1u32.to_ne_bytes(),
        };
        assert_eq!(
            parse_acdc_power_source_broadcast(PBT_POWERSETTINGCHANGE, &ac as *const _ as isize),
            Some(PowerSourceState::Ac)
        );
        assert_eq!(
            parse_acdc_power_source_broadcast(PBT_POWERSETTINGCHANGE, &dc as *const _ as isize),
            Some(PowerSourceState::Battery)
        );
        assert_eq!(
            parse_energy_saver_broadcast(PBT_POWERSETTINGCHANGE, &dc as *const _ as isize),
            None
        );

        let saver_byte = FakeSetting {
            guid: GUID_POWER_SAVING_STATUS,
            len: 1,
            data: [1, 0, 0, 0],
        };
        assert_eq!(
            parse_energy_saver_broadcast(PBT_POWERSETTINGCHANGE, &saver_byte as *const _ as isize),
            Some(true)
        );
        let empty = FakeSetting {
            guid: GUID_POWER_SAVING_STATUS,
            len: 0,
            data: [1, 0, 0, 0],
        };
        assert_eq!(
            parse_energy_saver_broadcast(PBT_POWERSETTINGCHANGE, &empty as *const _ as isize),
            None
        );

        assert_eq!(parse_wts_session_change(7), Some(SessionLockEvent::Locked));
        assert_eq!(
            parse_wts_session_change(8),
            Some(SessionLockEvent::Unlocked)
        );
        assert_eq!(parse_wts_session_change(1), None);

        assert!(should_enable_eco_qos(true, false, false, false, true));
        assert!(should_enable_eco_qos(false, true, false, false, true));
        assert!(should_enable_eco_qos(false, false, true, true, true));
        assert!(should_enable_eco_qos(false, false, false, false, false));
        assert!(!should_enable_eco_qos(false, false, false, false, true));
        assert!(!should_enable_eco_qos(false, false, true, false, true));
    }

    #[test]
    fn desktop_context_menu_formatters_quote_paths_with_spaces_safely() {
        let exe = Path::new(r"C:\My Apps\Glass Shell\glass_shell.exe");
        let cmd = format_desktop_context_menu_command(exe);
        assert_eq!(
            cmd,
            "\"C:\\My Apps\\Glass Shell\\glass_shell.exe\" --open-settings"
        );
        assert!(is_owned_autostart_value(&cmd));
        assert!(cmd.contains("--open-settings"));
        assert_eq!(
            format_desktop_context_menu_icon(exe),
            "\"C:\\My Apps\\Glass Shell\\glass_shell.exe\",0"
        );
    }

    #[test]
    fn battery_presence_uses_bitmask_and_rejects_unknown_flag() {
        assert!(is_battery_present(0, 80));
        assert!(is_battery_present(1, 95));
        assert!(is_battery_present(2, 20));
        assert!(is_battery_present(4, 5));
        assert!(is_battery_present(8, 50)); // charging
        assert!(is_battery_present(9, 100)); // high + charging
        assert!(!is_battery_present(128, 100)); // no system battery
        assert!(!is_battery_present(128 | 8, 50)); // bit 7 set alongside charging flag
        assert!(!is_battery_present(255, 50)); // unknown battery flag
        assert!(!is_battery_present(1, 101)); // invalid percentage
        assert!(!is_battery_present(1, 255)); // unknown percentage
    }

    #[test]
    fn single_flight_runs_one_job_at_a_time_off_the_caller_thread() {
        static FLAG: AtomicBool = AtomicBool::new(false);
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let (done, finished) = std::sync::mpsc::channel();
        let caller = std::thread::current().id();
        assert!(spawn_single_flight(&FLAG, "test-a", move || {
            let _ = wait.recv();
            let _ = done.send(std::thread::current().id());
        }));
        assert!(!spawn_single_flight(&FLAG, "test-b", || {}));
        release.send(()).expect("worker alive");
        assert_ne!(finished.recv().expect("job ran"), caller);
        for _ in 0..200 {
            if !FLAG.load(std::sync::atomic::Ordering::Acquire) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(spawn_single_flight(&FLAG, "test-c", || {}));
    }
}

#[cfg(test)]
mod localized_date_tests {
    #[test]
    fn weekday_names_follow_the_language() {
        let ru = super::localized_short_weekdays(glass_core::UiLang::Ru);
        assert_eq!(ru, ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"]);
        assert!(super::region_first_weekday() < 7);
    }

    #[test]
    fn russian_date_uses_the_genitive_month() {
        let d = super::localized_weekday_date(2026, 12, 22, glass_core::UiLang::Ru);
        assert_eq!(d.as_deref(), Some("Вторник, 22 декабря"));
    }
}
