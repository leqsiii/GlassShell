//! One cross-fade over the whole screen while the theme changes.
//!
//! The Dock, the bar, the widgets and the wallpaper each repaint at their own moment. A picture of
//! the screen covers them while they do, then dissolves, so the eye sees a single change.

use crate::motion::{global_motion, REDUCED_MOTION_FADE_MS, THEME_FADE_MS};
use crate::surface::wait_for_vblank_or_fallback;
use glass_core::config::LogLevel;
use glass_core::logging::log_msg;
use std::sync::atomic::{AtomicIsize, AtomicU8, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BitBlt, GdiFlush, GetDC, ReleaseDC, SRCCOPY};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetWindow, PeekMessageW,
    PostMessageW, RegisterClassExW, SetLayeredWindowAttributes, SetWindowPos, GW_HWNDPREV,
    HWND_TOP, HWND_TOPMOST, LWA_ALPHA, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSENDCHANGING, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, WINDOWPOS, WM_WINDOWPOSCHANGING,
    WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

/// The picture never stays longer than this, even if nobody calls [`release`].
const MAX_HOLD: Duration = Duration::from_millis(900);
/// How long the caller waits for the picture before it goes on without one.
const MAX_COVER_WAIT: Duration = Duration::from_millis(250);

/// What a picture on screen does next.
const HOLD: u8 = 0;
const DISSOLVE: u8 = 1;
/// A newer picture, which already shows this one, has taken over.
const VANISH: u8 = 2;

/// State of the newest picture.
static NEWEST: Mutex<Option<Arc<AtomicU8>>> = Mutex::new(None);
/// Lowest window of the newest picture, 0 when there is none.
static LOWEST_COVER: AtomicIsize = AtomicIsize::new(0);

/// Call from the window procedure of every shell window that raises itself. While a picture is on
/// screen such a window goes right under it: one frame above it would be a flash.
///
/// # Safety
/// `lparam` must be the one that came with `msg`.
pub unsafe fn stay_under_picture(msg: u32, lparam: LPARAM) {
    if msg != WM_WINDOWPOSCHANGING || lparam.0 == 0 {
        return;
    }
    let cover = LOWEST_COVER.load(Ordering::Acquire);
    let pos = &mut *(lparam.0 as *mut WINDOWPOS);
    if cover != 0 && raises_to_top(pos) {
        pos.hwndInsertAfter = HWND(cover as *mut _);
    }
}

fn raises_to_top(pos: &WINDOWPOS) -> bool {
    !pos.flags.contains(SWP_NOZORDER)
        && (pos.hwndInsertAfter == HWND_TOPMOST || pos.hwndInsertAfter == HWND_TOP)
}

/// Window to tell when the picture is gone, and the message to send it.
#[derive(Clone, Copy)]
pub struct FadeNotify {
    pub hwnd: isize,
    pub message: u32,
}

impl FadeNotify {
    pub(crate) fn send(self) {
        // SAFETY: posting to a window handle; a stale one only makes the call fail.
        let told = unsafe {
            PostMessageW(
                HWND(self.hwnd as *mut _),
                self.message,
                WPARAM(0),
                LPARAM(0),
            )
        };
        if let Err(e) = told {
            log_msg(LogLevel::Debug, "theme_fade", &format!("notify: {e}"));
        }
    }
}

static COVER: OnceLock<fn() -> bool> = OnceLock::new();

/// The app sets how the screen is covered: only it knows the monitors and whom to tell.
pub fn register_cover(cover: fn() -> bool) {
    if COVER.set(cover).is_err() {
        log_msg(LogLevel::Debug, "theme_fade", "cover is already set");
    }
}

/// Call before a popup repaints itself in the other theme, so that it changes together with
/// everything behind it. `false` means that no picture is up and the popup fades on its own.
pub fn cover_for_popup() -> bool {
    COVER.get().is_some_and(|cover| cover())
}

/// Covers `monitors` with a picture of themselves. Repaint everything after this returns, then call
/// [`release`]. Without a picture (`false`) the theme simply changes at once.
pub fn begin(monitors: Vec<RECT>, notify: FadeNotify) -> bool {
    if monitors.is_empty() {
        return false;
    }
    let motion = global_motion();
    let fade_ms = if motion.enabled && !motion.reduced_motion {
        THEME_FADE_MS
    } else {
        REDUCED_MOTION_FADE_MS
    };
    let state = Arc::new(AtomicU8::new(HOLD));
    // A picture still dissolving is part of the new one, so a quick second switch does not jump.
    let previous = match NEWEST.lock() {
        Ok(mut slot) => slot.replace(state.clone()),
        Err(_) => return false,
    };
    let (covered, ready) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("glass-theme-fade".into())
        .spawn(move || run(&monitors, fade_ms, &state, &covered, notify));
    if let Err(e) = spawned {
        log_msg(LogLevel::Warn, "theme_fade", &format!("no thread: {e}"));
        return false;
    }
    let covered = ready.recv_timeout(MAX_COVER_WAIT).is_ok();
    if !covered {
        log_msg(LogLevel::Warn, "theme_fade", "no picture in time");
        self::release();
    }
    if let Some(previous) = previous {
        previous.store(VANISH, Ordering::Release);
    }
    covered
}

/// Everything under the picture has its new colours: let it dissolve.
pub fn release() {
    if let Ok(slot) = NEWEST.lock() {
        if let Some(state) = slot.as_ref() {
            state.store(DISSOLVE, Ordering::Release);
        }
    }
}

/// Opacity of the picture `elapsed_ms` into the fade: slow at both ends.
fn cover_opacity(elapsed_ms: f32, fade_ms: f32) -> f32 {
    let t = (elapsed_ms / fade_ms.max(1.0)).clamp(0.0, 1.0);
    1.0 - t * t * (3.0 - 2.0 * t)
}

/// A click-through window with a picture of the screen under it.
struct Cover(HWND);

impl Drop for Cover {
    fn drop(&mut self) {
        // SAFETY: created by this thread and destroyed once.
        if let Err(e) = unsafe { DestroyWindow(self.0) } {
            log_msg(LogLevel::Warn, "theme_fade", &format!("DestroyWindow: {e}"));
        }
    }
}

impl Cover {
    fn new(area: &RECT) -> windows::core::Result<Self> {
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        // SAFETY: plain window and GDI calls on handles owned here.
        unsafe {
            let cover = Self(CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST,
                w!("GlassShellThemeFade"),
                w!(""),
                WS_POPUP,
                area.left,
                area.top,
                w,
                h,
                None,
                None,
                GetModuleHandleW(None)?,
                None,
            )?);
            // Invisible until it holds the picture.
            SetLayeredWindowAttributes(cover.0, COLORREF(0), 0, LWA_ALPHA)?;
            SetWindowPos(
                cover.0,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;
            let screen = GetDC(None);
            let own = GetDC(cover.0);
            let copied = BitBlt(own, 0, 0, w, h, screen, area.left, area.top, SRCCOPY);
            let _ = GdiFlush();
            ReleaseDC(cover.0, own);
            ReleaseDC(None, screen);
            copied?;
            SetLayeredWindowAttributes(cover.0, COLORREF(0), 255, LWA_ALPHA)?;
            Ok(cover)
        }
    }
}

/// Puts the covers back on top when another window got above them. The first stays the lowest.
fn keep_on_top(covers: &[Cover]) {
    let Some(lowest) = covers.first() else {
        return;
    };
    // SAFETY: reads the z-order and moves only this thread's own windows.
    unsafe {
        let mut above = GetWindow(lowest.0, GW_HWNDPREV);
        while let Ok(hwnd) = above {
            if hwnd.is_invalid() {
                return;
            }
            if !covers.iter().any(|c| c.0 == hwnd) {
                break;
            }
            above = GetWindow(hwnd, GW_HWNDPREV);
        }
        if above.is_err() {
            return;
        }
        for cover in covers {
            let raised = SetWindowPos(
                cover.0,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOSENDCHANGING,
            );
            if let Err(e) = raised {
                log_msg(LogLevel::Debug, "theme_fade", &format!("raise: {e}"));
            }
        }
    }
}

/// Answers sent messages: changing the wallpaper broadcasts to every window and waits for each.
fn pump() {
    let mut msg = MSG::default();
    // SAFETY: standard message loop of this thread.
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

fn run(
    monitors: &[RECT],
    fade_ms: f32,
    state: &AtomicU8,
    covered: &mpsc::Sender<()>,
    notify: FadeNotify,
) {
    register_class();
    let covers: Vec<Cover> = monitors
        .iter()
        .filter_map(|area| {
            Cover::new(area)
                .map_err(|e| log_msg(LogLevel::Warn, "theme_fade", &format!("no cover: {e}")))
                .ok()
        })
        .collect();
    let lowest = covers.first().map_or(0, |c| c.0 .0 as isize);
    LOWEST_COVER.store(lowest, Ordering::Release);
    // The picture has to be on screen before anything under it changes.
    wait_for_vblank_or_fallback();
    wait_for_vblank_or_fallback();
    // The caller may have stopped waiting; then the state is `DISSOLVE` and the cover fades right away.
    let _ = covered.send(());

    let shown = Instant::now();
    while state.load(Ordering::Acquire) == HOLD && shown.elapsed() < MAX_HOLD {
        pump();
        keep_on_top(&covers);
        wait_for_vblank_or_fallback();
    }
    let start = Instant::now();
    let mut applied = u8::MAX;
    loop {
        let opacity = cover_opacity(start.elapsed().as_secs_f32() * 1000.0, fade_ms);
        let alpha = (opacity * 255.0).round() as u8;
        if alpha == 0 || state.load(Ordering::Acquire) == VANISH {
            break;
        }
        pump();
        keep_on_top(&covers);
        for cover in &covers {
            if alpha != applied {
                // SAFETY: this thread's own layered window.
                let set =
                    unsafe { SetLayeredWindowAttributes(cover.0, COLORREF(0), alpha, LWA_ALPHA) };
                if let Err(e) = set {
                    log_msg(LogLevel::Warn, "theme_fade", &format!("fade: {e}"));
                }
            }
        }
        applied = alpha;
        wait_for_vblank_or_fallback();
    }
    // Only if no newer picture has taken its place.
    let _ = LOWEST_COVER.compare_exchange(lowest, 0, Ordering::AcqRel, Ordering::Acquire);
    drop(covers);
    pump();
    notify.send();
}

fn register_class() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // SAFETY: registers a class with a static name and the default procedure.
        let atom = unsafe {
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(cover_proc),
                hInstance: GetModuleHandleW(None).map(Into::into).unwrap_or_default(),
                lpszClassName: w!("GlassShellThemeFade"),
                ..Default::default()
            })
        };
        if atom == 0 {
            log_msg(LogLevel::Warn, "theme_fade", "RegisterClassExW failed");
        }
    });
}

unsafe extern "system" fn cover_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_dissolves_from_full_to_none_without_steps_back() {
        assert_eq!(cover_opacity(0.0, THEME_FADE_MS), 1.0);
        assert_eq!(cover_opacity(THEME_FADE_MS, THEME_FADE_MS), 0.0);
        assert_eq!(cover_opacity(THEME_FADE_MS * 5.0, THEME_FADE_MS), 0.0);
        let mut last = 1.0;
        for ms in 1..=THEME_FADE_MS as u32 {
            let now = cover_opacity(ms as f32, THEME_FADE_MS);
            assert!(now <= last && last - now < 0.01, "{ms} ms: {last} -> {now}");
            last = now;
        }
    }

    #[test]
    fn only_a_raise_to_the_top_is_redirected() {
        let mut pos = WINDOWPOS {
            hwndInsertAfter: HWND_TOPMOST,
            ..Default::default()
        };
        assert!(raises_to_top(&pos));
        pos.flags = SWP_NOZORDER;
        assert!(!raises_to_top(&pos));
        pos.flags = Default::default();
        pos.hwndInsertAfter = HWND(0x1234 as *mut _);
        assert!(
            !raises_to_top(&pos),
            "a window placed under the Dock stays there"
        );
    }

    #[test]
    fn release_without_a_picture_is_harmless() {
        release();
    }
}
