use crate::window_control::{
    bring_to_front, minimize_window, request_window_close, restore_window,
};
use glass_core::{config::LogLevel, logging::log_msg};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{s, w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, BOOL, COLORREF, HANDLE, HWND, LPARAM, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MapWindowPoints, MonitorFromWindow, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, ShellExecuteW, QUERY_USER_NOTIFICATION_STATE, QUNS_NOT_PRESENT,
    QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ClipCursor, EnumChildWindows, EnumWindows, FindWindowExW,
    FindWindowW, GetClassNameW, GetForegroundWindow, GetLayeredWindowAttributes, GetParent,
    GetTopWindow, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    PostMessageW, SendMessageTimeoutW, SetForegroundWindow, SetLayeredWindowAttributes, SetParent,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, ShowWindowAsync, GWLP_HWNDPARENT, GWL_EXSTYLE,
    GWL_STYLE, GW_HWNDNEXT, GW_OWNER, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST,
    LAYERED_WINDOW_ATTRIBUTES_FLAGS, LWA_ALPHA, MONITORINFOF_PRIMARY, SC_MINIMIZE,
    SMTO_ABORTIFHUNG, SWP_ASYNCWINDOWPOS, SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_FORCEMINIMIZE, SW_HIDE, SW_MINIMIZE, SW_SHOW,
    SW_SHOWNOACTIVATE, SW_SHOWNORMAL, WM_SYSCOMMAND, WS_CAPTION, WS_CHILD, WS_CLIPSIBLINGS,
    WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};

#[derive(Debug, Clone)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub exe_path: String,
    pub exe_name: String,
    pub is_minimized: bool,
    pub is_active: bool,
    /// Explicit per-window `PKEY_AppUserModel_ID` or packaged process `AppUserModelId`.
    pub aumid: String,
    /// Explicit `PKEY_AppUserModel_RelaunchCommand` set by the window, if any.
    pub relaunch_command: String,
    /// Explicit direct (non-`@dll,-id`) `PKEY_AppUserModel_RelaunchDisplayNameResource`, if any.
    pub relaunch_display_name: String,
}

#[derive(Debug, Clone, Default)]
pub struct WindowShellIdentity {
    pub aumid: String,
    pub relaunch_command: String,
    pub relaunch_display_name: String,
}

#[derive(Clone)]
struct CachedWindowIdentity {
    exe_path: String,
    exe_name: String,
    shell_id: WindowShellIdentity,
    first_seen: Instant,
}

const MAX_WINDOW_IDENTITY_CACHE: usize = 256;
const WINDOW_IDENTITY_SETTLE_WINDOW: Duration = Duration::from_secs(3);

static WINDOW_IDENTITY_CACHE: OnceLock<Mutex<HashMap<(isize, u32), CachedWindowIdentity>>> =
    OnceLock::new();

fn window_identity_cache() -> &'static Mutex<HashMap<(isize, u32), CachedWindowIdentity>> {
    WINDOW_IDENTITY_CACHE.get_or_init(|| Mutex::new(HashMap::with_capacity(64)))
}

pub(crate) fn clear_window_identity_cache() {
    if let Ok(mut guard) = window_identity_cache().lock() {
        guard.clear();
    }
}

/// Resolves or returns cached `(exe_path, exe_name, WindowShellIdentity)` for `(hwnd, raw_pid)`.
/// Newly created windows whose `aumid` is still empty or hosted inside `ApplicationFrameHost.exe`
/// are re-probed for up to 3 seconds so late `SetCurrentProcessExplicitAppUserModelID` / UWP child
/// attachment is captured, while steady-state refreshes do zero `OpenProcess` or COM calls.
fn resolve_window_identity_cached(
    hwnd: HWND,
    raw_pid: u32,
    fallback_title: &str,
) -> (String, String, WindowShellIdentity) {
    let hwnd_val = hwnd.0 as isize;
    let key = (hwnd_val, raw_pid);
    let mut prior_first_seen = None;

    if hwnd_val != 0 && raw_pid != 0 {
        if let Ok(guard) = window_identity_cache().lock() {
            if let Some(cached) = guard.get(&key) {
                let is_frame_host = cached
                    .exe_path
                    .rsplit(['\\', '/'])
                    .next()
                    .is_some_and(|n| n.eq_ignore_ascii_case("applicationframehost.exe"));
                let needs_reprobe = (cached.shell_id.aumid.is_empty() || is_frame_host)
                    && cached.first_seen.elapsed() < WINDOW_IDENTITY_SETTLE_WINDOW;
                if !needs_reprobe {
                    let exe_name = if cached.exe_name.is_empty() {
                        fallback_title.to_string()
                    } else {
                        cached.exe_name.clone()
                    };
                    return (cached.exe_path.clone(), exe_name, cached.shell_id.clone());
                }
                prior_first_seen = Some(cached.first_seen);
            }
        }
    }

    let (effective_pid, exe_path) = resolve_effective_window_pid_and_exe(hwnd);
    let stem = Path::new(&exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    let shell_id = query_window_shell_identity(hwnd, effective_pid);

    if hwnd_val != 0 && raw_pid != 0 {
        if let Ok(mut guard) = window_identity_cache().lock() {
            if guard.len() >= MAX_WINDOW_IDENTITY_CACHE && !guard.contains_key(&key) {
                guard.clear();
            }
            guard.insert(
                key,
                CachedWindowIdentity {
                    exe_path: exe_path.clone(),
                    exe_name: stem.clone(),
                    shell_id: shell_id.clone(),
                    first_seen: prior_first_seen.unwrap_or_else(Instant::now),
                },
            );
        }
    }

    let exe_name = if stem.is_empty() {
        fallback_title.to_string()
    } else {
        stem
    };
    (exe_path, exe_name, shell_id)
}

/// Reads the authoritative Windows taskbar identity properties (`PKEY_AppUserModel_ID`,
/// `PKEY_AppUserModel_RelaunchCommand`, `PKEY_AppUserModel_RelaunchDisplayNameResource`)
/// directly from `hwnd`, falling back to `GetApplicationUserModelId(effective_pid)` for packaged
/// MSIX/UWP apps hosted inside `ApplicationFrameHost.exe`.
pub(crate) fn query_window_shell_identity(hwnd: HWND, effective_pid: u32) -> WindowShellIdentity {
    let mut id = WindowShellIdentity::default();
    if !hwnd.0.is_null() {
        // SAFETY: `SHGetPropertyStoreForWindow` reads in-process window properties without
        // blocking on the target window's message queue; COM interface drops on exit.
        unsafe {
            if let Ok(store) = SHGetPropertyStoreForWindow::<_, IPropertyStore>(hwnd) {
                if let Some(aumid) = crate::shortcut::prop_store_string(
                    &store,
                    &crate::shortcut::PKEY_APP_USER_MODEL_ID,
                ) {
                    id.aumid = aumid;
                }
                if let Some(cmd) = crate::shortcut::prop_store_string(
                    &store,
                    &crate::shortcut::PKEY_APP_USER_MODEL_RELAUNCH_COMMAND,
                ) {
                    id.relaunch_command = cmd;
                }
                if let Some(name) = crate::shortcut::prop_store_string(
                    &store,
                    &crate::shortcut::PKEY_APP_USER_MODEL_RELAUNCH_DISPLAY_NAME_RESOURCE,
                ) {
                    // Skip unexpanded `@dll,-id` resource references on hot paths.
                    if !name.starts_with('@') {
                        id.relaunch_display_name = name;
                    }
                }
            }
        }
    }
    if id.aumid.is_empty() && effective_pid != 0 {
        if let Some(pkg_aumid) = query_pid_aumid(effective_pid) {
            id.aumid = pkg_aumid;
        }
    }
    id
}

/// Resolves `(effective_pid, exe_path)` for `hwnd` in a single pass, descending into the hosted
/// child window when `hwnd` is owned by `ApplicationFrameHost.exe`.
fn resolve_effective_window_pid_and_exe(hwnd: HWND) -> (u32, String) {
    // SAFETY: Queries window PID and child window PID synchronously (no `SendMessage`).
    unsafe {
        let mut raw_pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut raw_pid));
        let Some(raw_path) = get_pid_exe_path(raw_pid) else {
            return (raw_pid, String::new());
        };
        let is_frame_host = raw_path
            .rsplit(['\\', '/'])
            .next()
            .is_some_and(|n| n.eq_ignore_ascii_case("applicationframehost.exe"));
        if is_frame_host {
            let mut probe = UwpChildPidProbe {
                host_pid: raw_pid,
                found_pid: 0,
            };
            let _ = EnumChildWindows(
                hwnd,
                Some(enum_uwp_child_pid_cb),
                LPARAM(&mut probe as *mut UwpChildPidProbe as isize),
            );
            if probe.found_pid != 0 {
                if let Some(child_path) = get_pid_exe_path(probe.found_pid) {
                    return (probe.found_pid, child_path);
                }
                return (probe.found_pid, raw_path);
            }
        }
        (raw_pid, raw_path)
    }
}

type GetAppUserModelIdFn = unsafe extern "system" fn(HANDLE, *mut u32, *mut u16) -> i32;

fn load_get_aumid_fn() -> Option<GetAppUserModelIdFn> {
    static FN: OnceLock<Option<GetAppUserModelIdFn>> = OnceLock::new();
    *FN.get_or_init(|| {
        // SAFETY: `kernel32.dll` is always loaded in Win32 processes; symbol signature matches
        // Windows `GetApplicationUserModelId(HANDLE, UINT32*, PWSTR)`.
        unsafe {
            let hmod = GetModuleHandleW(w!("kernel32.dll")).ok()?;
            let proc = GetProcAddress(hmod, s!("GetApplicationUserModelId"))?;
            Some(std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                GetAppUserModelIdFn,
            >(proc))
        }
    })
}

pub(crate) fn query_pid_aumid(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let f = load_get_aumid_fn()?;
    // SAFETY: Opens limited-info process handle, calls `GetApplicationUserModelId` with a
    // fixed stack buffer, and closes the handle before returning.
    unsafe {
        let hproc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let rc = f(hproc, &mut len, buf.as_mut_ptr());
        let _ = CloseHandle(hproc);
        if rc == 0 && len > 1 {
            let end = (len as usize).min(buf.len()).saturating_sub(1);
            let s = String::from_utf16_lossy(&buf[..end]).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    }
}

/// Reads explicit `PKEY_AppUserModel_RelaunchIconResource` from `hwnd` (expanding `%VAR%` tokens)
/// so PWAs, Electron apps, and custom launchers render their authentic per-window icon.
pub(crate) fn query_window_relaunch_icon(hwnd: HWND) -> Option<String> {
    if hwnd.0.is_null() {
        return None;
    }
    // SAFETY: In-process window property read via `SHGetPropertyStoreForWindow`; COM interface drops on exit.
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd).ok()?;
        let raw = crate::shortcut::prop_store_string(
            &store,
            &crate::shortcut::PKEY_APP_USER_MODEL_RELAUNCH_ICON_RESOURCE,
        )?;
        let expanded = crate::shortcut::expand_cmd_env_vars(&raw);
        (!expanded.trim().is_empty()).then_some(expanded)
    }
}

/// Resolves the `AppUserModelId` for `hwnd` (checking per-window `PKEY_AppUserModel_ID` first,
/// then packaged process AUMID on the hosted UWP child PID when owned by `ApplicationFrameHost.exe`).
pub(crate) fn query_window_aumid(hwnd: HWND) -> Option<String> {
    if hwnd.0.is_null() {
        return None;
    }
    let (effective_pid, _) = resolve_effective_window_pid_and_exe(hwnd);
    let id = query_window_shell_identity(hwnd, effective_pid);
    (!id.aumid.is_empty()).then_some(id.aumid)
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn get_window_text(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

fn get_class_name(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let copied = GetClassNameW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

pub(crate) fn get_pid_exe_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(handle);
        if ok.is_ok() && size > 0 {
            Some(String::from_utf16_lossy(&buf[..size as usize]))
        } else {
            None
        }
    }
}

fn get_process_exe_path(hwnd: HWND) -> Option<String> {
    let (_, path) = resolve_effective_window_pid_and_exe(hwnd);
    (!path.is_empty()).then_some(path)
}

fn is_window_cloaked(hwnd: HWND) -> bool {
    unsafe {
        let mut cloaked: u32 = 0;
        let res = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut _ as *mut _,
            std::mem::size_of::<u32>() as u32,
        );
        res.is_ok() && cloaked != 0
    }
}

struct EnumContext {
    my_pid: u32,
    fg_hwnd: isize,
    live_keys: HashSet<(isize, u32)>,
    windows: Vec<WindowInfo>,
}

unsafe fn is_trackable_app_window_base(hwnd: HWND, my_pid: u32) -> bool {
    if !IsWindowVisible(hwnd).as_bool() {
        return false;
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == my_pid {
        return false;
    }

    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let is_tool = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
    let is_app = (ex_style & WS_EX_APPWINDOW.0) != 0;
    let is_noactivate = (ex_style & WS_EX_NOACTIVATE.0) != 0;

    if (is_tool || is_noactivate) && !is_app {
        return false;
    }

    let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
    if !owner.0.is_null() && !is_app {
        return false;
    }

    if is_window_cloaked(hwnd) {
        return false;
    }

    if GetWindowTextLengthW(hwnd) <= 0 {
        return false;
    }

    let class_name = get_class_name(hwnd);
    !matches!(
        class_name.as_str(),
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "ApplicationManager_ImmersiveShellWindow"
    )
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        enum_windows_proc_inner(hwnd, lparam)
    }))
    .unwrap_or(BOOL(0))
}

unsafe fn enum_windows_proc_inner(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if lparam.0 == 0 {
        return BOOL(0);
    }
    let ctx = &mut *(lparam.0 as *mut EnumContext);
    if !is_trackable_app_window_base(hwnd, ctx.my_pid) {
        return BOOL(1);
    }

    let title = get_window_text(hwnd);
    if title.is_empty() {
        return BOOL(1);
    }

    let mut raw_pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut raw_pid));
    let hwnd_val = hwnd.0 as isize;
    if hwnd_val != 0 && raw_pid != 0 {
        ctx.live_keys.insert((hwnd_val, raw_pid));
    }
    let (exe_path, exe_name, shell_id) = resolve_window_identity_cached(hwnd, raw_pid, &title);

    ctx.windows.push(WindowInfo {
        hwnd: hwnd_val,
        title,
        exe_path,
        exe_name,
        is_minimized: IsIconic(hwnd).as_bool(),
        is_active: hwnd_val == ctx.fg_hwnd,
        aumid: shell_id.aumid,
        relaunch_command: shell_id.relaunch_command,
        relaunch_display_name: shell_id.relaunch_display_name,
    });

    BOOL(1)
}

pub fn enumerate_app_windows() -> Vec<WindowInfo> {
    enumerate_app_windows_except_pid(std::process::id())
}

fn enumerate_app_windows_except_pid(excluded_pid: u32) -> Vec<WindowInfo> {
    unsafe {
        let fg = GetForegroundWindow();
        let mut ctx = EnumContext {
            my_pid: excluded_pid,
            fg_hwnd: fg.0 as isize,
            live_keys: HashSet::with_capacity(32),
            windows: Vec::with_capacity(32),
        };
        let _ = EnumWindows(
            Some(enum_windows_proc),
            LPARAM(&mut ctx as *mut EnumContext as isize),
        );
        if let Ok(mut guard) = window_identity_cache().lock() {
            if !guard.is_empty() {
                guard.retain(|k, _| ctx.live_keys.contains(k));
            }
        }
        ctx.windows
    }
}

/// Window class of GlassShell Settings, our one window that the Dock lists like any app.
pub const SETTINGS_WINDOW_CLASS: PCWSTR = w!("GlassShellSettings");

/// The open Settings window for the Dock. [`enumerate_app_windows`] leaves our windows out because
/// its other users look for foreign apps.
pub fn open_settings_window() -> Option<WindowInfo> {
    // SAFETY: Read-only queries; the handle is checked to be ours.
    unsafe {
        let hwnd = FindWindowW(SETTINGS_WINDOW_CLASS, None).ok()?;
        let hwnd_val = hwnd.0 as isize;
        if !is_own_window(hwnd_val) || !is_trackable_app_window_base(hwnd, 0) {
            return None;
        }
        let title = get_window_text(hwnd);
        let (exe_path, exe_name, shell_id) =
            resolve_window_identity_cached(hwnd, std::process::id(), &title);
        Some(WindowInfo {
            hwnd: hwnd_val,
            title,
            exe_path,
            exe_name,
            is_minimized: IsIconic(hwnd).as_bool(),
            is_active: GetForegroundWindow() == hwnd,
            aumid: shell_id.aumid,
            relaunch_command: shell_id.relaunch_command,
            relaunch_display_name: glass_core::APP_NAME.to_string(),
        })
    }
}

static WINDOW_LIST_LISTENER: AtomicIsize = AtomicIsize::new(0);
static WINDOW_LIST_MSG: AtomicU32 = AtomicU32::new(0);
static WINDOW_LIST_CHANGE_POSTED: AtomicBool = AtomicBool::new(false);

/// Sets the window that gets `msg` when the list of open windows changes (`0` removes it).
pub fn set_window_list_listener(hwnd: isize, msg: u32) {
    WINDOW_LIST_MSG.store(msg, Ordering::Relaxed);
    WINDOW_LIST_CHANGE_POSTED.store(false, Ordering::Relaxed);
    WINDOW_LIST_LISTENER.store(hwnd, Ordering::Release);
}

/// Asks the listener to read the windows again. Our own windows raise no window events, and the
/// command queue waits while Settings is open. Changes in a row become one message.
pub fn notify_window_list_changed() {
    let hwnd = WINDOW_LIST_LISTENER.load(Ordering::Acquire);
    if hwnd == 0 || WINDOW_LIST_CHANGE_POSTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let msg = WINDOW_LIST_MSG.load(Ordering::Relaxed);
    // SAFETY: Only posts; a stale handle makes the call fail.
    if let Err(e) = unsafe { PostMessageW(HWND(hwnd as *mut _), msg, WPARAM(0), LPARAM(0)) } {
        WINDOW_LIST_CHANGE_POSTED.store(false, Ordering::Release);
        log_msg(
            LogLevel::Warn,
            "windows",
            &format!("The Dock was not told about a window change: {e}"),
        );
    }
}

/// The listener calls this when it handles the message.
pub fn take_window_list_change() {
    WINDOW_LIST_CHANGE_POSTED.store(false, Ordering::Release);
}

/// Enumerates open application windows for `Alt+Tab`, guaranteeing that `explicit_fg_hwnd`
/// (if it is a valid visible external non-shell window such as a borderless fullscreen game)
/// is present at index `0` so the first `Alt+Tab` press always switches away from it.
/// Our own regular windows (Settings) are listed too; bars, popups and sheets are tool windows.
pub fn enumerate_app_windows_including_fg(explicit_fg_hwnd: isize) -> Vec<WindowInfo> {
    let mut list = enumerate_app_windows_except_pid(0);
    if explicit_fg_hwnd == 0 {
        return list;
    }
    if let Some(pos) = list.iter().position(|w| w.hwnd == explicit_fg_hwnd) {
        if pos > 0 {
            let fg_item = list.remove(pos);
            list.insert(0, fg_item);
        }
        return list;
    }
    // SAFETY: Validates live window handle, process ownership, visibility, and shell class exclusion.
    unsafe {
        let h = HWND(explicit_fg_hwnd as *mut _);
        if !IsWindow(h).as_bool() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
            return list;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return list;
        }
        let cls = get_class_name(h);
        if is_shell_system_class(&cls) || is_window_cloaked(h) {
            return list;
        }
        let raw_title = get_window_text(h);
        let (exe_path, exe_name, shell_id) = resolve_window_identity_cached(h, pid, &raw_title);
        let title = if raw_title.trim().is_empty() {
            if !exe_name.is_empty() {
                exe_name.clone()
            } else {
                cls
            }
        } else {
            raw_title
        };
        list.insert(
            0,
            WindowInfo {
                hwnd: explicit_fg_hwnd,
                title,
                exe_path,
                exe_name,
                is_minimized: false,
                is_active: true,
                aumid: shell_id.aumid,
                relaunch_command: shell_id.relaunch_command,
                relaunch_display_name: shell_id.relaunch_display_name,
            },
        );
    }
    list
}

/// Returns `true` if a class name belongs to Windows desktop / shell chrome overlays
/// (including Windows 11 XAML popup/context-menu hosts) that must never be treated as a
/// fullscreen application/game or forcibly minimized.
pub fn is_shell_system_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "Progman"
            | "WorkerW"
            | "Shell_Desktop"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "XamlExplorerHostIslandWindow"
            | "Xaml_WindowedPopupClass"
            | "TopLevelWindowForOverflowXamlIsland"
            | "DesktopWindowXamlSource"
            | "Microsoft.UI.Content.PopupWindowSiteBridge"
            | "Microsoft.UI.Content.DesktopChildSiteBridge"
            | "Shell_InputSwitchTopLevelWindow"
            | "Shell_InputSwitchDismissOverlayWindow"
            | "ControlCenterWindow"
            | "NotifyIconOverflowWindow"
            | "NativeHWNDHost"
            | "TaskListThumbnailWnd"
            | "MultitaskingViewFrame"
            | "ForegroundStaging"
            | "ApplicationManager_ImmersiveShellWindow"
            | "#32768"
            | "SysShadow"
    )
}

/// Returns `true` if a window belongs to a Windows shell host process (e.g. `explorer.exe`
/// non-folder chrome/XAML popup hosts or `ShellHost.exe`) that must never be minimized or
/// reordered during Show Desktop. Regular File Explorer folder windows (`CabinetWClass` /
/// `ExploreWClass`) remain eligible.
pub fn is_non_folder_shell_host_window(exe_path: &str, class_name: &str) -> bool {
    let file_name = exe_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match file_name.as_str() {
        "explorer.exe" => !matches!(class_name, "CabinetWClass" | "ExploreWClass"),
        "shellhost.exe"
        | "shellexperiencehost.exe"
        | "startmenuexperiencehost.exe"
        | "searchhost.exe"
        | "textinputhost.exe"
        | "dwm.exe"
        | "sihost.exe" => true,
        _ => false,
    }
}

/// Classifies Windows `SHQueryUserNotificationState` fullscreen/presentation states.
pub fn is_quns_fullscreen_state(state: QUERY_USER_NOTIFICATION_STATE) -> bool {
    state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE
}

/// Returns `true` ONLY when Windows reports exclusive Direct3D fullscreen
/// (`QUNS_RUNNING_D3D_FULL_SCREEN`). Borderless fullscreen games (such as CS2
/// Fullscreen Windowed) return `false`, allowing our anti-cheat-safe `Alt+Tab`
/// live grid and its `Desktop` tile to operate seamlessly.
pub fn is_exclusive_d3d_fullscreen() -> bool {
    unsafe {
        SHQueryUserNotificationState()
            .map(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN)
            .unwrap_or(false)
    }
}

/// Pure per-monitor Game Silence predicate.
///
/// Guarantees:
/// - Desktop/shell classes (`Progman`, `WorkerW`, `Shell_TrayWnd`, etc.) never trigger silence.
/// - Invalid, minimized, hidden, or self-owned foreground windows never trigger silence.
/// - A fullscreen app on monitor A silences monitor A while keeping monitor B live.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_monitor_game_silence(
    monitor_rect: (i32, i32, i32, i32),
    fg_monitor_rect: Option<(i32, i32, i32, i32)>,
    fg_is_valid_external: bool,
    fg_is_shell_class: bool,
    fg_covers_monitor: bool,
    quns_fullscreen: bool,
    total_monitors: usize,
) -> bool {
    if !fg_is_valid_external || fg_is_shell_class {
        return false;
    }
    let Some(fg_mon) = fg_monitor_rect else {
        return quns_fullscreen && total_monitors <= 1;
    };
    if fg_mon != monitor_rect {
        return false;
    }
    quns_fullscreen || fg_covers_monitor
}

/// Returns `true` when the specific monitor rectangle is occupied by a fullscreen D3D /
/// presentation / borderless game or app (ignoring desktop/shell windows and other monitors).
pub fn is_monitor_in_fullscreen_game(monitor_rect: RECT) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        let fg_is_valid_external = pid != 0 && pid != std::process::id();
        let class_name = get_class_name(fg);
        let fg_is_shell_class = is_shell_system_class(&class_name);
        if !fg_is_valid_external || fg_is_shell_class {
            return false;
        }
        let monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let fg_mon = if GetMonitorInfoW(monitor, &mut mi).as_bool() {
            Some((
                mi.rcMonitor.left,
                mi.rcMonitor.top,
                mi.rcMonitor.right,
                mi.rcMonitor.bottom,
            ))
        } else {
            None
        };
        let quns_fs = SHQueryUserNotificationState()
            .map(is_quns_fullscreen_state)
            .unwrap_or(false);
        let covers = if fg_mon
            == Some((
                monitor_rect.left,
                monitor_rect.top,
                monitor_rect.right,
                monitor_rect.bottom,
            ))
            && !quns_fs
        {
            window_covers_monitor_rect(fg, monitor_rect)
                || is_borderless_windowed_game_on_monitor(fg, pid, &class_name, &mi)
        } else {
            false
        };
        let total_monitors = windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(
            windows::Win32::UI::WindowsAndMessaging::SM_CMONITORS,
        )
        .max(1) as usize;
        evaluate_monitor_game_silence(
            (
                monitor_rect.left,
                monitor_rect.top,
                monitor_rect.right,
                monitor_rect.bottom,
            ),
            fg_mon,
            fg_is_valid_external,
            fg_is_shell_class,
            covers,
            quns_fs,
            total_monitors,
        )
    }
}

/// Pure rect-coverage helper with configurable pixel tolerance (`2 px` for borderless DXGI
/// flip-model games such as `1920x1079` and DPI rounding edges).
pub fn window_rect_covers_target(win_rect: RECT, target: RECT, tolerance_px: i32) -> bool {
    rect_covers_target(win_rect, target, tolerance_px)
}

/// Pure helper classifying a chromeless borderless-windowed ("fullscreen windowed") game
/// whose bounds were clamped to `rcWork` (for example below `TopAppBarGuard` or above a pinned Dock)
/// rather than full `rcMonitor`.
///
/// Requires all three conditions so normal titled maximized desktop apps and titled windowed
/// games are never misclassified as fullscreen:
/// 1. Window lacks `WS_CAPTION` (`(style_bits & WS_CAPTION.0) != WS_CAPTION.0`).
/// 2. Window covers `mi.rcWork` within `2 px` (`covers_work_area`).
/// 3. Window belongs to a detected game class, store install, or engine (`is_game`).
pub fn is_chromeless_work_area_borderless_game(
    style_bits: u32,
    covers_work_area: bool,
    is_game: bool,
) -> bool {
    let has_caption = (style_bits & WS_CAPTION.0) == WS_CAPTION.0;
    !has_caption && covers_work_area && is_game
}

/// A maximized window with a title bar hangs over the screen edges by its frame, so it covers the
/// whole monitor when no work area is reserved. It is not fullscreen. A real fullscreen window ends
/// exactly at the edges, also when it keeps `WS_CAPTION` (UWP apps).
pub fn is_plain_maximized_window(
    style_bits: u32,
    zoomed: bool,
    win_rect: RECT,
    monitor: RECT,
) -> bool {
    let has_caption = (style_bits & WS_CAPTION.0) == WS_CAPTION.0;
    has_caption
        && zoomed
        && win_rect.left < monitor.left
        && win_rect.top < monitor.top
        && win_rect.right > monitor.right
}

unsafe fn window_covers_monitor_rect(fg: HWND, m: RECT) -> bool {
    let mut win_rect = RECT::default();
    if GetWindowRect(fg, &mut win_rect).is_err() {
        return false;
    }
    let style_bits = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
    if is_plain_maximized_window(style_bits, IsZoomed(fg).as_bool(), win_rect, m) {
        return false;
    }
    // Allow 2px tolerance for borderless fullscreen browsers, video players, and DXGI flip-model games.
    if rect_covers_target(win_rect, m, 2) {
        return true;
    }
    let mut ext_rect = RECT::default();
    if DwmGetWindowAttribute(
        fg,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut ext_rect as *mut _ as *mut _,
        std::mem::size_of::<RECT>() as u32,
    )
    .is_ok()
    {
        return rect_covers_target(ext_rect, m, 2);
    }
    false
}

unsafe fn is_borderless_windowed_game_on_monitor(
    fg: HWND,
    pid: u32,
    class_name: &str,
    mi: &MONITORINFO,
) -> bool {
    let style_bits = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
    if (style_bits & WS_CAPTION.0) == WS_CAPTION.0 {
        return false;
    }
    if !window_covers_monitor_rect(fg, mi.rcWork) {
        return false;
    }
    let (exe_path, _, _) = resolve_window_identity_cached(fg, pid, "");
    let is_game = is_game_process_cached(pid, &exe_path, class_name);
    is_chromeless_work_area_borderless_game(style_bits, true, is_game)
}

/// Detects whether a real fullscreen application or borderless/D3D-exclusive game
/// occupies the given monitor rectangle (ignoring Windows Start/Shell overlays).
pub fn is_monitor_fullscreen(monitor_rect: RECT) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == std::process::id() {
            return false;
        }

        let class_name = get_class_name(fg);
        if is_shell_system_class(&class_name) {
            return false;
        }

        let monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut mi).as_bool() || mi.rcMonitor != monitor_rect {
            return false;
        }

        if let Ok(quns) = SHQueryUserNotificationState() {
            if is_quns_fullscreen_state(quns) {
                return true;
            }
        }

        window_covers_monitor_rect(fg, mi.rcMonitor)
            || is_borderless_windowed_game_on_monitor(fg, pid, &class_name, &mi)
    }
}

/// Detects whether a real fullscreen application or borderless-windowed game occupies
/// **any** connected monitor (primary or secondary), ignoring Windows Start/Shell overlays.
pub fn is_any_foreground_fullscreen() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return false;
        }

        let class_name = get_class_name(fg);
        if is_shell_system_class(&class_name) {
            return false;
        }

        if let Ok(quns) = SHQueryUserNotificationState() {
            if is_quns_fullscreen_state(quns) {
                return true;
            }
        }

        let monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut mi).as_bool() {
            return false;
        }

        window_covers_monitor_rect(fg, mi.rcMonitor)
            || is_borderless_windowed_game_on_monitor(fg, pid, &class_name, &mi)
    }
}

/// Detects whether a real fullscreen application or borderless-fullscreen game
/// occupies the **primary** monitor (ignoring secondary monitors and Windows Start/Shell overlays).
pub fn is_foreground_fullscreen() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == std::process::id() {
            return false;
        }

        let class_name = get_class_name(fg);
        if is_shell_system_class(&class_name) {
            return false;
        }

        let monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut mi).as_bool() {
            return false;
        }

        // Only hide primary-monitor Dock/TopBar when the fullscreen window is on the PRIMARY monitor
        if (mi.dwFlags & MONITORINFOF_PRIMARY) == 0 {
            return false;
        }

        if let Ok(quns) = SHQueryUserNotificationState() {
            if is_quns_fullscreen_state(quns) {
                return true;
            }
        }

        window_covers_monitor_rect(fg, mi.rcMonitor)
            || is_borderless_windowed_game_on_monitor(fg, pid, &class_name, &mi)
    }
}

unsafe fn is_window_maximized_or_overlapping_dock_on_monitor(
    hwnd: HWND,
    dock_top_px: i32,
    target_monitor_rect: Option<RECT>,
) -> bool {
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return false;
    }
    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(monitor, &mut mi).as_bool() {
        return false;
    }
    let matches_target = if let Some(target) = target_monitor_rect {
        mi.rcMonitor.left == target.left
            && mi.rcMonitor.top == target.top
            && mi.rcMonitor.right == target.right
            && mi.rcMonitor.bottom == target.bottom
    } else {
        (mi.dwFlags & MONITORINFOF_PRIMARY) != 0
    };
    if !matches_target {
        return false;
    }
    if IsZoomed(hwnd).as_bool() {
        return true;
    }
    let mut rect = RECT::default();
    let got_rect = DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut rect as *mut _ as *mut _,
        std::mem::size_of::<RECT>() as u32,
    )
    .is_ok()
        || GetWindowRect(hwnd, &mut rect).is_ok();
    if got_rect {
        let win_w = rect.right - rect.left;
        let win_h = rect.bottom - rect.top;
        if win_w > 120 && win_h > 80 && rect.bottom > dock_top_px {
            return true;
        }
    }
    false
}

/// Returns `true` if the active foreground application window is maximized (`IsZoomed`) on the
/// monitor containing `target_rect`. Used by `StandaloneTop` `smart_autohide` (zero polling).
pub fn is_foreground_window_maximized_on(target_rect: RECT) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
            return false;
        }
        if !IsZoomed(fg).as_bool() {
            return false;
        }
        let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(fg_mon, &mut mi).as_bool() {
            return false;
        }
        let cx = target_rect.left + (target_rect.right - target_rect.left) / 2;
        let cy = target_rect.top + (target_rect.bottom - target_rect.top) / 2;
        cx >= mi.rcMonitor.left
            && cx <= mi.rcMonitor.right
            && cy >= mi.rcMonitor.top
            && cy <= mi.rcMonitor.bottom
    }
}

/// Returns `true` if any visible non-minimized application window on the primary monitor
/// is maximized (`IsZoomed`) or overlaps the bottom dock zone (`dock_top_px`).
pub fn is_any_window_maximized_or_overlapping_dock(
    live_windows: &[WindowInfo],
    dock_top_px: i32,
) -> bool {
    is_any_window_maximized_or_overlapping_dock_on_monitor(live_windows, dock_top_px, None)
}

/// Returns `true` if any visible non-minimized application window on `monitor_rect`
/// (or primary monitor when `None`) is maximized or overlaps `dock_top_px`.
pub fn is_any_window_maximized_or_overlapping_dock_on_monitor(
    live_windows: &[WindowInfo],
    dock_top_px: i32,
    monitor_rect: Option<RECT>,
) -> bool {
    unsafe {
        for w in live_windows {
            if w.is_minimized || w.hwnd == 0 {
                continue;
            }
            if is_window_maximized_or_overlapping_dock_on_monitor(
                HWND(w.hwnd as *mut _),
                dock_top_px,
                monitor_rect,
            ) {
                return true;
            }
        }
    }
    false
}

struct BoundsCheckCtx {
    my_pid: u32,
    dock_top_px: i32,
    target_monitor_rect: Option<RECT>,
    any_non_minimized: bool,
    has_overlap: bool,
}

unsafe extern "system" fn bounds_check_enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        bounds_check_enum_proc_inner(hwnd, lparam)
    }))
    .unwrap_or(BOOL(0))
}

unsafe fn bounds_check_enum_proc_inner(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if lparam.0 == 0 {
        return BOOL(0);
    }
    let ctx = &mut *(lparam.0 as *mut BoundsCheckCtx);
    if !is_trackable_app_window_base(hwnd, ctx.my_pid) {
        return BOOL(1);
    }
    if !IsIconic(hwnd).as_bool() {
        ctx.any_non_minimized = true;
        if !ctx.has_overlap
            && is_window_maximized_or_overlapping_dock_on_monitor(
                hwnd,
                ctx.dock_top_px,
                ctx.target_monitor_rect,
            )
        {
            ctx.has_overlap = true;
        }
        if ctx.any_non_minimized && ctx.has_overlap {
            return BOOL(0);
        }
    }
    BOOL(1)
}

/// Zero-allocation check returning `(on_desktop, has_maximized_or_overlapping_dock)`
/// without calling `OpenProcess`, `QueryFullProcessImageNameW`, or `GetWindowTextW`.
pub fn check_desktop_and_dock_overlap(dock_top_px: i32) -> (bool, bool) {
    check_desktop_and_dock_overlap_on_monitor(dock_top_px, None)
}

/// Monitor-aware zero-allocation check returning `(on_desktop, has_maximized_or_overlapping_dock)`.
pub fn check_desktop_and_dock_overlap_on_monitor(
    dock_top_px: i32,
    target_monitor_rect: Option<RECT>,
) -> (bool, bool) {
    unsafe {
        let mut ctx = BoundsCheckCtx {
            my_pid: std::process::id(),
            dock_top_px,
            target_monitor_rect,
            any_non_minimized: false,
            has_overlap: false,
        };
        let _ = EnumWindows(
            Some(bounds_check_enum_proc),
            LPARAM(&mut ctx as *mut BoundsCheckCtx as isize),
        );
        let on_desktop = if !ctx.any_non_minimized {
            true
        } else {
            let fg = GetForegroundWindow();
            !fg.0.is_null() && matches!(get_class_name(fg).as_str(), "Progman" | "WorkerW")
        };
        (on_desktop, ctx.has_overlap)
    }
}

pub fn is_window_minimized(hwnd_val: isize) -> bool {
    if hwnd_val == 0 {
        return false;
    }
    unsafe { IsIconic(HWND(hwnd_val as *mut _)).as_bool() }
}

pub fn activate_or_toggle_window(hwnd_val: isize) {
    unsafe {
        let hwnd = HWND(hwnd_val as *mut _);
        if hwnd.0.is_null() {
            return;
        }
        let fg = GetForegroundWindow();
        if IsIconic(hwnd).as_bool() {
            restore_window(hwnd);
            bring_to_front(hwnd);
        } else if fg == hwnd {
            minimize_window(hwnd);
        } else {
            bring_to_front(hwnd);
        }
    }
}

/// Reliably restores (if minimized) and brings `hwnd_val` to the foreground without ever minimizing it.
/// Used for Windows-taskbar-style drag-and-drop hover activation so users can drag files/text/URLs
/// from Desktop or another app over a Dock icon and drop them straight into the target window.
pub fn restore_and_focus_window(hwnd_val: isize) {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetWindowThreadProcessId, IsWindow,
    };
    unsafe {
        let hwnd = HWND(hwnd_val as *mut _);
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return;
        }
        if IsIconic(hwnd).as_bool() {
            restore_window(hwnd);
        }
        let fg = GetForegroundWindow();
        if fg == hwnd {
            let _ = BringWindowToTop(hwnd);
            return;
        }
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let tgt_tid = GetWindowThreadProcessId(hwnd, None);
        let attach_fg =
            fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let attach_tgt = tgt_tid != 0
            && tgt_tid != cur_tid
            && tgt_tid != fg_tid
            && AttachThreadInput(cur_tid, tgt_tid, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        bring_to_front(hwnd);
        if attach_tgt {
            let _ = AttachThreadInput(cur_tid, tgt_tid, false);
        }
        if attach_fg {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
}

/// Opens one or more dropped file/folder paths with a target application executable.
pub fn open_paths_with_app(app_path: &str, file_paths: &[String]) {
    if app_path.is_empty() || file_paths.is_empty() {
        return;
    }
    let quoted_args: String = file_paths
        .iter()
        .map(|p| format!("\"{}\"", p.replace('"', "")))
        .collect::<Vec<_>>()
        .join(" ");
    launch_app(app_path, &quoted_args);
}

pub fn close_window(hwnd_val: isize) {
    request_window_close(HWND(hwnd_val as *mut _));
}

/// Posts `WM_CLOSE` to every valid window handle in `hwnds`.
pub fn close_all_windows(hwnds: &[isize]) {
    for &hwnd in hwnds {
        close_window(hwnd);
    }
}

/// Returns `true` for critical Windows shell/system processes that must never be
/// force-terminated from a Dock context menu.
pub fn is_protected_system_process(exe_name_or_path: &str) -> bool {
    let file_name = exe_name_or_path
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    matches!(
        file_name.as_str(),
        "explorer.exe"
            | "csrss.exe"
            | "winlogon.exe"
            | "lsass.exe"
            | "dwm.exe"
            | "svchost.exe"
            | "smss.exe"
            | "services.exe"
            | "wininit.exe"
            | "system"
            | "ntoskrnl.exe"
            | "sihost.exe"
            | "ctfmon.exe"
            | "conhost.exe"
            | "startmenuexperiencehost.exe"
            | "shellexperiencehost.exe"
            | "glass_shell.exe"
    )
}

struct UwpChildPidProbe {
    host_pid: u32,
    found_pid: u32,
}

unsafe extern "system" fn enum_uwp_child_pid_cb(child: HWND, lparam: LPARAM) -> BOOL {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if lparam.0 == 0 {
            return BOOL(0);
        }
        // SAFETY: `lparam` points to stack-owned `UwpChildPidProbe` for the synchronous duration of `EnumChildWindows`.
        let probe = unsafe { &mut *(lparam.0 as *mut UwpChildPidProbe) };
        let mut child_pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(child, Some(&mut child_pid));
        }
        if child_pid != 0 && child_pid != probe.host_pid {
            probe.found_pid = child_pid;
            return BOOL(0);
        }
        BOOL(1)
    }))
    .unwrap_or(BOOL(0))
}

/// Force-terminates the owning application process of `hwnd_val`, refusing to kill
/// GlassShell itself or critical Windows system/shell processes.
/// For UWP `ApplicationFrameHost.exe` windows, resolves the hosted child process PID first
/// so other UWP apps remain unaffected.
pub fn terminate_app_process(hwnd_val: isize) -> bool {
    let hwnd = HWND(hwnd_val as *mut _);
    if hwnd.0.is_null() {
        return false;
    }
    // SAFETY: Win32 handle checks and `OpenProcess`/`TerminateProcess` with strict PID & denylist guards
    // and immediate `CloseHandle` cleanup.
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return false;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return false;
        }
        let Some(mut exe_path) = get_pid_exe_path(pid) else {
            return false;
        };
        let exe_lower = exe_path
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if exe_lower == "applicationframehost.exe" {
            let mut probe = UwpChildPidProbe {
                host_pid: pid,
                found_pid: 0,
            };
            let _ = EnumChildWindows(
                hwnd,
                Some(enum_uwp_child_pid_cb),
                LPARAM(&mut probe as *mut _ as isize),
            );
            if probe.found_pid == 0 || probe.found_pid == std::process::id() {
                return false;
            }
            pid = probe.found_pid;
            let Some(child_exe) = get_pid_exe_path(pid) else {
                return false;
            };
            exe_path = child_exe;
        }
        if is_protected_system_process(&exe_path) {
            return false;
        }
        // Release any active cursor confinement and demote topmost / foreground state BEFORE
        // hard-terminating fullscreen games (e.g. CS2 / Source 2 / DXGI) so Explorer's desktop
        // does not get left with stale cursor-clip or dead foreground focus.
        let _ = ClipCursor(None);
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_TOPMOST.0) != 0 {
            let _ = SetWindowPos(
                hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            );
        }
        let fg_before = GetForegroundWindow();
        let mut fg_pid: u32 = 0;
        if !fg_before.0.is_null() {
            GetWindowThreadProcessId(fg_before, Some(&mut fg_pid));
        }
        if fg_before == hwnd || fg_pid == pid {
            focus_desktop_shell();
        }

        let (handle, can_sync) =
            match OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) {
                Ok(h) => (h, true),
                Err(_) => match OpenProcess(PROCESS_TERMINATE, false, pid) {
                    Ok(h) => (h, false),
                    Err(_) => return false,
                },
            };
        let terminated = TerminateProcess(handle, 1).is_ok();
        if terminated && can_sync {
            // Brief bounded wait so the kernel finishes tearing down the killed process's
            // HWNDs, DXGI fullscreen session, and cursor clip before we restore focus.
            let _ = WaitForSingleObject(handle, 200);
        }
        let _ = CloseHandle(handle);

        if terminated {
            let _ = ClipCursor(None);
            let fg_after = GetForegroundWindow();
            let mut fg_after_pid: u32 = 0;
            if !fg_after.0.is_null() {
                GetWindowThreadProcessId(fg_after, Some(&mut fg_after_pid));
            }
            let fg_invalid = fg_after.0.is_null()
                || !IsWindow(fg_after).as_bool()
                || !IsWindowVisible(fg_after).as_bool()
                || IsIconic(fg_after).as_bool()
                || fg_after_pid == pid;
            if fg_invalid {
                focus_desktop_shell();
            }
        }
        terminated
    }
}

pub fn launch_app(path: &str, args: &str) {
    let explorer = crate::system_ops::win_root_exe("explorer.exe");
    let (actual_path, actual_args) = if path.starts_with("shell:") && args.is_empty() {
        (explorer.as_str(), path)
    } else {
        (path, args)
    };
    let wide_path = to_wide(actual_path);
    let wide_args = to_wide(actual_args);
    let wide_open = to_wide("open");
    unsafe {
        let result = ShellExecuteW(
            HWND::default(),
            PCWSTR(wide_open.as_ptr()),
            PCWSTR(wide_path.as_ptr()),
            if actual_args.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(wide_args.as_ptr())
            },
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        // Values up to 32 are error codes, a refused elevation prompt among them.
        if result.0 as usize <= 32 {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Warn,
                "launch",
                &format!("Cannot start {path}: code {}", result.0 as usize),
            );
        }
    }
}

static LAST_EXT_FG_APP: OnceLock<Mutex<(String, String)>> = OnceLock::new();

fn last_ext_fg_store() -> &'static Mutex<(String, String)> {
    LAST_EXT_FG_APP.get_or_init(|| Mutex::new(("Finder".to_string(), "desktop".to_string())))
}

/// Returns the lowercase executable stem for any window handle (`"desktop"` for `Progman`/`WorkerW`).
pub fn get_exe_stem_for_hwnd(hwnd: HWND) -> String {
    if hwnd.0.is_null() {
        return String::new();
    }
    let cls = get_class_name(hwnd);
    if matches!(cls.as_str(), "Progman" | "WorkerW") {
        return "desktop".to_string();
    }
    get_process_exe_path(hwnd)
        .and_then(|p| {
            Path::new(&p)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
        })
        .unwrap_or_default()
}

/// Windows of Explorer that hold the foreground only in passing: the (hidden) taskbar, the task
/// switcher and the window that Windows activates between two apps. They are not an app, so the
/// bar keeps the last one instead of showing "Finder" for a moment.
fn is_transient_shell_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "ForegroundStaging"
            | "XamlExplorerHostIslandWindow"
            | "MultitaskingViewFrame"
            | "TaskSwitcherWnd"
            | "NotifyIconOverflowWindow"
            | "TopLevelWindowForOverflowXamlIsland"
    )
}

/// Returns the foreground window's lowercase executable stem (e.g. `"msedge"`, `"chrome"`, `"code"`).
/// Preserves the last external app when a GlassShell TopBar menu / popover / flyout takes temporary focus!
pub fn get_foreground_exe_stem() -> String {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return last_ext_fg_store()
                .lock()
                .map(|g| g.1.clone())
                .unwrap_or_else(|_| "desktop".to_string());
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == std::process::id() {
            return last_ext_fg_store()
                .lock()
                .map(|g| g.1.clone())
                .unwrap_or_else(|_| "desktop".to_string());
        }
        if is_transient_shell_class(&get_class_name(fg)) {
            return last_ext_fg_store()
                .lock()
                .map(|g| g.1.clone())
                .unwrap_or_else(|_| "desktop".to_string());
        }
        let stem = get_exe_stem_for_hwnd(fg);
        if let Ok(mut g) = last_ext_fg_store().lock() {
            g.1 = stem.clone();
        }
        stem
    }
}

/// Returns the HWND of the current foreground window (if it does not belong to GlassShell).
pub fn get_external_foreground_hwnd() -> isize {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return 0;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == std::process::id() {
            return 0;
        }
        fg.0 as isize
    }
}

/// Returns a clean display name for the currently focused application (for the Top Finder Bar).
/// Keeps showing the active external application while GlassShell popovers/menus are open!
pub fn get_foreground_app_name() -> String {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            return last_ext_fg_store()
                .lock()
                .map(|g| g.0.clone())
                .unwrap_or_else(|_| "Finder".to_string());
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == std::process::id() {
            return last_ext_fg_store()
                .lock()
                .map(|g| g.0.clone())
                .unwrap_or_else(|_| "Finder".to_string());
        }
        let class_name = get_class_name(fg);
        if is_transient_shell_class(&class_name) {
            return last_ext_fg_store()
                .lock()
                .map(|g| g.0.clone())
                .unwrap_or_else(|_| "Finder".to_string());
        }
        let resolved = if matches!(class_name.as_str(), "Progman" | "WorkerW") {
            "Finder".to_string()
        } else {
            let (exe, _, shell_id) = resolve_window_identity_cached(fg, pid, "");
            let exe_stem = Path::new(&exe)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            if exe_stem.eq_ignore_ascii_case("explorer") {
                "Finder".to_string()
            } else if !shell_id.relaunch_display_name.is_empty() {
                shell_id.relaunch_display_name
            } else if let Some(sc) = (!shell_id.aumid.is_empty())
                .then(|| crate::apps_index::lookup_shortcut_by_aumid(&shell_id.aumid))
                .flatten()
            {
                sc.name
            } else if let Some(sc) = (!shell_id.relaunch_command.is_empty())
                .then(|| {
                    crate::shortcut::parse_command_line_exe_and_args(&shell_id.relaunch_command)
                })
                .flatten()
                .filter(|(_, args)| !crate::shortcut::has_scoping_launch_args(args))
                .and_then(|(relaunch_exe, _)| {
                    crate::apps_index::lookup_shortcut_by_exe(&relaunch_exe)
                })
            {
                sc.name
            } else if let Some(sc) = (!exe.is_empty())
                .then(|| crate::apps_index::lookup_shortcut_by_exe(&exe))
                .flatten()
            {
                sc.name
            } else if let Some(ver_name) = (!exe.is_empty())
                .then(|| crate::apps_index::lookup_cached_exe_display_name(&exe))
                .flatten()
            {
                ver_name
            } else if !exe_stem.is_empty() {
                match exe_stem.to_ascii_lowercase().as_str() {
                    "windowsterminal" | "wt" => "Terminal".to_string(),
                    "taskmgr" => "Task Manager".to_string(),
                    _ => exe_stem.to_string(),
                }
            } else {
                let title = get_window_text(fg);
                if !title.is_empty() {
                    title.chars().take(24).collect()
                } else {
                    "Finder".to_string()
                }
            }
        };
        if let Ok(mut g) = last_ext_fg_store().lock() {
            g.0 = resolved.clone();
        }
        resolved
    }
}

/// Returns `true` when the user is viewing the Windows Desktop
/// (either Desktop is focused, e.g. Win+D / clicked wallpaper, or all open app windows are minimized).
pub fn is_on_desktop(live_windows: &[WindowInfo]) -> bool {
    if live_windows.iter().all(|w| w.is_minimized) {
        return true;
    }
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() {
            // Transient null foreground while switching windows should not falsely claim desktop
            return false;
        }
        let cls = get_class_name(fg);
        matches!(cls.as_str(), "Progman" | "WorkerW")
    }
}

// ---------------------------------------------------------------------------
// Force Show Desktop (minimizes ALL apps & borderless fullscreen games like CS2)
// ---------------------------------------------------------------------------

static SHOW_DESKTOP_SAVED: OnceLock<Mutex<Vec<isize>>> = OnceLock::new();

fn show_desktop_store() -> &'static Mutex<Vec<isize>> {
    SHOW_DESKTOP_SAVED.get_or_init(|| Mutex::new(Vec::new()))
}

struct ForceMinEnumCtx {
    my_pid: u32,
    targets: Vec<isize>,
}

unsafe extern "system" fn force_min_enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        force_min_enum_proc_inner(hwnd, lparam)
    }))
    .unwrap_or(BOOL(0))
}

/// Pure filter predicate for `force_toggle_show_desktop` / `show_desktop_from_hwnd`:
/// includes standard top-level app windows AND chromeless/owned fullscreen game windows
/// covering at least 75% of their monitor (while excluding click-through/noactivate overlays).
pub fn should_force_min_include_window(
    is_tool: bool,
    is_noactivate: bool,
    is_app: bool,
    has_owner: bool,
    is_transparent: bool,
    covers_large_monitor_area: bool,
) -> bool {
    if is_noactivate || is_transparent {
        return false;
    }
    if (!is_tool && !has_owner) || is_app {
        return true;
    }
    covers_large_monitor_area
}

/// Pure policy deciding whether switching away from `prev_hwnd` to `target_hwnd` via `Alt+Tab`
/// should demote `prev_hwnd` out of `WS_EX_TOPMOST` so `target_hwnd` is visible on top
/// (matching native Windows behavior: never force-minimizing a borderless game when switching apps).
pub fn should_demote_previous_topmost_window(
    prev_hwnd: isize,
    target_hwnd: isize,
    prev_is_topmost: bool,
) -> bool {
    prev_hwnd != 0 && prev_hwnd != target_hwnd && prev_is_topmost
}

unsafe fn force_min_enum_proc_inner(hwnd: HWND, lparam: LPARAM) -> BOOL {
    if lparam.0 == 0 {
        return BOOL(0);
    }
    let ctx = &mut *(lparam.0 as *mut ForceMinEnumCtx);
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return BOOL(1);
    }
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == ctx.my_pid {
        return BOOL(1);
    }
    let cls = get_class_name(hwnd);
    if is_shell_system_class(&cls) {
        return BOOL(1);
    }
    if let Some(exe_path) = get_pid_exe_path(pid) {
        if is_non_folder_shell_host_window(&exe_path, &cls) {
            return BOOL(1);
        }
    }
    if is_window_cloaked(hwnd) {
        return BOOL(1);
    }
    let mut r = RECT::default();
    if GetWindowRect(hwnd, &mut r).is_err() || (r.right - r.left) < 40 || (r.bottom - r.top) < 30 {
        return BOOL(1);
    }
    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let is_tool = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
    let is_app = (ex_style & WS_EX_APPWINDOW.0) != 0;
    let is_noactivate = (ex_style & WS_EX_NOACTIVATE.0) != 0;
    let is_transparent = (ex_style & WS_EX_TRANSPARENT.0) != 0;
    let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
    let has_owner = !owner.0.is_null();

    let mut covers_large_monitor_area = false;
    if is_tool || has_owner {
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            let mw = (mi.rcMonitor.right - mi.rcMonitor.left).max(1) as i64;
            let mh = (mi.rcMonitor.bottom - mi.rcMonitor.top).max(1) as i64;
            let ww = (r.right - r.left).max(0) as i64;
            let wh = (r.bottom - r.top).max(0) as i64;
            covers_large_monitor_area = ww * wh * 100 >= mw * mh * 75;
        }
    }

    if !should_force_min_include_window(
        is_tool,
        is_noactivate,
        is_app,
        has_owner,
        is_transparent,
        covers_large_monitor_area,
    ) {
        return BOOL(1);
    }
    ctx.targets.push(hwnd.0 as isize);
    BOOL(1)
}

/// Resolves the actual top-level desktop window that hosts `SHELLDLL_DefView` (`Progman` on
/// Win11 24H2/26H2 Raised Desktop and classic desktops, or the sibling top-level `WorkerW`
/// when Explorer moved `SHELLDLL_DefView` there) plus the `SHELLDLL_DefView` child HWND.
unsafe fn find_desktop_defview_host() -> (Option<HWND>, HWND, HWND) {
    let progman = FindWindowW(w!("Progman"), PCWSTR::null())
        .ok()
        .filter(|h| !h.0.is_null())
        .unwrap_or_default();
    if !progman.0.is_null() {
        if let Ok(defview) = FindWindowExW(
            progman,
            HWND::default(),
            w!("SHELLDLL_DefView"),
            PCWSTR::null(),
        ) {
            if !defview.0.is_null() {
                return (Some(progman), defview, progman);
            }
        }
    }
    let mut cur = HWND::default();
    for _ in 0..64 {
        let Ok(worker) = FindWindowExW(HWND::default(), cur, w!("WorkerW"), PCWSTR::null()) else {
            break;
        };
        if worker.0.is_null() {
            break;
        }
        if let Ok(defview) = FindWindowExW(
            worker,
            HWND::default(),
            w!("SHELLDLL_DefView"),
            PCWSTR::null(),
        ) {
            if !defview.0.is_null() {
                return (Some(worker), defview, progman);
            }
        }
        cur = worker;
    }
    let fallback = if !progman.0.is_null() {
        Some(progman)
    } else {
        FindWindowW(w!("WorkerW"), PCWSTR::null())
            .ok()
            .filter(|h| !h.0.is_null())
    };
    (fallback, HWND::default(), progman)
}

unsafe fn focus_desktop_shell() {
    use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    let _ = ClipCursor(None);
    let (target, defview, progman) = find_desktop_defview_host();
    let Some(dt) = target else {
        return;
    };
    // If a sibling top-level `WorkerW` owns `SHELLDLL_DefView`, ensure `Progman` stays behind
    // it so an empty `Progman` layer can never swallow desktop right-clicks.
    if !progman.0.is_null() && dt != progman {
        let _ = SetWindowPos(
            progman,
            HWND_BOTTOM,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        );
    }
    let mut dt_pid: u32 = 0;
    let dt_tid = GetWindowThreadProcessId(dt, Some(&mut dt_pid));
    if dt_pid != 0 {
        let _ = AllowSetForegroundWindow(dt_pid);
    }
    let cur_tid = GetCurrentThreadId();
    let fg = GetForegroundWindow();
    let fg_tid = if !fg.0.is_null() {
        GetWindowThreadProcessId(fg, None)
    } else {
        0
    };
    let att_fg =
        fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
    let att_dt = dt_tid != 0
        && dt_tid != cur_tid
        && dt_tid != fg_tid
        && AttachThreadInput(cur_tid, dt_tid, true).as_bool();
    // Never call `BringWindowToTop(Progman)` — raising `Progman` disrupts Explorer's desktop
    // Z-order and can block desktop right-click context menus on Windows 10/11.
    let _ = SetForegroundWindow(dt);
    if !defview.0.is_null() && IsWindow(defview).as_bool() {
        let _ = SetFocus(defview);
    }
    if att_dt {
        let _ = AttachThreadInput(cur_tid, dt_tid, false);
    }
    if att_fg {
        let _ = AttachThreadInput(cur_tid, fg_tid, false);
    }
}

/// Minimizes `h` cleanly like native Windows: uses standard `SW_MINIMIZE` for normal titled
/// desktop windows and escalates to `HWND_NOTOPMOST` + `SW_FORCEMINIMIZE` only for chromeless
/// borderless/topmost windows (such as CS2) that ignore standard `SW_MINIMIZE`.
unsafe fn force_minimize_single_window(h: HWND) {
    if h.0.is_null() || !IsWindow(h).as_bool() || IsIconic(h).as_bool() {
        return;
    }
    let style_bits = GetWindowLongPtrW(h, GWL_STYLE) as u32;
    let ex_style = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
    let has_caption = (style_bits & WS_CAPTION.0) == WS_CAPTION.0;
    let is_topmost = (ex_style & WS_EX_TOPMOST.0) != 0;
    if has_caption && !is_topmost {
        minimize_window(h);
        return;
    }
    let swp_flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    let _ = SetWindowPos(h, HWND_NOTOPMOST, 0, 0, 0, 0, swp_flags);
    let _ = SetWindowPos(h, HWND_BOTTOM, 0, 0, 0, 0, swp_flags);
    let _ = ShowWindowAsync(h, SW_FORCEMINIMIZE);
    let _ = ShowWindowAsync(h, SW_MINIMIZE);
    let _ = PostMessageW(h, WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
}

unsafe fn prepend_external_target_if_valid(targets: &mut Vec<isize>, candidate: HWND, my_pid: u32) {
    if candidate.0.is_null()
        || !IsWindow(candidate).as_bool()
        || !IsWindowVisible(candidate).as_bool()
        || IsIconic(candidate).as_bool()
    {
        return;
    }
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(candidate, Some(&mut pid));
    if pid == 0 || pid == my_pid {
        return;
    }
    let cls = get_class_name(candidate);
    if is_shell_system_class(&cls) {
        return;
    }
    if let Some(exe_path) = get_pid_exe_path(pid) {
        if is_non_folder_shell_host_window(&exe_path, &cls) {
            return;
        }
    }
    let val = candidate.0 as isize;
    if let Some(pos) = targets.iter().position(|&x| x == val) {
        if pos > 0 {
            targets.remove(pos);
            targets.insert(0, val);
        }
    } else {
        targets.insert(0, val);
    }
}

/// Switches focus from `prev_fg_hwnd` (captured before `Alt+Tab` opened) to `target_hwnd`
/// just like native Windows: releases any active cursor clip, demotes `WS_EX_TOPMOST` if
/// `prev_fg_hwnd` had it so `target_hwnd` renders cleanly on top, and focuses `target_hwnd`
/// without forcibly minimizing borderless-windowed games.
pub fn switch_window_from_alt_tab(prev_fg_hwnd: isize, target_hwnd: isize) {
    if target_hwnd == 0 {
        return;
    }
    unsafe {
        let _ = ClipCursor(None);
        let prev_h = HWND(prev_fg_hwnd as *mut _);
        if prev_fg_hwnd != 0 && prev_fg_hwnd != target_hwnd && IsWindow(prev_h).as_bool() {
            let mut prev_pid: u32 = 0;
            GetWindowThreadProcessId(prev_h, Some(&mut prev_pid));
            let prev_cls = get_class_name(prev_h);
            if prev_pid != 0 && prev_pid != std::process::id() && !is_shell_system_class(&prev_cls)
            {
                let ex_style = GetWindowLongPtrW(prev_h, GWL_EXSTYLE) as u32;
                let prev_topmost = (ex_style & WS_EX_TOPMOST.0) != 0;
                if should_demote_previous_topmost_window(prev_fg_hwnd, target_hwnd, prev_topmost) {
                    let _ = SetWindowPos(
                        prev_h,
                        HWND_NOTOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
                    );
                }
            }
        }
        // Picking the already-active window must only keep it focused: the Dock's click-to-toggle
        // (`activate_or_toggle_window`) would minimize it.
        restore_and_focus_window(target_hwnd);
    }
}

/// `true` when `hwnd` belongs to this process.
pub fn is_own_window(hwnd: isize) -> bool {
    let mut pid: u32 = 0;
    // SAFETY: Read-only query; a stale handle leaves `pid` at 0.
    unsafe { GetWindowThreadProcessId(HWND(hwnd as *mut _), Some(&mut pid)) };
    pid == std::process::id()
}

/// Lets the app the user switched to cover our always-on-top window `hwnd`.
/// Does nothing while the foreground window is one of ours (a sheet, a menu).
pub fn yield_topmost_to_foreground(hwnd: isize) {
    // SAFETY: Read-only queries plus z-order changes of a window owned by this thread.
    unsafe {
        let fg = GetForegroundWindow();
        if is_own_window(fg.0 as isize) {
            return;
        }
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let own = HWND(hwnd as *mut _);
        if !IsWindow(own).as_bool() {
            return;
        }
        if let Err(e) = SetWindowPos(own, HWND_NOTOPMOST, 0, 0, 0, 0, flags) {
            log_msg(
                LogLevel::Warn,
                "windows",
                &format!("Failed to lower an own window: {e}"),
            );
            return;
        }
        // The new foreground window may already be raised: go right below it. Never below the
        // desktop or an always-on-top window.
        let fg_topmost = GetWindowLongPtrW(fg, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        if !fg.0.is_null() && !fg_topmost && !is_shell_system_class(&get_class_name(fg)) {
            if let Err(e) = SetWindowPos(own, fg, 0, 0, 0, 0, flags) {
                log_msg(
                    LogLevel::Warn,
                    "windows",
                    &format!("Failed to place an own window below the active one: {e}"),
                );
            }
        }
    }
}

/// Puts an own window back on top when the user returns to it.
pub fn reclaim_topmost(hwnd: isize) {
    // SAFETY: Z-order change of a window owned by this thread.
    if let Err(e) = unsafe {
        SetWindowPos(
            HWND(hwnd as *mut _),
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    } {
        log_msg(
            LogLevel::Warn,
            "windows",
            &format!("Failed to raise an own window: {e}"),
        );
    }
}

/// One-way native Show Desktop helper used by the `Alt+Tab` `Desktop` tile, explicitly
/// including `extra_fg_hwnd` (the foreground game HWND saved before `Alt+Tab` took focus).
pub fn show_desktop_from_hwnd(extra_fg_hwnd: isize) {
    unsafe {
        let my_pid = std::process::id();
        let mut ctx = ForceMinEnumCtx {
            my_pid,
            targets: Vec::with_capacity(32),
        };
        let _ = EnumWindows(
            Some(force_min_enum_proc),
            LPARAM(&mut ctx as *mut ForceMinEnumCtx as isize),
        );

        let fg = GetForegroundWindow();
        prepend_external_target_if_valid(&mut ctx.targets, fg, my_pid);
        if extra_fg_hwnd != 0 {
            prepend_external_target_if_valid(
                &mut ctx.targets,
                HWND(extra_fg_hwnd as *mut _),
                my_pid,
            );
        }

        // Transfer focus to Progman FIRST so SDL2 / Source 2 / DXGI games receive
        // WM_ACTIVATEAPP(FALSE) and release cursor confinement before SW_FORCEMINIMIZE.
        focus_desktop_shell();
        for hwnd_val in ctx.targets {
            force_minimize_single_window(HWND(hwnd_val as *mut _));
        }
        focus_desktop_shell();
    }
}

pub fn show_desktop_native() {
    show_desktop_from_hwnd(0);
}

/// How long a dragged file rests on a Dock icon or on the *Show Desktop* corner before it acts.
pub const DRAG_HOVER_ACTIVATE_MS: u32 = 380;

/// Minimizes every window while the user is dragging a file, so it can be dropped on the desktop.
/// The next `force_toggle_show_desktop` brings the windows back.
///
/// Leaves the focus alone: `focus_desktop_shell` attaches input queues, which resets the state of
/// the mouse button, and the drag would end as if the button had been released.
pub fn show_desktop_during_drag() {
    let mut ctx = ForceMinEnumCtx {
        my_pid: std::process::id(),
        targets: Vec::with_capacity(32),
    };
    // SAFETY: `ctx` outlives the synchronous enumeration; the windows are only asked to minimize,
    // asynchronously, so a hung program cannot block the drag.
    unsafe {
        if let Err(e) = EnumWindows(
            Some(force_min_enum_proc),
            LPARAM(&mut ctx as *mut ForceMinEnumCtx as isize),
        ) {
            log_msg(
                LogLevel::Warn,
                "windows",
                &format!("Show desktop during a drag: windows not listed: {e}"),
            );
        }
        for &hwnd in &ctx.targets {
            force_minimize_single_window(HWND(hwnd as *mut _));
        }
    }
    // Nothing to minimize: keep the list of the last time.
    if !ctx.targets.is_empty() {
        *show_desktop_store()
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = ctx.targets;
    }
}

pub fn force_toggle_show_desktop() -> bool {
    unsafe {
        let my_pid = std::process::id();
        let mut ctx = ForceMinEnumCtx {
            my_pid,
            targets: Vec::with_capacity(32),
        };
        let _ = EnumWindows(
            Some(force_min_enum_proc),
            LPARAM(&mut ctx as *mut ForceMinEnumCtx as isize),
        );

        let fg = GetForegroundWindow();
        prepend_external_target_if_valid(&mut ctx.targets, fg, my_pid);

        if !ctx.targets.is_empty() {
            let mut minimized_list = Vec::with_capacity(ctx.targets.len());
            focus_desktop_shell();
            for hwnd_val in ctx.targets {
                force_minimize_single_window(HWND(hwnd_val as *mut _));
                minimized_list.push(hwnd_val);
            }
            if let Ok(mut guard) = show_desktop_store().lock() {
                *guard = minimized_list;
            }
            focus_desktop_shell();
            return true;
        }

        // All windows are already minimized: restore previously minimized batch
        let saved: Vec<isize> = show_desktop_store()
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        let mut last_restored: isize = 0;
        for hwnd_val in saved.into_iter().rev() {
            let h = HWND(hwnd_val as *mut _);
            if IsWindow(h).as_bool() {
                restore_window(h);
                last_restored = hwnd_val;
            }
        }
        if last_restored != 0 {
            restore_and_focus_window(last_restored);
        }
        false
    }
}

// ---------------------------------------------------------------------------
// TopBar Hidden Apps Shelf (tuck any running window into the TopBar Tray icon)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HiddenTrayApp {
    pub hwnd: isize,
    pub pid: u32,
    pub class_name: String,
    pub title: String,
    pub exe_path: String,
    pub exe_name: String,
}

static HIDDEN_TRAY_SHELF: OnceLock<Mutex<Vec<HiddenTrayApp>>> = OnceLock::new();

fn hidden_shelf_store() -> &'static Mutex<Vec<HiddenTrayApp>> {
    HIDDEN_TRAY_SHELF.get_or_init(|| Mutex::new(Vec::new()))
}

pub(crate) fn is_matching_window_identity(
    actual_pid: u32,
    actual_class: &str,
    expected_pid: u32,
    expected_class: &str,
) -> bool {
    expected_pid != 0
        && actual_pid == expected_pid
        && !expected_class.is_empty()
        && actual_class == expected_class
        && !is_shell_system_class(actual_class)
}

pub(crate) fn matches_window_identity(hwnd: HWND, expected_pid: u32, expected_class: &str) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return false;
        }
        let mut actual_pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut actual_pid));
        let actual_class = get_class_name(hwnd);
        is_matching_window_identity(actual_pid, &actual_class, expected_pid, expected_class)
    }
}

fn sync_hidden_tray_recovery_state() {
    let windows: Vec<crate::watchdog::HiddenWindowRecovery> = match hidden_shelf_store().try_lock()
    {
        Ok(g) => g
            .iter()
            .map(|e| crate::watchdog::HiddenWindowRecovery {
                hwnd: e.hwnd,
                pid: e.pid,
                class_name: e.class_name.clone(),
            })
            .collect(),
        Err(std::sync::TryLockError::Poisoned(p)) => p
            .into_inner()
            .iter()
            .map(|e| crate::watchdog::HiddenWindowRecovery {
                hwnd: e.hwnd,
                pid: e.pid,
                class_name: e.class_name.clone(),
            })
            .collect(),
        Err(std::sync::TryLockError::WouldBlock) => return,
    };
    crate::watchdog::update_recovery_hidden_windows(&windows);
}

/// Hides a running window from desktop/Alt+Tab/Dock into GlassShell's TopBar Tray shelf.
/// The window stays alive and can be unfolded/restored anytime from the TopBar Tray popup,
/// and is guaranteed to be restored automatically on GlassShell exit or panic.
pub fn hide_window_to_tray(hwnd_val: isize) -> Option<HiddenTrayApp> {
    if hwnd_val == 0 {
        return None;
    }
    unsafe {
        let hwnd = HWND(hwnd_val as *mut _);
        if !IsWindow(hwnd).as_bool() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let cls = get_class_name(hwnd);
        if cls.is_empty() || is_shell_system_class(&cls) {
            return None;
        }
        let title = get_window_text(hwnd);
        let exe_path = get_process_exe_path(hwnd).unwrap_or_default();
        let exe_name = Path::new(&exe_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(if title.is_empty() { "App" } else { &title })
            .to_string();
        let display_title = if title.is_empty() {
            exe_name.clone()
        } else {
            title
        };

        let _ = ShowWindow(hwnd, SW_HIDE);

        let entry = HiddenTrayApp {
            hwnd: hwnd_val,
            pid,
            class_name: cls,
            title: display_title,
            exe_path,
            exe_name,
        };
        if let Ok(mut guard) = hidden_shelf_store().lock() {
            guard.retain(|e| {
                e.hwnd != hwnd_val
                    && matches_window_identity(HWND(e.hwnd as *mut _), e.pid, &e.class_name)
            });
            guard.push(entry.clone());
        }
        sync_hidden_tray_recovery_state();
        Some(entry)
    }
}

/// Lists all currently hidden windows stored in the TopBar Tray shelf (pruning closed or recycled ones).
pub fn list_hidden_tray_windows() -> Vec<HiddenTrayApp> {
    unsafe {
        if let Ok(mut guard) = hidden_shelf_store().lock() {
            guard.retain(|e| {
                let h = HWND(e.hwnd as *mut _);
                matches_window_identity(h, e.pid, &e.class_name) && !IsWindowVisible(h).as_bool()
            });
            return guard.clone();
        }
    }
    Vec::new()
}

pub fn hidden_tray_count() -> usize {
    list_hidden_tray_windows().len()
}

/// Restores and focuses a window previously hidden in the TopBar Tray shelf,
/// verifying window validity, PID, and class name so a recycled HWND is never shown.
pub fn restore_window_from_tray(hwnd_val: isize) -> bool {
    if hwnd_val == 0 {
        return false;
    }
    let entry = hidden_shelf_store().lock().ok().and_then(|mut guard| {
        let pos = guard.iter().position(|e| e.hwnd == hwnd_val)?;
        Some(guard.remove(pos))
    });
    sync_hidden_tray_recovery_state();
    let Some(entry) = entry else {
        return false;
    };
    unsafe {
        let hwnd = HWND(hwnd_val as *mut _);
        if matches_window_identity(hwnd, entry.pid, &entry.class_name) {
            let _ = ShowWindow(hwnd, SW_SHOW);
            if IsIconic(hwnd).as_bool() {
                restore_window(hwnd);
            }
            bring_to_front(hwnd);
            return true;
        }
    }
    false
}

/// Restores EVERY verified window tucked into the TopBar Tray shelf.
/// Called on clean exit, panic hook, session end, and "Show All" button so no user window is ever lost.
pub fn restore_all_hidden_tray_windows() {
    let entries: Vec<HiddenTrayApp> = match hidden_shelf_store().try_lock() {
        Ok(mut g) => std::mem::take(&mut *g),
        Err(std::sync::TryLockError::Poisoned(p)) => std::mem::take(&mut *p.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => Vec::new(),
    };
    sync_hidden_tray_recovery_state();
    unsafe {
        for e in entries {
            let hwnd = HWND(e.hwnd as *mut _);
            if matches_window_identity(hwnd, e.pid, &e.class_name) {
                let _ = ShowWindow(hwnd, SW_SHOW);
                if IsIconic(hwnd).as_bool() {
                    restore_window(hwnd);
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// HI-1: Lightweight GameDetector, Per-Monitor Occlusion Engine &
//       Win11 24H2/25H2 Raised Desktop Host Discovery
// ---------------------------------------------------------------------------

/// Minimum continuous duration an occlusion condition must persist before auto-pause engages,
/// preventing Alt+Tab and 1-frame popup flashes. Resuming when uncovered is always `0 ms`.
pub const AUTO_PAUSE_DEBOUNCE: Duration = Duration::from_millis(500);

const GAME_STORE_FOLDERS: &[&str] = &[
    r"\steamapps\common\",
    r"\epic games\",
    r"\xboxgames\",
    r"\gog galaxy\games\",
    r"\gog games\",
    r"\riot games\",
    r"\ubisoft game launcher\games\",
    r"\ea games\",
    r"\origin games\",
    r"\battle.net\games\",
];

const GAME_NEIGHBOR_MARKERS: &[&str] = &[
    "UnityPlayer.dll",
    "GameAssembly.dll",
    "steam_api64.dll",
    "steam_api.dll",
    "EOSSDK-Win64-Shipping.dll",
    "EasyAntiCheat",
    "BattlEye",
    "Galaxy64.dll",
    "nvngx_dlss.dll",
    "amd_fidelityfx_dx12.dll",
    "sl.interposer.dll",
    "bink2w64.dll",
    "fmodstudio.dll",
    "PhysX3_x64.dll",
    "PhysX_64.dll",
    "oo2core_9_win64.dll",
    "oo2core_8_win64.dll",
];

const MAX_GAME_PID_CACHE: usize = 256;
static GAME_PID_CACHE: OnceLock<Mutex<HashMap<u32, (String, bool)>>> = OnceLock::new();

fn game_pid_cache() -> &'static Mutex<HashMap<u32, (String, bool)>> {
    GAME_PID_CACHE.get_or_init(|| Mutex::new(HashMap::with_capacity(32)))
}

/// Returns `true` for well-known game engine window classes (zero disk I/O).
pub fn is_game_window_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "UnrealWindow"
            | "UnityWndClass"
            | "SDL_app"
            | "Valve001"
            | "CryENGINE"
            | "GLFW30"
            | "RiotWindowClass"
    )
}

/// Returns the canonical store-launcher family name (e.g. `"steam"`, `"epic"`, `"ea"`,
/// `"ubisoft"`, `"battlenet"`, `"gog"`, `"riot"`) for known game store clients and their
/// UI/helper subprocesses, and `None` for actual games or unrelated applications.
pub fn game_store_launcher_family(exe_path: &str) -> Option<&'static str> {
    let norm = exe_path.trim().replace('/', "\\").to_ascii_lowercase();
    if norm.is_empty() || norm.contains(r"\steamapps\") {
        return None;
    }
    if norm.contains(r"\epic games\launcher\") {
        return Some("epic");
    }
    if norm.contains(r"\steam\bin\") {
        return Some("steam");
    }
    let fname = norm.rsplit('\\').next().unwrap_or("");
    match fname {
        "steam.exe" | "steamwebhelper.exe" => Some("steam"),
        "epicgameslauncher.exe" | "epicwebhelper.exe" => Some("epic"),
        "eadesktop.exe" | "eabackgroundservice.exe" => Some("ea"),
        "upc.exe" | "ubisoftconnect.exe" | "uplaywebcore.exe" => Some("ubisoft"),
        "battle.net.exe" | "battle.net helper.exe" => Some("battlenet"),
        "galaxyclient.exe" | "galaxyclient helper.exe" => Some("gog"),
        "riotclientservices.exe" | "riotclientux.exe" | "riotclientuxrender.exe" => Some("riot"),
        _ => None,
    }
}

/// Returns `true` for game store launchers that live inside game store folders
/// but should NOT themselves be treated as fullscreen games.
pub fn is_game_store_launcher_exe(exe_path: &str) -> bool {
    game_store_launcher_family(exe_path).is_some()
}

/// Pure, zero-disk-I/O game path heuristic matching known game store install locations
/// while excluding store launchers.
pub fn is_known_game_exe_path(exe_path: &str) -> bool {
    if exe_path.trim().is_empty() || is_game_store_launcher_exe(exe_path) {
        return false;
    }
    let norm = exe_path.trim().replace('/', "\\").to_ascii_lowercase();
    GAME_STORE_FOLDERS
        .iter()
        .any(|folder| norm.contains(folder))
}

/// Cached per-PID game detector supplementing `SHQueryUserNotificationState`.
/// Performs pure lexical checks first and caches any local neighbor-DLL check per `(pid, exe_path)`
/// so hot event/occlusion loops never re-poll the disk.
pub fn is_game_process_cached(pid: u32, exe_path: &str, class_name: &str) -> bool {
    if is_game_window_class(class_name) {
        return true;
    }
    if exe_path.trim().is_empty() || is_game_store_launcher_exe(exe_path) {
        return false;
    }
    if is_known_game_exe_path(exe_path) {
        return true;
    }
    if pid == 0 {
        return false;
    }
    if let Ok(cache) = game_pid_cache().lock() {
        if let Some((cached_path, is_game)) = cache.get(&pid) {
            if cached_path.eq_ignore_ascii_case(exe_path) {
                return *is_game;
            }
        }
    }

    // One-time local directory check (never hits UNC/network/device paths).
    let detected = if crate::icons::is_blocked_icon_path_lexical(exe_path) {
        false
    } else if let Some(dir) = Path::new(exe_path).parent() {
        GAME_NEIGHBOR_MARKERS.iter().any(|marker| {
            let p = dir.join(marker);
            std::fs::symlink_metadata(&p).is_ok()
        })
    } else {
        false
    };

    if let Ok(mut cache) = game_pid_cache().lock() {
        if cache.len() >= MAX_GAME_PID_CACHE {
            cache.clear();
        }
        cache.insert(pid, (exe_path.to_string(), detected));
    }
    detected
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OcclusionMode {
    FullscreenOnly,
    FullscreenOrMaximized,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorOcclusionTarget {
    /// Win32 display device name (e.g. `\\.\DISPLAY1`).
    pub id: String,
    pub hmonitor: isize,
    pub rect: RECT,
    pub work_rect: RECT,
    pub is_primary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OcclusionWindowSample {
    pub hwnd: isize,
    pub pid: u32,
    pub class_name: String,
    pub exe_path: String,
    pub rect: RECT,
    pub is_maximized: bool,
    pub is_foreground: bool,
    pub is_transparent: bool,
    pub is_cloaked: bool,
    pub is_shell: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerPauseSample {
    pub ac_line_status: u8,
    pub battery_flag: u8,
    pub system_status_flag: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OcclusionProbeSnapshot {
    pub monitors: Vec<MonitorOcclusionTarget>,
    pub windows_z_order: Vec<OcclusionWindowSample>,
    pub quns_fullscreen: bool,
    pub session_locked: bool,
    pub power: Option<PowerPauseSample>,
}

/// Output of the per-monitor occlusion & auto-pause engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityDecision {
    /// Pause all desktop surfaces (`0%` background render ticks).
    pub pause_all: bool,
    /// `true` ONLY when every desktop monitor is 100% occluded (or the session is locked),
    /// making `glass_gfx::trim_gpu_memory()` invisible to the user.
    /// Always `false` for partial multi-monitor occlusion, battery-only pause, or manual pause.
    pub can_release_vram: bool,
    /// Device names (e.g. `\\.\DISPLAY1`) of currently occluded monitors.
    pub paused_monitors: HashSet<String>,
    /// `HMONITOR` handles corresponding to `paused_monitors` for O(1) lookup by widget hosts.
    pub paused_hmonitors: HashSet<isize>,
    /// Whether the primary monitor currently has a fullscreen/game app.
    pub primary_fullscreen: bool,
    pub reason: String,
}

impl ActivityDecision {
    pub fn active() -> Self {
        Self {
            pause_all: false,
            can_release_vram: false,
            paused_monitors: HashSet::new(),
            paused_hmonitors: HashSet::new(),
            primary_fullscreen: false,
            reason: "Desktop visible".to_string(),
        }
    }
}

/// Pure power-rule helper interpreting Win32 `SYSTEM_POWER_STATUS`:
/// - `ac_line_status`: `0` = Battery, `1` = AC, `255` = Unknown.
/// - `battery_flag`: bit `0x80` (`128`) = No system battery (desktop PC).
/// - `system_status_flag`: `1` = Windows Energy/Battery Saver active.
pub fn evaluate_power_pause(
    pause_on_battery: bool,
    ac_line_status: u8,
    battery_flag: u8,
    system_status_flag: u8,
) -> Option<&'static str> {
    if !pause_on_battery {
        return None;
    }
    if system_status_flag == 1 {
        return Some("Windows Power Saver active");
    }
    let has_battery = (battery_flag & 0x80) == 0;
    if ac_line_status == 0 && has_battery {
        return Some("Running on Battery power");
    }
    None
}

fn rect_covers_target(win: RECT, target: RECT, tolerance_px: i32) -> bool {
    let w = target.right - target.left;
    let h = target.bottom - target.top;
    if w <= 0 || h <= 0 {
        return false;
    }
    win.left <= target.left + tolerance_px
        && win.top <= target.top + tolerance_px
        && win.right >= target.right - tolerance_px
        && win.bottom >= target.bottom - tolerance_px
}

fn rect_center_inside(win: RECT, monitor: RECT) -> bool {
    let cx = win.left.saturating_add(win.right) / 2;
    let cy = win.top.saturating_add(win.bottom) / 2;
    cx >= monitor.left && cx < monitor.right && cy >= monitor.top && cy < monitor.bottom
}

/// Pure, deterministic per-monitor occlusion evaluator over a probed snapshot.
pub fn evaluate_occlusion_snapshot(
    snapshot: &OcclusionProbeSnapshot,
    mode: OcclusionMode,
    pause_on_battery: bool,
) -> ActivityDecision {
    if snapshot.session_locked {
        return ActivityDecision {
            pause_all: true,
            can_release_vram: true,
            paused_monitors: snapshot.monitors.iter().map(|m| m.id.clone()).collect(),
            paused_hmonitors: snapshot.monitors.iter().map(|m| m.hmonitor).collect(),
            primary_fullscreen: true,
            reason: "Session locked".to_string(),
        };
    }

    let mut paused_monitors = HashSet::new();
    let mut paused_hmonitors = HashSet::new();
    let mut primary_fullscreen = false;
    let mut reason = String::new();

    for mon in &snapshot.monitors {
        let mut covered_reason: Option<&'static str> = None;

        for win in &snapshot.windows_z_order {
            if win.is_cloaked || win.is_transparent || win.is_shell {
                continue;
            }
            if is_shell_system_class(&win.class_name) {
                continue;
            }

            let covers_full = rect_covers_target(win.rect, mon.rect, 2);
            let is_game = win.is_foreground
                && rect_center_inside(win.rect, mon.rect)
                && (is_game_window_class(&win.class_name) || is_known_game_exe_path(&win.exe_path));

            if covers_full {
                covered_reason = Some(if is_game {
                    "Fullscreen game"
                } else {
                    "Fullscreen window"
                });
                if mon.is_primary {
                    primary_fullscreen = true;
                }
                break;
            }

            if win.is_foreground
                && snapshot.quns_fullscreen
                && rect_center_inside(win.rect, mon.rect)
            {
                covered_reason = Some("Exclusive D3D / Presentation fullscreen");
                if mon.is_primary {
                    primary_fullscreen = true;
                }
                break;
            }

            if is_game && rect_covers_target(win.rect, mon.work_rect, 2) {
                covered_reason = Some("Borderless game window");
                if mon.is_primary {
                    primary_fullscreen = true;
                }
                break;
            }

            if mode == OcclusionMode::FullscreenOrMaximized
                && (win.is_maximized && rect_center_inside(win.rect, mon.rect)
                    || rect_covers_target(win.rect, mon.work_rect, 1))
            {
                covered_reason = Some("Maximized window covering desktop");
                break;
            }
        }

        // Single-monitor exclusive D3D fallback when QUNS reports D3D fullscreen even if the
        // game window did not expose a normal top-level rect.
        if covered_reason.is_none() && snapshot.quns_fullscreen && snapshot.monitors.len() == 1 {
            covered_reason = Some("Exclusive D3D fullscreen");
            if mon.is_primary {
                primary_fullscreen = true;
            }
        }

        if let Some(r) = covered_reason {
            paused_monitors.insert(mon.id.clone());
            paused_hmonitors.insert(mon.hmonitor);
            if reason.is_empty() {
                reason = r.to_string();
            }
        }
    }

    let all_monitors_occluded =
        !snapshot.monitors.is_empty() && paused_monitors.len() >= snapshot.monitors.len();

    let power_reason = snapshot.power.and_then(|p| {
        evaluate_power_pause(
            pause_on_battery,
            p.ac_line_status,
            p.battery_flag,
            p.system_status_flag,
        )
    });

    if all_monitors_occluded {
        ActivityDecision {
            pause_all: true,
            can_release_vram: true,
            paused_monitors,
            paused_hmonitors,
            primary_fullscreen,
            reason: if reason.is_empty() {
                "All monitors occluded".to_string()
            } else {
                reason
            },
        }
    } else if let Some(pr) = power_reason {
        ActivityDecision {
            pause_all: true,
            // Desktop remains visible on battery pause -> never evict VRAM!
            can_release_vram: false,
            paused_monitors,
            paused_hmonitors,
            primary_fullscreen,
            reason: pr.to_string(),
        }
    } else if !paused_monitors.is_empty() {
        ActivityDecision {
            pause_all: false,
            can_release_vram: false,
            paused_monitors,
            paused_hmonitors,
            primary_fullscreen,
            reason,
        }
    } else {
        ActivityDecision::active()
    }
}

/// Pure, time-injected confirmation debouncer for Auto-Pause:
/// - Engaging `pause_all` or adding any monitor to `paused_monitors` requires continuous
///   occlusion for at least `debounce` (`500 ms`), eliminating Alt+Tab and popup flashes.
/// - Releasing / resuming when a monitor becomes visible again is instantaneous (`0 ms`).
#[derive(Debug, Clone)]
pub struct AutoPauseDebouncer {
    debounce: Duration,
    pending_all_since: Option<Instant>,
    pending_monitors_since: HashMap<String, Instant>,
    confirmed_all: bool,
    confirmed_monitors: HashSet<String>,
}

impl AutoPauseDebouncer {
    pub fn new(debounce: Duration) -> Self {
        Self {
            debounce,
            pending_all_since: None,
            pending_monitors_since: HashMap::new(),
            confirmed_all: false,
            confirmed_monitors: HashSet::new(),
        }
    }

    pub fn reset(&mut self) {
        self.pending_all_since = None;
        self.pending_monitors_since.clear();
        self.confirmed_all = false;
        self.confirmed_monitors.clear();
    }

    /// Returns `true` when at least one occlusion state is currently waiting for its
    /// `500 ms` confirmation deadline (used to arm a single one-shot timer with zero idle polling).
    pub fn has_pending(&self) -> bool {
        let all_pending = self.pending_all_since.is_some() && !self.confirmed_all;
        let mon_pending = self
            .pending_monitors_since
            .keys()
            .any(|m| !self.confirmed_monitors.contains(m));
        all_pending || mon_pending
    }

    pub fn filter(&mut self, raw: ActivityDecision, now: Instant) -> ActivityDecision {
        // 1. Debounce each monitor independently (`0 ms` instant removal when uncovered).
        self.pending_monitors_since
            .retain(|mon, _| raw.paused_monitors.contains(mon));
        let mut confirmed_monitors = HashSet::new();
        for mon in &raw.paused_monitors {
            let started = *self
                .pending_monitors_since
                .entry(mon.clone())
                .or_insert(now);
            if now.saturating_duration_since(started) >= self.debounce {
                confirmed_monitors.insert(mon.clone());
            }
        }
        self.confirmed_monitors = confirmed_monitors.clone();

        // 2. Debounce global `pause_all` (`0 ms` instant release when `raw.pause_all == false`).
        let confirmed_all = if raw.pause_all {
            let started = *self.pending_all_since.get_or_insert(now);
            now.saturating_duration_since(started) >= self.debounce
        } else {
            self.pending_all_since = None;
            false
        };
        self.confirmed_all = confirmed_all;

        if !confirmed_all && confirmed_monitors.is_empty() {
            return ActivityDecision::active();
        }

        let confirmed_hmonitors = if confirmed_monitors.len() == raw.paused_monitors.len() {
            raw.paused_hmonitors
        } else {
            // Preserve HMONITOR set only when every raw paused monitor confirmed; partial
            // mismatches are mapped via `paused_monitors` device names by callers.
            HashSet::new()
        };

        ActivityDecision {
            pause_all: confirmed_all,
            can_release_vram: confirmed_all && raw.can_release_vram,
            paused_monitors: confirmed_monitors,
            paused_hmonitors: confirmed_hmonitors,
            primary_fullscreen: confirmed_all && raw.primary_fullscreen
                || (raw.primary_fullscreen && !self.confirmed_monitors.is_empty()),
            reason: raw.reason,
        }
    }
}

/// Coordinates user manual Pause/Resume with Smart Auto-Pause so manual Resume never fights
/// an active auto-pause rule, and manual pause NEVER releases VRAM (`can_release_vram = false`).
#[derive(Debug, Default, Clone)]
pub struct PauseStateMachine {
    manual_paused: bool,
    suppressed_auto_reason: Option<String>,
}

impl PauseStateMachine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear_manual_pause(&mut self) {
        self.manual_paused = false;
    }

    pub fn toggle(&mut self, auto_pause_all: bool, auto_reason: &str) -> bool {
        let (currently_paused, _, _) = self.evaluate(auto_pause_all, false, auto_reason);
        if currently_paused {
            self.manual_paused = false;
            if auto_pause_all && !auto_reason.is_empty() {
                self.suppressed_auto_reason = Some(auto_reason.to_string());
            }
            false
        } else {
            self.manual_paused = true;
            self.suppressed_auto_reason = None;
            true
        }
    }

    pub fn set_manual(&mut self, paused: bool, auto_pause_all: bool, auto_reason: &str) {
        self.manual_paused = paused;
        if paused {
            self.suppressed_auto_reason = None;
        } else if auto_pause_all && !auto_reason.is_empty() {
            self.suppressed_auto_reason = Some(auto_reason.to_string());
        } else {
            self.suppressed_auto_reason = None;
        }
    }

    pub fn is_auto_suppressed(&self) -> bool {
        self.suppressed_auto_reason.is_some()
    }

    /// Returns `(should_pause_all, can_release_vram, effective_reason)`.
    pub fn evaluate(
        &mut self,
        auto_pause_all: bool,
        auto_can_release_vram: bool,
        auto_reason: &str,
    ) -> (bool, bool, String) {
        if !auto_pause_all || self.suppressed_auto_reason.as_deref() != Some(auto_reason) {
            self.suppressed_auto_reason = None;
        }
        if self.manual_paused {
            return (true, false, "Manually paused".to_string());
        }
        if auto_pause_all {
            if self.suppressed_auto_reason.as_deref() == Some(auto_reason) {
                return (false, false, String::new());
            }
            return (true, auto_can_release_vram, auto_reason.to_string());
        }
        (false, false, String::new())
    }
}

/// Mockable system probe boundary (`M-MOCKABLE-SYSCALLS`) for per-monitor occlusion checks.
pub trait OcclusionSystemProbe {
    fn sample_snapshot(&self, self_pid: u32) -> OcclusionProbeSnapshot;
}

/// Production Win32 probe querying `EnumDisplayMonitors`, Z-order top-level windows,
/// `SHQueryUserNotificationState`, and `GetSystemPowerStatus`.
pub struct WindowsOcclusionProbe;

unsafe extern "system" fn enum_occlusion_monitors_cb(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    catch_unwind(AssertUnwindSafe(|| {
        if lparam.0 == 0 {
            return BOOL(0);
        }
        // SAFETY: `lparam` points to stack-owned `Vec<MonitorOcclusionTarget>` for the synchronous
        // duration of `EnumDisplayMonitors`.
        let list = unsafe { &mut *(lparam.0 as *mut Vec<MonitorOcclusionTarget>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: `info` is a valid `MONITORINFOEXW` whose `monitorInfo.cbSize` is initialized.
        let ok =
            unsafe { GetMonitorInfoW(hmon, &mut info.monitorInfo as *mut MONITORINFO).as_bool() };
        if ok {
            let len = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            let id = String::from_utf16_lossy(&info.szDevice[..len]);
            list.push(MonitorOcclusionTarget {
                id,
                hmonitor: hmon.0 as isize,
                rect: info.monitorInfo.rcMonitor,
                work_rect: info.monitorInfo.rcWork,
                is_primary: (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0,
            });
        }
        BOOL(1)
    }))
    .unwrap_or(BOOL(0))
}

/// Returns the Win32 display device name (e.g. `\\.\DISPLAY1`) for an `HMONITOR`, if valid.
pub fn monitor_device_name_for_hmonitor(hmonitor_raw: isize) -> Option<String> {
    if hmonitor_raw == 0 {
        return None;
    }
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: `info` is a valid stack `MONITORINFOEXW` with initialized `cbSize`.
    let ok = unsafe {
        GetMonitorInfoW(
            HMONITOR(hmonitor_raw as *mut _),
            &mut info.monitorInfo as *mut MONITORINFO,
        )
        .as_bool()
    };
    if !ok {
        return None;
    }
    let len = info
        .szDevice
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(info.szDevice.len());
    Some(String::from_utf16_lossy(&info.szDevice[..len]))
}

impl OcclusionSystemProbe for WindowsOcclusionProbe {
    fn sample_snapshot(&self, self_pid: u32) -> OcclusionProbeSnapshot {
        let mut monitors: Vec<MonitorOcclusionTarget> = Vec::with_capacity(4);
        // SAFETY: Synchronous `EnumDisplayMonitors` with `catch_unwind`-wrapped callback writing
        // into stack-owned `monitors`.
        unsafe {
            let _ = EnumDisplayMonitors(
                HDC::default(),
                None,
                Some(enum_occlusion_monitors_cb),
                LPARAM(&mut monitors as *mut Vec<MonitorOcclusionTarget> as isize),
            );
        }

        // SAFETY: Querying Win32 foreground window and shell notification state.
        let fg_hwnd = unsafe { GetForegroundWindow() };
        let (quns_fullscreen, session_locked) = unsafe {
            match SHQueryUserNotificationState() {
                Ok(state) => (is_quns_fullscreen_state(state), state == QUNS_NOT_PRESENT),
                Err(_) => (false, false),
            }
        };

        let power = {
            let mut st = SYSTEM_POWER_STATUS::default();
            // SAFETY: `st` is a valid stack `SYSTEM_POWER_STATUS`.
            if unsafe { GetSystemPowerStatus(&mut st) }.is_ok() {
                Some(PowerPauseSample {
                    ac_line_status: st.ACLineStatus,
                    battery_flag: st.BatteryFlag,
                    system_status_flag: st.SystemStatusFlag,
                })
            } else {
                None
            }
        };

        let mut windows_z_order = Vec::with_capacity(16);
        // SAFETY: Walks the top-level Z-order list bounded to 512 windows, stopping at `Progman`/`WorkerW`.
        unsafe {
            let mut cur = GetTopWindow(HWND::default()).unwrap_or_default();
            let mut steps = 0usize;
            while !cur.0.is_null() && steps < 512 {
                steps += 1;
                let next = GetWindow(cur, GW_HWNDNEXT).unwrap_or_default();
                if !IsWindowVisible(cur).as_bool() || IsIconic(cur).as_bool() {
                    cur = next;
                    continue;
                }
                let mut pid: u32 = 0;
                GetWindowThreadProcessId(cur, Some(&mut pid));
                if pid == 0 || pid == self_pid {
                    cur = next;
                    continue;
                }

                let class_name = get_class_name(cur);
                if matches!(class_name.as_str(), "Progman" | "WorkerW") {
                    // Reached desktop background layer; nothing below this can cover the desktop.
                    break;
                }
                let is_shell = is_shell_system_class(&class_name);
                if is_shell {
                    cur = next;
                    continue;
                }

                let ex_style = GetWindowLongPtrW(cur, GWL_EXSTYLE) as u32;
                let mut is_transparent = (ex_style & WS_EX_TRANSPARENT.0) != 0;
                if !is_transparent && (ex_style & WS_EX_LAYERED.0) != 0 {
                    let mut alpha = 255u8;
                    let mut flags = LAYERED_WINDOW_ATTRIBUTES_FLAGS(0);
                    if GetLayeredWindowAttributes(cur, None, Some(&mut alpha), Some(&mut flags))
                        .is_ok()
                        && (flags.0 & LWA_ALPHA.0) != 0
                        && alpha < 245
                    {
                        is_transparent = true;
                    }
                }
                let is_cloaked = is_window_cloaked(cur);
                if is_transparent || is_cloaked {
                    cur = next;
                    continue;
                }

                let mut rect = RECT::default();
                let got_rect = DwmGetWindowAttribute(
                    cur,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    &mut rect as *mut _ as *mut _,
                    std::mem::size_of::<RECT>() as u32,
                )
                .is_ok()
                    || GetWindowRect(cur, &mut rect).is_ok();
                if !got_rect {
                    cur = next;
                    continue;
                }

                let is_foreground = cur == fg_hwnd;
                let is_maximized = IsZoomed(cur).as_bool();
                let covers_any = monitors.iter().any(|m| {
                    rect_covers_target(rect, m.rect, 1) || rect_covers_target(rect, m.work_rect, 2)
                });
                // Avoid calling OpenProcess/UWP-child-probe for small non-covering background windows.
                let exe_path = if is_foreground || covers_any {
                    let p = get_process_exe_path(cur).unwrap_or_default();
                    // Warm bounded per-PID game cache without re-polling disk on future frames.
                    let _ = is_game_process_cached(pid, &p, &class_name);
                    p
                } else {
                    String::new()
                };

                windows_z_order.push(OcclusionWindowSample {
                    hwnd: cur.0 as isize,
                    pid,
                    class_name,
                    exe_path,
                    rect,
                    is_maximized,
                    is_foreground,
                    is_transparent,
                    is_cloaked,
                    is_shell,
                });
                cur = next;
            }
        }

        OcclusionProbeSnapshot {
            monitors,
            windows_z_order,
            quns_fullscreen,
            session_locked,
            power,
        }
    }
}

/// Stateful Per-Monitor Occlusion Engine combining a mockable [`OcclusionSystemProbe`],
/// [`AutoPauseDebouncer`] (`500 ms` engage / `0 ms` instant resume), [`PauseStateMachine`],
/// and edge-triggered `can_release_vram` notifications.
pub struct PerMonitorOcclusionEngine<P: OcclusionSystemProbe = WindowsOcclusionProbe> {
    probe: P,
    self_pid: u32,
    debouncer: AutoPauseDebouncer,
    state_machine: PauseStateMachine,
    last_decision: ActivityDecision,
    last_vram_releasable: bool,
    pending_vram_trim: bool,
}

impl PerMonitorOcclusionEngine<WindowsOcclusionProbe> {
    pub fn new_windows() -> Self {
        Self::with_probe(WindowsOcclusionProbe, AUTO_PAUSE_DEBOUNCE)
    }
}

impl<P: OcclusionSystemProbe> PerMonitorOcclusionEngine<P> {
    pub fn with_probe(probe: P, debounce: Duration) -> Self {
        Self {
            probe,
            self_pid: std::process::id(),
            debouncer: AutoPauseDebouncer::new(debounce),
            state_machine: PauseStateMachine::new(),
            last_decision: ActivityDecision::active(),
            last_vram_releasable: false,
            pending_vram_trim: false,
        }
    }

    pub fn evaluate_now(
        &mut self,
        mode: OcclusionMode,
        pause_on_battery: bool,
    ) -> &ActivityDecision {
        self.evaluate_at(mode, pause_on_battery, Instant::now())
    }

    pub fn evaluate_at(
        &mut self,
        mode: OcclusionMode,
        pause_on_battery: bool,
        now: Instant,
    ) -> &ActivityDecision {
        let snapshot = self.probe.sample_snapshot(self.self_pid);
        let raw = evaluate_occlusion_snapshot(&snapshot, mode, pause_on_battery);
        let mut debounced = self.debouncer.filter(raw, now);

        // Rebuild exact HMONITOR set from confirmed monitor device names so partial multi-monitor
        // confirmations stay 100% accurate.
        if !debounced.paused_monitors.is_empty() && debounced.paused_hmonitors.is_empty() {
            for mon in &snapshot.monitors {
                if debounced.paused_monitors.contains(&mon.id) {
                    debounced.paused_hmonitors.insert(mon.hmonitor);
                }
            }
        }

        let (eff_pause_all, eff_release_vram, eff_reason) = self.state_machine.evaluate(
            debounced.pause_all,
            debounced.can_release_vram,
            &debounced.reason,
        );
        debounced.pause_all = eff_pause_all;
        debounced.can_release_vram = eff_release_vram;
        if !eff_reason.is_empty() {
            debounced.reason = eff_reason;
        } else if !debounced.pause_all && debounced.paused_monitors.is_empty() {
            debounced.reason = "Desktop visible".to_string();
        }

        if debounced.can_release_vram && !self.last_vram_releasable {
            self.pending_vram_trim = true;
        } else if !debounced.can_release_vram {
            self.pending_vram_trim = false;
        }
        self.last_vram_releasable = debounced.can_release_vram;
        self.last_decision = debounced;
        &self.last_decision
    }

    /// Returns `true` when an occlusion state is awaiting its `500 ms` confirmation deadline.
    pub fn has_pending_confirmation(&self) -> bool {
        self.debouncer.has_pending()
    }

    /// Edge-triggered signal returning `true` once when `can_release_vram` transitions `false -> true`
    /// (every monitor confirmed occluded), telling callers to invoke `glass_gfx::trim_gpu_memory()`.
    pub fn take_should_trim_vram(&mut self) -> bool {
        let should = self.pending_vram_trim;
        self.pending_vram_trim = false;
        should
    }

    pub fn invalidate(&mut self) {
        self.debouncer.reset();
        self.last_vram_releasable = false;
        self.pending_vram_trim = false;
    }

    pub fn last_decision(&self) -> &ActivityDecision {
        &self.last_decision
    }

    pub fn state_machine_mut(&mut self) -> &mut PauseStateMachine {
        &mut self.state_machine
    }
}

// ---------------------------------------------------------------------------
// Win11 24H2/25H2 Raised Desktop Host Discovery & 1x1 Layered Fix
// ---------------------------------------------------------------------------

const WM_SPAWN_WORKERW: u32 = 0x052C;

/// Three-mode Windows desktop shell attachment topology.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopAttachMode {
    /// Windows 11 24H2/25H2+ Raised Desktop: `SHELLDLL_DefView` remains a direct child of
    /// `Progman`, with a child `WorkerW` created behind `SHELLDLL_DefView` inside `Progman`.
    Win11RaisedDesktop24H2,
    /// Classic Windows 10 / Windows 11 (<= 23H2): `SHELLDLL_DefView` lives in a top-level
    /// `WorkerW`, with a sibling `WorkerW` immediately after it in Z-order.
    ClassicWorkerW,
    /// Direct `Progman` fallback when no `WorkerW` layer could be discovered.
    ProgmanFallback,
}

impl DesktopAttachMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Win11RaisedDesktop24H2 => "Windows 11 24H2+ Raised Desktop (Progman -> WorkerW)",
            Self::ClassicWorkerW => "Classic Win10/Win11 WorkerW",
            Self::ProgmanFallback => "Progman Direct Fallback",
        }
    }
}

/// Discovered Windows desktop host hierarchy for attaching desktop widgets/layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesktopHostInfo {
    /// Target child-attachment container (`WorkerW` child/sibling, or `Progman` fallback).
    pub parent_hwnd: isize,
    /// Top-level `Progman` window handle.
    pub progman_hwnd: isize,
    /// `SHELLDLL_DefView` desktop icon host, when present.
    pub defview_hwnd: Option<isize>,
    /// Top-level desktop window that owns `SHELLDLL_DefView` (`Progman` on Win11 24H2+,
    /// or the top-level `WorkerW` containing `SHELLDLL_DefView` on Classic Win10/11).
    pub owner_hwnd: isize,
    pub mode: DesktopAttachMode,
    /// Whether `parent_hwnd` or `progman_hwnd` carries `WS_EX_LAYERED` (triggers the Win11 24H2 `1x1` fix).
    pub parent_is_layered: bool,
}

/// Pure 3-mode desktop host classifier (unit-testable without a live Explorer session).
pub fn classify_desktop_host(
    progman_hwnd: isize,
    progman_layered: bool,
    defview_in_progman: Option<isize>,
    workerw_child_in_progman: Option<(isize, bool)>,
    classic_worker_host: Option<isize>,
    classic_defview: Option<isize>,
    classic_worker_sibling: Option<(isize, bool)>,
) -> Option<DesktopHostInfo> {
    if progman_hwnd == 0 {
        return None;
    }
    if let Some(defview) = defview_in_progman.filter(|&h| h != 0) {
        if let Some((workerw, worker_layered)) = workerw_child_in_progman.filter(|&(h, _)| h != 0) {
            return Some(DesktopHostInfo {
                parent_hwnd: workerw,
                progman_hwnd,
                defview_hwnd: Some(defview),
                owner_hwnd: progman_hwnd,
                mode: DesktopAttachMode::Win11RaisedDesktop24H2,
                parent_is_layered: worker_layered || progman_layered,
            });
        }
        return Some(DesktopHostInfo {
            parent_hwnd: progman_hwnd,
            progman_hwnd,
            defview_hwnd: Some(defview),
            owner_hwnd: progman_hwnd,
            mode: DesktopAttachMode::Win11RaisedDesktop24H2,
            parent_is_layered: progman_layered,
        });
    }

    if let Some((sibling_workerw, worker_layered)) = classic_worker_sibling.filter(|&(h, _)| h != 0)
    {
        let owner_hwnd = classic_worker_host
            .filter(|&h| h != 0)
            .unwrap_or(progman_hwnd);
        return Some(DesktopHostInfo {
            parent_hwnd: sibling_workerw,
            progman_hwnd,
            defview_hwnd: classic_defview.filter(|&h| h != 0),
            owner_hwnd,
            mode: DesktopAttachMode::ClassicWorkerW,
            parent_is_layered: worker_layered,
        });
    }

    Some(DesktopHostInfo {
        parent_hwnd: progman_hwnd,
        progman_hwnd,
        defview_hwnd: classic_defview.filter(|&h| h != 0),
        owner_hwnd: progman_hwnd,
        mode: DesktopAttachMode::ProgmanFallback,
        parent_is_layered: progman_layered,
    })
}

struct ClassicWorkerSearchCtx {
    host_workerw: Option<HWND>,
    sibling_workerw: Option<HWND>,
    defview: Option<HWND>,
}

unsafe extern "system" fn find_classic_workerw_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    catch_unwind(AssertUnwindSafe(|| {
        if lparam.0 == 0 {
            return BOOL(0);
        }
        // SAFETY: `lparam` points to stack-owned `ClassicWorkerSearchCtx` during `EnumWindows`.
        let ctx = unsafe { &mut *(lparam.0 as *mut ClassicWorkerSearchCtx) };
        // SAFETY: Querying child `SHELLDLL_DefView` and next sibling `WorkerW` via Win32 `FindWindowExW`.
        unsafe {
            if let Ok(defview) = FindWindowExW(
                hwnd,
                HWND::default(),
                w!("SHELLDLL_DefView"),
                PCWSTR::null(),
            ) {
                if !defview.0.is_null() {
                    ctx.host_workerw = Some(hwnd);
                    ctx.defview = Some(defview);
                    if let Ok(sibling) =
                        FindWindowExW(HWND::default(), hwnd, w!("WorkerW"), PCWSTR::null())
                    {
                        if !sibling.0.is_null() {
                            ctx.sibling_workerw = Some(sibling);
                        }
                    }
                    return BOOL(0);
                }
            }
        }
        BOOL(1)
    }))
    .unwrap_or(BOOL(0))
}

/// Discovers the current Windows desktop shell host (`Win11RaisedDesktop24H2`, `ClassicWorkerW`,
/// or `ProgmanFallback`) safely, wrapping all `EnumWindows` callbacks in `catch_unwind`.
pub fn discover_desktop_host() -> Option<DesktopHostInfo> {
    // SAFETY: Standard Win32 shell window discovery (`FindWindowW`, `SendMessageTimeoutW`,
    // `FindWindowExW`, `GetWindowLongPtrW`, `EnumWindows`) with `catch_unwind` callback guard.
    unsafe {
        let progman = FindWindowW(w!("Progman"), PCWSTR::null()).ok()?;
        if progman.0.is_null() {
            return None;
        }

        // Ask Explorer to ensure the desktop WorkerW layer exists (0xD, 1 for Win11 24H2+).
        let mut msg_result: usize = 0;
        let _ = SendMessageTimeoutW(
            progman,
            WM_SPAWN_WORKERW,
            WPARAM(0x0000_000D),
            LPARAM(0x0000_0001),
            SMTO_ABORTIFHUNG,
            1000,
            Some(&mut msg_result),
        );

        let progman_ex = GetWindowLongPtrW(progman, GWL_EXSTYLE) as u32;
        let progman_layered = (progman_ex & WS_EX_LAYERED.0) != 0;

        let defview_in_progman = FindWindowExW(
            progman,
            HWND::default(),
            w!("SHELLDLL_DefView"),
            PCWSTR::null(),
        )
        .ok()
        .filter(|h| !h.0.is_null());

        if let Some(defview) = defview_in_progman {
            let mut workerw_child =
                FindWindowExW(progman, HWND::default(), w!("WorkerW"), PCWSTR::null())
                    .ok()
                    .filter(|h| !h.0.is_null());
            if workerw_child.is_none() {
                let _ = SendMessageTimeoutW(
                    progman,
                    WM_SPAWN_WORKERW,
                    WPARAM(0),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG,
                    1000,
                    Some(&mut msg_result),
                );
                workerw_child =
                    FindWindowExW(progman, HWND::default(), w!("WorkerW"), PCWSTR::null())
                        .ok()
                        .filter(|h| !h.0.is_null());
            }

            let worker_pair = workerw_child.map(|w| {
                let w_ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
                let w_layered = (w_ex & WS_EX_LAYERED.0) != 0;
                // Keep child WorkerW strictly behind SHELLDLL_DefView so desktop icons stay intact.
                let _ = SetWindowPos(
                    w,
                    defview,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let _ = ShowWindow(w, SW_SHOWNOACTIVATE);
                (w.0 as isize, w_layered)
            });

            return classify_desktop_host(
                progman.0 as isize,
                progman_layered,
                Some(defview.0 as isize),
                worker_pair,
                None,
                None,
                None,
            );
        }

        // Classic Win10 / Win11 (<= 23H2) path.
        let _ = SendMessageTimeoutW(
            progman,
            WM_SPAWN_WORKERW,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            1000,
            Some(&mut msg_result),
        );

        let mut search = ClassicWorkerSearchCtx {
            host_workerw: None,
            sibling_workerw: None,
            defview: None,
        };
        let _ = EnumWindows(
            Some(find_classic_workerw_cb),
            LPARAM(&mut search as *mut ClassicWorkerSearchCtx as isize),
        );

        let sibling_pair = search.sibling_workerw.map(|w| {
            let w_ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
            let _ = ShowWindow(w, SW_SHOWNOACTIVATE);
            (w.0 as isize, (w_ex & WS_EX_LAYERED.0) != 0)
        });

        classify_desktop_host(
            progman.0 as isize,
            progman_layered,
            None,
            None,
            search.host_workerw.map(|h| h.0 as isize),
            search.defview.map(|h| h.0 as isize),
            sibling_pair,
        )
    }
}

/// Pure guard helper for `WM_WINDOWPOSCHANGING` on desktop-attached windows:
/// returns `true` when an external shell reshuffle is trying to apply `SWP_HIDEWINDOW`
/// while GlassShell itself did not request an internal hide.
pub const fn should_strip_external_hide(allow_internal_hide: bool, wp_flags: u32) -> bool {
    !allow_internal_hide && (wp_flags & SWP_HIDEWINDOW.0) != 0
}

/// Attaches a `1×1` newly-created window as a child of `host.parent_hwnd` using the Win11 24H2+
/// `1×1` layered-fix sequence:
/// 1. Caller creates `hwnd` at `(screen_x, screen_y)` with size `1×1` on the target display.
/// 2. Applies `WS_EX_LAYERED` (+ `SetLayeredWindowAttributes(..., 255, LWA_ALPHA)` when not using
///    `WS_EX_NOREDIRECTIONBITMAP`) if the desktop host is layered / Win11 24H2+.
/// 3. Converts style to `WS_CHILD | WS_CLIPSIBLINGS` and calls `SetParent(hwnd, parent)`.
/// 4. Maps `(screen_x, screen_y)` into `parent`'s client coordinates and resizes to `(w_px, h_px)`
///    with `SWP_FRAMECHANGED` (avoiding the 24H2 black-surface bug).
pub fn attach_desktop_child_1x1(
    hwnd: HWND,
    host: &DesktopHostInfo,
    screen_x: i32,
    screen_y: i32,
    w_px: i32,
    h_px: i32,
    behind_defview: bool,
) -> bool {
    if hwnd.0.is_null() || host.parent_hwnd == 0 {
        return false;
    }
    let parent = HWND(host.parent_hwnd as *mut _);
    // SAFETY: Validated non-null `hwnd` and `parent` handles; verifies `IsWindow` and `GetParent`
    // and rolls back `WS_POPUP` style cleanly if `SetParent` fails.
    unsafe {
        if !IsWindow(hwnd).as_bool() || !IsWindow(parent).as_bool() {
            return false;
        }
        let orig_style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let orig_ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let needs_layered =
            host.parent_is_layered || host.mode == DesktopAttachMode::Win11RaisedDesktop24H2;
        if needs_layered && (orig_ex & WS_EX_LAYERED.0) == 0 {
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (orig_ex | WS_EX_LAYERED.0) as isize);
            if (orig_ex & WS_EX_NOREDIRECTIONBITMAP.0) == 0 {
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            }
        }

        let child_style = (WS_CHILD.0 | WS_CLIPSIBLINGS.0) as isize;
        let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, child_style);
        let _ = SetParent(hwnd, parent);
        let actual_parent = GetParent(hwnd).unwrap_or_default();
        if actual_parent != parent {
            let _ = SetParent(hwnd, HWND::default());
            let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, orig_style);
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, orig_ex as isize);
            return false;
        }

        let mut pt = [POINT {
            x: screen_x,
            y: screen_y,
        }];
        let _ = MapWindowPoints(HWND::default(), parent, &mut pt);
        let insert_after = if behind_defview {
            host.defview_hwnd
                .filter(|&h| h != 0 && host.parent_hwnd == host.progman_hwnd)
                .map(|h| HWND(h as *mut _))
                .unwrap_or(HWND_TOP)
        } else {
            HWND_TOP
        };

        SetWindowPos(
            hwnd,
            insert_after,
            pt[0].x,
            pt[0].y,
            w_px.max(1),
            h_px.max(1),
            SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
        )
        .is_ok()
    }
}

/// Attaches an interactive top-level `WS_POPUP` DirectComposition widget window to the desktop
/// host owner (`Progman` on Win11 24H2+ Raised Desktop, or the `WorkerW` hosting `SHELLDLL_DefView`
/// on Classic Win10/11) via `GWLP_HWNDPARENT`, then resizes it from `1×1` to `(w_px, h_px)`.
///
/// This preserves `CreateDesktopWindowTarget` (`RoundedBlurBackdrop`), DirectComposition,
/// per-monitor `WM_DPICHANGED`, and mouse input while keeping desktop widgets alive across Win+D.
pub fn attach_desktop_popup_owner_1x1(
    hwnd: HWND,
    host: &DesktopHostInfo,
    screen_x: i32,
    screen_y: i32,
    w_px: i32,
    h_px: i32,
) -> bool {
    if hwnd.0.is_null() || host.owner_hwnd == 0 {
        return false;
    }
    let owner = HWND(host.owner_hwnd as *mut _);
    // SAFETY: Validated non-null `hwnd` and live `owner` window (`Progman` / `WorkerW`).
    // Setting `GWLP_HWNDPARENT` on a `WS_POPUP` sets its Win32 owner without changing it to `WS_CHILD`.
    unsafe {
        if !IsWindow(hwnd).as_bool() || !IsWindow(owner).as_bool() {
            return false;
        }
        let _ = SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner.0 as isize);
        SetWindowPos(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HWND_BOTTOM,
            screen_x,
            screen_y,
            w_px.max(1),
            h_px.max(1),
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )
        .is_ok()
    }
}

/// Clears the desktop owner (`GWLP_HWNDPARENT = 0`) so a widget (e.g. topmost `PinnedWindow`)
/// can float above application windows freely.
pub fn detach_desktop_popup_owner(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    // SAFETY: Validated non-null live `hwnd`.
    unsafe {
        if IsWindow(hwnd).as_bool() {
            let _ = SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_taskbar_and_the_switcher_do_not_rename_the_app_in_the_bar() {
        for class in [
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
            "ForegroundStaging",
            "XamlExplorerHostIslandWindow",
        ] {
            assert!(is_transient_shell_class(class), "{class}");
        }
        // Real folders and the desktop are "Finder".
        for class in ["CabinetWClass", "ExploreWClass", "Progman", "WorkerW"] {
            assert!(!is_transient_shell_class(class), "{class}");
        }
    }

    #[test]
    fn shell_overlays_are_never_treated_as_fullscreen_games() {
        assert!(is_shell_system_class("Windows.UI.Core.CoreWindow"));
        assert!(is_shell_system_class("XamlExplorerHostIslandWindow"));
        assert!(is_shell_system_class("Xaml_WindowedPopupClass"));
        assert!(is_shell_system_class(
            "Microsoft.UI.Content.PopupWindowSiteBridge"
        ));
        assert!(is_shell_system_class("DesktopWindowXamlSource"));
        assert!(is_shell_system_class("#32768"));
        assert!(is_shell_system_class("Progman"));
        assert!(is_shell_system_class("WorkerW"));
        assert!(is_shell_system_class("Shell_TrayWnd"));
        assert!(is_shell_system_class("MultitaskingViewFrame"));

        // Real apps / games must NOT be excluded
        assert!(!is_shell_system_class("SDL_app"));
        assert!(!is_shell_system_class("UnrealWindow"));
        assert!(!is_shell_system_class("Chrome_WidgetWin_1"));

        // Shell popup host windows must never be minimized, while Explorer folder windows remain eligible
        assert!(is_non_folder_shell_host_window(
            r"C:\Windows\explorer.exe",
            "Xaml_WindowedPopupClass"
        ));
        assert!(is_non_folder_shell_host_window(
            r"C:\Windows\System32\ShellHost.exe",
            "ApplicationFrameWindow"
        ));
        assert!(!is_non_folder_shell_host_window(
            r"C:\Windows\explorer.exe",
            "CabinetWClass"
        ));
        assert!(!is_non_folder_shell_host_window(
            r"C:\Program Files (x86)\Steam\steamapps\common\Counter-Strike Global Offensive\game\bin\win64\cs2.exe",
            "SDL_app"
        ));
    }

    #[test]
    fn desktop_detection_true_when_all_windows_minimized() {
        let wins = vec![
            WindowInfo {
                hwnd: 101,
                title: "Chrome".into(),
                exe_path: String::new(),
                exe_name: "chrome".into(),
                is_minimized: true,
                is_active: false,
                aumid: String::new(),
                relaunch_command: String::new(),
                relaunch_display_name: String::new(),
            },
            WindowInfo {
                hwnd: 102,
                title: "Steam".into(),
                exe_path: String::new(),
                exe_name: "steam".into(),
                is_minimized: true,
                is_active: false,
                aumid: String::new(),
                relaunch_command: String::new(),
                relaunch_display_name: String::new(),
            },
        ];
        assert!(is_on_desktop(&[]));
        assert!(is_on_desktop(&wins));
    }

    #[test]
    fn classifies_quns_fullscreen_states_accurately() {
        use windows::Win32::UI::Shell::{QUNS_ACCEPTS_NOTIFICATIONS, QUNS_BUSY, QUNS_NOT_PRESENT};
        assert!(is_quns_fullscreen_state(QUNS_RUNNING_D3D_FULL_SCREEN));
        assert!(is_quns_fullscreen_state(QUNS_PRESENTATION_MODE));
        assert!(!is_quns_fullscreen_state(QUNS_ACCEPTS_NOTIFICATIONS));
        assert!(!is_quns_fullscreen_state(QUNS_NOT_PRESENT));
        assert!(!is_quns_fullscreen_state(QUNS_BUSY));
    }

    #[test]
    fn hidden_window_identity_validation_rejects_recycled_or_system_windows() {
        assert!(is_matching_window_identity(
            4242,
            "Chrome_WidgetWin_1",
            4242,
            "Chrome_WidgetWin_1"
        ));
        // Recycled HWND with different PID or different class name must be rejected
        assert!(!is_matching_window_identity(
            9999,
            "Chrome_WidgetWin_1",
            4242,
            "Chrome_WidgetWin_1"
        ));
        assert!(!is_matching_window_identity(
            4242,
            "Notepad",
            4242,
            "Chrome_WidgetWin_1"
        ));
        // Zero PID, empty class, or system/shell class must never match
        assert!(!is_matching_window_identity(
            0,
            "Chrome_WidgetWin_1",
            0,
            "Chrome_WidgetWin_1"
        ));
        assert!(!is_matching_window_identity(4242, "", 4242, ""));
        assert!(!is_matching_window_identity(
            1200,
            "Shell_TrayWnd",
            1200,
            "Shell_TrayWnd"
        ));
        assert!(!is_matching_window_identity(
            1200, "Progman", 1200, "Progman"
        ));
    }

    #[test]
    fn protected_system_processes_are_blocked_from_force_quit() {
        assert!(is_protected_system_process(r"C:\Windows\explorer.exe"));
        assert!(is_protected_system_process(r"C:\Windows\System32\dwm.exe"));
        assert!(is_protected_system_process("CSRSS.EXE"));
        assert!(is_protected_system_process("glass_shell.exe"));
        assert!(!is_protected_system_process(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe"
        ));
        assert!(!is_protected_system_process("notepad.exe"));
    }

    #[test]
    fn game_detector_matches_game_folders_and_classes_but_excludes_launchers() {
        assert!(is_known_game_exe_path(
            r"C:\Program Files (x86)\Steam\steamapps\common\Counter-Strike Global Offensive\game\bin\win64\cs2.exe"
        ));
        assert!(is_known_game_exe_path(
            r"D:\Epic Games\Fortnite\FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe"
        ));
        assert!(is_known_game_exe_path(
            r"C:\Riot Games\VALORANT\live\ShooterGame\Binaries\Win64\VALORANT-Win64-Shipping.exe"
        ));
        assert!(is_game_window_class("UnrealWindow"));
        assert!(is_game_window_class("UnityWndClass"));
        assert!(is_game_window_class("SDL_app"));

        // Store launchers and normal desktop apps must NOT trigger game detection.
        assert!(!is_known_game_exe_path(
            r"C:\Program Files (x86)\Steam\steam.exe"
        ));
        assert!(!is_known_game_exe_path(
            r"C:\Program Files (x86)\Steam\bin\cef\steamwebhelper.exe"
        ));
        assert!(!is_known_game_exe_path(
            r"C:\Program Files (x86)\Epic Games\Launcher\Portal\Binaries\Win64\EpicGamesLauncher.exe"
        ));
        assert!(!is_known_game_exe_path(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe"
        ));
        assert!(!is_game_window_class("Chrome_WidgetWin_1"));

        // Store-launcher family classification keeps helpers paired and excludes games/steamapps.
        assert_eq!(
            game_store_launcher_family(r"C:\Program Files (x86)\Steam\steam.exe"),
            Some("steam")
        );
        assert_eq!(
            game_store_launcher_family(
                r"C:\Program Files (x86)\Steam\bin\cef\cef.win7x64\steamwebhelper.exe"
            ),
            Some("steam")
        );
        assert_eq!(
            game_store_launcher_family(
                r"C:\Program Files (x86)\Steam\steamapps\common\Counter-Strike Global Offensive\game\bin\win64\cs2.exe"
            ),
            None
        );
        assert_eq!(
            game_store_launcher_family(r"D:\SteamLibrary\steamapps\common\SomeApp\steam.exe"),
            None
        );
        assert_eq!(
            game_store_launcher_family(
                r"C:\Program Files (x86)\Epic Games\Launcher\Engine\Binaries\Win64\EpicWebHelper.exe"
            ),
            Some("epic")
        );
        assert_eq!(
            game_store_launcher_family(
                r"D:\Epic Games\Fortnite\FortniteGame\Binaries\Win64\FortniteClient-Win64-Shipping.exe"
            ),
            None
        );
        assert_eq!(
            game_store_launcher_family(
                r"C:\Program Files (x86)\Ubisoft\Ubisoft Game Launcher\upc.exe"
            ),
            Some("ubisoft")
        );
    }

    #[test]
    fn reads_window_aumid_relaunch_command_and_display_name_from_real_hwnd() {
        use crate::com_guard::ComApartmentGuard;
        use crate::shortcut::{
            PKEY_APP_USER_MODEL_ID, PKEY_APP_USER_MODEL_RELAUNCH_COMMAND,
            PKEY_APP_USER_MODEL_RELAUNCH_DISPLAY_NAME_RESOURCE,
        };
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, HMENU, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
        };
        use windows_core::PROPVARIANT;

        let _com = ComApartmentGuard::init_sta().expect("STA COM");
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("GlassShellIdentityTest"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                16,
                16,
                HWND::default(),
                HMENU::default(),
                hinst,
                None,
            )
            .expect("create hidden test HWND");
            let store: IPropertyStore =
                SHGetPropertyStoreForWindow(hwnd).expect("SHGetPropertyStoreForWindow");
            store
                .SetValue(
                    &PKEY_APP_USER_MODEL_ID,
                    &PROPVARIANT::from("GlassShell.UnitTest.WindowId"),
                )
                .expect("set AUMID");
            store
                .SetValue(
                    &PKEY_APP_USER_MODEL_RELAUNCH_COMMAND,
                    &PROPVARIANT::from(r#""C:\Apps\MyApp.exe" --app-id=xyz"#),
                )
                .expect("set RelaunchCommand");
            store
                .SetValue(
                    &PKEY_APP_USER_MODEL_RELAUNCH_DISPLAY_NAME_RESOURCE,
                    &PROPVARIANT::from("My Test App"),
                )
                .expect("set RelaunchDisplayName");
            store.Commit().expect("commit window props");

            let id = query_window_shell_identity(hwnd, 0);
            let _ = DestroyWindow(hwnd);

            assert_eq!(id.aumid, "GlassShell.UnitTest.WindowId");
            assert_eq!(id.relaunch_command, r#""C:\Apps\MyApp.exe" --app-id=xyz"#);
            assert_eq!(id.relaunch_display_name, "My Test App");
        }
    }

    #[test]
    fn auto_pause_debouncer_requires_500ms_to_engage_and_0ms_to_resume() {
        let mut debouncer = AutoPauseDebouncer::new(AUTO_PAUSE_DEBOUNCE);
        let t0 = Instant::now();

        let make_occluded = |all: bool, mons: &[&str]| ActivityDecision {
            pause_all: all,
            can_release_vram: all,
            paused_monitors: mons.iter().map(|s| (*s).to_string()).collect(),
            paused_hmonitors: HashSet::new(),
            primary_fullscreen: true,
            reason: "Fullscreen game".to_string(),
        };

        // At t=0ms: pending only (Alt+Tab flicker suppressed).
        let d0 = debouncer.filter(make_occluded(true, &[r"\\.\DISPLAY1"]), t0);
        assert!(!d0.pause_all);
        assert!(!d0.can_release_vram);
        assert!(d0.paused_monitors.is_empty());
        assert!(debouncer.has_pending());

        // At t=499ms: still not confirmed.
        let d1 = debouncer.filter(
            make_occluded(true, &[r"\\.\DISPLAY1"]),
            t0 + Duration::from_millis(499),
        );
        assert!(!d1.pause_all);
        assert!(!d1.can_release_vram);
        assert!(debouncer.has_pending());

        // At t=500ms: confirmed!
        let d2 = debouncer.filter(
            make_occluded(true, &[r"\\.\DISPLAY1"]),
            t0 + Duration::from_millis(500),
        );
        assert!(d2.pause_all);
        assert!(d2.can_release_vram);
        assert!(d2.paused_monitors.contains(r"\\.\DISPLAY1"));
        assert!(!debouncer.has_pending());

        // At t=501ms (0ms resume lag): desktop visible again -> immediate resume!
        let d3 = debouncer.filter(ActivityDecision::active(), t0 + Duration::from_millis(501));
        assert!(!d3.pause_all);
        assert!(!d3.can_release_vram);
        assert!(d3.paused_monitors.is_empty());
        assert!(!debouncer.has_pending());
    }

    #[test]
    fn pause_state_machine_never_releases_vram_on_manual_pause_and_suppresses_until_clear() {
        let mut sm = PauseStateMachine::new();

        // Active auto-pause with VRAM release allowed.
        let (p, vram, reason) = sm.evaluate(true, true, "Fullscreen game");
        assert!(p);
        assert!(vram);
        assert_eq!(reason, "Fullscreen game");

        // User toggles Resume while auto-pause is active -> suppresses this auto reason.
        assert!(!sm.toggle(true, "Fullscreen game"));
        assert!(sm.is_auto_suppressed());
        let (p2, vram2, _) = sm.evaluate(true, true, "Fullscreen game");
        assert!(!p2);
        assert!(!vram2);

        // Auto-pause clears, then re-engages later -> suppression resets cleanly.
        let _ = sm.evaluate(false, false, "");
        assert!(!sm.is_auto_suppressed());
        let (p3, vram3, _) = sm.evaluate(true, true, "Fullscreen game");
        assert!(p3);
        assert!(vram3);

        // Manual pause when desktop is visible -> pauses, but NEVER releases VRAM.
        assert!(sm.toggle(false, ""));
        let (pm, vram_m, reason_m) = sm.evaluate(false, false, "");
        assert!(pm);
        assert!(!vram_m);
        assert_eq!(reason_m, "Manually paused");
    }

    #[test]
    fn evaluate_power_pause_distinguishes_desktop_no_battery_from_laptop_and_power_saver() {
        // Desktop PC (battery_flag = 128 = No system battery) must NOT pause as "on battery".
        assert_eq!(evaluate_power_pause(true, 0, 128, 0), None);
        // Laptop on AC power.
        assert_eq!(evaluate_power_pause(true, 1, 1, 0), None);
        // Laptop on battery power.
        assert_eq!(
            evaluate_power_pause(true, 0, 1, 0),
            Some("Running on Battery power")
        );
        // Windows Power Saver active (even on AC).
        assert_eq!(
            evaluate_power_pause(true, 1, 128, 1),
            Some("Windows Power Saver active")
        );
        // Disabled policy.
        assert_eq!(evaluate_power_pause(false, 0, 1, 1), None);
    }

    struct MockOcclusionProbe {
        snapshot: std::cell::RefCell<OcclusionProbeSnapshot>,
    }

    impl OcclusionSystemProbe for MockOcclusionProbe {
        fn sample_snapshot(&self, _self_pid: u32) -> OcclusionProbeSnapshot {
            self.snapshot.borrow().clone()
        }
    }

    #[test]
    fn per_monitor_occlusion_engine_tracks_partial_vs_full_vram_release_via_mock_probe() {
        let mon1 = MonitorOcclusionTarget {
            id: r"\\.\DISPLAY1".to_string(),
            hmonitor: 101,
            rect: RECT {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            work_rect: RECT {
                left: 0,
                top: 32,
                right: 1920,
                bottom: 1080,
            },
            is_primary: true,
        };
        let mon2 = MonitorOcclusionTarget {
            id: r"\\.\DISPLAY2".to_string(),
            hmonitor: 202,
            rect: RECT {
                left: 1920,
                top: 0,
                right: 3840,
                bottom: 1080,
            },
            work_rect: RECT {
                left: 1920,
                top: 32,
                right: 3840,
                bottom: 1080,
            },
            is_primary: false,
        };

        let full_win_mon1 = OcclusionWindowSample {
            hwnd: 5001,
            pid: 7001,
            class_name: "UnrealWindow".to_string(),
            exe_path: r"C:\Steam\steamapps\common\Game\Game.exe".to_string(),
            rect: mon1.rect,
            is_maximized: false,
            is_foreground: true,
            is_transparent: false,
            is_cloaked: false,
            is_shell: false,
        };
        let full_win_mon2 = OcclusionWindowSample {
            hwnd: 5002,
            pid: 7002,
            class_name: "Chrome_WidgetWin_1".to_string(),
            exe_path: r"C:\Program Files\Google\Chrome\Application\chrome.exe".to_string(),
            rect: mon2.rect,
            is_maximized: false,
            is_foreground: false,
            is_transparent: false,
            is_cloaked: false,
            is_shell: false,
        };
        let cloaked_overlay_mon2 = OcclusionWindowSample {
            hwnd: 5003,
            pid: 7003,
            class_name: "Overlay".to_string(),
            exe_path: String::new(),
            rect: mon2.rect,
            is_maximized: false,
            is_foreground: false,
            is_transparent: false,
            is_cloaked: true,
            is_shell: false,
        };

        // Start with only DISPLAY1 occluded (DISPLAY2 has only a cloaked window).
        let probe = MockOcclusionProbe {
            snapshot: std::cell::RefCell::new(OcclusionProbeSnapshot {
                monitors: vec![mon1.clone(), mon2.clone()],
                windows_z_order: vec![full_win_mon1.clone(), cloaked_overlay_mon2],
                quns_fullscreen: false,
                session_locked: false,
                power: None,
            }),
        };
        let mut engine = PerMonitorOcclusionEngine::with_probe(probe, AUTO_PAUSE_DEBOUNCE);
        let t0 = Instant::now();

        let d0 = engine.evaluate_at(OcclusionMode::FullscreenOnly, false, t0);
        assert!(d0.paused_monitors.is_empty());
        assert!(engine.has_pending_confirmation());
        assert!(!engine.take_should_trim_vram());

        // After 500ms: DISPLAY1 confirmed occluded, DISPLAY2 still visible -> NO VRAM release!
        let d1 = engine.evaluate_at(
            OcclusionMode::FullscreenOnly,
            false,
            t0 + Duration::from_millis(500),
        );
        assert!(!d1.pause_all);
        assert!(!d1.can_release_vram);
        assert!(d1.paused_monitors.contains(r"\\.\DISPLAY1"));
        assert!(!d1.paused_monitors.contains(r"\\.\DISPLAY2"));
        assert!(d1.paused_hmonitors.contains(&101));
        assert!(!d1.paused_hmonitors.contains(&202));
        assert!(!engine.take_should_trim_vram());

        // Now cover DISPLAY2 as well.
        engine.probe.snapshot.borrow_mut().windows_z_order = vec![full_win_mon1, full_win_mon2];
        let t2 = t0 + Duration::from_millis(600);
        let d2 = engine.evaluate_at(OcclusionMode::FullscreenOnly, false, t2);
        assert!(!d2.can_release_vram); // DISPLAY2 + pause_all awaiting 500ms confirm

        let d3 = engine.evaluate_at(
            OcclusionMode::FullscreenOnly,
            false,
            t2 + Duration::from_millis(500),
        );
        assert!(d3.pause_all);
        assert!(d3.can_release_vram);
        assert_eq!(d3.paused_monitors.len(), 2);
        assert!(engine.take_should_trim_vram());
        // Edge-triggered: second call without transition returns false!
        assert!(!engine.take_should_trim_vram());

        // Instant 0ms resume when windows minimize/close.
        engine.probe.snapshot.borrow_mut().windows_z_order.clear();
        let d4 = engine.evaluate_at(
            OcclusionMode::FullscreenOnly,
            false,
            t2 + Duration::from_millis(501),
        );
        assert!(!d4.pause_all);
        assert!(!d4.can_release_vram);
        assert!(d4.paused_monitors.is_empty());
    }

    #[test]
    fn desktop_host_classifier_covers_all_three_modes_and_external_hide_guard() {
        // 1. Win11 24H2+ Raised Desktop with child WorkerW inside Progman
        let raised =
            classify_desktop_host(100, true, Some(200), Some((300, true)), None, None, None)
                .unwrap();
        assert_eq!(raised.mode, DesktopAttachMode::Win11RaisedDesktop24H2);
        assert_eq!(raised.parent_hwnd, 300);
        assert_eq!(raised.owner_hwnd, 100);
        assert_eq!(raised.defview_hwnd, Some(200));
        assert!(raised.parent_is_layered);

        // 1b. Win11 24H2+ Raised Desktop without child WorkerW yet (falls back to Progman behind DefView)
        let raised_prog =
            classify_desktop_host(100, true, Some(200), None, None, None, None).unwrap();
        assert_eq!(raised_prog.mode, DesktopAttachMode::Win11RaisedDesktop24H2);
        assert_eq!(raised_prog.parent_hwnd, 100);
        assert_eq!(raised_prog.owner_hwnd, 100);

        // 2. Classic Win10 / Win11 <= 23H2 WorkerW
        let classic = classify_desktop_host(
            100,
            false,
            None,
            None,
            Some(400),
            Some(200),
            Some((500, false)),
        )
        .unwrap();
        assert_eq!(classic.mode, DesktopAttachMode::ClassicWorkerW);
        assert_eq!(classic.parent_hwnd, 500);
        assert_eq!(classic.owner_hwnd, 400);
        assert_eq!(classic.defview_hwnd, Some(200));
        assert!(!classic.parent_is_layered);

        // 3. Progman Fallback
        let fallback = classify_desktop_host(100, false, None, None, None, None, None).unwrap();
        assert_eq!(fallback.mode, DesktopAttachMode::ProgmanFallback);
        assert_eq!(fallback.parent_hwnd, 100);
        assert_eq!(fallback.owner_hwnd, 100);

        // Invalid Progman -> None
        assert!(classify_desktop_host(0, false, None, None, None, None, None).is_none());

        // External SWP_HIDEWINDOW guard
        assert!(should_strip_external_hide(
            false,
            SWP_HIDEWINDOW.0 | SWP_NOACTIVATE.0
        ));
        assert!(!should_strip_external_hide(
            true,
            SWP_HIDEWINDOW.0 | SWP_NOACTIVATE.0
        ));
        assert!(!should_strip_external_hide(
            false,
            SWP_SHOWWINDOW.0 | SWP_NOACTIVATE.0
        ));
    }

    #[test]
    fn maximized_window_is_not_a_fullscreen_game() {
        let rect = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let mon = rect(0, 0, 2560, 1440);
        let maximized = rect(-8, -8, 2568, 1448);
        assert!(rect_covers_target(maximized, mon, 2));
        assert!(is_plain_maximized_window(
            WS_CAPTION.0,
            true,
            maximized,
            mon
        ));
        // Borderless game, fullscreen UWP app with a caption, and a window that is only large.
        assert!(!is_plain_maximized_window(0, true, maximized, mon));
        assert!(!is_plain_maximized_window(WS_CAPTION.0, true, mon, mon));
        assert!(!is_plain_maximized_window(
            WS_CAPTION.0,
            false,
            maximized,
            mon
        ));
        // Second monitor above and to the right of the main one.
        let mon2 = rect(2560, -160, 5120, 1440);
        assert!(is_plain_maximized_window(
            WS_CAPTION.0,
            true,
            rect(2550, -170, 5130, 1450),
            mon2
        ));
    }

    #[test]
    fn per_monitor_game_silence_isolates_monitors_and_ignores_shell() {
        let primary = (0, 0, 1920, 1080);
        let secondary = (1920, 0, 3840, 1080);

        // Fullscreen borderless game on primary silences primary, leaves secondary active.
        assert!(evaluate_monitor_game_silence(
            primary,
            Some(primary),
            true,
            false,
            true,
            false,
            2,
        ));
        assert!(!evaluate_monitor_game_silence(
            secondary,
            Some(primary),
            true,
            false,
            true,
            false,
            2,
        ));

        // Exclusive D3D QUNS on primary silences primary only on multi-monitor.
        assert!(evaluate_monitor_game_silence(
            primary,
            Some(primary),
            true,
            false,
            false,
            true,
            2,
        ));
        assert!(!evaluate_monitor_game_silence(
            secondary,
            Some(primary),
            true,
            false,
            false,
            true,
            2,
        ));

        // Desktop/shell windows (Progman, WorkerW, Shell_TrayWnd) never trigger silence.
        assert!(!evaluate_monitor_game_silence(
            primary,
            Some(primary),
            true,
            true,
            true,
            true,
            1,
        ));

        // Self/invalid/minimized windows never trigger silence.
        assert!(!evaluate_monitor_game_silence(
            primary,
            Some(primary),
            false,
            false,
            true,
            true,
            1,
        ));

        // Normal non-covering window (taskbar visible) does not trigger silence.
        assert!(!evaluate_monitor_game_silence(
            primary,
            Some(primary),
            true,
            false,
            false,
            false,
            2,
        ));
    }

    #[test]
    fn borderless_windowed_and_dxgi_flip_offset_detection() {
        let mon = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let work_with_topbar = RECT {
            left: 0,
            top: 28,
            right: 1920,
            bottom: 1080,
        };

        // DXGI flip-model borderless window (1920x1079 or 2px inset) counts as full monitor coverage.
        let dxgi_flip = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1078,
        };
        assert!(window_rect_covers_target(dxgi_flip, mon, 2));

        // Chromeless borderless-windowed game clamped below 28px TopBar matches fullscreen game.
        let clamped_game = RECT {
            left: 0,
            top: 28,
            right: 1920,
            bottom: 1080,
        };
        assert!(!window_rect_covers_target(clamped_game, mon, 2));
        assert!(window_rect_covers_target(clamped_game, work_with_topbar, 2));
        assert!(is_chromeless_work_area_borderless_game(
            0x8000_0000,
            true,
            true
        ));

        // Titled maximized window (WS_CAPTION = 0x00C0_0000) or non-game borderless app is NOT treated as fullscreen game.
        assert!(!is_chromeless_work_area_borderless_game(
            WS_CAPTION.0,
            true,
            true
        ));
        assert!(!is_chromeless_work_area_borderless_game(
            0x8000_0000,
            true,
            false
        ));
    }

    #[test]
    fn force_minimize_and_alt_tab_demote_policies_cover_borderless_games() {
        // Owned or tool-styled fullscreen game covering >= 75% of monitor is included in force-minimize.
        assert!(should_force_min_include_window(
            false, false, false, true, false, true
        ));
        assert!(should_force_min_include_window(
            true, false, false, false, false, true
        ));
        // Transparent or no-activate HUD overlays are never minimized.
        assert!(!should_force_min_include_window(
            false, true, false, false, false, true
        ));
        assert!(!should_force_min_include_window(
            false, false, false, false, true, true
        ));
        // Small owned popup dialog is skipped unless it has WS_EX_APPWINDOW.
        assert!(!should_force_min_include_window(
            false, false, false, true, false, false
        ));
        assert!(should_force_min_include_window(
            false, false, true, true, false, false
        ));

        // Switching from a topmost borderless game to another window demotes topmost
        // without forcibly minimizing the borderless game (native Windows behavior).
        assert!(should_demote_previous_topmost_window(101, 202, true));
        assert!(!should_demote_previous_topmost_window(101, 202, false));
        assert!(!should_demote_previous_topmost_window(101, 101, true));
        assert!(!should_demote_previous_topmost_window(0, 202, true));
    }

    /// A real foreground window cannot be arranged reliably in tests, so guard the source: the
    /// switcher must never reach the Dock's click-to-toggle, which minimizes the active window.
    #[test]
    fn alt_tab_switch_never_toggles_or_minimizes_the_picked_window() {
        let src = include_str!("windows_tracker.rs");
        let start = src.find("pub fn switch_window_from_alt_tab(").unwrap();
        let body = &src[start..];
        let body = &body[..body.find("pub fn show_desktop_from_hwnd(").unwrap()];
        assert!(body.contains("restore_and_focus_window(target_hwnd)"));
        assert!(!body.contains("activate_or_toggle_window(target_hwnd)"));
        assert!(!body.contains("SW_MINIMIZE"));
    }
}
