//! Restoring, minimizing, closing and focusing other programs' windows.
//!
//! Windows refuses the direct calls (`ShowWindow`, `WM_CLOSE`) when the target runs as
//! administrator and GlassShell does not. The same request sent as a title bar command is
//! accepted, so every surface goes through here instead of calling Win32 itself.

use glass_core::logging::log_msg;
use glass_core::LogLevel;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    GetLastActivePopup, IsWindow, PostMessageW, SetForegroundWindow, ShowWindowAsync,
    SwitchToThisWindow, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SHOW_WINDOW_CMD,
    SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, WM_CLOSE, WM_SYSCOMMAND,
};

fn system_command(hwnd: HWND, command: u32) {
    // SAFETY: posting to a window handle has no memory preconditions; a dead handle only fails.
    if let Err(e) =
        unsafe { PostMessageW(hwnd, WM_SYSCOMMAND, WPARAM(command as usize), LPARAM(0)) }
    {
        log_msg(
            LogLevel::Warn,
            "window_control",
            &format!("Window refused command {command:#x}: {e}"),
        );
    }
}

fn show(hwnd: HWND, how: SHOW_WINDOW_CMD, fallback: u32) {
    // SAFETY: plain calls on a handle that is checked first.
    unsafe {
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return;
        }
        // Asynchronous, so a hung program can't freeze the shell.
        if !ShowWindowAsync(hwnd, how).as_bool() {
            system_command(hwnd, fallback);
        }
    }
}

/// Un-minimizes or un-maximizes.
pub fn restore_window(hwnd: HWND) {
    show(hwnd, SW_RESTORE, SC_RESTORE);
}

pub fn minimize_window(hwnd: HWND) {
    show(hwnd, SW_MINIMIZE, SC_MINIMIZE);
}

pub fn maximize_window(hwnd: HWND) {
    show(hwnd, SW_MAXIMIZE, SC_MAXIMIZE);
}

/// Asks the window to close, as its close button would.
pub fn request_window_close(hwnd: HWND) {
    // SAFETY: as above.
    unsafe {
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return;
        }
        if PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)).is_err() {
            system_command(hwnd, SC_CLOSE);
        }
    }
}

/// Makes `hwnd` the foreground window. If a dialog blocks it, the dialog gets the focus, as from the
/// Windows taskbar: a blocked window takes no keys.
pub fn bring_to_front(hwnd: HWND) {
    // SAFETY: as above.
    unsafe {
        if hwnd.0.is_null() || !IsWindow(hwnd).as_bool() {
            return;
        }
        let hwnd = if IsWindowEnabled(hwnd).as_bool() {
            hwnd
        } else {
            GetLastActivePopup(hwnd)
        };
        if !SetForegroundWindow(hwnd).as_bool() {
            // The path Alt+Tab uses; it is not subject to the foreground lock.
            SwitchToThisWindow(hwnd, true);
        }
    }
}
