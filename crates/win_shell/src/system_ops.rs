use crate::appbar::restore_all_monitor_work_areas;
use crate::com_guard::ComApartmentGuard;
use crate::taskbar::force_restore_taskbar;
use glass_core::AppConfig;
use std::cell::RefCell;
use std::ffi::OsStr;
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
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
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::Graphics::Gdi::{
    ChangeDisplaySettingsExW, EnumDisplaySettingsW, GetSysColor, MonitorFromPoint,
    CDS_UPDATEREGISTRY, COLOR_BTNFACE, COLOR_BTNTEXT, COLOR_GRAYTEXT, COLOR_HIGHLIGHT,
    COLOR_HIGHLIGHTTEXT, COLOR_HOTLIGHT, COLOR_WINDOW, COLOR_WINDOWTEXT, DEVMODEW,
    DISP_CHANGE_SUCCESSFUL, DM_BITSPERPEL, DM_DISPLAYFREQUENCY, DM_PELSHEIGHT, DM_PELSWIDTH,
    ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE, MONITOR_DEFAULTTOPRIMARY, SYS_COLOR_INDEX,
};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, IMMDevice, IMMDeviceEnumerator,
    MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Power::{
    CallNtPowerInformation, GetSystemPowerStatus, IsPwrHibernateAllowed, PowerEnumerate,
    PowerGetActiveScheme, PowerReadDCValueIndex, PowerReadFriendlyName, PowerSetActiveScheme,
    PowerWriteACValueIndex, PowerWriteDCValueIndex, RegisterPowerSettingNotification,
    SetSuspendState, SetThreadExecutionState, SystemBatteryState,
    UnregisterPowerSettingNotification, ACCESS_SCHEME, ES_CONTINUOUS, ES_DISPLAY_REQUIRED,
    ES_SYSTEM_REQUIRED, HPOWERNOTIFY, SYSTEM_BATTERY_STATE, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegFlushKey, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    KEY_WRITE, REG_BINARY, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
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
    GetKeyboardLayout, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_CONTROL, VK_D, VK_ESCAPE, VK_LEFT, VK_LWIN,
    VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MENU, VK_N, VK_OEM_PERIOD,
    VK_P, VK_RETURN, VK_RIGHT, VK_S, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Recent, SHEmptyRecycleBinW, SHGetKnownFolderPath, ShellExecuteW, KF_FLAG_DEFAULT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, FindWindowW, GetAncestor, GetForegroundWindow, GetWindowThreadProcessId,
    IsIconic, IsWindow, PostMessageW, SendNotifyMessageW, SetForegroundWindow, ShowWindow,
    SystemParametersInfoW, GA_ROOT, HWND_BROADCAST, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
    SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SPI_SETHIGHCONTRAST, SW_RESTORE,
    SW_SHOWNORMAL, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WM_CLOSE, WM_SETTINGCHANGE,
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

fn shell_exec(verb: &str, file: &str, params: &str) {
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

fn send_key_chord(mod_key: VIRTUAL_KEY, key: VIRTUAL_KEY) {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: mod_key,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: mod_key,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn send_win_ctrl_vk(vk: u16) {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LWIN,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_CONTROL,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_CONTROL,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_LWIN,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn send_single_vk(vk: VIRTUAL_KEY) {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn focus_target_root(target_hwnd: isize) {
    if target_hwnd == 0 {
        return;
    }
    unsafe {
        let h = HWND(target_hwnd as *mut _);
        if IsWindow(h).as_bool() {
            let root = GetAncestor(h, GA_ROOT);
            let target = if !root.0.is_null() && IsWindow(root).as_bool() {
                root
            } else {
                h
            };
            if IsIconic(target).as_bool() {
                let _ = ShowWindow(target, SW_RESTORE);
            }
            let cur_fg = GetForegroundWindow();
            let cur_tid = GetCurrentThreadId();
            let fg_tid = if !cur_fg.0.is_null() {
                GetWindowThreadProcessId(cur_fg, None)
            } else {
                0
            };
            let target_tid = GetWindowThreadProcessId(target, None);
            let attach_fg = fg_tid != 0
                && fg_tid != cur_tid
                && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
            let attach_tgt = target_tid != 0
                && target_tid != cur_tid
                && target_tid != fg_tid
                && AttachThreadInput(cur_tid, target_tid, true).as_bool();
            let _ = BringWindowToTop(target);
            let _ = SetForegroundWindow(target);
            if attach_tgt {
                let _ = AttachThreadInput(cur_tid, target_tid, false);
            }
            if attach_fg {
                let _ = AttachThreadInput(cur_tid, fg_tid, false);
            }
            std::thread::sleep(std::time::Duration::from_millis(45));
        }
    }
}

/// Focuses `target_hwnd` (returning from any TopBar popover using `AttachThreadInput`),
/// waits briefly for focus transfer, and sends a clean scan-coded keyboard chord so TopBar
/// menu actions reliably reach any Electron, Chromium, Explorer, or Win32 window.
pub fn focus_and_send_shortcut(target_hwnd: isize, ctrl: bool, shift: bool, alt: bool, vk: u16) {
    focus_target_root(target_hwnd);
    let mut seq: Vec<INPUT> = Vec::with_capacity(8);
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
    if ctrl {
        push_key(&mut seq, VK_CONTROL, false);
    }
    if shift {
        push_key(&mut seq, VK_SHIFT, false);
    }
    if alt {
        push_key(&mut seq, VK_MENU, false);
    }
    push_key(&mut seq, VIRTUAL_KEY(vk), false);
    push_key(&mut seq, VIRTUAL_KEY(vk), true);
    if alt {
        push_key(&mut seq, VK_MENU, true);
    }
    if shift {
        push_key(&mut seq, VK_SHIFT, true);
    }
    if ctrl {
        push_key(&mut seq, VK_CONTROL, true);
    }
    unsafe {
        let _ = SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Empties the Windows Recycle Bin with standard confirmation/progress UI.
pub fn empty_recycle_bin() -> bool {
    unsafe { SHEmptyRecycleBinW(HWND::default(), PCWSTR::null(), 0).is_ok() }
}

/// Current multi-display projection topology reported by Windows Display Configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayTopology {
    Internal,
    Clone,
    Extend,
    External,
    Unknown,
}

/// Queries the current Windows display projection topology via `QueryDisplayConfig`.
pub fn get_display_topology() -> DisplayTopology {
    unsafe {
        let mut num_paths = 0u32;
        let mut num_modes = 0u32;
        if GetDisplayConfigBufferSizes(QDC_DATABASE_CURRENT, &mut num_paths, &mut num_modes)
            .is_err()
        {
            return DisplayTopology::Unknown;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths.max(1) as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes.max(1) as usize];
        let mut topo = DISPLAYCONFIG_TOPOLOGY_ID::default();
        if QueryDisplayConfig(
            QDC_DATABASE_CURRENT,
            &mut num_paths,
            paths.as_mut_ptr(),
            &mut num_modes,
            modes.as_mut_ptr(),
            Some(&mut topo),
        )
        .is_err()
        {
            return DisplayTopology::Unknown;
        }
        if topo == DISPLAYCONFIG_TOPOLOGY_INTERNAL {
            DisplayTopology::Internal
        } else if topo == DISPLAYCONFIG_TOPOLOGY_CLONE {
            DisplayTopology::Clone
        } else if topo == DISPLAYCONFIG_TOPOLOGY_EXTEND {
            DisplayTopology::Extend
        } else if topo == DISPLAYCONFIG_TOPOLOGY_EXTERNAL {
            DisplayTopology::External
        } else {
            DisplayTopology::Unknown
        }
    }
}

/// Applies a Windows display projection topology using `DisplaySwitch.exe`.
pub fn set_display_topology(mode: DisplayTopology) -> bool {
    let arg = match mode {
        DisplayTopology::Internal => "/internal",
        DisplayTopology::Clone => "/clone",
        DisplayTopology::Extend => "/extend",
        DisplayTopology::External => "/external",
        DisplayTopology::Unknown => return false,
    };
    Command::new(sys32_exe("DisplaySwitch.exe"))
        .arg(arg)
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .is_ok()
}

/// Single Windows power plan entry returned by `powercfg /list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerPlanEntry {
    pub guid: String,
    pub name: String,
    pub is_active: bool,
}

/// Parses `powercfg /list` output across English/Russian/Ukrainian/all Windows locales.
pub fn parse_powercfg_list(output: &str) -> Vec<PowerPlanEntry> {
    let mut plans = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        let is_active = trimmed.ends_with('*');
        let Some(colon) = trimmed.find(':') else {
            continue;
        };
        let after = trimmed[colon + 1..].trim();
        let Some(lparen) = after.find('(') else {
            continue;
        };
        let guid = after[..lparen].trim();
        if guid.len() < 32 || !guid.contains('-') {
            continue;
        }
        let rest = &after[lparen + 1..];
        let Some(rparen) = rest.rfind(')') else {
            continue;
        };
        let name = rest[..rparen].trim();
        if !name.is_empty() {
            plans.push(PowerPlanEntry {
                guid: guid.to_string(),
                name: name.to_string(),
                is_active,
            });
        }
    }
    plans
}

/// Formats a Win32 `GUID` as canonical lowercase `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`.
pub fn format_guid_lower(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7],
    )
}

/// Parses a `GUID` from canonical hyphenated hex string (with or without `{}`).
pub fn parse_guid_str(s: &str) -> Option<GUID> {
    let clean = s.trim().trim_start_matches('{').trim_end_matches('}');
    let mut parts = clean.split('-');
    let p1 = parts.next()?;
    let p2 = parts.next()?;
    let p3 = parts.next()?;
    let p4 = parts.next()?;
    let p5 = parts.next()?;
    if parts.next().is_some()
        || p1.len() != 8
        || p2.len() != 4
        || p3.len() != 4
        || p4.len() != 4
        || p5.len() != 12
    {
        return None;
    }
    let data1 = u32::from_str_radix(p1, 16).ok()?;
    let data2 = u16::from_str_radix(p2, 16).ok()?;
    let data3 = u16::from_str_radix(p3, 16).ok()?;
    let tail = format!("{p4}{p5}");
    let mut data4 = [0u8; 8];
    for (i, slot) in data4.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&tail[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(GUID::from_values(data1, data2, data3, data4))
}

unsafe fn native_active_power_scheme() -> Option<GUID> {
    let mut active_ptr: *mut GUID = std::ptr::null_mut();
    let err = PowerGetActiveScheme(HKEY::default(), &mut active_ptr);
    if err != ERROR_SUCCESS || active_ptr.is_null() {
        return None;
    }
    let guid = *active_ptr;
    let _ = LocalFree(HLOCAL(active_ptr as *mut _));
    Some(guid)
}

unsafe fn native_read_scheme_name(scheme: &GUID) -> String {
    let mut size: u32 = 0;
    let err = PowerReadFriendlyName(HKEY::default(), Some(scheme), None, None, None, &mut size);
    if (err == ERROR_SUCCESS || err == ERROR_MORE_DATA) && size >= 2 {
        let mut buf = vec![0u8; size as usize];
        if PowerReadFriendlyName(
            HKEY::default(),
            Some(scheme),
            None,
            None,
            Some(buf.as_mut_ptr()),
            &mut size,
        ) == ERROR_SUCCESS
        {
            let usable = (size as usize).min(buf.len());
            let utf16: Vec<u16> = buf[..usable]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&ch| ch != 0)
                .collect();
            let decoded = String::from_utf16_lossy(&utf16).trim().to_string();
            if !decoded.is_empty() {
                return decoded;
            }
        }
    }
    format_guid_lower(scheme)
}

/// Lists all registered Windows power plans using native `powrprof.dll` (`PowerEnumerate`).
pub fn list_power_plans() -> Vec<PowerPlanEntry> {
    let mut plans = Vec::new();
    unsafe {
        let active_guid = native_active_power_scheme();
        for index in 0..64u32 {
            let mut guid = GUID::zeroed();
            let mut size = std::mem::size_of::<GUID>() as u32;
            let err = PowerEnumerate(
                HKEY::default(),
                None,
                None,
                ACCESS_SCHEME,
                index,
                Some(&mut guid as *mut GUID as *mut u8),
                &mut size,
            );
            if err == ERROR_NO_MORE_ITEMS {
                break;
            }
            if err != ERROR_SUCCESS {
                continue;
            }
            let name = native_read_scheme_name(&guid);
            let is_active = active_guid.map(|a| a == guid).unwrap_or(false);
            plans.push(PowerPlanEntry {
                guid: format_guid_lower(&guid),
                name,
                is_active,
            });
        }
    }
    if !plans.is_empty() {
        return plans;
    }

    let Ok(out) = Command::new(sys32_exe("powercfg.exe"))
        .args(["/list"])
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    parse_powercfg_list(&text)
}

/// Activates a specific Windows power plan by GUID using native `PowerSetActiveScheme`.
pub fn set_active_power_plan(guid: &str) -> bool {
    if guid.is_empty() {
        return false;
    }
    if let Some(parsed) = parse_guid_str(guid) {
        if unsafe { PowerSetActiveScheme(HKEY::default(), Some(&parsed)) } == ERROR_SUCCESS {
            return true;
        }
    }
    Command::new(sys32_exe("powercfg.exe"))
        .args(["/setactive", guid])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BatteryHardwareInfo {
    pub health_pct: Option<u8>,
    pub design_capacity_mwh: Option<u32>,
    pub full_capacity_mwh: Option<u32>,
    pub cycle_count: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
enum BatteryHwProbeState {
    Unprobed,
    Probing,
    Ready(BatteryHardwareInfo),
}

static BATTERY_HW_STATE: OnceLock<(Mutex<BatteryHwProbeState>, std::sync::Condvar)> =
    OnceLock::new();

fn battery_hw_store() -> &'static (Mutex<BatteryHwProbeState>, std::sync::Condvar) {
    BATTERY_HW_STATE.get_or_init(|| {
        (
            Mutex::new(BatteryHwProbeState::Unprobed),
            std::sync::Condvar::new(),
        )
    })
}

fn query_battery_hardware_info_wmi_sync() -> BatteryHardwareInfo {
    let script = "$f=(Get-CimInstance -Namespace root\\wmi -ClassName BatteryFullChargedCapacity -EA SilentlyContinue | Measure-Object -Property FullChargedCapacity -Sum).Sum; \
                  $d=(Get-CimInstance -Namespace root\\wmi -ClassName BatteryStaticData -EA SilentlyContinue | Measure-Object -Property DesignedCapacity -Sum).Sum; \
                  $c=(Get-CimInstance -Namespace root\\wmi -ClassName BatteryCycleCount -EA SilentlyContinue | Measure-Object -Property CycleCount -Maximum).Maximum; \
                  Write-Output (\"$([int]$f)|$([int]$d)|$([int]$c)\")";
    let mut info = BatteryHardwareInfo::default();
    if let Ok(out) = Command::new(pwsh_51_exe())
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
    {
        let s = String::from_utf8_lossy(&out.stdout);
        let parts: Vec<&str> = s.trim().split('|').collect();
        if parts.len() >= 2 {
            let full = parts[0].trim().parse::<u32>().ok().filter(|&v| v > 0);
            let design = parts[1].trim().parse::<u32>().ok().filter(|&v| v > 0);
            let cycles = parts
                .get(2)
                .and_then(|p| p.trim().parse::<u32>().ok())
                .filter(|&v| v > 0);
            info.full_capacity_mwh = full;
            info.design_capacity_mwh = design;
            info.cycle_count = cycles;
            if let (Some(f), Some(d)) = (full, design) {
                let pct = ((f as f64 * 100.0) / (d as f64)).round().clamp(1.0, 100.0) as u8;
                info.health_pct = Some(pct);
            }
        }
    }
    info
}

fn start_battery_hw_probe_if_needed() {
    let store = battery_hw_store();
    let should_spawn = {
        let Ok(mut g) = store.0.lock() else {
            return;
        };
        if matches!(*g, BatteryHwProbeState::Unprobed) {
            *g = BatteryHwProbeState::Probing;
            true
        } else {
            false
        }
    };
    if should_spawn {
        let _ = std::thread::Builder::new()
            .name("glass-battery-wmi".into())
            .spawn(|| {
                let info = query_battery_hardware_info_wmi_sync();
                let store = battery_hw_store();
                if let Ok(mut g) = store.0.lock() {
                    *g = BatteryHwProbeState::Ready(info);
                    store.1.notify_all();
                }
            });
    }
}

/// Non-blocking battery hardware health reader (never runs `powershell.exe` on the caller/UI thread).
/// Triggers a single background WMI probe on first call and returns cached data once ready.
pub fn get_battery_hardware_info() -> BatteryHardwareInfo {
    let store = battery_hw_store();
    if let Ok(g) = store.0.lock() {
        if let BatteryHwProbeState::Ready(cached) = *g {
            return cached;
        }
    }
    start_battery_hw_probe_if_needed();
    BatteryHardwareInfo::default()
}

/// Background-thread variant that awaits the single-flight WMI battery probe without spawning
/// duplicate `powershell.exe` processes. Never call from the UI thread.
pub fn get_battery_hardware_info_blocking() -> BatteryHardwareInfo {
    start_battery_hw_probe_if_needed();
    let store = battery_hw_store();
    let Ok(guard) = store.0.lock() else {
        return BatteryHardwareInfo::default();
    };
    let Ok(guard) = store
        .1
        .wait_while(guard, |st| !matches!(*st, BatteryHwProbeState::Ready(_)))
    else {
        return BatteryHardwareInfo::default();
    };
    match *guard {
        BatteryHwProbeState::Ready(info) => info,
        _ => BatteryHardwareInfo::default(),
    }
}

/// Non-blocking battery wear health % (`FullChargedCapacity / DesignedCapacity * 100`).
pub fn get_battery_health_percent() -> Option<u8> {
    get_battery_hardware_info().health_pct
}

/// Background-thread battery wear health % awaiting the single-flight WMI probe.
pub fn get_battery_health_percent_blocking() -> Option<u8> {
    get_battery_hardware_info_blocking().health_pct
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
            Self::PowerShell => shell_exec("open", &pwsh_51_exe(), ""),
            Self::PowerShellAdmin => shell_exec("runas", &pwsh_51_exe(), ""),
            Self::TaskManager => shell_exec("open", &sys32_exe("taskmgr.exe"), ""),
            Self::ControlPanel => shell_exec("open", &sys32_exe("control.exe"), ""),
            Self::FileExplorer => shell_exec("open", &win_root_exe("explorer.exe"), ""),
            Self::Search => send_key_chord(VK_LWIN, VK_S),
            Self::RunDialog => shell_exec(
                "open",
                &win_root_exe("explorer.exe"),
                "Shell:::{2559a1f3-21d7-11d4-bdaf-00c04f60b9f0}",
            ),
            Self::ShowDesktop => send_key_chord(VK_LWIN, VK_D),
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

pub fn open_emoji_picker() {
    send_key_chord(VK_LWIN, VK_OEM_PERIOD);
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
    send_key_chord(VK_LWIN, VIRTUAL_KEY(b'V' as u16));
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

const NIGHT_LIGHT_STATE_SUBKEY: PCWSTR = w!(
    r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate"
);

const NIGHT_LIGHT_SETTINGS_SUBKEY: PCWSTR = w!(
    r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.settings\windows.data.bluelightreduction.settings"
);

pub const NIGHT_LIGHT_MIN_KELVIN: u32 = 1200;
pub const NIGHT_LIGHT_MAX_KELVIN: u32 = 6500;
pub const NIGHT_LIGHT_DEFAULT_KELVIN: u32 = 3400;

/// Maps Night Light UI strength (`0.0` cool daylight .. `1.0` warmest) to Kelvin (`6500..=1200`).
pub fn night_light_strength_to_kelvin(strength: f32) -> u32 {
    let s = strength.clamp(0.0, 1.0);
    let span = (NIGHT_LIGHT_MAX_KELVIN - NIGHT_LIGHT_MIN_KELVIN) as f32;
    (NIGHT_LIGHT_MAX_KELVIN as f32 - s * span)
        .round()
        .clamp(NIGHT_LIGHT_MIN_KELVIN as f32, NIGHT_LIGHT_MAX_KELVIN as f32) as u32
}

/// Maps Kelvin (`1200..=6500`) to Night Light UI strength (`1.0` warmest .. `0.0` coolest).
pub fn night_light_kelvin_to_strength(kelvin: u32) -> f32 {
    let k = kelvin.clamp(NIGHT_LIGHT_MIN_KELVIN, NIGHT_LIGHT_MAX_KELVIN);
    let span = (NIGHT_LIGHT_MAX_KELVIN - NIGHT_LIGHT_MIN_KELVIN) as f32;
    ((NIGHT_LIGHT_MAX_KELVIN - k) as f32 / span).clamp(0.0, 1.0)
}

/// Locates `(len_idx, payload_start)` for the inner Bond `43 42 01 00` struct inside a CloudStore blob.
fn find_cloudstore_inner_bond(data: &[u8]) -> Option<(usize, usize)> {
    // Prefer exact `[0x2A, 0x2B, 0x0E, <len>, 0x43, 0x42, 0x01, 0x00]` sequence
    if data.len() >= 23 {
        for i in 10..=data.len().saturating_sub(8) {
            if data[i] == 0x2A
                && data[i + 1] == 0x2B
                && data[i + 2] == 0x0E
                && data[i + 4] == 0x43
                && data[i + 5] == 0x42
                && data[i + 6] == 0x01
                && data[i + 7] == 0x00
            {
                return Some((i + 3, i + 8));
            }
        }
        // Fallback: second occurrence of `43 42 01 00` (after byte 12)
        for i in 12..=data.len().saturating_sub(4) {
            if data[i] == 0x43 && data[i + 1] == 0x42 && data[i + 2] == 0x01 && data[i + 3] == 0x00
            {
                return Some((i.saturating_sub(1), i + 4));
            }
        }
    }
    None
}

static NIGHT_LIGHT_LOCK: Mutex<()> = Mutex::new(());

fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_700_000_000)
}

fn default_night_light_state_blob() -> Vec<u8> {
    let mut blob = vec![
        0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0x80, 0x80, 0x80, 0x80, 0x06,
        0x2A, 0x2B, 0x0E, 0x13, 0x43, 0x42, 0x01, 0x00, 0xD0, 0x0A, 0x02, 0xC6, 0x14, 0xB8, 0x9C,
        0xD2, 0xDF, 0xD2, 0x8E, 0xFB, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    bump_cloudstore_timestamp(&mut blob);
    blob
}

fn default_night_light_settings_blob(kelvin: u32) -> Vec<u8> {
    let k = kelvin.clamp(NIGHT_LIGHT_MIN_KELVIN, NIGHT_LIGHT_MAX_KELVIN);
    let b0 = (((k & 0x3F) << 1) | 0x80) as u8;
    let b1 = ((k >> 6) & 0xFF) as u8;
    let mut blob = vec![
        0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0x80, 0x80, 0x80, 0x80, 0x06,
        0x2A, 0x2B, 0x0E, 0x1B, 0x43, 0x42, 0x01, 0x00, 0xCA, 0x14, 0x0E, 0x15, 0x00, 0xCA, 0x1E,
        0x0E, 0x07, 0x00, 0xCF, 0x28, b0, b1, 0xCA, 0x32, 0x00, 0xCA, 0x3C, 0x00, 0x00, 0x00,
    ];
    bump_cloudstore_timestamp(&mut blob);
    blob
}

fn bump_cloudstore_timestamp(out: &mut [u8]) {
    // CloudStore outer header carries a 5-byte LEB128 Unix timestamp at bytes [10..15]
    // (bytes 10..13 have continuation bit 0x80 set; byte 14 has bit 0x80 clear).
    // Properly decode -> strictly increment (at least now_unix_secs) -> re-encode in-place
    // so bit 7 continuation flags are NEVER corrupted (which would cause Windows to reject the blob).
    if out.len() >= 15 && out[8] == 0x2A && out[9] == 0x06 {
        let mut span = 0usize;
        let mut cur_val: u64 = 0;
        let mut valid_varint = false;
        for i in 0..5 {
            let b = out[10 + i];
            cur_val |= ((b & 0x7F) as u64) << (i * 7);
            span = i + 1;
            if (b & 0x80) == 0 {
                valid_varint = true;
                break;
            }
        }
        if valid_varint && span >= 1 {
            let max_for_span = (1u64 << (span * 7)).saturating_sub(1);
            let now_ts = now_unix_secs().min(max_for_span);
            let mut next_val = cur_val.saturating_add(1).max(now_ts);
            if next_val > max_for_span {
                next_val = cur_val.saturating_add(1).min(max_for_span);
            }
            for i in 0..span {
                let mut byte = ((next_val >> (i * 7)) & 0x7F) as u8;
                if i + 1 < span {
                    byte |= 0x80;
                }
                out[10 + i] = byte;
            }
            return;
        }
    }

    // Fallback for minimal synthetic test blobs without CloudStore `2A 06` header
    for idx in 10..15 {
        if let Some(b) = out.get_mut(idx) {
            if *b != 0xFF {
                *b = b.wrapping_add(1);
                break;
            } else {
                *b = 0;
            }
        }
    }
}

/// Strictly increments the inner Bond `C6 14 <LEB128>` transition timestamp in-place
/// (preserving varint byte span so inner Bond length never shifts).
fn bump_inner_transition_timestamp(out: &mut [u8], search_from: usize) {
    if out.len() < search_from + 4 {
        return;
    }
    for i in search_from..out.len().saturating_sub(3) {
        if out[i] == 0xC6 && out[i + 1] == 0x14 {
            let start = i + 2;
            let mut span = 0usize;
            let mut val: u64 = 0;
            let mut valid = false;
            for k in 0..9 {
                if start + k >= out.len() {
                    break;
                }
                let b = out[start + k];
                val |= ((b & 0x7F) as u64) << (k * 7);
                span = k + 1;
                if (b & 0x80) == 0 {
                    valid = true;
                    break;
                }
            }
            if valid && span >= 1 {
                let max_for_span = if span >= 9 {
                    u64::MAX >> 1
                } else {
                    (1u64 << (span * 7)).saturating_sub(1)
                };
                let next_val = val.saturating_add(1).min(max_for_span);
                for k in 0..span {
                    let mut byte = ((next_val >> (k * 7)) & 0x7F) as u8;
                    if k + 1 < span {
                        byte |= 0x80;
                    }
                    out[start + k] = byte;
                }
            }
            break;
        }
    }
}

pub fn parse_night_light_enabled(data: &[u8]) -> Option<bool> {
    if let Some((_, payload_start)) = find_cloudstore_inner_bond(data) {
        if payload_start + 2 <= data.len() {
            return Some(data[payload_start] == 0x10 && data[payload_start + 1] == 0x00);
        }
        return Some(false);
    }
    // Backwards-compatible fallback for minimal/synthetic blobs without Bond header
    if data.len() > 24 && data[18] == 0x15 {
        Some(true)
    } else if data.len() > 18 && data[18] == 0x13 {
        Some(false)
    } else {
        None
    }
}

pub fn set_night_light_blob(data: &[u8], desired_on: bool) -> Option<(Vec<u8>, bool)> {
    let currently_on = parse_night_light_enabled(data)?;
    if currently_on == desired_on {
        return Some((data.to_vec(), desired_on));
    }
    if let Some((len_idx, payload_start)) = find_cloudstore_inner_bond(data) {
        let mut out = if currently_on {
            if payload_start + 2 > data.len() {
                return None;
            }
            let mut v = Vec::with_capacity(data.len() - 2);
            v.extend_from_slice(&data[..payload_start]);
            v.extend_from_slice(&data[payload_start + 2..]);
            if let Some(lb) = v.get_mut(len_idx) {
                *lb = lb.saturating_sub(2);
            }
            v
        } else {
            let mut v = Vec::with_capacity(data.len() + 2);
            v.extend_from_slice(&data[..payload_start]);
            v.extend_from_slice(&[0x10, 0x00]);
            v.extend_from_slice(&data[payload_start..]);
            if let Some(lb) = v.get_mut(len_idx) {
                *lb = lb.saturating_add(2);
            }
            v
        };
        bump_cloudstore_timestamp(&mut out);
        bump_inner_transition_timestamp(&mut out, payload_start);
        return Some((out, desired_on));
    }

    // Legacy offset-18/23 path (unit tests & older synthetic blobs)
    let mut out = if currently_on {
        if data.len() < 25 {
            return None;
        }
        let mut v = Vec::with_capacity(data.len() - 2);
        v.extend_from_slice(&data[..23]);
        v.extend_from_slice(&data[25..]);
        v[18] = 0x13;
        v
    } else {
        if data.len() < 23 {
            return None;
        }
        let mut v = Vec::with_capacity(data.len() + 2);
        v.extend_from_slice(&data[..23]);
        v.extend_from_slice(&[0x10, 0x00]);
        v.extend_from_slice(&data[23..]);
        v[18] = 0x15;
        v
    };
    bump_cloudstore_timestamp(&mut out);
    Some((out, desired_on))
}

pub fn toggle_night_light_blob(data: &[u8]) -> Option<(Vec<u8>, bool)> {
    let currently_on = parse_night_light_enabled(data)?;
    set_night_light_blob(data, !currently_on)
}

/// Parses Kelvin temperature (`1200..=6500`) from a `bluelightreduction.settings` CloudStore blob.
pub fn parse_night_light_kelvin_blob(data: &[u8]) -> Option<u32> {
    if data.len() < 4 {
        return None;
    }
    for i in 0..=data.len().saturating_sub(4) {
        if data[i] == 0xCF && data[i + 1] == 0x28 {
            let b0 = data[i + 2];
            let b1 = data[i + 3];
            let kelvin = (((b0 & 0x7F) >> 1) as u32) | ((b1 as u32) << 6);
            if (800..=7000).contains(&kelvin) {
                return Some(kelvin.clamp(NIGHT_LIGHT_MIN_KELVIN, NIGHT_LIGHT_MAX_KELVIN));
            }
        }
    }
    None
}

/// Patches Kelvin temperature (`1200..=6500`) inside a `bluelightreduction.settings` CloudStore blob.
pub fn patch_night_light_kelvin_blob(data: &[u8], kelvin: u32) -> Option<Vec<u8>> {
    let k = kelvin.clamp(NIGHT_LIGHT_MIN_KELVIN, NIGHT_LIGHT_MAX_KELVIN);
    let b0 = (((k & 0x3F) << 1) | 0x80) as u8;
    let b1 = ((k >> 6) & 0xFF) as u8;

    let mut out = data.to_vec();
    // 1. Update existing `0xCF, 0x28, b0, b1` in place without shifting any other Bond fields
    for i in 0..=out.len().saturating_sub(4) {
        if out[i] == 0xCF && out[i + 1] == 0x28 {
            out[i + 2] = b0;
            out[i + 3] = b1;
            bump_cloudstore_timestamp(&mut out);
            return Some(out);
        }
    }
    // 2. If `0xCF, 0x28` is not yet present, insert right before trailing Bond terminators
    if let Some((len_idx, _)) = find_cloudstore_inner_bond(&out) {
        let mut insert_pos = out.len();
        while insert_pos > len_idx + 5 && out[insert_pos - 1] == 0x00 {
            insert_pos -= 1;
            if out.len() - insert_pos >= 2 {
                break;
            }
        }
        let mut v = Vec::with_capacity(out.len() + 4);
        v.extend_from_slice(&out[..insert_pos]);
        v.extend_from_slice(&[0xCF, 0x28, b0, b1]);
        v.extend_from_slice(&out[insert_pos..]);
        if let Some(lb) = v.get_mut(len_idx) {
            *lb = lb.saturating_add(4);
        }
        bump_cloudstore_timestamp(&mut v);
        return Some(v);
    }
    None
}

fn read_cloudstore_data(subkey: PCWSTR) -> Option<Vec<u8>> {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut byte_len = 0u32;
        if RegQueryValueExW(hkey, w!("Data"), None, None, None, Some(&mut byte_len)).is_err()
            || byte_len == 0
            || byte_len > 4096
        {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u8; byte_len as usize];
        let ok = RegQueryValueExW(
            hkey,
            w!("Data"),
            None,
            None,
            Some(buf.as_mut_ptr()),
            Some(&mut byte_len),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok {
            buf.truncate(byte_len as usize);
            Some(buf)
        } else {
            None
        }
    }
}

fn write_cloudstore_data(subkey: PCWSTR, data: &[u8]) -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let mut disp = Default::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            Some(&mut disp),
        )
        .is_err()
        {
            return false;
        }
        let wrote = RegSetValueExW(hkey, w!("Data"), 0, REG_BINARY, Some(data)).is_ok();
        if wrote {
            let _ = RegFlushKey(hkey);
        }
        let _ = RegCloseKey(hkey);
        wrote
    }
}

/// Returns `true` if Windows Night Light is available (all Windows 10 1809+ and Windows 11 builds).
pub fn is_night_light_supported() -> bool {
    get_windows_build_number() >= MIN_SUPPORTED_WINDOWS_BUILD
}

/// Reads Windows Night Light state from CloudStore registry (`Some(true/false)`, or `None` if unavailable).
pub fn is_night_light_enabled() -> Option<bool> {
    let _guard = NIGHT_LIGHT_LOCK.lock().ok();
    let buf = read_cloudstore_data(NIGHT_LIGHT_STATE_SUBKEY)?;
    parse_night_light_enabled(&buf)
}

fn set_night_light_enabled_locked(desired_on: bool) -> Option<bool> {
    if desired_on && read_cloudstore_data(NIGHT_LIGHT_SETTINGS_SUBKEY).is_none() {
        let default_settings = default_night_light_settings_blob(NIGHT_LIGHT_DEFAULT_KELVIN);
        let _ = write_cloudstore_data(NIGHT_LIGHT_SETTINGS_SUBKEY, &default_settings);
    }
    let buf = read_cloudstore_data(NIGHT_LIGHT_STATE_SUBKEY)
        .unwrap_or_else(default_night_light_state_blob);
    let (updated, next_state) = set_night_light_blob(&buf, desired_on)?;
    if write_cloudstore_data(NIGHT_LIGHT_STATE_SUBKEY, &updated) {
        Some(next_state)
    } else {
        None
    }
}

/// Sets Windows Night Light ON/OFF directly in CloudStore registry. Returns `Some(new_state)` on success.
pub fn set_night_light_enabled(desired_on: bool) -> Option<bool> {
    let _guard = NIGHT_LIGHT_LOCK.lock().ok();
    set_night_light_enabled_locked(desired_on)
}

/// Toggles Windows Night Light directly in CloudStore registry. Returns `Some(new_state)` on success.
pub fn toggle_night_light() -> Option<bool> {
    let _guard = NIGHT_LIGHT_LOCK.lock().ok();
    let buf = read_cloudstore_data(NIGHT_LIGHT_STATE_SUBKEY)
        .unwrap_or_else(default_night_light_state_blob);
    let (updated, next_state) = toggle_night_light_blob(&buf)?;
    if write_cloudstore_data(NIGHT_LIGHT_STATE_SUBKEY, &updated) {
        Some(next_state)
    } else {
        None
    }
}

/// Reads Windows Night Light strength (`0.0`..=`1.0`) and Kelvin temperature (`1200..=6500`).
pub fn get_night_light_strength() -> (f32, u32) {
    let _guard = NIGHT_LIGHT_LOCK.lock().ok();
    let kelvin = read_cloudstore_data(NIGHT_LIGHT_SETTINGS_SUBKEY)
        .and_then(|buf| parse_night_light_kelvin_blob(&buf))
        .unwrap_or(NIGHT_LIGHT_DEFAULT_KELVIN);
    (night_light_kelvin_to_strength(kelvin), kelvin)
}

/// Updates Windows Night Light strength (`0.0`..=`1.0`) directly in CloudStore `settings`.
pub fn set_night_light_strength(strength: f32) -> bool {
    set_night_light_strength_live(strength, false)
}

/// Updates Windows Night Light strength (`0.0`..=`1.0`) atomically in CloudStore `settings`,
/// optionally enabling Night Light immediately so the warmth change is visible live on screen.
pub fn set_night_light_strength_live(strength: f32, ensure_enabled: bool) -> bool {
    let _guard = NIGHT_LIGHT_LOCK.lock().ok();
    let kelvin = night_light_strength_to_kelvin(strength);
    let updated = match read_cloudstore_data(NIGHT_LIGHT_SETTINGS_SUBKEY) {
        Some(buf) => match patch_night_light_kelvin_blob(&buf, kelvin) {
            Some(v) => v,
            None => default_night_light_settings_blob(kelvin),
        },
        None => default_night_light_settings_blob(kelvin),
    };
    let wrote_settings = write_cloudstore_data(NIGHT_LIGHT_SETTINGS_SUBKEY, &updated);
    if ensure_enabled {
        let cur_on = read_cloudstore_data(NIGHT_LIGHT_STATE_SUBKEY)
            .and_then(|b| parse_night_light_enabled(&b))
            .unwrap_or(false);
        if !cur_on {
            let _ = set_night_light_enabled_locked(true);
        }
    }
    wrote_settings
}

fn find_primary_display_path_index(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
) -> Option<usize> {
    if paths.is_empty() {
        return None;
    }
    for (idx, path) in paths.iter().enumerate() {
        let mode_idx = unsafe { path.sourceInfo.Anonymous.modeInfoIdx };
        if mode_idx != u32::MAX {
            if let Some(mode) = modes.get(mode_idx as usize) {
                if mode.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE {
                    let pos = unsafe { mode.Anonymous.sourceMode.position };
                    if pos.x == 0 && pos.y == 0 {
                        return Some(idx);
                    }
                }
            }
        }
    }
    Some(0)
}

/// Returns `(hdr_supported, hdr_enabled)` on the primary display via `DisplayConfigGetDeviceInfo`.
pub fn get_primary_hdr_state() -> (bool, bool) {
    unsafe {
        let mut num_paths = 0u32;
        let mut num_modes = 0u32;
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut num_paths, &mut num_modes)
            .is_err()
        {
            return (false, false);
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths.max(1) as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes.max(1) as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut num_paths,
            paths.as_mut_ptr(),
            &mut num_modes,
            modes.as_mut_ptr(),
            None,
        )
        .is_err()
        {
            return (false, false);
        }
        let active_paths = &paths[..num_paths as usize];
        let active_modes = &modes[..num_modes as usize];
        let primary_idx = find_primary_display_path_index(active_paths, active_modes);
        for idx in primary_idx
            .into_iter()
            .chain((0..active_paths.len()).filter(move |&i| Some(i) != primary_idx))
        {
            let path = &active_paths[idx];
            let mut info = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
            info.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO,
                size: std::mem::size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            };
            if DisplayConfigGetDeviceInfo(&mut info.header) == 0 {
                let bits = info.Anonymous.value;
                let supported = (bits & 0x1) != 0;
                let enabled = (bits & 0x2) != 0;
                return (supported, enabled);
            }
        }
        (false, false)
    }
}

/// Enables or disables Windows HDR on the primary active display via `DisplayConfigSetDeviceInfo`.
pub fn set_primary_hdr_enabled(enabled: bool) -> bool {
    unsafe {
        let mut num_paths = 0u32;
        let mut num_modes = 0u32;
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut num_paths, &mut num_modes)
            .is_err()
        {
            return false;
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); num_paths.max(1) as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); num_modes.max(1) as usize];
        if QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut num_paths,
            paths.as_mut_ptr(),
            &mut num_modes,
            modes.as_mut_ptr(),
            None,
        )
        .is_err()
        {
            return false;
        }
        let active_paths = &paths[..num_paths as usize];
        let active_modes = &modes[..num_modes as usize];
        let primary_idx = find_primary_display_path_index(active_paths, active_modes);
        for idx in primary_idx
            .into_iter()
            .chain((0..active_paths.len()).filter(move |&i| Some(i) != primary_idx))
        {
            let path = &active_paths[idx];
            let mut set_hdr = DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE::default();
            set_hdr.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_SET_ADVANCED_COLOR_STATE,
                size: std::mem::size_of::<DISPLAYCONFIG_SET_ADVANCED_COLOR_STATE>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            };
            set_hdr.Anonymous.value = if enabled { 1 } else { 0 };
            if DisplayConfigSetDeviceInfo(&set_hdr.header) == 0 {
                return true;
            }
        }
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DisplayModeInfo {
    pub width: u32,
    pub height: u32,
    pub hz: u32,
    pub scale_pct: u32,
}

/// Sorts ascending, deduplicates, and collapses fractional duplicate pairs `n` & `n+1`
/// where `n` is in `[59, 119, 143, 239]` (dropping `n` unless `active_hz == n`).
pub fn normalize_refresh_rates(raw: &[u32], active_hz: u32) -> Vec<u32> {
    let mut rates = raw.to_vec();
    rates.sort_unstable();
    rates.dedup();
    const FRACTIONAL_BASES: [u32; 4] = [59, 119, 143, 239];
    let snapshot = rates.clone();
    rates.retain(|&hz| {
        !(FRACTIONAL_BASES.contains(&hz)
            && snapshot.binary_search(&(hz + 1)).is_ok()
            && active_hz != hz)
    });
    rates
}

/// Queries primary display resolution, refresh rate (Hz), DPI scaling %, and supported refresh rates.
pub fn get_current_display_info() -> (DisplayModeInfo, Vec<u32>) {
    unsafe {
        let mut cur = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        let mut dpi_x = 0u32;
        let mut dpi_y = 0u32;
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let dpi = if !hmon.is_invalid()
            && GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok()
            && dpi_x > 0
        {
            dpi_x
        } else {
            GetDpiForSystem()
        };
        let scale_pct = ((dpi as f32 / 96.0) * 100.0).round() as u32;
        if !EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut cur).as_bool() {
            return (
                DisplayModeInfo {
                    width: 0,
                    height: 0,
                    hz: 60,
                    scale_pct: scale_pct.max(100),
                },
                Vec::new(),
            );
        }
        let info = DisplayModeInfo {
            width: cur.dmPelsWidth,
            height: cur.dmPelsHeight,
            hz: cur.dmDisplayFrequency,
            scale_pct: scale_pct.max(100),
        };
        let mut raw_rates: Vec<u32> = Vec::new();
        let mut idx = 0u32;
        loop {
            let mut dm = DEVMODEW {
                dmSize: std::mem::size_of::<DEVMODEW>() as u16,
                ..Default::default()
            };
            if !EnumDisplaySettingsW(PCWSTR::null(), ENUM_DISPLAY_SETTINGS_MODE(idx), &mut dm)
                .as_bool()
            {
                break;
            }
            if dm.dmPelsWidth == info.width
                && dm.dmPelsHeight == info.height
                && dm.dmBitsPerPel == cur.dmBitsPerPel
                && dm.dmDisplayFrequency >= 24
            {
                raw_rates.push(dm.dmDisplayFrequency);
            }
            idx += 1;
            if idx > 2048 {
                break;
            }
        }
        let rates = normalize_refresh_rates(&raw_rates, info.hz);
        (info, rates)
    }
}

/// Switches the primary display refresh rate (`hz`) at the current resolution.
pub fn set_display_refresh_rate(hz: u32) -> bool {
    if hz < 24 {
        return false;
    }
    unsafe {
        let mut dm = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if !EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut dm).as_bool() {
            return false;
        }
        dm.dmDisplayFrequency = hz;
        dm.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT | DM_BITSPERPEL | DM_DISPLAYFREQUENCY;
        ChangeDisplaySettingsExW(
            PCWSTR::null(),
            Some(&dm),
            HWND::default(),
            CDS_UPDATEREGISTRY,
            None,
        ) == DISP_CHANGE_SUCCESSFUL
    }
}

pub fn open_hdr_settings() {
    shell_exec("open", "ms-settings:display-advancedgraphics", "");
}

pub fn open_focus_assist() {
    shell_exec("open", "ms-settings:quiethours", "");
}

const FOCUS_NOTIF_SUBKEY: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings");
const FOCUS_TOASTS_VALUE: PCWSTR = w!("NOC_GLOBAL_SETTING_TOASTS_ENABLED");

/// Returns `true` on Windows 10/11 when the Notifications Settings registry key is accessible or creatable.
pub fn is_focus_dnd_supported() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            FOCUS_NOTIF_SUBKEY,
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_ok()
        {
            let _ = RegCloseKey(hkey);
            return true;
        }
        let mut disp = Default::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            FOCUS_NOTIF_SUBKEY,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_READ | KEY_WRITE,
            None,
            &mut hkey,
            Some(&mut disp),
        )
        .is_ok()
        {
            let _ = RegCloseKey(hkey);
            return true;
        }
        false
    }
}

/// Returns `true` when global toast notifications are disabled (`NOC_GLOBAL_SETTING_TOASTS_ENABLED == 0`).
pub fn is_focus_dnd_active() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            FOCUS_NOTIF_SUBKEY,
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let mut val: u32 = 1;
        let mut size = std::mem::size_of::<u32>() as u32;
        let ok = RegQueryValueExW(
            hkey,
            FOCUS_TOASTS_VALUE,
            None,
            None,
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok && val == 0
    }
}

/// Enables (`active = true`, value `0`) or disables (`active = false`, value `1`) Windows Focus / DND toast suppression.
pub fn set_focus_dnd_active(active: bool) -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let mut disp = Default::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            FOCUS_NOTIF_SUBKEY,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            Some(&mut disp),
        )
        .is_err()
        {
            return false;
        }
        let val: u32 = if active { 0 } else { 1 };
        let bytes = val.to_le_bytes();
        let wrote = RegSetValueExW(hkey, FOCUS_TOASTS_VALUE, 0, REG_DWORD, Some(&bytes)).is_ok();
        let _ = RegCloseKey(hkey);
        if wrote {
            let area = w!("Notifications");
            let _ = SendNotifyMessageW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(area.as_ptr() as isize),
            );
        }
        wrote
    }
}

pub fn open_hotspot_settings() {
    shell_exec("open", "ms-settings:network-mobilehotspot", "");
}

pub fn open_camera_settings() {
    shell_exec("open", "ms-settings:camera", "");
}

pub fn open_camera_app() {
    shell_exec("open", "microsoft.windows.camera:", "");
}

pub fn open_location_privacy_settings() {
    shell_exec("open", "ms-settings:privacy-location", "");
}

pub fn open_airplane_mode_settings() {
    shell_exec("open", "ms-settings:network-airplanemode", "");
}

pub fn open_accessibility_settings() {
    shell_exec("open", "ms-settings:easeofaccess", "");
}

pub fn open_color_filters_settings() {
    shell_exec("open", "ms-settings:easeofaccess-colorfilter", "");
}

pub fn open_high_contrast_settings() {
    shell_exec("open", "ms-settings:easeofaccess-highcontrast", "");
}

pub fn open_captions_settings() {
    shell_exec("open", "ms-settings:easeofaccess-closedcaptioning", "");
}

pub fn open_narrator_settings() {
    shell_exec("open", "ms-settings:easeofaccess-narrator", "");
}

pub fn launch_magnifier() {
    let exe = sys32_exe("Magnify.exe");
    shell_exec("open", &exe, "");
}

pub fn is_magnifier_running() -> bool {
    unsafe {
        FindWindowW(w!("MagUIClass"), PCWSTR::null())
            .map(|h| !h.0.is_null())
            .unwrap_or(false)
            || FindWindowW(w!("Screen Magnifier Window"), PCWSTR::null())
                .map(|h| !h.0.is_null())
                .unwrap_or(false)
    }
}

pub fn toggle_magnifier() -> bool {
    if is_magnifier_running() {
        send_key_chord(VK_LWIN, VK_ESCAPE);
        false
    } else {
        launch_magnifier();
        true
    }
}

pub fn is_live_captions_running() -> bool {
    unsafe {
        FindWindowW(w!("LiveCaptionsDesktopWindow"), PCWSTR::null())
            .map(|h| !h.0.is_null())
            .unwrap_or(false)
    }
}

pub fn toggle_live_captions() -> bool {
    if get_windows_build_number() >= 22621 {
        let was = is_live_captions_running();
        send_win_ctrl_vk(b'L' as u16);
        !was
    } else {
        open_captions_settings();
        false
    }
}

pub fn is_high_contrast_enabled() -> bool {
    unsafe {
        let mut hc = HIGHCONTRASTW {
            cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        if SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some(&mut hc as *mut _ as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            return (hc.dwFlags & HCF_HIGHCONTRASTON) != HIGHCONTRASTW_FLAGS(0);
        }
    }
    false
}

pub fn toggle_high_contrast() -> bool {
    unsafe {
        let mut hc = HIGHCONTRASTW {
            cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        let _ = SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some(&mut hc as *mut _ as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let enable = (hc.dwFlags & HCF_HIGHCONTRASTON) == HIGHCONTRASTW_FLAGS(0);
        if enable {
            hc.dwFlags |= HCF_HIGHCONTRASTON;
        } else {
            hc.dwFlags &= !HCF_HIGHCONTRASTON;
        }
        if SystemParametersInfoW(
            SPI_SETHIGHCONTRAST,
            hc.cbSize,
            Some(&mut hc as *mut _ as *mut core::ffi::c_void),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .is_ok()
        {
            return enable;
        }
        open_high_contrast_settings();
        enable
    }
}

pub fn is_narrator_running() -> bool {
    unsafe {
        FindWindowW(w!("NarratorHelperWindow"), PCWSTR::null())
            .map(|h| !h.0.is_null())
            .unwrap_or(false)
    }
}

pub fn toggle_narrator() -> bool {
    let was = is_narrator_running();
    send_win_ctrl_vk(VK_RETURN.0);
    !was
}

pub fn is_osk_running() -> bool {
    unsafe {
        FindWindowW(w!("OSKMainClass"), PCWSTR::null())
            .map(|h| !h.0.is_null())
            .unwrap_or(false)
            || FindWindowW(w!("IPTip_Main_Window"), PCWSTR::null())
                .map(|h| !h.0.is_null())
                .unwrap_or(false)
    }
}

pub fn toggle_osk() -> bool {
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("OSKMainClass"), PCWSTR::null()) {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                return false;
            }
        }
    }
    open_osk();
    true
}

pub fn toggle_color_filters() -> bool {
    let was = is_color_filters_enabled();
    unsafe {
        let mut hkey = HKEY::default();
        let mut disp = Default::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\ColorFiltering"),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            Some(&mut disp),
        )
        .is_ok()
        {
            let hot_bytes = 1u32.to_le_bytes();
            let _ = RegSetValueExW(hkey, w!("HotkeyEnabled"), 0, REG_DWORD, Some(&hot_bytes));
            let _ = RegCloseKey(hkey);
        }
    }
    send_win_ctrl_vk(b'C' as u16);
    !was
}

pub fn is_airplane_mode_enabled() -> bool {
    read_reg_dword(
        HKEY_LOCAL_MACHINE,
        w!(r"SYSTEM\CurrentControlSet\Control\RadioManagement\SystemRadioState"),
        w!(""),
    )
    .map(|v| v == 1)
    .unwrap_or(false)
}

pub fn is_color_filters_enabled() -> bool {
    read_reg_dword(
        HKEY_CURRENT_USER,
        w!(r"Software\Microsoft\ColorFiltering"),
        w!("Active"),
    )
    .map(|v| v == 1)
    .unwrap_or(false)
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

/// Sends `Ctrl + <vk>` to the currently focused window (used by adaptive TopBar menus).
pub fn send_ctrl_vk(vk: u16) {
    send_key_chord(VK_CONTROL, VIRTUAL_KEY(vk));
}

/// Sends `Ctrl + Shift + <vk>` to the currently focused window.
pub fn send_ctrl_shift_vk(vk: u16) {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_CONTROL,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_SHIFT,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_SHIFT,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_CONTROL,
                    dwFlags: KEYEVENTF_KEYUP,
                    ..Default::default()
                },
            },
        },
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

// --- Autostart Registry Management ---

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutostartStatus {
    Disabled,
    Enabled,
    DisabledByTaskManager,
    PathMissing(String),
    PathMismatch { registered: String, current: String },
}

/// Extracts the executable path from a Windows `HKCU\...\Run` command line,
/// supporting both quoted (`"C:\Dir Name\app.exe" --flag`) and unquoted forms.
pub fn parse_autostart_exe_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let exe_str = if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        &rest[..end]
    } else {
        let lower = trimmed.to_ascii_lowercase();
        if let Some(pos) = lower.find(".exe") {
            &trimmed[..pos + 4]
        } else {
            trimmed.split_whitespace().next()?
        }
    };
    let exe_str = exe_str.trim();
    (!exe_str.is_empty()).then(|| PathBuf::from(exe_str))
}

/// Evaluates a Windows `StartupApproved\Run` `REG_BINARY` blob.
/// Missing/empty blobs mean enabled; even first byte (`0x02`, `0x06`, `0x00`) = enabled,
/// odd first byte (`0x03`, `0x01`, `0x07`, ...) = disabled in Task Manager / Settings.
pub fn is_startup_approved_enabled(bytes: &[u8]) -> bool {
    bytes.is_empty() || (bytes[0] & 1) == 0
}

fn normalize_win_path_key(p: &Path) -> String {
    let raw = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let s = raw.to_string_lossy();
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    stripped.replace('/', "\\").to_ascii_lowercase()
}

pub fn paths_match_exe(registered: &Path, current: &Path) -> bool {
    normalize_win_path_key(registered) == normalize_win_path_key(current)
}

fn read_startup_approved_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            STARTUP_APPROVED_RUN_SUBKEY,
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return true;
        }
        let mut buf = [0u8; 32];
        let mut sz = buf.len() as u32;
        let ok = RegQueryValueExW(
            hkey,
            RUN_VALUE_NAME,
            None,
            None,
            Some(buf.as_mut_ptr()),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok {
            let len = (sz as usize).min(buf.len());
            is_startup_approved_enabled(&buf[..len])
        } else {
            true
        }
    }
}

fn write_startup_approved_state(enabled: bool) {
    unsafe {
        let mut hkey = HKEY::default();
        if enabled {
            let mut disp = Default::default();
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                STARTUP_APPROVED_RUN_SUBKEY,
                0,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hkey,
                Some(&mut disp),
            )
            .is_ok()
            {
                let blob: [u8; 12] = [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
                let _ = RegSetValueExW(hkey, RUN_VALUE_NAME, 0, REG_BINARY, Some(&blob));
                let _ = RegCloseKey(hkey);
            }
        } else if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            STARTUP_APPROVED_RUN_SUBKEY,
            0,
            KEY_WRITE,
            &mut hkey,
        )
        .is_ok()
        {
            let _ = RegDeleteValueW(hkey, RUN_VALUE_NAME);
            let _ = RegCloseKey(hkey);
        }
    }
}

/// Inspects `HKCU\...\Run\GlassShell`, `StartupApproved\Run`, file existence, and path match
/// against the running executable so the UI never shows a false-positive enabled state.
pub fn diagnose_autostart_status() -> AutostartStatus {
    let Some(raw) = read_run_autostart_value() else {
        return AutostartStatus::Disabled;
    };
    if !is_owned_autostart_value(&raw) {
        return AutostartStatus::Disabled;
    }
    let Some(reg_path) = parse_autostart_exe_path(&raw) else {
        return AutostartStatus::PathMissing(raw);
    };
    if !reg_path.exists() {
        return AutostartStatus::PathMissing(reg_path.display().to_string());
    }
    if let Ok(cur_exe) = std::env::current_exe() {
        if !paths_match_exe(&reg_path, &cur_exe) {
            return AutostartStatus::PathMismatch {
                registered: reg_path.display().to_string(),
                current: cur_exe.display().to_string(),
            };
        }
    }
    if !read_startup_approved_enabled() {
        return AutostartStatus::DisabledByTaskManager;
    }
    AutostartStatus::Enabled
}

pub fn is_autostart_enabled() -> bool {
    matches!(diagnose_autostart_status(), AutostartStatus::Enabled)
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let exe_opt = if enabled {
        Some(std::env::current_exe().map_err(|e| e.to_string())?)
    } else {
        None
    };
    unsafe {
        let mut hkey = HKEY::default();
        RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_WRITE, &mut hkey)
            .ok()
            .map_err(|e| format!("RegOpenKeyExW failed: {e}"))?;

        let result = if let Some(exe) = exe_opt {
            let cmdline = format!("\"{}\" --autostart", exe.display());
            let wide = to_wide(&cmdline);
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            RegSetValueExW(hkey, RUN_VALUE_NAME, 0, REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| format!("RegSetValueExW failed: {e}"))
        } else {
            let _ = RegDeleteValueW(hkey, RUN_VALUE_NAME);
            Ok(())
        };

        let _ = RegCloseKey(hkey);
        if result.is_ok() {
            write_startup_approved_state(enabled);
        }
        result
    }
}

pub fn is_owned_autostart_value(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }
    trimmed.to_ascii_lowercase().contains("glass_shell.exe")
}

/// Formats the HKCU Desktop context menu shell command invoking GlassShell Settings.
pub fn format_desktop_context_menu_command(exe: &Path) -> String {
    format!("\"{}\" --open-settings", exe.display())
}

/// Formats the HKCU Desktop context menu icon reference pointing to the standalone exe icon.
pub fn format_desktop_context_menu_icon(exe: &Path) -> String {
    format!("\"{}\",0", exe.display())
}

struct OwnedRegKey(HKEY);
impl Drop for OwnedRegKey {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Key handle is owned exclusively by this guard.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

fn write_reg_sz(hkey: HKEY, name: Option<PCWSTR>, value: &str) -> Result<(), String> {
    let wide = to_wide(value);
    // SAFETY: `wide` is null-terminated UTF-16 and lives for the duration of `RegSetValueExW`.
    unsafe {
        let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
        RegSetValueExW(hkey, name.unwrap_or(PCWSTR::null()), 0, REG_SZ, Some(bytes))
            .ok()
            .map_err(|e| format!("RegSetValueExW failed: {e}"))
    }
}

/// Returns `true` when the per-user HKCU Desktop right-click menu entry for GlassShell Settings
/// exists and points to a `glass_shell.exe --open-settings` command.
pub fn is_desktop_context_menu_enabled() -> bool {
    // SAFETY: Read-only HKCU probe; handle always released by `OwnedRegKey`.
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            DESKTOP_CTX_CMD_SUBKEY,
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let _guard = OwnedRegKey(hkey);
        let mut buf = vec![0u16; 520];
        let mut sz = (buf.len() * 2) as u32;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR::null(),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        if !ok || sz < 2 {
            return false;
        }
        let end = (sz as usize / 2).min(buf.len());
        let val = String::from_utf16_lossy(&buf[..end]);
        let trimmed = val.trim_matches('\0');
        is_owned_autostart_value(trimmed) && trimmed.contains("--open-settings")
    }
}

/// Registers or removes the per-user `GlassShell Settings` entry in the Windows Desktop
/// background right-click menu (`HKCU\Software\Classes\DesktopBackground\Shell\...`, zero admin).
pub fn set_desktop_context_menu_enabled(enabled: bool) -> Result<(), String> {
    if !enabled {
        // SAFETY: Deletes only GlassShell's own HKCU desktop shell subkey tree.
        unsafe {
            let status = RegDeleteTreeW(HKEY_CURRENT_USER, DESKTOP_CTX_SUBKEY);
            if status == ERROR_SUCCESS || status == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND
            {
                return Ok(());
            }
            return Err(format!("RegDeleteTreeW failed: {status:?}"));
        }
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let icon = format_desktop_context_menu_icon(&exe);
    let cmd = format_desktop_context_menu_command(&exe);
    // SAFETY: Creates only GlassShell's own HKCU subkeys; guards close every handle on all paths.
    unsafe {
        let mut root_key = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            DESKTOP_CTX_SUBKEY,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut root_key,
            None,
        )
        .ok()
        .map_err(|e| format!("RegCreateKeyExW root failed: {e}"))?;
        let _root_guard = OwnedRegKey(root_key);
        write_reg_sz(root_key, None, "GlassShell Settings")?;
        write_reg_sz(root_key, Some(w!("Icon")), &icon)?;
        write_reg_sz(root_key, Some(w!("Position")), "Bottom")?;

        let mut cmd_key = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            DESKTOP_CTX_CMD_SUBKEY,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut cmd_key,
            None,
        )
        .ok()
        .map_err(|e| format!("RegCreateKeyExW command failed: {e}"))?;
        let _cmd_guard = OwnedRegKey(cmd_key);
        write_reg_sz(cmd_key, None, &cmd)?;
        Ok(())
    }
}

fn read_run_autostart_value() -> Option<String> {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut buf = vec![0u16; 520];
        let mut sz = (buf.len() * 2) as u32;
        let ok = RegQueryValueExW(
            hkey,
            RUN_VALUE_NAME,
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok && sz >= 2 {
            let end = (sz as usize / 2).min(buf.len());
            let s = String::from_utf16_lossy(&buf[..end])
                .trim_matches('\0')
                .to_string();
            (!s.is_empty()).then_some(s)
        } else {
            None
        }
    }
}

pub fn remove_all_registry_entries() {
    unsafe {
        if let Some(val) = read_run_autostart_value() {
            if is_owned_autostart_value(&val) {
                let mut hkey = HKEY::default();
                if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_WRITE, &mut hkey).is_ok() {
                    let _ = RegDeleteValueW(hkey, RUN_VALUE_NAME);
                    let _ = RegCloseKey(hkey);
                }
                write_startup_approved_state(false);
            }
        }
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, APP_REG_SUBKEY);
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, DESKTOP_CTX_SUBKEY);
    }
}

/// Complete, zero-trace uninstaller:
/// - Restores Windows Taskbar & Desktop WorkArea
/// - Removes autostart & all GlassShell registry keys
/// - Deletes `%APPDATA%\GlassShell` and `%LOCALAPPDATA%\GlassShell`
/// - Optionally schedules clean self-deletion of the executable after exit
#[derive(Debug, Clone)]
pub struct UninstallReport {
    pub taskbar_restored: bool,
    pub work_area_reset: bool,
    pub registry_cleaned: bool,
    pub appdata_removed: bool,
    pub local_data_removed: bool,
    pub exe_deletion_scheduled: bool,
}

pub fn clean_uninstall(delete_exe: bool) -> UninstallReport {
    if glass_core::paths::data_dir().join("identity").exists() {
        let _ = crate::notification_bridge::unregister_sparse_package_identity();
    }
    let rep = perform_safe_cleanup(
        &CleanupOptions {
            clear_cache: true,
            clear_logs: true,
            clear_updates: true,
            remove_config_and_data: true,
            remove_legacy_appdata: true,
            remove_verified_registry: true,
            preserve_registry_backup: true,
            registry_backup_dir: None,
            export_backup_first: None,
            delete_exe,
        },
        None,
    );
    UninstallReport {
        taskbar_restored: true,
        work_area_reset: true,
        registry_cleaned: rep.failures.is_empty(),
        appdata_removed: rep.failures.is_empty(),
        local_data_removed: rep.failures.is_empty(),
        exe_deletion_scheduled: rep.exe_deletion_scheduled,
    }
}

// --- Hardware / OS Capability Detection, Explorer Helpers & Safe Granular Cleanup ---

#[derive(Debug, Clone)]
pub struct HardwareProfile {
    pub logical_cores: usize,
    pub total_ram_mb: u64,
    pub avail_ram_mb: u64,
    pub gpu_name: String,
    pub gpu_vram_mb: u64,
    pub is_software_warp_only: bool,
    pub os_reduced_motion: bool,
    pub os_dark_theme: bool,
}

pub fn is_os_reduced_motion_enabled() -> bool {
    unsafe {
        let mut anim_enabled: windows::Win32::Foundation::BOOL =
            windows::Win32::Foundation::BOOL(1);
        if SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut anim_enabled as *mut _ as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            return !anim_enabled.as_bool();
        }
    }
    false
}

pub fn is_windows_dark_theme_enabled() -> bool {
    let sub = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    read_reg_dword(HKEY_CURRENT_USER, sub, w!("AppsUseLightTheme"))
        .map(|v| v == 0)
        .unwrap_or(true)
}

/// Returns `false` when Windows Settings -> Accessibility/Personalization disables transparency
/// (`EnableTransparency == 0`). Defaults to `true` when the key is absent.
pub fn is_windows_transparency_enabled() -> bool {
    let sub = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    read_reg_dword(HKEY_CURRENT_USER, sub, w!("EnableTransparency"))
        .map(|v| v != 0)
        .unwrap_or(true)
}

/// Normalized (`0.0..=1.0`) RGBA snapshot of classic Win32 `GetSysColor` roles used when
/// Windows High Contrast mode is active.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SystemHighContrastColors {
    pub window_bg: [f32; 4],
    pub window_text: [f32; 4],
    pub highlight_bg: [f32; 4],
    pub highlight_text: [f32; 4],
    pub btn_face: [f32; 4],
    pub btn_text: [f32; 4],
    pub gray_text: [f32; 4],
    pub hotlight: [f32; 4],
}

fn colorref_to_rgba(c: u32) -> [f32; 4] {
    [
        (c & 0xFF) as f32 / 255.0,
        ((c >> 8) & 0xFF) as f32 / 255.0,
        ((c >> 16) & 0xFF) as f32 / 255.0,
        1.0,
    ]
}

/// Reads the live OS High Contrast palette via `GetSysColor`.
pub fn get_system_high_contrast_colors() -> SystemHighContrastColors {
    let sys = |idx: SYS_COLOR_INDEX| -> [f32; 4] {
        // SAFETY: `GetSysColor` is a pure read-only USER32 query taking a `SYS_COLOR_INDEX` enum.
        colorref_to_rgba(unsafe { GetSysColor(idx) })
    };
    SystemHighContrastColors {
        window_bg: sys(COLOR_WINDOW),
        window_text: sys(COLOR_WINDOWTEXT),
        highlight_bg: sys(COLOR_HIGHLIGHT),
        highlight_text: sys(COLOR_HIGHLIGHTTEXT),
        btn_face: sys(COLOR_BTNFACE),
        btn_text: sys(COLOR_BTNTEXT),
        gray_text: sys(COLOR_GRAYTEXT),
        hotlight: sys(COLOR_HOTLIGHT),
    }
}

/// Switches Windows Apps & System theme (Dark / Light) natively and broadcasts `ImmersiveColorSet`.
pub fn set_windows_dark_theme_enabled(dark: bool) -> bool {
    let sub = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let val: u32 = if dark { 0 } else { 1 };
    let bytes = val.to_le_bytes();
    unsafe {
        let mut hkey = HKEY::default();
        let mut disp = Default::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            Some(&mut disp),
        )
        .is_err()
        {
            return false;
        }
        let ok1 = RegSetValueExW(hkey, w!("AppsUseLightTheme"), 0, REG_DWORD, Some(&bytes)).is_ok();
        let ok2 =
            RegSetValueExW(hkey, w!("SystemUsesLightTheme"), 0, REG_DWORD, Some(&bytes)).is_ok();
        let _ = RegCloseKey(hkey);
        if ok1 || ok2 {
            let area = w!("ImmersiveColorSet");
            let _ = SendNotifyMessageW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(area.as_ptr() as isize),
            );
            true
        } else {
            false
        }
    }
}

pub fn detect_hardware_capabilities() -> HardwareProfile {
    let logical_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2);
    // SAFETY: Queries installed physical RAM (via SMBIOS) with fallback to OS-usable RAM
    // from `GlobalMemoryStatusEx` when firmware tables omit or disallow physical totals.
    let (total_ram_mb, avail_ram_mb) = unsafe {
        let mut phys_kb = 0u64;
        let phys_mb = if GetPhysicallyInstalledSystemMemory(&mut phys_kb).is_ok() && phys_kb > 0 {
            phys_kb / 1024
        } else {
            0
        };
        let mut ms = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let (usable_mb, avail_mb) = if GlobalMemoryStatusEx(&mut ms).is_ok() {
            (
                ms.ullTotalPhys / (1024 * 1024),
                ms.ullAvailPhys / (1024 * 1024),
            )
        } else {
            (0, 0)
        };
        (if phys_mb > 0 { phys_mb } else { usable_mb }, avail_mb)
    };

    let mut gpu_name = String::from("Microsoft Basic Render / WARP");
    let mut gpu_vram_mb = 0u64;
    let mut is_software_warp_only = true;
    unsafe {
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            let mut idx = 0u32;
            while let Ok(adapter) = factory.EnumAdapters1(idx) {
                idx += 1;
                if let Ok(desc) = adapter.GetDesc1() {
                    if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                        continue;
                    }
                    let end = desc
                        .Description
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(desc.Description.len());
                    let name = String::from_utf16_lossy(&desc.Description[..end])
                        .trim()
                        .to_string();
                    if !name.is_empty() {
                        gpu_name = name;
                        gpu_vram_mb = (desc.DedicatedVideoMemory as u64) / (1024 * 1024);
                        is_software_warp_only = false;
                        break;
                    }
                }
            }
        }
    }

    HardwareProfile {
        logical_cores,
        total_ram_mb,
        avail_ram_mb,
        gpu_name,
        gpu_vram_mb,
        is_software_warp_only,
        os_reduced_motion: is_os_reduced_motion_enabled(),
        os_dark_theme: is_windows_dark_theme_enabled(),
    }
}

/// Returns `true` if the optional `HKCU\Software\GlassShell` registry key currently exists.
pub fn has_app_registry_key() -> bool {
    // SAFETY: Read-only registry existence probe with immediate `RegCloseKey` cleanup.
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, APP_REG_SUBKEY, 0, KEY_READ, &mut hkey).is_ok() {
            let _ = RegCloseKey(hkey);
            true
        } else {
            false
        }
    }
}

/// Probes real hardware capabilities in <5 ms (zero PowerShell, zero Location prompt)
/// to build a safe, device-tailored first-run preset.
pub fn detect_device_preset_input() -> glass_core::DevicePresetInput {
    let hw = detect_hardware_capabilities();
    let has_battery = unsafe {
        let mut sps = SYSTEM_POWER_STATUS::default();
        GetSystemPowerStatus(&mut sps).is_ok()
            && sps.BatteryFlag != 255
            && (sps.BatteryFlag & 128) == 0
    };
    let net = crate::get_network_summary_no_location();
    let has_wifi = net.has_wifi_adapter;
    let has_ethernet = net.ethernet_connected;
    let has_bluetooth = crate::query_bluetooth_radio_state().0;
    let keyboard_layout_count = crate::list_installed_keyboard_layouts(0).len().max(1);
    let monitor_count = crate::enumerate_monitors().len().max(1);
    glass_core::DevicePresetInput {
        has_battery,
        has_wifi,
        has_ethernet,
        has_bluetooth,
        keyboard_layout_count,
        monitor_count,
        logical_cores: hw.logical_cores,
        total_ram_mb: hw.total_ram_mb,
        is_software_warp_only: hw.is_software_warp_only,
        os_dark_theme: hw.os_dark_theme,
        os_reduced_motion: hw.os_reduced_motion,
        gpu_name: hw.gpu_name,
    }
}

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
        open_folder_in_explorer(path);
    }
}

pub fn open_url_in_browser(url: &str) {
    if url.starts_with("https://") {
        shell_exec("open", url, "");
    }
}

#[derive(Debug, Clone)]
pub struct CleanupOptions {
    pub clear_cache: bool,
    pub clear_logs: bool,
    pub clear_updates: bool,
    pub remove_config_and_data: bool,
    pub remove_legacy_appdata: bool,
    pub remove_verified_registry: bool,
    pub preserve_registry_backup: bool,
    pub registry_backup_dir: Option<PathBuf>,
    pub export_backup_first: Option<PathBuf>,
    pub delete_exe: bool,
}

impl Default for CleanupOptions {
    fn default() -> Self {
        Self {
            clear_cache: false,
            clear_logs: false,
            clear_updates: false,
            remove_config_and_data: false,
            remove_legacy_appdata: false,
            remove_verified_registry: false,
            preserve_registry_backup: true,
            registry_backup_dir: None,
            export_backup_first: None,
            delete_exe: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CleanupReport {
    pub removed_items: Vec<String>,
    pub preserved_items: Vec<String>,
    pub registry_removed: Vec<String>,
    pub registry_backup_path: Option<PathBuf>,
    pub bytes_freed: u64,
    pub failures: Vec<String>,
    pub exe_deletion_scheduled: bool,
}

fn choose_surviving_registry_backup_dir(
    opts: &CleanupOptions,
    paths: &glass_core::paths::ResolvedPaths,
) -> PathBuf {
    if let Some(dir) = &opts.registry_backup_dir {
        return dir.clone();
    }
    if opts.remove_config_and_data {
        if let Some(export_dest) = &opts.export_backup_first {
            if let Some(parent) = export_dest.parent() {
                if !parent.as_os_str().is_empty()
                    && !parent.starts_with(&paths.data_dir)
                    && glass_core::paths::is_dir_writable(parent)
                {
                    return parent.to_path_buf();
                }
            }
        }
        if !opts.delete_exe {
            let sibling = paths.exe_dir.join("GlassShell-Registry-Backup");
            if !sibling.starts_with(&paths.data_dir) && glass_core::paths::is_dir_writable(&sibling)
            {
                return sibling;
            }
        }
        return std::env::temp_dir().join("GlassShell-Registry-Backup");
    }
    paths.backups_dir()
}

fn write_registry_backup_file(
    autostart_val: &str,
    opts: &CleanupOptions,
    paths: &glass_core::paths::ResolvedPaths,
) -> Option<PathBuf> {
    let bak_dir = choose_surviving_registry_backup_dir(opts, paths);
    if fs::create_dir_all(&bak_dir).is_err() {
        return None;
    }
    let dest = bak_dir.join("GlassShell-registry-backup.reg");
    let escaped = autostart_val.replace('\\', "\\\\").replace('"', "\\\"");
    let content = format!(
        "Windows Registry Editor Version 5.00\r\n\r\n\
         ; Preserved verified GlassShell registry entries before cleanup\r\n\
         [HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run]\r\n\
         \"GlassShell\"=\"{escaped}\"\r\n\r\n\
         ; Optional metadata key (re-created only if used)\r\n\
         ; [HKEY_CURRENT_USER\\Software\\GlassShell]\r\n"
    );
    fs::write(&dest, content).ok().map(|_| dest)
}

const MAX_CLEANUP_WALK_DEPTH: usize = 64;

#[cfg(windows)]
fn is_reparse_directory_attrs(attrs: u32) -> bool {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0010;
    (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 && (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0
}

fn is_symlink_or_junction(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if is_reparse_directory_attrs(meta.file_attributes()) {
            return true;
        }
    }
    false
}

fn is_dir_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0010;
        (meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_dir()
    }
}

fn unlink_symlink_or_junction(
    path: &Path,
    meta: &fs::Metadata,
    failures: &mut Vec<String>,
) -> bool {
    let res = if is_dir_link(meta) {
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    };
    if let Err(e) = res {
        failures.push(format!("{}: {e}", path.display()));
        false
    } else {
        true
    }
}

pub(crate) fn remove_dir_best_effort(
    dir: &Path,
    bytes_freed: &mut u64,
    failures: &mut Vec<String>,
) -> bool {
    remove_dir_best_effort_inner(dir, bytes_freed, failures, 0)
}

fn remove_dir_best_effort_inner(
    dir: &Path,
    bytes_freed: &mut u64,
    failures: &mut Vec<String>,
    depth: usize,
) -> bool {
    if depth > MAX_CLEANUP_WALK_DEPTH {
        failures.push(format!(
            "{}: maximum directory depth exceeded",
            dir.display()
        ));
        return false;
    }
    let meta = match fs::symlink_metadata(dir) {
        Ok(m) => m,
        Err(e) => {
            failures.push(format!("{}: {e}", dir.display()));
            return false;
        }
    };
    if is_symlink_or_junction(&meta) {
        return unlink_symlink_or_junction(dir, &meta, failures);
    }
    if !meta.is_dir() {
        return match fs::remove_file(dir) {
            Ok(()) => {
                *bytes_freed = bytes_freed.saturating_add(meta.len());
                true
            }
            Err(e) => {
                failures.push(format!("{}: {e}", dir.display()));
                false
            }
        };
    }

    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => {
            failures.push(format!("{}: {e}", dir.display()));
            return false;
        }
    };

    let mut all_ok = true;
    for entry in rd.flatten() {
        let p = entry.path();
        let em = match fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(e) => {
                all_ok = false;
                failures.push(format!("{}: {e}", p.display()));
                continue;
            }
        };
        if is_symlink_or_junction(&em) {
            if !unlink_symlink_or_junction(&p, &em, failures) {
                all_ok = false;
            }
        } else if em.is_dir() {
            if !remove_dir_best_effort_inner(&p, bytes_freed, failures, depth + 1) {
                all_ok = false;
            }
        } else {
            let sz = em.len();
            match fs::remove_file(&p) {
                Ok(()) => *bytes_freed = bytes_freed.saturating_add(sz),
                Err(e) => {
                    all_ok = false;
                    failures.push(format!("{}: {e}", p.display()));
                }
            }
        }
    }
    if all_ok {
        if let Err(e) = fs::remove_dir(dir) {
            all_ok = false;
            failures.push(format!("{}: {e}", dir.display()));
        }
    }
    all_ok
}

fn build_self_delete_command(exe: &Path, pid: u32) -> Command {
    let mut cmd = Command::new(pwsh_51_exe());
    cmd.env("GLASS_SELF_EXE", exe)
        .env("GLASS_SELF_PID", pid.to_string())
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            "$p = $env:GLASS_SELF_EXE; if (-not $p) { exit 0 }; $pidNum = 0; if ([int]::TryParse($env:GLASS_SELF_PID, [ref]$pidNum) -and $pidNum -gt 0) { try { Wait-Process -Id $pidNum -Timeout 10 -ErrorAction SilentlyContinue } catch {} }; for ($i = 0; $i -lt 10; $i++) { if (-not (Test-Path -LiteralPath $p)) { exit 0 }; try { Remove-Item -LiteralPath $p -Force -ErrorAction Stop; exit 0 } catch { Start-Sleep -Milliseconds 400 } }",
        ])
        .creation_flags(CREATE_NO_WINDOW.0);
    cmd
}

pub fn perform_safe_cleanup(
    opts: &CleanupOptions,
    current_cfg: Option<&AppConfig>,
) -> CleanupReport {
    let paths = glass_core::paths::current_paths();
    perform_safe_cleanup_with_paths(opts, current_cfg, &paths, true)
}

pub fn perform_safe_cleanup_with_paths(
    opts: &CleanupOptions,
    current_cfg: Option<&AppConfig>,
    paths: &glass_core::paths::ResolvedPaths,
    apply_live_os_ops: bool,
) -> CleanupReport {
    perform_safe_cleanup_internal(opts, current_cfg, paths, apply_live_os_ops, None)
}

fn perform_safe_cleanup_internal(
    opts: &CleanupOptions,
    current_cfg: Option<&AppConfig>,
    paths: &glass_core::paths::ResolvedPaths,
    apply_live_os_ops: bool,
    simulated_autostart_val: Option<&str>,
) -> CleanupReport {
    let mut rep = CleanupReport::default();

    if let Some(dest) = &opts.export_backup_first {
        if let Some(cfg) = current_cfg {
            match glass_core::backup::create_backup_zip(cfg, dest, "pre-cleanup") {
                Ok(()) => rep
                    .preserved_items
                    .push(format!("Backup exported: {}", dest.display())),
                Err(e) => rep.failures.push(format!("Backup export failed: {e}")),
            }
        }
    }

    if opts.remove_verified_registry {
        let found_val = simulated_autostart_val.map(|s| s.to_string()).or_else(|| {
            if apply_live_os_ops {
                read_run_autostart_value()
            } else {
                None
            }
        });

        if let Some(val) = found_val {
            if is_owned_autostart_value(&val) {
                if opts.preserve_registry_backup {
                    if let Some(rb) = write_registry_backup_file(&val, opts, paths) {
                        rep.preserved_items
                            .push(format!("Registry backup preserved: {}", rb.display()));
                        rep.registry_backup_path = Some(rb);
                    }
                }
                if apply_live_os_ops {
                    unsafe {
                        let mut hkey = HKEY::default();
                        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_WRITE, &mut hkey)
                            .is_ok()
                        {
                            if RegDeleteValueW(hkey, RUN_VALUE_NAME).is_ok() {
                                rep.registry_removed.push(
                                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run\GlassShell"
                                        .into(),
                                );
                            }
                            let _ = RegCloseKey(hkey);
                        }
                    }
                } else {
                    rep.registry_removed.push(
                        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run\GlassShell".into(),
                    );
                }
            } else {
                rep.preserved_items.push(
                    "Preserved Run\\GlassShell registry value (did not match glass_shell.exe)"
                        .into(),
                );
            }
        }

        if apply_live_os_ops {
            unsafe {
                let mut hkey = HKEY::default();
                if RegOpenKeyExW(HKEY_CURRENT_USER, APP_REG_SUBKEY, 0, KEY_READ, &mut hkey).is_ok()
                {
                    let _ = RegCloseKey(hkey);
                    if RegDeleteTreeW(HKEY_CURRENT_USER, APP_REG_SUBKEY).is_ok() {
                        rep.registry_removed
                            .push(r"HKCU\Software\GlassShell".into());
                    }
                }
                let mut h_sa = HKEY::default();
                if RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    STARTUP_APPROVED_RUN_SUBKEY,
                    0,
                    KEY_WRITE,
                    &mut h_sa,
                )
                .is_ok()
                {
                    if RegDeleteValueW(h_sa, RUN_VALUE_NAME).is_ok() {
                        rep.registry_removed.push(
                            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run\GlassShell"
                                .into(),
                        );
                    }
                    let _ = RegCloseKey(h_sa);
                }
                let mut h_ctx = HKEY::default();
                if RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    DESKTOP_CTX_SUBKEY,
                    0,
                    KEY_READ,
                    &mut h_ctx,
                )
                .is_ok()
                {
                    let _ = RegCloseKey(h_ctx);
                    if RegDeleteTreeW(HKEY_CURRENT_USER, DESKTOP_CTX_SUBKEY).is_ok() {
                        rep.registry_removed.push(
                            r"HKCU\Software\Classes\DesktopBackground\Shell\GlassShellSettings"
                                .into(),
                        );
                    }
                }
            }
        }
    }

    if opts.remove_config_and_data && apply_live_os_ops {
        AppConfig::mark_uninstalling();
        force_restore_taskbar();
        restore_all_monitor_work_areas();
    }

    let mut targets: Vec<(&str, PathBuf)> = Vec::new();
    if opts.remove_config_and_data {
        targets.push(("Portable Data directory", paths.data_dir.clone()));
        targets.push(("Updates directory", paths.updates_dir.clone()));
    } else {
        if opts.clear_cache {
            targets.push(("Cache", paths.cache_dir.clone()));
        }
        if opts.clear_logs {
            targets.push(("Logs", paths.logs_dir()));
        }
        if opts.clear_updates {
            targets.push(("Updates", paths.updates_dir.clone()));
        }
    }
    if opts.remove_legacy_appdata && apply_live_os_ops {
        let legacy_roaming = glass_core::paths::ResolvedPaths::legacy_appdata_dir();
        if legacy_roaming.exists()
            && legacy_roaming.ends_with("GlassShell")
            && legacy_roaming != paths.data_dir
        {
            targets.push(("Legacy %APPDATA%\\GlassShell", legacy_roaming));
        }
        let legacy_local = glass_core::paths::ResolvedPaths::legacy_localdata_dir();
        if legacy_local.exists()
            && legacy_local.ends_with("GlassShell")
            && legacy_local != paths.data_dir
        {
            targets.push(("Legacy %LOCALAPPDATA%\\GlassShell", legacy_local));
        }
    }

    for (label, dir) in targets {
        if !dir.exists() {
            continue;
        }
        let mut freed_here = 0u64;
        if remove_dir_best_effort(&dir, &mut freed_here, &mut rep.failures) {
            rep.bytes_freed = rep.bytes_freed.saturating_add(freed_here);
            rep.removed_items
                .push(format!("{label}: {}", dir.display()));
        } else {
            rep.bytes_freed = rep.bytes_freed.saturating_add(freed_here);
            if freed_here > 0 {
                rep.removed_items
                    .push(format!("{label} (partial): {}", dir.display()));
            }
        }
    }

    if !opts.remove_config_and_data && paths.config_path().exists() {
        rep.preserved_items.push(format!(
            "Config preserved: {}",
            paths.config_path().display()
        ));
    }

    if opts.remove_config_and_data && opts.delete_exe && apply_live_os_ops {
        let marker = paths.marker_file_path();
        if marker.exists() {
            let sz = fs::symlink_metadata(&marker).map(|m| m.len()).unwrap_or(0);
            if fs::remove_file(&marker).is_ok() {
                rep.bytes_freed = rep.bytes_freed.saturating_add(sz);
                rep.removed_items
                    .push(format!("Portable marker: {}", marker.display()));
            }
        }
    }

    if opts.delete_exe && apply_live_os_ops {
        if let Ok(exe) = std::env::current_exe() {
            rep.exe_deletion_scheduled = build_self_delete_command(&exe, std::process::id())
                .spawn()
                .is_ok();
        }
    }

    rep
}

// --- Native Backup Export / Import File Dialogs ---

pub fn pick_export_zip_path(owner: HWND, default_name: &str) -> Option<PathBuf> {
    unsafe {
        let mut buf = vec![0u16; 520];
        let def = to_wide(default_name);
        let copy_len = def.len().min(buf.len());
        buf[..copy_len].copy_from_slice(&def[..copy_len]);

        let filter: Vec<u16> = "GlassShell Backup Archive (*.zip)\0*.zip\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let def_ext = to_wide("zip");
        let title = to_wide("Export GlassShell Archive");

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            lpstrDefExt: PCWSTR(def_ext.as_ptr()),
            Flags: OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetSaveFileNameW(&mut ofn).as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(PathBuf::from(String::from_utf16_lossy(&buf[..end])))
        } else {
            None
        }
    }
}

pub fn pick_import_backup_path(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let mut buf = vec![0u16; 520];
        let filter: Vec<u16> =
            "GlassShell Backup (*.zip;*.toml)\0*.zip;*.toml\0All Files (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = to_wide("Import GlassShell Backup");

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetOpenFileNameW(&mut ofn).as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let path = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
            if Path::new(&path).exists() {
                return Some(path);
            }
        }
        None
    }
}

pub fn pick_export_config_path(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let mut buf = vec![0u16; 520];
        let default_name = to_wide("GlassShell-backup.toml");
        buf[..default_name.len()].copy_from_slice(&default_name);

        let filter: Vec<u16> = "GlassShell Config (*.toml)\0*.toml\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let def_ext = to_wide("toml");
        let title = to_wide("Export GlassShell Settings Backup");

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            lpstrDefExt: PCWSTR(def_ext.as_ptr()),
            Flags: OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetSaveFileNameW(&mut ofn).as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(PathBuf::from(String::from_utf16_lossy(&buf[..end])))
        } else {
            None
        }
    }
}

pub fn pick_import_config_path(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let mut buf = vec![0u16; 520];
        let filter: Vec<u16> = "GlassShell Config (*.toml)\0*.toml\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title = to_wide("Import GlassShell Settings Backup");

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetOpenFileNameW(&mut ofn).as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let path = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
            if Path::new(&path).exists() {
                return Some(path);
            }
        }
        None
    }
}

/// Opens the native Windows file picker for selecting an application executable or shortcut
/// (e.g. Spotify.exe, Discord.exe, Telegram.exe) to add to Control Center or Dock.
pub fn pick_executable_path(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let mut buf = vec![0u16; 1024];
        let filter: Vec<u16> =
            "Applications (*.exe;*.lnk;*.bat;*.cmd)\0*.exe;*.lnk;*.bat;*.cmd\0All Files (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = to_wide("Select Application");

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetOpenFileNameW(&mut ofn).as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let path = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
            if Path::new(&path).exists() {
                return Some(path);
            }
        }
        None
    }
}

/// Opens the native Windows file picker for selecting a local photo (JPG/PNG/BMP/WebP/GIF)
/// for the desktop Photos widget.
pub fn pick_image_path(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let mut buf = vec![0u16; 1024];
        let filter: Vec<u16> =
            "Images (*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.gif)\0*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.gif\0All Files (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = to_wide("Select Photo");

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetOpenFileNameW(&mut ofn).as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let path = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
            if Path::new(&path).exists() {
                return Some(path);
            }
        }
        None
    }
}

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

/// Returns `Some((percent, is_charging))` if the system has a battery, or `None` on desktop PCs without battery.
pub fn get_battery_info() -> Option<(u8, bool)> {
    get_battery_status_full().map(|(pct, charging, _)| (pct, charging))
}

/// Returns `Some((percent, is_charging, battery_saver))` using zero-cost Win32 `GetSystemPowerStatus`.
pub fn get_battery_status_full() -> Option<(u8, bool, bool)> {
    unsafe {
        let mut status = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut status).is_ok() {
            // 128 = no system battery, 255 = unknown
            if status.BatteryFlag != 128 && status.BatteryLifePercent <= 100 {
                let charging = status.ACLineStatus == 1 || (status.BatteryFlag & 8) != 0;
                let saver = (status.SystemStatusFlag & 1) != 0;
                return Some((status.BatteryLifePercent, charging, saver));
            }
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerMode {
    PowerSaver,
    Balanced,
    HighPerformance,
}

#[derive(Debug, Clone)]
pub struct BatteryDetails {
    pub present: bool,
    pub percent: u8,
    pub is_charging: bool,
    pub ac_online: bool,
    pub battery_saver: bool,
    pub remaining_secs: Option<u32>,
    pub time_to_full_secs: Option<u32>,
    pub power_rate_mw: Option<i32>,
    pub remaining_capacity_mwh: Option<u32>,
    pub max_capacity_mwh: Option<u32>,
    pub power_mode: PowerMode,
    pub screen_timeout_dc_min: u32,
    pub sleep_timeout_dc_min: u32,
    pub battery_saver_threshold: u8,
}

/// Actionable Windows-style energy recommendation that can be applied in one click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryRecommendation {
    EnableEnergySaver,
    UseBalancedPowerMode,
    ShortenScreenTimeout,
    ShortenSleepTimeout,
    SetEnergySaverThreshold,
    LowerBrightness,
    LowerRefreshRate,
    EnableDarkMode,
}

/// Evaluates real Windows power/display settings and returns actionable energy-saving recommendations.
pub fn evaluate_battery_recommendations(
    details: &BatteryDetails,
    energy_saver: bool,
    brightness: Option<f32>,
    display_hz: u32,
    supports_60hz: bool,
    windows_dark_mode: bool,
) -> Vec<BatteryRecommendation> {
    let mut recs = Vec::new();
    if details.present && !details.ac_online && !energy_saver {
        recs.push(BatteryRecommendation::EnableEnergySaver);
    }
    if details.power_mode == PowerMode::HighPerformance {
        recs.push(BatteryRecommendation::UseBalancedPowerMode);
    }
    if details.present && (details.screen_timeout_dc_min == 0 || details.screen_timeout_dc_min > 5)
    {
        recs.push(BatteryRecommendation::ShortenScreenTimeout);
    }
    if details.present && (details.sleep_timeout_dc_min == 0 || details.sleep_timeout_dc_min > 10) {
        recs.push(BatteryRecommendation::ShortenSleepTimeout);
    }
    if details.present && details.battery_saver_threshold < 20 {
        recs.push(BatteryRecommendation::SetEnergySaverThreshold);
    }
    if brightness.map(|b| b > 0.75).unwrap_or(false) {
        recs.push(BatteryRecommendation::LowerBrightness);
    }
    if display_hz > 60 && supports_60hz {
        recs.push(BatteryRecommendation::LowerRefreshRate);
    }
    if !windows_dark_mode {
        recs.push(BatteryRecommendation::EnableDarkMode);
    }
    recs
}

/// Applies a single native Windows energy recommendation immediately.
pub fn apply_battery_recommendation(rec: BatteryRecommendation) -> bool {
    match rec {
        BatteryRecommendation::EnableEnergySaver => toggle_energy_saver(true),
        BatteryRecommendation::UseBalancedPowerMode => set_power_mode(PowerMode::Balanced),
        BatteryRecommendation::ShortenScreenTimeout => set_screen_timeout_dc_minutes(3),
        BatteryRecommendation::ShortenSleepTimeout => set_sleep_timeout_dc_minutes(5),
        BatteryRecommendation::SetEnergySaverThreshold => set_battery_saver_threshold(20),
        BatteryRecommendation::LowerRefreshRate => set_display_refresh_rate(60),
        BatteryRecommendation::EnableDarkMode => set_windows_dark_theme_enabled(true),
        BatteryRecommendation::LowerBrightness => false,
    }
}

const OVERLAY_BETTER_BATTERY: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const OVERLAY_BALANCED: GUID = GUID::from_u128(0x00000000_0000_0000_0000_000000000000);
const OVERLAY_MAX_PERF: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

const GUID_SCHEME_POWER_SAVER: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);
const GUID_SCHEME_BALANCED: GUID = GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);
const GUID_SCHEME_HIGH_PERF: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);

const GUID_SUB_VIDEO: GUID = GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99);
const GUID_VIDEOIDLE: GUID = GUID::from_u128(0x3c0bc021_c8a8_4e07_a973_6b14cbcb2b7e);
const GUID_SUB_SLEEP: GUID = GUID::from_u128(0x238c9fa8_0aad_41ed_83f4_97be242c8f20);
const GUID_STANDBYIDLE: GUID = GUID::from_u128(0x29f6c1db_86da_48c5_9fdb_f2b67b1f44da);
const GUID_SUB_ENERGYSAVER: GUID = GUID::from_u128(0xde830923_a562_41af_a086_e3a2c6bad2da);
const GUID_ESBATTTHRESHOLD: GUID = GUID::from_u128(0xe69653ca_cf7f_4f05_aa73_cb833fa90ad4);

const SCHEME_POWER_SAVER: &str = "a1841308-3541-4fab-bc81-f71556f20b4a";
const SCHEME_BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
const SCHEME_HIGH_PERF: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

pub fn parse_powercfg_dc_hex(output: &str) -> Option<u32> {
    let mut last_hex = None;
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some((_, rhs)) = trimmed.rsplit_once(':') {
            let token = rhs.trim();
            if let Some(hex) = token
                .strip_prefix("0x")
                .or_else(|| token.strip_prefix("0X"))
            {
                if let Ok(val) = u32::from_str_radix(hex.trim(), 16) {
                    last_hex = Some(val);
                }
            }
        }
    }
    last_hex
}

fn query_native_dc_value(subgroup: &GUID, setting: &GUID) -> Option<u32> {
    unsafe {
        let active = native_active_power_scheme()?;
        let mut val: u32 = 0;
        let rc = PowerReadDCValueIndex(
            HKEY::default(),
            Some(&active),
            Some(subgroup),
            Some(setting),
            &mut val,
        );
        if rc == ERROR_SUCCESS.0 {
            Some(val)
        } else {
            None
        }
    }
}

fn write_native_dc_value(subgroup: &GUID, setting: &GUID, val: u32) -> bool {
    unsafe {
        let Some(active) = native_active_power_scheme() else {
            return false;
        };
        let rc =
            PowerWriteDCValueIndex(HKEY::default(), &active, Some(subgroup), Some(setting), val);
        if rc != ERROR_SUCCESS.0 {
            return false;
        }
        PowerSetActiveScheme(HKEY::default(), Some(&active)) == ERROR_SUCCESS
    }
}

fn write_native_ac_value(subgroup: &GUID, setting: &GUID, val: u32) -> bool {
    unsafe {
        let Some(active) = native_active_power_scheme() else {
            return false;
        };
        let rc =
            PowerWriteACValueIndex(HKEY::default(), &active, Some(subgroup), Some(setting), val);
        if rc != ERROR_SUCCESS {
            return false;
        }
        PowerSetActiveScheme(HKEY::default(), Some(&active)) == ERROR_SUCCESS
    }
}

static SAVED_ES_THRESHOLD: AtomicU8 = AtomicU8::new(20);

/// Immediately enables or disables Windows Energy Saver (both battery threshold & power mode).
pub fn toggle_energy_saver(enable: bool) -> bool {
    let threshold: u8 = if enable {
        if let Some(cur) = query_native_dc_value(&GUID_SUB_ENERGYSAVER, &GUID_ESBATTTHRESHOLD) {
            if cur < 100 {
                SAVED_ES_THRESHOLD.store(cur as u8, Ordering::Relaxed);
            }
        }
        100
    } else {
        SAVED_ES_THRESHOLD.load(Ordering::Relaxed).min(99)
    };
    let ok_dc = set_battery_saver_threshold(threshold);
    let ok_ac = if write_native_ac_value(
        &GUID_SUB_ENERGYSAVER,
        &GUID_ESBATTTHRESHOLD,
        threshold as u32,
    ) {
        true
    } else {
        let val = threshold.to_string();
        Command::new(sys32_exe("powercfg.exe"))
            .args([
                "/setacvalueindex",
                "SCHEME_CURRENT",
                "SUB_ENERGYSAVER",
                "ESBATTTHRESHOLD",
                &val,
            ])
            .creation_flags(CREATE_NO_WINDOW.0)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    };
    let ok_mode = set_power_mode(if enable {
        PowerMode::PowerSaver
    } else {
        PowerMode::Balanced
    });
    ok_dc || ok_ac || ok_mode
}

/// Returns `true` if Windows Energy Saver is active via system status, active power mode, or 100% threshold.
pub fn is_energy_saver_effective() -> bool {
    unsafe {
        let mut status = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut status).is_ok() && (status.SystemStatusFlag & 1) != 0 {
            return true;
        }
    }
    if get_active_power_mode() == PowerMode::PowerSaver {
        return true;
    }
    query_native_dc_value(&GUID_SUB_ENERGYSAVER, &GUID_ESBATTTHRESHOLD) == Some(100)
}

/// Windows `GUID_POWER_SAVING_STATUS` (`{E00958C0-C213-4ACE-AC77-FECCED2EEEA5}`).
pub const GUID_POWER_SAVING_STATUS: GUID = GUID::from_u128(0xE00958C0_C213_4ACE_AC77_FECCED2EEEA5);

/// Display power state delivered by `GUID_CONSOLE_DISPLAY_STATE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayPowerState {
    Off,
    On,
    Dimmed,
}

/// Power source state delivered by `GUID_ACDC_POWER_SOURCE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerSourceState {
    Ac,
    Battery,
    ShortTerm,
}

/// Session lock state delivered by `WM_WTSSESSION_CHANGE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionLockEvent {
    Locked,
    Unlocked,
}

/// RAII registration for Windows `PBT_POWERSETTINGCHANGE` notifications on an `HWND`.
/// Delivers zero-polling `WM_POWERBROADCAST` events for Energy Saver, display power, or AC/DC changes.
pub struct PowerSettingNotifyGuard(HPOWERNOTIFY);

impl PowerSettingNotifyGuard {
    pub fn register_guid(hwnd: HWND, guid: &'static GUID) -> Option<Self> {
        if hwnd.0.is_null() {
            return None;
        }
        // SAFETY: `hwnd` is a valid top-level window handle, `guid` is `'static`, and the
        // returned `HPOWERNOTIFY` handle is freed once via `UnregisterPowerSettingNotification` in `Drop`.
        unsafe {
            let handle = RegisterPowerSettingNotification(
                HANDLE(hwnd.0),
                guid,
                windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_WINDOW_HANDLE,
            )
            .ok()?;
            if handle.is_invalid() || handle.0 == 0 {
                None
            } else {
                Some(Self(handle))
            }
        }
    }

    pub fn register_energy_saver(hwnd: HWND) -> Option<Self> {
        Self::register_guid(hwnd, &GUID_POWER_SAVING_STATUS)
    }

    pub fn register_display_state(hwnd: HWND) -> Option<Self> {
        Self::register_guid(hwnd, &GUID_CONSOLE_DISPLAY_STATE)
    }

    pub fn register_acdc_power_source(hwnd: HWND) -> Option<Self> {
        Self::register_guid(hwnd, &GUID_ACDC_POWER_SOURCE)
    }
}

impl Drop for PowerSettingNotifyGuard {
    fn drop(&mut self) {
        if self.0.is_invalid() || self.0 .0 == 0 {
            return;
        }
        // SAFETY: `self.0` was returned by `RegisterPowerSettingNotification` and is freed once.
        unsafe {
            let _ = UnregisterPowerSettingNotification(self.0);
        }
        self.0 = HPOWERNOTIFY(0);
    }
}

/// RAII registration for `WTSRegisterSessionNotification` (`WM_WTSSESSION_CHANGE` Lock/Unlock events).
pub struct SessionNotifyGuard(HWND);

impl SessionNotifyGuard {
    pub fn register(hwnd: HWND) -> Option<Self> {
        if hwnd.0.is_null() {
            return None;
        }
        // SAFETY: `hwnd` is a valid window owned by the calling session; `Drop` unregisters it.
        unsafe {
            WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).ok()?;
        }
        Some(Self(hwnd))
    }
}

impl Drop for SessionNotifyGuard {
    fn drop(&mut self) {
        if self.0 .0.is_null() {
            return;
        }
        // SAFETY: `self.0` was registered with `WTSRegisterSessionNotification` and is released once.
        unsafe {
            let _ = WTSUnRegisterSessionNotification(self.0);
        }
        self.0 = HWND::default();
    }
}

/// Parses `wparam` from `WM_WTSSESSION_CHANGE` into a lock/unlock transition.
pub fn parse_wts_session_change(wparam: usize) -> Option<SessionLockEvent> {
    match wparam as u32 {
        windows::Win32::UI::WindowsAndMessaging::WTS_SESSION_LOCK => Some(SessionLockEvent::Locked),
        windows::Win32::UI::WindowsAndMessaging::WTS_SESSION_UNLOCK => {
            Some(SessionLockEvent::Unlocked)
        }
        _ => None,
    }
}

fn parse_power_broadcast_value(wparam: usize, lparam: isize, expected_guid: &GUID) -> Option<u32> {
    const PBT_POWERSETTINGCHANGE: usize = 0x8013;
    if wparam != PBT_POWERSETTINGCHANGE || lparam == 0 {
        return None;
    }
    #[repr(C)]
    struct PowerBroadcastSettingHead {
        power_setting: GUID,
        data_length: u32,
        data: [u8; 4],
    }
    // SAFETY: Windows passes a pointer to `POWERBROADCAST_SETTING` in `lparam` for
    // `PBT_POWERSETTINGCHANGE`; we read header fields unaligned and verify `data_length`.
    unsafe {
        let ptr = lparam as *const PowerBroadcastSettingHead;
        let guid = std::ptr::read_unaligned(std::ptr::addr_of!((*ptr).power_setting));
        if guid != *expected_guid {
            return None;
        }
        let len = std::ptr::read_unaligned(std::ptr::addr_of!((*ptr).data_length));
        if len >= 4 {
            let bytes = std::ptr::read_unaligned(std::ptr::addr_of!((*ptr).data));
            Some(u32::from_ne_bytes(bytes))
        } else if len >= 1 {
            let b = std::ptr::read_unaligned(std::ptr::addr_of!((*ptr).data) as *const u8);
            Some(b as u32)
        } else {
            None
        }
    }
}

/// Parses a `WM_POWERBROADCAST` message. When `wparam == PBT_POWERSETTINGCHANGE` for
/// `GUID_POWER_SAVING_STATUS`, returns `Some(enabled)` from the event payload without extra OS calls.
pub fn parse_energy_saver_broadcast(wparam: usize, lparam: isize) -> Option<bool> {
    parse_power_broadcast_value(wparam, lparam, &GUID_POWER_SAVING_STATUS).map(|v| v != 0)
}

/// Parses a `WM_POWERBROADCAST` message for `GUID_CONSOLE_DISPLAY_STATE`.
pub fn parse_display_state_broadcast(wparam: usize, lparam: isize) -> Option<DisplayPowerState> {
    match parse_power_broadcast_value(wparam, lparam, &GUID_CONSOLE_DISPLAY_STATE)? {
        0 => Some(DisplayPowerState::Off),
        1 => Some(DisplayPowerState::On),
        2 => Some(DisplayPowerState::Dimmed),
        _ => None,
    }
}

/// Parses a `WM_POWERBROADCAST` message for `GUID_ACDC_POWER_SOURCE`.
pub fn parse_acdc_power_source_broadcast(wparam: usize, lparam: isize) -> Option<PowerSourceState> {
    match parse_power_broadcast_value(wparam, lparam, &GUID_ACDC_POWER_SOURCE)? {
        0 => Some(PowerSourceState::Ac),
        1 => Some(PowerSourceState::Battery),
        2 => Some(PowerSourceState::ShortTerm),
        _ => None,
    }
}

/// Determines whether Windows EcoQoS (`PROCESS_POWER_THROTTLING_EXECUTION_SPEED`) should be active.
/// Always enabled when locked, display off, battery saver is active, or idle; disabled during
/// active animations on AC / normal battery so 60–360 Hz frames never drop.
pub const fn should_enable_eco_qos(
    session_locked: bool,
    display_off: bool,
    on_battery: bool,
    battery_saver: bool,
    is_animating: bool,
) -> bool {
    if session_locked || display_off || battery_saver {
        return true;
    }
    if is_animating {
        let _ = on_battery;
        return false;
    }
    true
}

/// Enables or disables Windows EcoQoS (`PROCESS_POWER_THROTTLING_EXECUTION_SPEED`) for the
/// current process. Returns `false` cleanly on OS builds that do not support the flag.
pub fn set_process_eco_qos(enabled: bool) -> bool {
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if enabled {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
    };
    // SAFETY: `GetCurrentProcess()` returns the current process pseudo-handle and `state` is a
    // valid initialized `PROCESS_POWER_THROTTLING_STATE` passed with its exact byte size.
    unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            &state as *const PROCESS_POWER_THROTTLING_STATE as *const core::ffi::c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
        .is_ok()
    }
}

pub fn get_active_power_mode() -> PowerMode {
    unsafe {
        if let Ok(lib) = LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) {
            type GetOverlayFn = unsafe extern "system" fn(*mut GUID) -> u32;
            let res = if let Some(proc) = GetProcAddress(lib, s!("PowerGetActualOverlayScheme")) {
                let func: GetOverlayFn = std::mem::transmute(proc);
                let mut guid = GUID::zeroed();
                if func(&mut guid) == 0 {
                    if guid == OVERLAY_BETTER_BATTERY {
                        Some(PowerMode::PowerSaver)
                    } else if guid == OVERLAY_MAX_PERF {
                        Some(PowerMode::HighPerformance)
                    } else if guid == OVERLAY_BALANCED {
                        Some(PowerMode::Balanced)
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            let _ = FreeLibrary(lib);
            if let Some(mode) = res {
                return mode;
            }
        }

        if let Some(active) = native_active_power_scheme() {
            if active == GUID_SCHEME_POWER_SAVER {
                return PowerMode::PowerSaver;
            }
            if active == GUID_SCHEME_HIGH_PERF {
                return PowerMode::HighPerformance;
            }
            if active == GUID_SCHEME_BALANCED {
                return PowerMode::Balanced;
            }
        }
    }
    PowerMode::Balanced
}

pub fn set_power_mode(mode: PowerMode) -> bool {
    let overlay_guid = match mode {
        PowerMode::PowerSaver => OVERLAY_BETTER_BATTERY,
        PowerMode::Balanced => OVERLAY_BALANCED,
        PowerMode::HighPerformance => OVERLAY_MAX_PERF,
    };

    let overlay_ok = unsafe {
        if let Ok(lib) = LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) {
            type SetOverlayFn = unsafe extern "system" fn(*const GUID) -> u32;
            let ok = if let Some(proc) = GetProcAddress(lib, s!("PowerSetActiveOverlayScheme")) {
                let func: SetOverlayFn = std::mem::transmute(proc);
                func(&overlay_guid) == 0
            } else {
                false
            };
            let _ = FreeLibrary(lib);
            ok
        } else {
            false
        }
    };

    if overlay_ok {
        return true;
    }

    let target_guid = match mode {
        PowerMode::PowerSaver => GUID_SCHEME_POWER_SAVER,
        PowerMode::Balanced => GUID_SCHEME_BALANCED,
        PowerMode::HighPerformance => GUID_SCHEME_HIGH_PERF,
    };
    if unsafe { PowerSetActiveScheme(HKEY::default(), Some(&target_guid)) } == ERROR_SUCCESS {
        return true;
    }

    let scheme = match mode {
        PowerMode::PowerSaver => SCHEME_POWER_SAVER,
        PowerMode::Balanced => SCHEME_BALANCED,
        PowerMode::HighPerformance => SCHEME_HIGH_PERF,
    };
    Command::new(sys32_exe("powercfg.exe"))
        .args(["/setactive", scheme])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn set_screen_timeout_dc_minutes(minutes: u32) -> bool {
    let secs = minutes.min(180).saturating_mul(60);
    if write_native_dc_value(&GUID_SUB_VIDEO, &GUID_VIDEOIDLE, secs) {
        return true;
    }
    let val = minutes.min(180).to_string();
    Command::new(sys32_exe("powercfg.exe"))
        .args(["/change", "monitor-timeout-dc", &val])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn set_sleep_timeout_dc_minutes(minutes: u32) -> bool {
    let secs = minutes.min(240).saturating_mul(60);
    if write_native_dc_value(&GUID_SUB_SLEEP, &GUID_STANDBYIDLE, secs) {
        return true;
    }
    let val = minutes.min(240).to_string();
    Command::new(sys32_exe("powercfg.exe"))
        .args(["/change", "standby-timeout-dc", &val])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn set_battery_saver_threshold(percent: u8) -> bool {
    let clamped = percent.min(100) as u32;
    if write_native_dc_value(&GUID_SUB_ENERGYSAVER, &GUID_ESBATTTHRESHOLD, clamped) {
        return true;
    }
    let val = percent.min(100).to_string();
    let ok = Command::new(sys32_exe("powercfg.exe"))
        .args([
            "/setdcvalueindex",
            "SCHEME_CURRENT",
            "SUB_ENERGYSAVER",
            "ESBATTTHRESHOLD",
            &val,
        ])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        let _ = Command::new(sys32_exe("powercfg.exe"))
            .args(["/setactive", "SCHEME_CURRENT"])
            .creation_flags(CREATE_NO_WINDOW.0)
            .status();
    }
    ok
}

pub fn get_battery_details() -> BatteryDetails {
    let mut status = SYSTEM_POWER_STATUS::default();
    let ok = unsafe { GetSystemPowerStatus(&mut status).is_ok() };
    let present = ok && status.BatteryFlag != 128 && status.BatteryLifePercent <= 100;
    let percent = if present {
        status.BatteryLifePercent
    } else {
        100
    };
    let ac_online = ok && status.ACLineStatus == 1;
    let is_charging = ok && (status.ACLineStatus == 1 || (status.BatteryFlag & 8) != 0);
    let battery_saver = ok && (status.SystemStatusFlag & 1) != 0;
    let mut remaining_secs = if ok && !ac_online && status.BatteryLifeTime != u32::MAX {
        Some(status.BatteryLifeTime)
    } else {
        None
    };

    // Native <0.1ms battery telemetry via CallNtPowerInformation(SystemBatteryState)
    let mut power_rate_mw: Option<i32> = None;
    let mut remaining_capacity_mwh: Option<u32> = None;
    let mut max_capacity_mwh: Option<u32> = None;
    let mut time_to_full_secs: Option<u32> = None;
    if present {
        let mut sbs = SYSTEM_BATTERY_STATE::default();
        let nt_ok = unsafe {
            CallNtPowerInformation(
                SystemBatteryState,
                None,
                0,
                Some(&mut sbs as *mut SYSTEM_BATTERY_STATE as *mut core::ffi::c_void),
                std::mem::size_of::<SYSTEM_BATTERY_STATE>() as u32,
            ) == NTSTATUS(0)
        };
        if nt_ok && bool::from(sbs.BatteryPresent) {
            if sbs.MaxCapacity > 0 && sbs.MaxCapacity != u32::MAX {
                max_capacity_mwh = Some(sbs.MaxCapacity);
            }
            if sbs.RemainingCapacity > 0 && sbs.RemainingCapacity != u32::MAX {
                remaining_capacity_mwh = Some(sbs.RemainingCapacity);
            }
            // Rate is a signed i32 in mW; 0x80000000 (i32::MIN) means unknown
            let rate_signed = sbs.Rate as i32;
            if rate_signed != i32::MIN && rate_signed != 0 && rate_signed.abs() < 400_000 {
                power_rate_mw = Some(rate_signed);
            }
            if !ac_online
                && remaining_secs.is_none()
                && sbs.EstimatedTime > 0
                && sbs.EstimatedTime < 200_000
            {
                remaining_secs = Some(sbs.EstimatedTime);
            }
            if is_charging {
                if let (Some(max_c), Some(rem_c), Some(rate)) =
                    (max_capacity_mwh, remaining_capacity_mwh, power_rate_mw)
                {
                    if rate > 500 && max_c > rem_c {
                        let secs = (((max_c - rem_c) as f64 / rate as f64) * 3600.0).round() as u32;
                        if (60..86_400).contains(&secs) {
                            time_to_full_secs = Some(secs);
                        }
                    }
                }
            }
        }
    }

    let screen_timeout_dc_min = query_native_dc_value(&GUID_SUB_VIDEO, &GUID_VIDEOIDLE)
        .map(|s| s / 60)
        .unwrap_or(5);
    let sleep_timeout_dc_min = query_native_dc_value(&GUID_SUB_SLEEP, &GUID_STANDBYIDLE)
        .map(|s| s / 60)
        .unwrap_or(15);
    let battery_saver_threshold =
        query_native_dc_value(&GUID_SUB_ENERGYSAVER, &GUID_ESBATTTHRESHOLD)
            .map(|v| v.min(100) as u8)
            .unwrap_or(20);

    BatteryDetails {
        present,
        percent,
        is_charging,
        ac_online,
        battery_saver,
        remaining_secs,
        time_to_full_secs,
        power_rate_mw,
        remaining_capacity_mwh,
        max_capacity_mwh,
        power_mode: get_active_power_mode(),
        screen_timeout_dc_min,
        sleep_timeout_dc_min,
        battery_saver_threshold,
    }
}

static KEEP_AWAKE_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Returns `true` while GlassShell's Keep Awake execution state is active.
pub fn is_awake_enabled() -> bool {
    KEEP_AWAKE_ACTIVE.load(Ordering::Relaxed)
}

/// Prevents system sleep and display turn-off with 0% CPU via `SetThreadExecutionState`.
pub fn set_awake_enabled(enabled: bool) {
    KEEP_AWAKE_ACTIVE.store(enabled, Ordering::Relaxed);
    unsafe {
        if enabled {
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
        } else {
            SetThreadExecutionState(ES_CONTINUOUS);
        }
    }
}

pub fn open_battery_settings() {
    shell_exec("open", "ms-settings:powersleep", "");
}

pub fn open_control_panel_power_options() {
    shell_exec("open", &sys32_exe("control.exe"), "powercfg.cpl");
}

pub fn open_battery_saver_settings() {
    shell_exec("open", "ms-settings:batterysaver", "");
}

pub fn generate_and_open_battery_report() -> Option<PathBuf> {
    let dir = AppConfig::local_data_dir();
    let _ = fs::create_dir_all(&dir);
    let out_path = dir.join("battery-report.html");
    let out_str = out_path.to_string_lossy().to_string();
    let ok = Command::new(sys32_exe("powercfg.exe"))
        .args(["/batteryreport", "/output", &out_str])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok && out_path.exists() {
        shell_exec("open", &out_str, "");
        Some(out_path)
    } else {
        None
    }
}

thread_local! {
    static AUDIO_ENUM: RefCell<Option<IMMDeviceEnumerator>> = const { RefCell::new(None) };
}

/// Releases thread-local COM Core Audio enumerators before `OleUninitialize` / `CoUninitialize`.
pub fn shutdown_audio_thread_locals() {
    AUDIO_ENUM.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            *g = None;
        }
    });
}

fn with_audio_endpoint<T>(
    pick_device: impl Fn(&IMMDeviceEnumerator) -> windows::core::Result<IMMDevice>,
    f: impl Fn(&IAudioEndpointVolume) -> Option<T>,
) -> Option<T> {
    let Ok(com) = ComApartmentGuard::ensure_any() else {
        return None;
    };
    let res = {
        unsafe {
            let mut out = None;
            for attempt in 0..2 {
                let enumerator = if !com.owns_apartment() {
                    let (cached, old_to_drop) = AUDIO_ENUM.with(|cell| {
                        let Ok(mut guard) = cell.try_borrow_mut() else {
                            return (None, None);
                        };
                        if attempt == 1 {
                            (None, guard.take())
                        } else {
                            (guard.clone(), None)
                        }
                    });
                    // Drop any stale COM proxy strictly outside the `RefCell` borrow.
                    drop(old_to_drop);
                    if let Some(en) = cached {
                        Some(en)
                    } else {
                        let created = CoCreateInstance::<_, IMMDeviceEnumerator>(
                            &MMDeviceEnumerator,
                            None,
                            CLSCTX_ALL,
                        )
                        .ok();
                        if let Some(ref en) = created {
                            AUDIO_ENUM.with(|cell| {
                                if let Ok(mut guard) = cell.try_borrow_mut() {
                                    if guard.is_none() {
                                        *guard = Some(en.clone());
                                    }
                                }
                            });
                        }
                        created
                    }
                } else {
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()
                };
                let Some(enumerator) = enumerator else {
                    break;
                };
                if let Ok(device) = pick_device(&enumerator) {
                    if let Ok(endpoint) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
                    {
                        out = f(&endpoint);
                        break;
                    }
                }
            }
            out
        }
    };
    drop(com);
    res
}

fn with_default_audio_endpoint<T>(f: impl Fn(&IAudioEndpointVolume) -> Option<T>) -> Option<T> {
    with_audio_endpoint(
        |enumerator| unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) },
        f,
    )
}

/// Reads master output volume (`0.0..=1.0`, `is_muted`) via Windows Core Audio COM.
pub fn get_master_volume() -> Option<(f32, bool)> {
    with_default_audio_endpoint(|endpoint| unsafe {
        let level = endpoint.GetMasterVolumeLevelScalar().ok()?;
        let muted = endpoint.GetMute().ok()?.as_bool();
        Some((level.clamp(0.0, 1.0), muted))
    })
}

pub fn set_master_volume(level: f32) {
    let clamped = level.clamp(0.0, 1.0);
    let _ = with_default_audio_endpoint(|endpoint| unsafe {
        let _ = endpoint.SetMasterVolumeLevelScalar(clamped, std::ptr::null());
        Some(())
    });
}

pub fn toggle_master_mute() {
    let _ = with_default_audio_endpoint(|endpoint| unsafe {
        if let Ok(muted) = endpoint.GetMute() {
            let _ = endpoint.SetMute(!muted.as_bool(), std::ptr::null());
        }
        Some(())
    });
}

fn with_default_mic_endpoint<T>(f: impl Fn(&IAudioEndpointVolume) -> Option<T>) -> Option<T> {
    with_audio_endpoint(
        |enumerator| unsafe {
            enumerator
                .GetDefaultAudioEndpoint(eCapture, eCommunications)
                .or_else(|_| enumerator.GetDefaultAudioEndpoint(eCapture, eConsole))
        },
        f,
    )
}

/// Reads default microphone input volume (`0.0..=1.0`, `is_muted`) via Core Audio `eCapture`.
pub fn get_master_mic_volume() -> Option<(f32, bool)> {
    with_default_mic_endpoint(|endpoint| unsafe {
        let level = endpoint.GetMasterVolumeLevelScalar().ok()?;
        let muted = endpoint.GetMute().ok()?.as_bool();
        Some((level.clamp(0.0, 1.0), muted))
    })
}

pub fn set_master_mic_volume(level: f32) {
    let clamped = level.clamp(0.0, 1.0);
    let _ = with_default_mic_endpoint(|endpoint| unsafe {
        let _ = endpoint.SetMasterVolumeLevelScalar(clamped, std::ptr::null());
        if clamped > 0.001 {
            let _ = endpoint.SetMute(false, std::ptr::null());
        }
        Some(())
    });
}

pub fn toggle_master_mic_mute() {
    let _ = with_default_mic_endpoint(|endpoint| unsafe {
        if let Ok(muted) = endpoint.GetMute() {
            let _ = endpoint.SetMute(!muted.as_bool(), std::ptr::null());
        }
        Some(())
    });
}

/// Local date/time parts using Win32 `GetLocalTime` (zero external time crate).
#[derive(Debug, Clone)]
pub struct LocalDateTime {
    pub year: u16,
    pub month: u16,
    pub month_short: &'static str,
    pub day: u16,
    pub weekday_idx: u16, // 0=Sun..6=Sat
    pub weekday_short: &'static str,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

impl LocalDateTime {
    pub fn now() -> Self {
        let st = unsafe { GetLocalTime() };
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        let month_short = MONTHS
            .get((st.wMonth as usize).saturating_sub(1))
            .copied()
            .unwrap_or("Jan");
        let weekday_short = DAYS.get(st.wDayOfWeek as usize).copied().unwrap_or("Mon");
        Self {
            year: st.wYear,
            month: st.wMonth,
            month_short,
            day: st.wDay,
            weekday_idx: st.wDayOfWeek,
            weekday_short,
            hour: st.wHour,
            minute: st.wMinute,
            second: st.wSecond,
        }
    }

    pub fn format_topbar(&self) -> String {
        format!(
            "{} {} {} {:02}:{:02}",
            self.month_short, self.day, self.weekday_short, self.hour, self.minute
        )
    }

    pub fn format_topbar_lang(&self, lang: glass_core::UiLang) -> String {
        self.format_topbar_configured(lang, true, false, true)
    }

    /// Formats the TopBar clock according to 12/24h mode, seconds visibility, date visibility, and localization.
    pub fn format_topbar_configured(
        &self,
        lang: glass_core::UiLang,
        use_24h: bool,
        show_seconds: bool,
        show_date: bool,
    ) -> String {
        let time_str = if use_24h {
            if show_seconds {
                format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
            } else {
                format!("{:02}:{:02}", self.hour, self.minute)
            }
        } else {
            let am_pm = if self.hour < 12 { "AM" } else { "PM" };
            let h12 = match self.hour % 12 {
                0 => 12,
                h => h,
            };
            if show_seconds {
                format!("{h12}:{:02}:{:02} {am_pm}", self.minute, self.second)
            } else {
                format!("{h12}:{:02} {am_pm}", self.minute)
            }
        };

        if !show_date {
            return time_str;
        }

        let m = (self.month as usize).saturating_sub(1).min(11);
        let d = (self.weekday_idx as usize).min(6);
        let (mon, wd) = match lang {
            glass_core::UiLang::Ru => {
                const M: [&str; 12] = [
                    "янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя",
                    "дек",
                ];
                const D: [&str; 7] = ["Вс", "Пн", "Вт", "Ср", "Чт", "Пт", "Сб"];
                (M[m], D[d])
            }
            glass_core::UiLang::Uk => {
                const M: [&str; 12] = [
                    "січ", "лют", "бер", "кві", "тра", "чер", "лип", "сер", "вер", "жов", "лис",
                    "гру",
                ];
                const D: [&str; 7] = ["Нд", "Пн", "Вт", "Ср", "Чт", "Пт", "Сб"];
                (M[m], D[d])
            }
            _ => (self.month_short, self.weekday_short),
        };
        match lang {
            glass_core::UiLang::En => format!("{mon} {} {wd} {time_str}", self.day),
            _ => format!("{} {mon}, {wd} {time_str}", self.day),
        }
    }
}

pub fn localized_month_name(month: u16, lang: glass_core::UiLang) -> &'static str {
    let idx = (month as usize).saturating_sub(1).min(11);
    match lang {
        glass_core::UiLang::Ru => [
            "Январь",
            "Февраль",
            "Март",
            "Апрель",
            "Май",
            "Июнь",
            "Июль",
            "Август",
            "Сентябрь",
            "Октябрь",
            "Ноябрь",
            "Декабрь",
        ][idx],
        glass_core::UiLang::Uk => [
            "Січень",
            "Лютий",
            "Березень",
            "Квітень",
            "Травень",
            "Червень",
            "Липень",
            "Серпень",
            "Вересень",
            "Жовтень",
            "Листопад",
            "Грудень",
        ][idx],
        _ => [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ][idx],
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

/// Checks dynamically whether the current process has Windows Package Identity
/// required for `UserNotificationListener`. Unpackaged Win32 builds return `false`.
pub fn is_user_notification_listener_available() -> bool {
    unsafe {
        let Ok(hmod) = GetModuleHandleW(w!("kernel32.dll")) else {
            return false;
        };
        let proc = GetProcAddress(hmod, s!("GetCurrentPackageFullName"));
        if let Some(p) = proc {
            type FnPkg = unsafe extern "system" fn(*mut u32, *mut u16) -> i32;
            let f: FnPkg = std::mem::transmute(p);
            let mut len = 0u32;
            let rc = f(&mut len, std::ptr::null_mut());
            // APPMODEL_ERROR_NO_PACKAGE = 15700; ERROR_INSUFFICIENT_BUFFER = 122 means packaged
            rc == 122
        } else {
            false
        }
    }
}

pub fn open_notifications_settings() {
    shell_exec("open", "ms-settings:notifications", "");
}

pub fn open_windows_notification_center() {
    send_key_chord(VK_LWIN, VK_N);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentItem {
    pub name: String,
    pub path: String,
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
    for (_, name, path) in candidates.into_iter().take(limit) {
        items.push(RecentItem {
            name,
            path: path.to_string_lossy().to_string(),
        });
    }
    items
}

pub fn open_recent_item(path: &str) {
    if !path.is_empty() && Path::new(path).exists() {
        shell_exec("open", path, "");
    }
}

/// Minimum supported Windows build (Windows 10 version 1809, October 2018 Update).
/// Required for DirectComposition flip-model alpha, WinRT GSMTC media sessions, and Per-Monitor DPI v2.
pub const MIN_SUPPORTED_WINDOWS_BUILD: u32 = 17763;

/// Reads the real OS build number from `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\CurrentBuildNumber`
/// (unaffected by manifest compatibility shims).
pub fn get_windows_build_number() -> u32 {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return 0;
        }
        let mut buf = [0u16; 64];
        let mut byte_len = (buf.len() * 2) as u32;
        let ok = RegQueryValueExW(
            hkey,
            w!("CurrentBuildNumber"),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut byte_len),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok && byte_len >= 2 {
            let chars = (byte_len as usize / 2).min(buf.len());
            let s = String::from_utf16_lossy(&buf[..chars]);
            return s.trim_matches('\0').trim().parse::<u32>().unwrap_or(0);
        }
    }
    0
}

/// System hardware & OS specifications for the macOS-style "About This PC" window.
#[derive(Debug, Clone)]
pub struct SystemSpecs {
    pub computer_name: String,
    pub model_line: String,
    pub is_laptop: bool,
    pub processor: String,
    pub processor_detail: String,
    pub graphics: Vec<String>,
    pub memory: String,
    pub display: String,
    pub os_name: String,
    pub os_build: String,
}

fn read_reg_string(root: HKEY, subkey: PCWSTR, value: PCWSTR) -> Option<String> {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(root, subkey, 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut byte_len = 0u32;
        if RegQueryValueExW(hkey, value, None, None, None, Some(&mut byte_len)).is_err()
            || byte_len == 0
            || byte_len > 4096
        {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u16; (byte_len as usize / 2) + 1];
        let ok = RegQueryValueExW(
            hkey,
            value,
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut byte_len),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if !ok {
            return None;
        }
        let chars = (byte_len as usize / 2).min(buf.len());
        let s = String::from_utf16_lossy(&buf[..chars])
            .trim_matches('\0')
            .trim()
            .to_string();
        (!s.is_empty()).then_some(s)
    }
}

fn read_reg_dword(root: HKEY, subkey: PCWSTR, value: PCWSTR) -> Option<u32> {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(root, subkey, 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut val = 0u32;
        let mut sz = std::mem::size_of::<u32>() as u32;
        let ok = RegQueryValueExW(
            hkey,
            value,
            None,
            None,
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok.then_some(val)
    }
}

fn format_vram(bytes: usize) -> String {
    let mb = (bytes as f64) / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        let gb = mb / 1024.0;
        if (gb - gb.round()).abs() < 0.15 {
            format!("{} GB", gb.round() as u64)
        } else {
            format!("{:.1} GB", gb)
        }
    } else {
        format!("{} MB", mb.round().max(1.0) as u64)
    }
}

/// Parses SMBIOS raw `RSMB` table for Type 17 Memory Device `(speed_mhz, ddr_type)`.
pub fn parse_smbios_memory_speed_and_type(raw: &[u8]) -> (Option<u32>, Option<&'static str>) {
    if raw.len() < 8 {
        return (None, None);
    }
    let table_len = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
    let data = &raw[8..raw.len().min(8 + table_len)];
    let mut i = 0usize;
    let mut best_speed: Option<u32> = None;
    let mut best_type: Option<&'static str> = None;

    while i + 4 <= data.len() {
        let rec_type = data[i];
        let rec_len = data[i + 1] as usize;
        if rec_len < 4 || i + rec_len > data.len() {
            break;
        }
        if rec_type == 17 && rec_len >= 0x17 {
            let size_word = u16::from_le_bytes([data[i + 0x0C], data[i + 0x0D]]);
            if size_word != 0 {
                let mem_type = data[i + 0x12];
                let ddr_name = match mem_type {
                    0x12 => Some("DDR"),
                    0x13 => Some("DDR2"),
                    0x18 => Some("DDR3"),
                    0x1A => Some("DDR4"),
                    0x1B => Some("LPDDR"),
                    0x1C => Some("LPDDR2"),
                    0x1D => Some("LPDDR3"),
                    0x1E => Some("LPDDR4"),
                    0x22 => Some("DDR5"),
                    0x23 => Some("LPDDR5"),
                    _ => None,
                };
                if best_type.is_none() {
                    best_type = ddr_name;
                }
                let conf_speed = if rec_len >= 0x22 {
                    u16::from_le_bytes([data[i + 0x20], data[i + 0x21]]) as u32
                } else {
                    0
                };
                let std_speed = u16::from_le_bytes([data[i + 0x15], data[i + 0x16]]) as u32;
                let speed = if conf_speed > 0 && conf_speed != 0xFFFF {
                    conf_speed
                } else if std_speed > 0 && std_speed != 0xFFFF {
                    std_speed
                } else {
                    0
                };
                if speed > 0 {
                    best_speed = Some(best_speed.map(|prev| prev.max(speed)).unwrap_or(speed));
                }
            }
        }
        // Advance past formatted struct + double-null-terminated string table
        let mut next = i + rec_len;
        while next + 1 < data.len() {
            if data[next] == 0 && data[next + 1] == 0 {
                next += 2;
                break;
            }
            next += 1;
        }
        if next <= i {
            break;
        }
        i = next;
        if rec_type == 127 {
            break;
        }
    }
    (best_speed, best_type)
}

/// Collects real hardware & OS specifications for the "About This PC" dialog (<1ms, zero PowerShell).
pub fn get_system_specs() -> SystemSpecs {
    let computer_name = unsafe {
        let mut buf = [0u16; 128];
        let mut len = buf.len() as u32;
        if GetComputerNameExW(
            ComputerNameDnsHostname,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok()
            && len > 0
        {
            String::from_utf16_lossy(&buf[..len as usize])
                .trim()
                .to_string()
        } else {
            std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows PC".into())
        }
    };

    let bios_key = w!(r"HARDWARE\DESCRIPTION\System\BIOS");
    let product =
        read_reg_string(HKEY_LOCAL_MACHINE, bios_key, w!("SystemProductName")).filter(|s| {
            !s.eq_ignore_ascii_case("System Product Name")
                && !s.eq_ignore_ascii_case("To Be Filled By O.E.M.")
        });
    let mfg = read_reg_string(HKEY_LOCAL_MACHINE, bios_key, w!("SystemManufacturer")).filter(|s| {
        !s.eq_ignore_ascii_case("System manufacturer")
            && !s.eq_ignore_ascii_case("To Be Filled By O.E.M.")
    });
    let model_line = product
        .or(mfg)
        .unwrap_or_else(|| "Windows Workstation".into());

    let is_laptop = get_battery_status_full().is_some()
        || computer_name.to_ascii_uppercase().contains("LAPTOP");

    let cpu_key = w!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
    let raw_cpu_name = read_reg_string(HKEY_LOCAL_MACHINE, cpu_key, w!("ProcessorNameString"))
        .unwrap_or_else(|| "x86_64 Processor".into());
    // Strip repetitive trademark noise for clean readable display while keeping exact model
    let clean_cpu = raw_cpu_name
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace("(tm)", "")
        .replace("CPU ", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let processor = if clean_cpu.is_empty() {
        raw_cpu_name
    } else {
        clean_cpu
    };
    let cpu_mhz = read_reg_dword(HKEY_LOCAL_MACHINE, cpu_key, w!("~MHz")).unwrap_or(0);
    let logical_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(0);
    let mut cpu_detail_parts: Vec<String> = Vec::new();
    if logical_threads > 0 {
        cpu_detail_parts.push(format!("{logical_threads} threads"));
    }
    if cpu_mhz > 0 {
        cpu_detail_parts.push(format!("{:.2} GHz", cpu_mhz as f64 / 1000.0));
    }
    let processor_detail = cpu_detail_parts.join("  •  ");

    // Graphics via DXGI (skipping software renderers & duplicates; sort discrete GPU first)
    let mut gpu_entries: Vec<(usize, String)> = Vec::new();
    let mut seen_luid: Vec<(u32, i32)> = Vec::new();
    unsafe {
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            let mut idx = 0u32;
            while let Ok(adapter) = factory.EnumAdapters1(idx) {
                idx += 1;
                if let Ok(desc) = adapter.GetDesc1() {
                    if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                        continue;
                    }
                    let luid = (desc.AdapterLuid.LowPart, desc.AdapterLuid.HighPart);
                    if seen_luid.contains(&luid) {
                        continue;
                    }
                    seen_luid.push(luid);
                    let end = desc
                        .Description
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(desc.Description.len());
                    let raw_name = String::from_utf16_lossy(&desc.Description[..end])
                        .trim()
                        .to_string();
                    let name = raw_name
                        .replace("(R)", "")
                        .replace("(TM)", "")
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    if !name.is_empty() {
                        let ded = desc.DedicatedVideoMemory;
                        let formatted = if ded >= 512 * 1024 * 1024 {
                            format!("{name}  •  {} VRAM", format_vram(ded))
                        } else if ded > 0 {
                            format!("{name}  •  Integrated")
                        } else {
                            name
                        };
                        gpu_entries.push((ded, formatted));
                    }
                }
            }
        }
    }
    // Present highest-VRAM discrete GPU first so the main graphics card is immediately visible
    gpu_entries.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut graphics: Vec<String> = gpu_entries.into_iter().map(|(_, s)| s).collect();
    if graphics.is_empty() {
        graphics.push("Standard Display Adapter".into());
    }

    // Memory size + SMBIOS speed/type
    let total_gb = unsafe {
        let mut ms = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut ms).is_ok() {
            (ms.ullTotalPhys as f64) / (1024.0 * 1024.0 * 1024.0)
        } else {
            0.0
        }
    };
    let (ram_speed, ram_type) = unsafe {
        const RSMB: FIRMWARE_TABLE_PROVIDER = FIRMWARE_TABLE_PROVIDER(u32::from_be_bytes(*b"RSMB"));
        let sz = GetSystemFirmwareTable(RSMB, 0, None);
        if sz > 8 && sz < 256 * 1024 {
            let mut buf = vec![0u8; sz as usize];
            let got = GetSystemFirmwareTable(RSMB, 0, Some(&mut buf));
            if got > 8 {
                parse_smbios_memory_speed_and_type(&buf[..got as usize])
            } else {
                (None, None)
            }
        } else {
            (None, None)
        }
    };
    let size_label = if total_gb > 0.0 {
        // Show standard nominal module size cleanly alongside usable if hardware-reserved reduces it
        let nominal = [
            4.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 64.0, 96.0, 128.0, 192.0, 256.0,
        ]
        .into_iter()
        .find(|&n| total_gb <= n && (n - total_gb) <= n * 0.12);
        if let Some(nom) = nominal {
            if (nom - total_gb).abs() < 0.25 {
                format!("{} GB", nom as u64)
            } else {
                format!("{} GB ({:.1} GB usable)", nom as u64, total_gb)
            }
        } else {
            format!("{:.1} GB", total_gb)
        }
    } else {
        "Unknown".into()
    };
    let mut mem_parts = vec![size_label];
    match (ram_speed, ram_type) {
        (Some(sp), Some(ty)) => mem_parts.push(format!("{sp} MHz {ty}")),
        (Some(sp), None) => mem_parts.push(format!("{sp} MHz")),
        (None, Some(ty)) => mem_parts.push(ty.to_string()),
        (None, None) => {}
    }
    let memory = mem_parts.join("  •  ");

    // Primary display resolution & refresh rate
    let (disp, _) = get_current_display_info();
    let display = if disp.width > 0 && disp.height > 0 {
        if disp.hz > 0 {
            format!("{} × {}  •  {} Hz", disp.width, disp.height, disp.hz)
        } else {
            format!("{} × {}", disp.width, disp.height)
        }
    } else {
        String::new()
    };

    let nt_key = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let raw_prod = read_reg_string(HKEY_LOCAL_MACHINE, nt_key, w!("ProductName"))
        .unwrap_or_else(|| "Windows".into());
    let disp_ver = read_reg_string(HKEY_LOCAL_MACHINE, nt_key, w!("DisplayVersion"));
    let build_num = get_windows_build_number();
    let base_os = if build_num >= 22000 && raw_prod.starts_with("Windows 10") {
        raw_prod.replacen("Windows 10", "Windows 11", 1)
    } else {
        raw_prod
    };
    let os_name = match disp_ver {
        Some(v) if !v.is_empty() && !base_os.contains(&v) => format!("{base_os} ({v})"),
        _ => base_os,
    };
    let ubr = read_reg_dword(HKEY_LOCAL_MACHINE, nt_key, w!("UBR"));
    let os_build = match (build_num, ubr) {
        (b, Some(u)) if b > 0 => format!("Build {b}.{u}"),
        (b, None) if b > 0 => format!("Build {b}"),
        _ => String::new(),
    };

    SystemSpecs {
        computer_name,
        model_line,
        is_laptop,
        processor,
        processor_detail,
        graphics,
        memory,
        display,
        os_name,
        os_build,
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
    fn normalizes_fractional_refresh_rates_preserving_high_hz() {
        let raw = [60, 59, 144, 143, 120, 119, 240, 239, 120, 60, 165, 360];
        assert_eq!(
            normalize_refresh_rates(&raw, 144),
            vec![60, 120, 144, 165, 240, 360]
        );
        // Preserves 59Hz if it is the currently active refresh rate.
        assert_eq!(
            normalize_refresh_rates(&[59, 60, 143, 144], 59),
            vec![59, 60, 144]
        );
        // Preserves 59Hz if 60Hz is not present as a pair.
        assert_eq!(normalize_refresh_rates(&[59, 144], 144), vec![59, 144]);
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
        fs::write(p.cache_dir.join("temp.dat"), b"abcdef").unwrap();
        let unlocked_log = p.logs_dir().join("old.log");
        fs::write(&unlocked_log, b"old log").unwrap();
        let locked_log = p.logs_dir().join("locked.log");
        fs::write(&locked_log, b"locked log").unwrap();

        // Hold an exclusive Windows file handle (share_mode = 0) so remove_file fails gracefully
        let _lock = fs::OpenOptions::new()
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

        drop(_lock);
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
            dt.format_topbar_configured(glass_core::UiLang::En, true, false, true),
            "Dec 6 Sun 00:05"
        );
        assert_eq!(
            dt.format_topbar_configured(glass_core::UiLang::En, false, true, false),
            "12:05:09 AM"
        );
        assert_eq!(
            dt.format_topbar_configured(glass_core::UiLang::Uk, true, true, true),
            "6 гру, Нд 00:05:09"
        );

        let noon = LocalDateTime { hour: 12, ..dt };
        assert_eq!(
            noon.format_topbar_configured(glass_core::UiLang::En, false, false, false),
            "12:05 PM"
        );
        assert!(!is_user_notification_listener_available());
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
}
