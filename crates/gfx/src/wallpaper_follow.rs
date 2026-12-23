//! Keeps the glass in step with the wallpaper while Windows fades one picture into another.
//!
//! DWM does not see that fade as a change under our windows: the glass keeps the old picture for
//! about a second and then jumps. An almost invisible window right above the desktop moves by one
//! pixel every frame, so DWM reads the background again for all glass at once.

use crate::motion::WALLPAPER_FOLLOW_MS;
use crate::surface::wait_for_vblank_or_fallback;
use crate::theme_fade::FadeNotify;
use glass_core::config::LogLevel;
use glass_core::logging::log_msg;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, PeekMessageW, SetLayeredWindowAttributes,
    SetWindowPos, HWND_BOTTOM, LWA_ALPHA, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSENDCHANGING, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

/// Opacity of the window out of 255: DWM skips a window with 0, and 1 cannot be seen.
const FAINT: u8 = 1;

/// Until when the running thread works; `None` when there is no thread.
static UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// Call when the wallpaper starts to change; `notify` hears when it is over. Calls during a fade only make it last longer.
pub fn follow(monitors: Vec<RECT>, notify: FadeNotify) {
    let until = Instant::now() + Duration::from_millis(WALLPAPER_FOLLOW_MS as u64);
    let Ok(mut slot) = UNTIL.lock() else {
        return;
    };
    if slot.replace(until).is_some() || monitors.is_empty() {
        if monitors.is_empty() {
            *slot = None;
        }
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("glass-wall-follow".into())
        .spawn(move || {
            run(&monitors);
            notify.send();
        });
    if let Err(e) = spawned {
        *slot = None;
        log_msg(LogLevel::Warn, "wallpaper", &format!("no thread: {e}"));
    }
}

/// `true` while the picture on the desktop is still changing; `notify` comes later.
pub fn is_running() -> bool {
    UNTIL.lock().is_ok_and(|slot| slot.is_some())
}

/// Whether the thread goes on. Clears the slot under the same lock, so a later call starts anew.
fn still_wanted(slot: &mut Option<Instant>, now: Instant) -> bool {
    let wanted = slot.is_some_and(|until| now < until);
    if !wanted {
        *slot = None;
    }
    wanted
}

struct Veil {
    hwnd: HWND,
    left: i32,
    top: i32,
}

impl Drop for Veil {
    fn drop(&mut self) {
        // SAFETY: created by this thread and destroyed once.
        if let Err(e) = unsafe { DestroyWindow(self.hwnd) } {
            log_msg(LogLevel::Warn, "wallpaper", &format!("DestroyWindow: {e}"));
        }
    }
}

impl Veil {
    fn new(area: &RECT) -> windows::core::Result<Self> {
        // SAFETY: creates a plain click-through window owned by this thread.
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("Static"),
                w!(""),
                WS_POPUP,
                area.left,
                area.top,
                // One pixel wider, so that a step aside never uncovers an edge.
                area.right - area.left + 1,
                area.bottom - area.top,
                None,
                None,
                None,
                None,
            )?;
            let veil = Self {
                hwnd,
                left: area.left,
                top: area.top,
            };
            SetLayeredWindowAttributes(hwnd, COLORREF(0), FAINT, LWA_ALPHA)?;
            SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;
            Ok(veil)
        }
    }

    fn step(&self, aside: bool) -> windows::core::Result<()> {
        // SAFETY: moves this thread's own window.
        unsafe {
            SetWindowPos(
                self.hwnd,
                None,
                self.left - i32::from(aside),
                self.top,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSENDCHANGING,
            )
        }
    }
}

fn run(monitors: &[RECT]) {
    let veils: Vec<Veil> = monitors
        .iter()
        .filter_map(|area| {
            Veil::new(area)
                .map_err(|e| log_msg(LogLevel::Warn, "wallpaper", &format!("no veil: {e}")))
                .ok()
        })
        .collect();
    let mut aside = false;
    loop {
        let wanted = UNTIL
            .lock()
            .is_ok_and(|mut slot| still_wanted(&mut slot, Instant::now()));
        if !wanted {
            return;
        }
        let mut msg = MSG::default();
        // SAFETY: standard message loop of this thread; broadcasts wait for every window.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        aside = !aside;
        for veil in &veils {
            if let Err(e) = veil.step(aside) {
                log_msg(LogLevel::Debug, "wallpaper", &format!("veil: {e}"));
            }
        }
        wait_for_vblank_or_fallback();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_thread_stops_on_time_and_frees_the_slot() {
        let now = Instant::now();
        let mut slot = Some(now + Duration::from_millis(10));
        assert!(still_wanted(&mut slot, now));
        assert!(slot.is_some());
        assert!(!still_wanted(&mut slot, now + Duration::from_millis(10)));
        assert!(
            slot.is_none(),
            "the next wallpaper change starts a new thread"
        );
    }
}
