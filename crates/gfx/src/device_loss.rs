//! Tells every window of the UI thread that the shared GPU device was lost, so that windows with no
//! animation or input repaint too instead of staying blank.
use glass_core::logging::log_once;
use glass_core::LogLevel;
use std::cell::Cell;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, PostMessageW, WM_APP};

/// Posted to all top-level windows of the thread. The handler calls
/// `GfxSurface::recover_from_device_loss`, drops its bitmaps and repaints.
pub const WM_APP_GFX_DEVICE_LOST: u32 = WM_APP + 780;

/// A driver that keeps failing must not turn recovery into a busy loop.
const MIN_INTERVAL: Duration = Duration::from_millis(500);

thread_local! {
    static LAST_NOTIFY: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub(crate) fn notify_thread_windows() {
    let now = Instant::now();
    if LAST_NOTIFY.with(|c| c.get().is_some_and(|t| now - t < MIN_INTERVAL)) {
        log_once(
            LogLevel::Error,
            "gfx",
            "GPU device is lost repeatedly, windows may stay blank until the next repaint",
        );
        return;
    }
    LAST_NOTIFY.with(|c| c.set(Some(now)));
    // SAFETY: the callback only posts messages and does not unwind.
    unsafe {
        // The result only repeats what the callback returned.
        let _ = EnumThreadWindows(GetCurrentThreadId(), Some(post_device_lost), LPARAM(0));
    }
}

unsafe extern "system" fn post_device_lost(hwnd: HWND, _: LPARAM) -> BOOL {
    // A window destroyed in the meantime needs no message.
    let _ = PostMessageW(hwnd, WM_APP_GFX_DEVICE_LOST, WPARAM(0), LPARAM(0));
    BOOL(1)
}

#[cfg(test)]
pub(crate) fn reset_throttle_for_test() {
    LAST_NOTIFY.with(|c| c.set(None));
}
