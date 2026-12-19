use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, ShellExecuteW, QUERY_USER_NOTIFICATION_STATE,
    QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, FindWindowW, GetClassNameW, GetForegroundWindow, GetWindow,
    GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed, PostMessageW,
    SetForegroundWindow, ShowWindow, ShowWindowAsync, GWL_EXSTYLE, GW_OWNER, MONITORINFOF_PRIMARY,
    SC_MINIMIZE, SW_FORCEMINIMIZE, SW_HIDE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SW_SHOWNORMAL,
    WM_CLOSE, WM_SYSCOMMAND, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

#[derive(Debug, Clone)]
pub struct WindowInfo {
    pub hwnd: isize,
    pub title: String,
    pub exe_path: String,
    pub exe_name: String,
    pub is_minimized: bool,
    pub is_active: bool,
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

fn get_pid_exe_path(pid: u32) -> Option<String> {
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
    // SAFETY: Queries the process image path for `hwnd`. For UWP windows hosted by
    // `ApplicationFrameHost.exe`, enumerates child windows synchronously to resolve the
    // real hosted app PID so Dock/TopBar/Spaces match Store apps accurately.
    unsafe {
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let path = get_pid_exe_path(pid)?;
        let fname = path
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        if fname == "applicationframehost.exe" {
            let mut probe = UwpChildPidProbe {
                host_pid: pid,
                found_pid: 0,
            };
            let _ = EnumChildWindows(
                hwnd,
                Some(enum_uwp_child_pid_cb),
                LPARAM(&mut probe as *mut UwpChildPidProbe as isize),
            );
            if probe.found_pid != 0 {
                if let Some(child_path) = get_pid_exe_path(probe.found_pid) {
                    return Some(child_path);
                }
            }
        }
        Some(path)
    }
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

    let exe_path = get_process_exe_path(hwnd).unwrap_or_default();
    let exe_name = Path::new(&exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(&title)
        .to_string();

    let hwnd_val = hwnd.0 as isize;
    ctx.windows.push(WindowInfo {
        hwnd: hwnd_val,
        title,
        exe_path,
        exe_name,
        is_minimized: IsIconic(hwnd).as_bool(),
        is_active: hwnd_val == ctx.fg_hwnd,
    });

    BOOL(1)
}

pub fn enumerate_app_windows() -> Vec<WindowInfo> {
    unsafe {
        let fg = GetForegroundWindow();
        let mut ctx = EnumContext {
            my_pid: std::process::id(),
            fg_hwnd: fg.0 as isize,
            windows: Vec::with_capacity(32),
        };
        let _ = EnumWindows(
            Some(enum_windows_proc),
            LPARAM(&mut ctx as *mut EnumContext as isize),
        );
        ctx.windows
    }
}

/// Returns `true` if a class name belongs to Windows desktop / shell chrome overlays
/// that must never be treated as a fullscreen application or game.
pub fn is_shell_system_class(class_name: &str) -> bool {
    matches!(
        class_name,
        "Progman"
            | "WorkerW"
            | "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Windows.UI.Core.CoreWindow"
            | "XamlExplorerHostIslandWindow"
            | "TaskListThumbnailWnd"
            | "MultitaskingViewFrame"
            | "ForegroundStaging"
            | "ApplicationManager_ImmersiveShellWindow"
    )
}

/// Classifies Windows `SHQueryUserNotificationState` fullscreen/presentation states.
pub fn is_quns_fullscreen_state(state: QUERY_USER_NOTIFICATION_STATE) -> bool {
    state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE
}

unsafe fn window_covers_monitor_rect(fg: HWND, m: RECT) -> bool {
    let mut win_rect = RECT::default();
    if GetWindowRect(fg, &mut win_rect).is_err() {
        return false;
    }
    // Allow 1px tolerance for borderless fullscreen browsers / video players / games
    let covers_raw = win_rect.left <= m.left + 1
        && win_rect.top <= m.top + 1
        && win_rect.right >= m.right - 1
        && win_rect.bottom >= m.bottom - 1;
    if covers_raw {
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
        return ext_rect.left <= m.left + 1
            && ext_rect.top <= m.top + 1
            && ext_rect.right >= m.right - 1
            && ext_rect.bottom >= m.bottom - 1;
    }
    false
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
    }
}

unsafe fn is_window_maximized_or_overlapping_primary_dock(hwnd: HWND, dock_top_px: i32) -> bool {
    if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        return false;
    }
    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(monitor, &mut mi).as_bool() || (mi.dwFlags & MONITORINFOF_PRIMARY) == 0 {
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

/// Returns `true` if any visible non-minimized application window on the primary monitor
/// is maximized (`IsZoomed`) or overlaps the bottom dock zone (`dock_top_px`).
pub fn is_any_window_maximized_or_overlapping_dock(
    live_windows: &[WindowInfo],
    dock_top_px: i32,
) -> bool {
    unsafe {
        for w in live_windows {
            if w.is_minimized || w.hwnd == 0 {
                continue;
            }
            if is_window_maximized_or_overlapping_primary_dock(HWND(w.hwnd as *mut _), dock_top_px)
            {
                return true;
            }
        }
    }
    false
}

struct BoundsCheckCtx {
    my_pid: u32,
    dock_top_px: i32,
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
            && is_window_maximized_or_overlapping_primary_dock(hwnd, ctx.dock_top_px)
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
    unsafe {
        let mut ctx = BoundsCheckCtx {
            my_pid: std::process::id(),
            dock_top_px,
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
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        } else if fg == hwnd {
            let _ = ShowWindowAsync(hwnd, SW_MINIMIZE);
        } else {
            let _ = SetForegroundWindow(hwnd);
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
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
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
        let _ = SetForegroundWindow(hwnd);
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
    unsafe {
        let hwnd = HWND(hwnd_val as *mut _);
        if !hwnd.0.is_null() {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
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
        let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, pid) else {
            return false;
        };
        let terminated = TerminateProcess(handle, 1).is_ok();
        let _ = CloseHandle(handle);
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
        ShellExecuteW(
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
    }
}

static LAST_EXT_FG_APP: OnceLock<Mutex<(String, String)>> = OnceLock::new();

fn last_ext_fg_store() -> &'static Mutex<(String, String)> {
    LAST_EXT_FG_APP.get_or_init(|| Mutex::new(("Finder".to_string(), "desktop".to_string())))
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
        let cls = get_class_name(fg);
        let stem = if matches!(cls.as_str(), "Progman" | "WorkerW") {
            "desktop".to_string()
        } else {
            get_process_exe_path(fg)
                .and_then(|p| {
                    Path::new(&p)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .map(|s| s.to_ascii_lowercase())
                })
                .unwrap_or_default()
        };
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
        let resolved = if matches!(class_name.as_str(), "Progman" | "WorkerW") {
            "Finder".to_string()
        } else if let Some(exe) = get_process_exe_path(fg) {
            if let Some(stem) = Path::new(&exe).file_stem().and_then(|s| s.to_str()) {
                let pretty = match stem.to_ascii_lowercase().as_str() {
                    "explorer" => "Finder",
                    "msedge" => "Microsoft Edge",
                    "chrome" => "Google Chrome",
                    "firefox" => "Firefox",
                    "code" => "Visual Studio Code",
                    "antigravity" => "Antigravity",
                    "windowsterminal" | "wt" => "Terminal",
                    "powershell" | "pwsh" => "PowerShell",
                    "notepad" => "Notepad",
                    "spotify" => "Spotify",
                    "telegram" => "Telegram",
                    "discord" => "Discord",
                    "steam" => "Steam",
                    "taskmgr" => "Task Manager",
                    _ => stem,
                };
                pretty.to_string()
            } else {
                "Finder".to_string()
            }
        } else {
            let title = get_window_text(fg);
            if !title.is_empty() {
                title.chars().take(24).collect()
            } else {
                "Finder".to_string()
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
    if pid == ctx.my_pid {
        return BOOL(1);
    }
    let cls = get_class_name(hwnd);
    if is_shell_system_class(&cls) {
        return BOOL(1);
    }
    let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
    let is_tool = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
    let is_app = (ex_style & WS_EX_APPWINDOW.0) != 0;
    let is_noactivate = (ex_style & WS_EX_NOACTIVATE.0) != 0;
    if (is_tool || is_noactivate) && !is_app {
        return BOOL(1);
    }
    let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
    if !owner.0.is_null() && !is_app {
        return BOOL(1);
    }
    if is_window_cloaked(hwnd) {
        return BOOL(1);
    }
    let mut r = RECT::default();
    if GetWindowRect(hwnd, &mut r).is_ok() && ((r.right - r.left) < 40 || (r.bottom - r.top) < 30) {
        return BOOL(1);
    }
    ctx.targets.push(hwnd.0 as isize);
    BOOL(1)
}

/// Forcibly minimizes ALL visible application and borderless-fullscreen game windows
/// (such as CS2 / SDL / Unreal / DirectX borderless windows that ignore Windows' `Win+D`).
/// Clicking a second time when everything is already minimized restores the saved windows.
/// Returns `true` if windows were minimized, `false` if restored.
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

        // Explicitly include the foreground window even if a game uses unusual window styles
        // (e.g., borderless fullscreen CS2 / SDL2 / Vulkan / DX12 window without standard title/owner flags).
        let fg = GetForegroundWindow();
        if !fg.0.is_null() && IsWindowVisible(fg).as_bool() && !IsIconic(fg).as_bool() {
            let mut fg_pid: u32 = 0;
            GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            let fg_cls = get_class_name(fg);
            if fg_pid != my_pid && !is_shell_system_class(&fg_cls) {
                let fg_val = fg.0 as isize;
                if !ctx.targets.contains(&fg_val) {
                    ctx.targets.insert(0, fg_val);
                }
            }
        }

        if !ctx.targets.is_empty() {
            let mut minimized_list = Vec::with_capacity(ctx.targets.len());
            for hwnd_val in ctx.targets {
                let h = HWND(hwnd_val as *mut _);
                let _ = ShowWindowAsync(h, SW_MINIMIZE);
                // Borderless games (CS2 / Source 2 / DXGI) sometimes ignore SW_MINIMIZE;
                // issue WM_SYSCOMMAND(SC_MINIMIZE) + SW_FORCEMINIMIZE as reinforcement.
                if !IsIconic(h).as_bool() {
                    let _ = PostMessageW(h, WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
                    let _ = ShowWindowAsync(h, SW_FORCEMINIMIZE);
                }
                minimized_list.push(hwnd_val);
            }
            if let Ok(mut guard) = show_desktop_store().lock() {
                *guard = minimized_list;
            }
            if let Ok(progman) = FindWindowW(w!("Progman"), PCWSTR::null()) {
                if !progman.0.is_null() {
                    let _ = SetForegroundWindow(progman);
                }
            }
            return true;
        }

        // All windows are already minimized -> restore previously minimized batch
        let saved: Vec<isize> = show_desktop_store()
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        for hwnd_val in saved.into_iter().rev() {
            let h = HWND(hwnd_val as *mut _);
            if IsWindow(h).as_bool() {
                let _ = ShowWindowAsync(h, SW_RESTORE);
            }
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
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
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
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_overlays_are_never_treated_as_fullscreen_games() {
        assert!(is_shell_system_class("Windows.UI.Core.CoreWindow"));
        assert!(is_shell_system_class("XamlExplorerHostIslandWindow"));
        assert!(is_shell_system_class("Progman"));
        assert!(is_shell_system_class("WorkerW"));
        assert!(is_shell_system_class("Shell_TrayWnd"));
        assert!(is_shell_system_class("MultitaskingViewFrame"));

        // Real apps / games must NOT be excluded
        assert!(!is_shell_system_class("SDL_app"));
        assert!(!is_shell_system_class("UnrealWindow"));
        assert!(!is_shell_system_class("Chrome_WidgetWin_1"));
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
            },
            WindowInfo {
                hwnd: 102,
                title: "Steam".into(),
                exe_path: String::new(),
                exe_name: "steam".into(),
                is_minimized: true,
                is_active: false,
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
}
