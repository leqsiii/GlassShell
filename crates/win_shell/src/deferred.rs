//! Keeps the UI thread from waiting for Explorer inside a wait for Explorer.
//!
//! A COM call into Explorer (which wallpaper is set?) lets sent messages in while it waits. A
//! handler that then reserves screen space asks the same thread of Explorer and waits for it too.
//! Neither answer ever comes: the shell hangs, and the taskbar stays hidden. Such messages are
//! posted instead, and a posted message stays in the queue until the first wait is over.

use glass_core::logging::log_msg;
use glass_core::LogLevel;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    InSendMessage, PostMessageW, WM_APP, WM_DISPLAYCHANGE, WM_SETTINGCHANGE,
};

/// A postponed display or settings change: `WPARAM` is the message, `LPARAM` its `WPARAM`.
pub const WM_APP_DISPLAY_CHANGED: u32 = WM_APP + 790;

/// Posts the message to the same window. `false` when that failed.
pub fn post_display_change(hwnd: HWND, msg: u32, wparam: WPARAM) -> bool {
    // SAFETY: the message carries only numbers.
    let posted = unsafe {
        PostMessageW(
            hwnd,
            WM_APP_DISPLAY_CHANGED,
            WPARAM(msg as usize),
            LPARAM(wparam.0 as isize),
        )
    };
    if let Err(e) = &posted {
        log_msg(LogLevel::Warn, "display", &format!("not postponed: {e}"));
    }
    posted.is_ok()
}

/// `true` when `msg` came from another program and is handled later as [`WM_APP_DISPLAY_CHANGED`].
pub fn postpone_display_change(hwnd: HWND, msg: u32, wparam: WPARAM) -> bool {
    matches!(msg, WM_DISPLAYCHANGE | WM_SETTINGCHANGE)
        // SAFETY: no arguments, it only looks at the calling thread.
        && unsafe { InSendMessage() }.as_bool()
        && post_display_change(hwnd, msg, wparam)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, Instant};
    use windows::core::w;
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW,
        RegisterClassW, SendMessageW, MSG, PM_REMOVE, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW,
    };

    static INSIDE: AtomicU32 = AtomicU32::new(0);
    static LATER: AtomicU32 = AtomicU32::new(0);

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if postpone_display_change(hwnd, msg, w) {
            return LRESULT(0);
        }
        match msg {
            WM_SETTINGCHANGE => INSIDE.fetch_add(1, Ordering::SeqCst),
            WM_APP_DISPLAY_CHANGED => {
                assert_eq!((w.0 as u32, l.0), (WM_SETTINGCHANGE, 47));
                LATER.fetch_add(1, Ordering::SeqCst)
            }
            _ => return DefWindowProcW(hwnd, msg, w, l),
        };
        LRESULT(0)
    }

    #[test]
    fn a_change_sent_by_another_thread_is_handled_after_the_wait() {
        // SAFETY: a window of this thread, destroyed at the end; the other thread only sends to it.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                lpszClassName: w!("GlassShellDeferredTest"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("GlassShellDeferredTest"),
                w!(""),
                WINDOW_STYLE(0),
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let raw = hwnd.0 as isize;
            let sender = std::thread::spawn(move || {
                SendMessageW(HWND(raw as *mut _), WM_SETTINGCHANGE, WPARAM(47), LPARAM(0));
            });
            let end = Instant::now() + Duration::from_secs(5);
            let mut msg = MSG::default();
            while LATER.load(Ordering::SeqCst) == 0 && Instant::now() < end {
                if PeekMessageW(&mut msg, hwnd, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
            }
            sender.join().unwrap();
            DestroyWindow(hwnd).unwrap();
        }
        assert_eq!(INSIDE.load(Ordering::SeqCst), 0);
        assert_eq!(LATER.load(Ordering::SeqCst), 1);
    }
}
