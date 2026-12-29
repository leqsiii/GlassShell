//! Is a game or a full-screen window in front.

use super::*;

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

pub(super) unsafe fn window_covers_monitor_rect(fg: HWND, m: RECT) -> bool {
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

pub(super) unsafe fn is_borderless_windowed_game_on_monitor(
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

/// What one app window does to the desktop of the Dock's monitor: `(hides it, covers the Dock)`.
/// Tiny helper windows and windows parked off the screen do neither.
pub(super) fn window_covers_desktop(
    frame: RECT,
    zoomed: bool,
    monitor: RECT,
    dock_top_px: i32,
) -> (bool, bool) {
    if zoomed {
        return (true, true);
    }
    let on_screen = frame.left < monitor.right
        && frame.right > monitor.left
        && frame.top < monitor.bottom
        && frame.bottom > monitor.top;
    let open = on_screen && frame.right - frame.left > 120 && frame.bottom - frame.top > 80;
    (open, open && frame.bottom > dock_top_px)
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
