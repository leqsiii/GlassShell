use crate::backdrop::{
    compute_backdrop_inset_for_os, defer_window_pos_pair, has_native_blur, is_windows_11_or_newer,
    GlassBackdropWindow,
};
use crate::composition_blur::RoundedBlurBackdrop;
use crate::monitor::{
    clamp_popup_rect_in_work_area, dpi_from_wm_dpichanged, monitor_from_point, monitor_from_window,
    PopupAlignX, PopupAlignY,
};
use crate::motion::{DIALOG_IN_MS, DIALOG_IN_SCALE, DIALOG_OUT_MS, DIALOG_OUT_SCALE};
use crate::surface::{FontWeight, GfxSurface, TextAlign};
use crate::theme::{color_with_alpha, draw_specular_rim, DesignTokens};
use glass_core::config::LogLevel;
use glass_core::logging::log_msg;
use glass_core::{
    Spring, SurfaceRole, ThemeConfig, HAIRLINE_DARK_ALPHA, HAIRLINE_LIGHT_ALPHA, LIGHT_INK_RGB,
};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{CloseHandle, BOOL};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ROUNDED_RECT};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, PROCESS_QUERY_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetAsyncKeyState, GetKeyState, GetKeyboardLayout, MapVirtualKeyExW,
    ReleaseCapture, SetCapture, SetFocus, ToUnicodeEx, TrackMouseEvent, MAPVK_VK_TO_VSC, TME_LEAVE,
    TRACKMOUSEEVENT, VK_CAPITAL, VK_CONTROL, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_LWIN,
    VK_MENU, VK_RETURN, VK_RIGHT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetForegroundWindow, GetWindow, GetWindowRect, GetWindowThreadProcessId,
    IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, KillTimer, LoadCursorW, PeekMessageW,
    PostMessageW, PostQuitMessage, RegisterClassExW, SetCursor, SetForegroundWindow, SetTimer,
    SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW, ShowWindow, TranslateMessage,
    UnhookWindowsHookEx, WaitMessage, EVENT_SYSTEM_FOREGROUND, GWLP_HWNDPARENT, GW_OWNER, HHOOK,
    HMENU, HTCLIENT, HWND_TOPMOST, IDC_ARROW, KBDLLHOOKSTRUCT, MA_NOACTIVATE, MSG, MSLLHOOKSTRUCT,
    PM_NOREMOVE, PM_REMOVE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_SHOW, SW_SHOWNOACTIVATE,
    WA_INACTIVE, WH_KEYBOARD_LL, WH_MOUSE_LL, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
    WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN,
    WM_KEYFIRST, WM_KEYLAST, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEACTIVATE,
    WM_MOUSEFIRST, WM_MOUSELAST, WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONDOWN, WM_SETCURSOR, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetGUIThreadInfo, GetMessageW, PostThreadMessageW, GUITHREADINFO,
};

static ACTIVE_MODAL_HWND: AtomicIsize = AtomicIsize::new(0);
static START_MENU_KEEP_DOCK_HWND: AtomicIsize = AtomicIsize::new(0);

pub fn set_start_menu_keep_dock_hwnd(hwnd: isize) {
    START_MENU_KEEP_DOCK_HWND.store(hwnd, Ordering::SeqCst);
}
static TRANSIENT_HOOK_HWND: AtomicIsize = AtomicIsize::new(0);
static TRANSIENT_HOOK_EXTRA_HWND: AtomicIsize = AtomicIsize::new(0);
/// Number of open persistent utility windows (Settings, About, ...) on the modal stack.
static PERSISTENT_MODALS: AtomicIsize = AtomicIsize::new(0);
/// The window in `ACTIVE_MODAL_HWND` is a persistent one, with no popup above it.
static ACTIVE_MODAL_STAYS: AtomicBool = AtomicBool::new(false);
/// Popup that is open without the foreground, and the app window that keeps it ([`QuietPopup`]).
static QUIET_POPUP_HWND: AtomicIsize = AtomicIsize::new(0);
static QUIET_OWNER_HWND: AtomicIsize = AtomicIsize::new(0);
static LAST_OUTSIDE_DISMISS_MS: AtomicU64 = AtomicU64::new(0);
/// The Start Menu is open and asked to keep the Dock visible regardless of auto-hide.
static START_MENU_KEEP_DOCK_VISIBLE: AtomicBool = AtomicBool::new(false);
pub fn set_start_menu_keep_dock_visible(active: bool) {
    START_MENU_KEEP_DOCK_VISIBLE.store(active, Ordering::Release);
}
pub fn start_menu_keep_dock_visible() -> bool {
    START_MENU_KEEP_DOCK_VISIBLE.load(Ordering::Acquire)
}
static BG_SHELL_TICK_PAUSED: AtomicBool = AtomicBool::new(false);

/// Thread-local callback pair `(is_animating, step_once_returns_still_anim)` registered by
/// `glass_shell` so persistent shell surfaces (Dock, Top Bar, Glass Island) keep animating
/// concurrently while Settings or an L3 popover, flyout, menu, or overlay is open.
type BgShellTickPair = (fn() -> bool, fn() -> bool);

thread_local! {
    static POST_MODAL_WAKE: Cell<Option<(isize, u32, usize, isize)>> = const { Cell::new(None) };
    static POST_MODAL_CASCADE: Cell<bool> = const { Cell::new(false) };
    /// `dismiss_all_modals` asked the whole stack to close, persistent windows included.
    static FORCE_DISMISS_MODALS: Cell<bool> = const { Cell::new(false) };
    static BG_SHELL_TICK: Cell<Option<BgShellTickPair>> = const { Cell::new(None) };
    static IN_BG_TICK: Cell<bool> = const { Cell::new(false) };
}

/// Registers the UI-thread background shell tick callbacks (`is_animating`, `step_frame`).
pub fn register_bg_shell_tick(is_animating: fn() -> bool, step_frame: fn() -> bool) {
    BG_SHELL_TICK.with(|c| c.set(Some((is_animating, step_frame))));
}

/// Clears the UI-thread background shell tick callbacks during shutdown.
pub fn clear_bg_shell_tick() {
    BG_SHELL_TICK.with(|c| c.set(None));
}

/// Pauses or resumes background shell frame ticking inside nested modal loops.
/// For surfaces that cover the whole screen (Launchpad) and for tests.
pub fn set_bg_shell_ticks_paused(paused: bool) {
    BG_SHELL_TICK_PAUSED.store(paused, Ordering::Release);
}

/// Returns `true` when background shell ticks are explicitly paused (e.g. Launchpad open).
pub fn is_bg_shell_ticks_paused() -> bool {
    BG_SHELL_TICK_PAUSED.load(Ordering::Acquire)
}

/// Returns `true` when background shell ticking is allowed and at least one background shell
/// surface (`Dock`, `Top Bar`, `Glass Island`) currently has pending animation frames.
pub fn is_bg_shell_animating() -> bool {
    if BG_SHELL_TICK_PAUSED.load(Ordering::Acquire) {
        return false;
    }
    if IN_BG_TICK.with(|c| c.get()) {
        return false;
    }
    let hook = BG_SHELL_TICK.with(|c| c.get());
    let Some((is_anim, _)) = hook else {
        return false;
    };
    IN_BG_TICK.with(|c| c.set(true));
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(is_anim)).unwrap_or(false);
    IN_BG_TICK.with(|c| c.set(false));
    res
}

/// Advances all active background shell surfaces by one non-blocking frame (never calls
/// `DwmFlush`). Returns `true` if any background surface still needs another frame.
pub fn step_bg_shell_frame() -> bool {
    if BG_SHELL_TICK_PAUSED.load(Ordering::Acquire) {
        return false;
    }
    if IN_BG_TICK.with(|c| c.get()) {
        return false;
    }
    let hook = BG_SHELL_TICK.with(|c| c.get());
    let Some((_, step_fn)) = hook else {
        return false;
    };
    IN_BG_TICK.with(|c| c.set(true));
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(step_fn)).unwrap_or(false);
    IN_BG_TICK.with(|c| c.set(false));
    res
}

/// Pure predicate deciding whether background shell surfaces (`Island`, `Top Bar`, `Dock`, etc.)
/// should keep animating inside an active modal loop.
/// Only GlassShell's own Settings window, Game Silence, or explicit pause may suppress ticks.
#[inline]
pub const fn should_tick_background_in_modal(
    settings_open: bool,
    game_silence: bool,
    bg_anim_pending: bool,
) -> bool {
    !settings_open && !game_silence && bg_anim_pending
}

/// Shared non-starving modal message loop that keeps GlassShell background surfaces (`Dock`,
/// `Top Bar`, `Glass Island`) gliding smoothly at VBlank cadence whenever any L3 popover, flyout,
/// menu, or overlay is open (sleeping at `0%` CPU in `WaitMessage()` once all animations settle).
/// Re-posts `WM_QUIT` cleanly so the outer loop exits deterministically.
/// Coalesces consecutive high-polling-rate (`1000–8000 Hz`) `WM_MOUSEMOVE` events targeting
/// the same `HWND` into only the latest coordinate while strictly preserving causal order across
/// button, wheel, key, and cross-window messages.
/// Returns `true` if `WM_QUIT` was received (and re-posted cleanly).
///
/// # Safety
/// Must be called on the UI thread owning the message queue.
pub unsafe fn pump_messages_coalescing_mouse<FStop>(
    max_messages: u32,
    mut should_stop: FStop,
) -> bool
where
    FStop: FnMut() -> bool,
{
    let mut msg = MSG::default();
    let mut pending_move: Option<MSG> = None;
    let mut pumped = 0u32;
    let mut quit_received = false;

    while pumped < max_messages
        && PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool()
    {
        pumped += 1;
        if msg.message == WM_QUIT {
            if let Some(pm) = pending_move.take() {
                let _ = TranslateMessage(&pm);
                DispatchMessageW(&pm);
            }
            PostQuitMessage(msg.wParam.0 as i32);
            quit_received = true;
            break;
        }
        if msg.message == WM_MOUSEMOVE {
            if let Some(prev) = pending_move {
                if prev.hwnd == msg.hwnd {
                    pending_move = Some(msg);
                    continue;
                }
                let _ = TranslateMessage(&prev);
                DispatchMessageW(&prev);
                if should_stop() {
                    pending_move = None;
                    break;
                }
            }
            pending_move = Some(msg);
            continue;
        }
        if let Some(pm) = pending_move.take() {
            let _ = TranslateMessage(&pm);
            DispatchMessageW(&pm);
            if should_stop() {
                break;
            }
        }
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
        if should_stop() {
            break;
        }
    }
    if !quit_received {
        if let Some(pm) = pending_move.take() {
            if !should_stop() {
                let _ = TranslateMessage(&pm);
                DispatchMessageW(&pm);
            }
        }
    }
    quit_received
}

/// Pure batch coalescer used to unit-test high-polling-rate mouse-move collapsing order.
pub fn coalesce_mouse_move_batch(events: &[(isize, u32, i32, i32)]) -> Vec<(isize, u32, i32, i32)> {
    let mut out = Vec::with_capacity(events.len());
    let mut pending: Option<(isize, u32, i32, i32)> = None;
    for &ev in events {
        if ev.1 == WM_MOUSEMOVE {
            if let Some(prev) = pending {
                if prev.0 == ev.0 {
                    pending = Some(ev);
                    continue;
                }
                out.push(prev);
            }
            pending = Some(ev);
        } else {
            if let Some(pm) = pending.take() {
                out.push(pm);
            }
            out.push(ev);
        }
    }
    if let Some(pm) = pending {
        out.push(pm);
    }
    out
}

/// Keeps a new dialog unseen until [`fade_dialog`] brings it in.
pub fn cloak_dialog(hwnd: HWND, cloaked: bool) {
    let value = BOOL::from(cloaked);
    // SAFETY: `value` outlives the call and its size is passed with it.
    let res = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK,
            std::ptr::from_ref(&value).cast(),
            std::mem::size_of::<BOOL>() as u32,
        )
    };
    if let Err(e) = res {
        glass_core::logging::log_msg(
            glass_core::LogLevel::Warn,
            "dialog",
            &format!("cloak({cloaked}) failed: {e}"),
        );
    }
}

/// A click, wheel turn or key press.
pub fn is_user_input(msg: u32) -> bool {
    (WM_KEYFIRST..=WM_KEYLAST).contains(&msg)
        || (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&msg) && msg != WM_MOUSEMOVE
}

/// Answer to user input in a window that is on its way out: a second click or Enter must not
/// repeat the action that closed it. A drag that was going on ends here.
pub fn ignore_input_while_closing(msg: u32) -> LRESULT {
    if msg == WM_LBUTTONUP {
        // SAFETY: no pointers; releases only what this thread captured.
        if let Err(e) = unsafe { ReleaseCapture() } {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Warn,
                "popover",
                &format!("ReleaseCapture failed: {e}"),
            );
        }
    }
    LRESULT(0)
}

/// What a fade moves, lent by the dialog for one frame at a time.
pub struct DialogLayers<'a> {
    pub surface: Option<&'a mut GfxSurface>,
    /// False with Reduced Motion: a short fade without the zoom.
    pub animate: bool,
}

/// The one way a dialog appears and leaves: it fades and scales as one
/// opaque sheet. A closed dialog ends up hidden.
///
/// `lend` hands the dialog's layers to the given function and lets go of them again: messages
/// are pumped between frames, because the compositor only commits then.
pub fn fade_dialog<F>(hwnd: HWND, opening: bool, mut lend: F)
where
    F: FnMut(&mut dyn FnMut(DialogLayers<'_>)),
{
    let mut animate = false;
    lend(&mut |layers| animate = layers.animate);
    let (ms, from) = if opening {
        (DIALOG_IN_MS, DIALOG_IN_SCALE)
    } else {
        (DIALOG_OUT_MS, DIALOG_OUT_SCALE)
    };
    let (ms, from) = if animate {
        (ms / crate::motion::global_motion().intensity, from)
    } else {
        (crate::motion::REDUCED_MOTION_FADE_MS, 1.0)
    };
    let mut apply = |presence: f32| {
        lend(&mut |layers| {
            let scale = from + (1.0 - from) * presence;
            if let Some(surface) = layers.surface {
                let cx = surface.width_px() as f32 * 0.5;
                let cy = surface.height_px() as f32 * 0.5;
                if let Err(e) = surface
                    .set_visual_transform_and_opacity(scale, scale, cx, cy, 0.0, 0.0, presence)
                {
                    glass_core::logging::log_msg(
                        glass_core::LogLevel::Warn,
                        "dialog",
                        &format!("fade failed: {e}"),
                    );
                }
            }
        });
    };
    let next_frame = || {
        // SAFETY: called on the UI thread that owns the dialog and its message queue.
        let quit = unsafe { pump_messages_coalescing_mouse(MAX_PUMP_PER_FRAME, || false) };
        if is_bg_shell_animating() {
            step_bg_shell_frame();
        }
        crate::wait_for_vblank_or_fallback();
        quit
    };
    if opening {
        apply(0.0);
        next_frame();
        cloak_dialog(hwnd, false);
    }
    {
        let start = Instant::now();
        loop {
            let t = (start.elapsed().as_secs_f32() * 1000.0 / ms).min(1.0);
            // Fast then settling on the way in, soft at both ends on the way out.
            let presence = if opening {
                1.0 - (1.0 - t).powi(3)
            } else {
                1.0 - t * t * (3.0 - 2.0 * t)
            };
            apply(presence);
            if next_frame() || t >= 1.0 {
                break;
            }
        }
    }
    if !opening {
        // SAFETY: Read-only query; without an owner there is nothing to unblock.
        if let Ok(below) = unsafe { GetWindow(hwnd, GW_OWNER) } {
            unblock_window_below(hwnd, below);
        }
        crate::hide_before_teardown(hwnd);
    }
}

pub fn run_modal_frame_loop<FStatus, FStep>(mut status: FStatus, mut step_popup: FStep)
where
    FStatus: FnMut() -> (bool, bool),
    FStep: FnMut() -> bool,
{
    let mut last_frame_at: Option<Instant> = None;
    unsafe {
        loop {
            let (is_closed, popup_anim) = status();
            if is_closed {
                break;
            }
            let bg_anim = is_bg_shell_animating();
            if popup_anim || bg_anim {
                let quit_received =
                    pump_messages_coalescing_mouse(MAX_PUMP_PER_FRAME, || status().0);
                if quit_received {
                    break;
                }
                let (closed_before, _) = status();
                if closed_before {
                    break;
                }
                let frame_start = Instant::now();
                if popup_anim {
                    step_popup();
                }
                // The popup's own animation must not freeze the Dock, Top Bar or toasts behind it:
                // step both, then wait for a single vblank.
                let bg_still = if is_bg_shell_animating() {
                    step_bg_shell_frame()
                } else {
                    false
                };
                if crate::perf_trace::perf_trace_enabled() {
                    let work_us = frame_start.elapsed().as_micros() as u64;
                    let interval_us = last_frame_at
                        .map(|t| frame_start.duration_since(t).as_micros() as u64)
                        .unwrap_or(0);
                    last_frame_at = Some(frame_start);
                    crate::perf_trace::perf_trace_record_frame(
                        "modal_overlay",
                        work_us,
                        interval_us,
                    );
                }
                // Always after a popup step, whatever it says about the next one: two frames within
                // one refresh put a half painted one on the screen.
                if popup_anim || bg_still {
                    crate::wait_for_vblank_or_fallback();
                }
            } else {
                last_frame_at = None;
                let _ = WaitMessage();
                let quit_received =
                    pump_messages_coalescing_mouse(MAX_PUMP_PER_FRAME, || status().0);
                if quit_received {
                    break;
                }
            }
        }
    }
}

const MAX_PUMP_PER_FRAME: u32 = 128;

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Returns `true` if a transient popup was closed by an outside click within the last `within_ms`.
pub fn was_recently_dismissed_outside(within_ms: u64) -> bool {
    let ts = LAST_OUTSIDE_DISMISS_MS.load(Ordering::SeqCst);
    if ts == 0 {
        return false;
    }
    now_epoch_ms().saturating_sub(ts) <= within_ms
}

unsafe extern "system" fn outside_click_mouse_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if code >= 0 {
            let msg = wparam.0 as u32;
            if msg == WM_LBUTTONDOWN || msg == WM_RBUTTONDOWN || msg == WM_MBUTTONDOWN {
                let raw = TRANSIENT_HOOK_HWND.load(Ordering::SeqCst);
                let extra_raw = TRANSIENT_HOOK_EXTRA_HWND.load(Ordering::SeqCst);
                if raw != 0 && lparam.0 != 0 {
                    let hwnd = HWND(raw as *mut _);
                    let extra_hwnd = if extra_raw != 0 {
                        HWND(extra_raw as *mut _)
                    } else {
                        HWND::default()
                    };
                    let cap = thread_capture_for_window(hwnd);
                    let extra_cap = if extra_hwnd.0.is_null() {
                        HWND::default()
                    } else {
                        thread_capture_for_window(extra_hwnd)
                    };
                    let capture_held = cap == hwnd
                        || (!extra_hwnd.0.is_null()
                            && (cap == extra_hwnd || extra_cap == extra_hwnd));
                    if IsWindow(hwnd).as_bool() && !capture_held {
                        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
                        let mut rect = RECT::default();
                        let mut inside = false;
                        if GetWindowRect(hwnd, &mut rect).is_ok() {
                            inside = info.pt.x >= rect.left
                                && info.pt.x <= rect.right
                                && info.pt.y >= rect.top
                                && info.pt.y <= rect.bottom;
                        }
                        if !inside && !extra_hwnd.0.is_null() && IsWindow(extra_hwnd).as_bool() {
                            let mut erect = RECT::default();
                            if GetWindowRect(extra_hwnd, &mut erect).is_ok() {
                                inside = info.pt.x >= erect.left
                                    && info.pt.x <= erect.right
                                    && info.pt.y >= erect.top
                                    && info.pt.y <= erect.bottom;
                            }
                        }
                        if !inside {
                            let dock_raw = START_MENU_KEEP_DOCK_HWND.load(Ordering::SeqCst);
                            if dock_raw != 0 {
                                let dock = HWND(dock_raw as *mut _);
                                if IsWindow(dock).as_bool() {
                                    let mut drect = RECT::default();
                                    if GetWindowRect(dock, &mut drect).is_ok() {
                                        inside = info.pt.x >= drect.left
                                            && info.pt.x <= drect.right
                                            && info.pt.y >= drect.top
                                            && info.pt.y <= drect.bottom;
                                    }
                                }
                            }
                        }
                        if !inside {
                            LAST_OUTSIDE_DISMISS_MS.store(now_epoch_ms(), Ordering::SeqCst);
                            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                    }
                }
            }
        }
        CallNextHookEx(HHOOK::default(), code, wparam, lparam)
    }))
    .unwrap_or_else(|_| CallNextHookEx(HHOOK::default(), code, wparam, lparam))
}

fn thread_capture_for_window(hwnd: HWND) -> HWND {
    // SAFETY: `hwnd` is only queried for its owning thread; `GetGUIThreadInfo`
    // reads that thread's capture atomically without touching its message queue.
    let tid = unsafe { GetWindowThreadProcessId(hwnd, None) };
    if tid == 0 {
        return HWND::default();
    }
    let mut info = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a valid zeroed GUITHREADINFO with `cbSize` set.
    if unsafe { GetGUIThreadInfo(tid, &mut info) }.is_ok() {
        info.hwndCapture
    } else {
        HWND::default()
    }
}

/// How long the UI thread waits for the hook thread to start.
const MOUSE_HOOK_READY_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

/// A low-level hook on a thread of its own, so a busy UI thread never delays input.
pub struct HookThread {
    tid: u32,
    join: std::thread::JoinHandle<()>,
}

impl HookThread {
    /// Runs `install` on its own thread and pumps messages there until `stop`, then runs `remove`.
    /// `None` when the hook was not installed or the thread did not answer within `timeout`.
    pub fn spawn(
        name: &'static str,
        timeout: std::time::Duration,
        install: impl FnOnce() -> windows::core::Result<HHOOK> + Send + 'static,
        remove: impl FnOnce(HHOOK) + Send + 'static,
    ) -> Option<Self> {
        // No buffer: `send` succeeds only if the UI thread really took the answer. A thread that
        // comes too late gets an error and removes its hook, so nobody has to wait for it.
        let (tx, rx) = std::sync::mpsc::sync_channel::<Option<u32>>(0);
        let join = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let mut msg = MSG::default();
                // SAFETY: `msg` is a valid buffer. The call creates the message queue of this
                // thread, so a `WM_QUIT` posted right after the answer cannot be lost.
                unsafe {
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                }
                let hook = match install() {
                    Ok(hook) => hook,
                    Err(e) => {
                        log_msg(
                            LogLevel::Warn,
                            "popover",
                            &format!("{name}: install failed: {e}"),
                        );
                        // Nobody listens any more after a timeout, which was logged there.
                        let _ = tx.send(None);
                        return;
                    }
                };
                // SAFETY: `GetCurrentThreadId` has no preconditions.
                if tx.send(Some(unsafe { GetCurrentThreadId() })).is_ok() {
                    // SAFETY: `msg` is a valid buffer owned by this thread; the loop ends on
                    // `WM_QUIT` (0) and on an error (-1).
                    unsafe {
                        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                }
                remove(hook);
            })
            .map_err(|e| {
                log_msg(
                    LogLevel::Warn,
                    "popover",
                    &format!("{name}: thread spawn failed: {e}"),
                );
            })
            .ok()?;
        match rx.recv_timeout(timeout) {
            Ok(tid) => tid.map(|tid| Self { tid, join }),
            Err(e) => {
                log_msg(
                    LogLevel::Warn,
                    "popover",
                    &format!("{name}: not ready: {e}"),
                );
                None
            }
        }
    }

    pub fn stop(self) {
        // SAFETY: `join` is still held, so the thread id has not been reused; the thread created
        // its message queue before it reported the id.
        if let Err(e) = unsafe { PostThreadMessageW(self.tid, WM_QUIT, WPARAM(0), LPARAM(0)) } {
            // Without the message the thread may never end: leave it rather than hang the UI.
            log_msg(
                LogLevel::Warn,
                "popover",
                &format!("WM_QUIT to a hook thread failed: {e}"),
            );
            return;
        }
        if self.join.join().is_err() {
            log_msg(LogLevel::Error, "popover", "A hook thread panicked");
        }
    }
}

struct MouseHookState {
    refs: usize,
    thread: Option<HookThread>,
}

static MOUSE_HOOK: Mutex<MouseHookState> = Mutex::new(MouseHookState {
    refs: 0,
    thread: None,
});

/// Dedicated-thread WH_MOUSE_LL owner. Keeping the hook off the UI thread means
/// cursor input stays responsive while modal animations block on vblank waits.
struct TransientMouseHook;

impl TransientMouseHook {
    fn install() -> Option<Self> {
        let mut state = MOUSE_HOOK.lock().unwrap_or_else(|e| e.into_inner());
        if state.refs == 0 {
            state.thread = Some(HookThread::spawn(
                "glass-mouse-hook",
                MOUSE_HOOK_READY_TIMEOUT,
                // SAFETY: the callback uses only atomics and thread-safe Win32 calls, and the
                // thread that installs it pumps messages right after.
                || unsafe {
                    SetWindowsHookExW(WH_MOUSE_LL, Some(outside_click_mouse_proc), None, 0)
                },
                |hook| {
                    // SAFETY: `hook` was installed by this thread and is removed once.
                    if let Err(e) = unsafe { UnhookWindowsHookEx(hook) } {
                        log_msg(
                            LogLevel::Warn,
                            "popover",
                            &format!("WH_MOUSE_LL hook was not removed: {e}"),
                        );
                    }
                },
            )?);
        }
        state.refs += 1;
        Some(Self)
    }
}

impl Drop for TransientMouseHook {
    fn drop(&mut self) {
        let last = {
            let mut state = MOUSE_HOOK.lock().unwrap_or_else(|e| e.into_inner());
            state.refs = state.refs.saturating_sub(1);
            if state.refs == 0 {
                state.thread.take()
            } else {
                None
            }
        };
        // The lock is released first: `stop` waits for the thread.
        if let Some(thread) = last {
            thread.stop();
        }
    }
}

/// Reliably brings a popup/modal window (Launchpad, Spotlight, Settings, Flyouts) to foreground
/// even when triggered from a `WS_EX_NOACTIVATE` dock or topbar window.
pub fn force_foreground_window(hwnd: HWND) {
    if hwnd.0.is_null() {
        return;
    }
    unsafe {
        let fg = GetForegroundWindow();
        if fg == hwnd {
            let _ = SetFocus(hwnd);
            return;
        }
        // Sharing the input queue of a hung app would hang this thread with it.
        if IsHungAppWindow(fg).as_bool() {
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
            return;
        }
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let attached =
            fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
}

/// `true` while the key is physically down. Unlike `GetKeyState`, this is also right for keys
/// forwarded to a popup that does not own the keyboard focus.
pub fn is_key_down(vk: u16) -> bool {
    // SAFETY: reads global key state, no pointers involved.
    unsafe { GetAsyncKeyState(i32::from(vk)) as u16 & 0x8000 != 0 }
}

/// `true` if the popup is open without taking the foreground from the active app.
pub fn is_quiet_popup(hwnd: HWND) -> bool {
    !hwnd.0.is_null() && QUIET_POPUP_HWND.load(Ordering::SeqCst) == hwnd.0 as isize
}

/// Keeps the active app active while one of our menus is open, the way system menus do.
///
/// A menu that takes the foreground makes the app behind it redraw as inactive, and moving from
/// one menu to the next blinks. The popup is shown without activation instead, and the keys it
/// needs are forwarded to it until this guard is dropped.
pub struct QuietPopup {
    keys: Option<HookThread>,
    foreground: HWINEVENTHOOK,
    prev_popup: isize,
    prev_owner: isize,
}

impl QuietPopup {
    /// `None` when the popup has to take the foreground: one of our own windows is active, or an
    /// elevated app is, because low-level hooks get no input from it.
    fn open(popup: HWND) -> Option<Self> {
        // SAFETY: the owner handle is checked for null, the process handle is closed right away,
        // and both hooks are removed in `Drop`.
        unsafe {
            let owner = GetForegroundWindow();
            if owner.0.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(owner, Some(&mut pid));
            if pid == 0 || pid == std::process::id() {
                return None;
            }
            let process = OpenProcess(PROCESS_QUERY_INFORMATION, false, pid).ok()?;
            let _ = CloseHandle(process);
            // A failure is logged by the thread; the menu takes focus then.
            let keys = HookThread::spawn(
                "glass-menu-keys",
                MOUSE_HOOK_READY_TIMEOUT,
                // SAFETY: the callback uses only atomics and thread-safe Win32 calls, and the
                // thread that installs it pumps messages right after.
                || SetWindowsHookExW(WH_KEYBOARD_LL, Some(quiet_popup_key_proc), None, 0),
                |hook| {
                    // SAFETY: `hook` was installed by this thread and is removed once.
                    if let Err(e) = UnhookWindowsHookEx(hook) {
                        log_msg(
                            LogLevel::Warn,
                            "popover",
                            &format!("Keyboard hook was not removed: {e}"),
                        );
                    }
                },
            )?;
            let foreground = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(quiet_popup_foreground_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            );
            if foreground.0.is_null() {
                log_msg(
                    LogLevel::Warn,
                    "popover",
                    "Foreground hook failed: the menu stays open when another app comes to the front",
                );
            }
            Some(Self {
                keys: Some(keys),
                foreground,
                prev_popup: QUIET_POPUP_HWND.swap(popup.0 as isize, Ordering::SeqCst),
                prev_owner: QUIET_OWNER_HWND.swap(owner.0 as isize, Ordering::SeqCst),
            })
        }
    }
}

impl Drop for QuietPopup {
    fn drop(&mut self) {
        QUIET_POPUP_HWND.store(self.prev_popup, Ordering::SeqCst);
        QUIET_OWNER_HWND.store(self.prev_owner, Ordering::SeqCst);
        if let Some(keys) = self.keys.take() {
            keys.stop();
        }
        // SAFETY: the event hook was installed by this guard on this thread.
        unsafe {
            if !self.foreground.0.is_null() {
                let _ = UnhookWinEvent(self.foreground);
            }
        }
    }
}

/// Shows a menu or panel. The active app stays active if it can; hold the guard until it closes.
pub fn present_popup(hwnd: HWND) -> Option<QuietPopup> {
    let quiet = QuietPopup::open(hwnd);
    // SAFETY: `hwnd` is a live window of this thread.
    unsafe {
        if quiet.is_some() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
            force_foreground_window(hwnd);
        }
    }
    quiet
}

/// Posted to a popup by [`request_text_focus`]. Handle it with [`take_text_focus`].
pub const WM_APP_POPUP_TEXT_FOCUS: u32 = WM_APP + 781;

/// A quiet popup is about to accept text. Input methods, layouts and shortcuts need real keyboard
/// focus, so the popup takes it now. The switch runs later, when the caller holds no state.
pub fn request_text_focus(popup: HWND) {
    if !is_quiet_popup(popup) {
        return;
    }
    // SAFETY: posts to a window of this process.
    if let Err(e) = unsafe { PostMessageW(popup, WM_APP_POPUP_TEXT_FOCUS, WPARAM(0), LPARAM(0)) } {
        log_msg(LogLevel::Warn, "popover", &format!("No text focus: {e}"));
    }
}

/// Answer to [`WM_APP_POPUP_TEXT_FOCUS`]. Call it without holding the popup's state.
pub fn take_text_focus(popup: HWND) {
    force_foreground_window(popup);
}

/// `true` while keys reach the popup through the hook: `WM_CHAR` then has the wrong layout and no
/// Shift, and [`quiet_popup_char`] has to be used instead.
pub fn popup_keys_are_forwarded(popup: HWND) -> bool {
    // SAFETY: reads the foreground window handle.
    is_quiet_popup(popup) && unsafe { GetForegroundWindow() } != popup
}

/// The character of a forwarded key in the layout of the active app. `None` for keys without one.
pub fn quiet_popup_char(popup: HWND, vk: u16) -> Option<char> {
    if !popup_keys_are_forwarded(popup) {
        return None;
    }
    let mut keys = [0u8; 256];
    if is_key_down(VK_SHIFT.0) {
        keys[usize::from(VK_SHIFT.0)] = 0x80;
    }
    let mut out = [0u16; 4];
    // SAFETY: plain queries; the buffers are owned here. Flag 4 keeps the dead keys of the app.
    let n = unsafe {
        keys[usize::from(VK_CAPITAL.0)] = (GetKeyState(i32::from(VK_CAPITAL.0)) & 1) as u8;
        let owner = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let layout = GetKeyboardLayout(owner);
        let scan = MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC, layout);
        ToUnicodeEx(u32::from(vk), scan, &keys, &mut out, 4, layout)
    };
    let typed = usize::try_from(n).ok()?.min(out.len());
    char::decode_utf16(out[..typed].iter().copied())
        .next()?
        .ok()
        .filter(|c| !c.is_control())
}

/// Keys an open menu leaves alone: modifiers, locks, Print Screen, media and volume keys.
fn is_menu_passthrough_key(vk: u16) -> bool {
    matches!(vk, 0x10..=0x12 | 0x14 | 0x2C | 0x5B | 0x5C | 0x90 | 0x91 | 0xA0..=0xB7)
}

unsafe extern "system" fn quiet_popup_key_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        let raw = QUIET_POPUP_HWND.load(Ordering::SeqCst);
        if code >= 0 && wparam.0 as u32 == WM_KEYDOWN && lparam.0 != 0 && raw != 0 {
            let popup = HWND(raw as *mut _);
            let vk = (*(lparam.0 as *const KBDLLHOOKSTRUCT)).vkCode as u16;
            let chord = [VK_CONTROL.0, VK_MENU.0, VK_LWIN.0, VK_RWIN.0]
                .into_iter()
                .any(is_key_down);
            if !chord
                && !is_menu_passthrough_key(vk)
                && GetForegroundWindow() != popup
                && PostMessageW(popup, WM_KEYDOWN, WPARAM(usize::from(vk)), LPARAM(1)).is_ok()
            {
                return LRESULT(1);
            }
        }
        CallNextHookEx(HHOOK::default(), code, wparam, lparam)
    }))
    .unwrap_or_else(|_| CallNextHookEx(HHOOK::default(), code, wparam, lparam))
}

/// Another app came to the front: the menu belongs to the old one, so it closes.
unsafe extern "system" fn quiet_popup_foreground_proc(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if QUIET_POPUP_HWND.load(Ordering::SeqCst) != 0
            && hwnd.0 as isize != QUIET_OWNER_HWND.load(Ordering::SeqCst)
        {
            arm_foreground_check();
        }
    }));
}

/// Windows can hand the foreground to a window without a name for a few milliseconds, for example
/// while it changes the wallpaper. Only an app that is still in front after this is a real switch.
const FOREGROUND_SETTLE_MS: u32 = 60;

/// Timer of the running check, 0 when there is none.
static FOREGROUND_CHECK: AtomicUsize = AtomicUsize::new(0);

fn arm_foreground_check() {
    // SAFETY: a timer of this thread, which also runs the message loop of the popup.
    let id = unsafe {
        SetTimer(
            None,
            FOREGROUND_CHECK.load(Ordering::SeqCst),
            FOREGROUND_SETTLE_MS,
            Some(quiet_popup_foreground_settled),
        )
    };
    if id == 0 {
        log_msg(
            LogLevel::Warn,
            "popover",
            "No timer, a menu may stay open after a switch to another app",
        );
    }
    FOREGROUND_CHECK.store(id, Ordering::SeqCst);
}

/// Whether the foreground belongs to somebody else than the app the popup was opened over.
fn is_real_switch(foreground: isize, owner: isize, foreground_is_ours: bool) -> bool {
    foreground != 0 && foreground != owner && !foreground_is_ours
}

unsafe extern "system" fn quiet_popup_foreground_settled(_: HWND, _: u32, id: usize, _: u32) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        FOREGROUND_CHECK.store(0, Ordering::SeqCst);
        if let Err(e) = KillTimer(None, id) {
            log_msg(LogLevel::Warn, "popover", &format!("KillTimer: {e}"));
        }
        let popup = QUIET_POPUP_HWND.load(Ordering::SeqCst);
        let foreground = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(foreground, Some(&mut pid));
        let owner = QUIET_OWNER_HWND.load(Ordering::SeqCst);
        if popup != 0 && is_real_switch(foreground.0 as isize, owner, pid == std::process::id()) {
            // The popup may be gone already: then there is nothing left to close.
            let _ = PostMessageW(HWND(popup as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }));
}

static SHELL_CLOSE: OnceLock<fn() -> bool> = OnceLock::new();

/// The app sets how the whole shell quits when Windows asks one of its windows to close.
pub fn register_shell_close(ask: fn() -> bool) {
    if SHELL_CLOSE.set(ask).is_err() {
        log_msg(LogLevel::Debug, "shell", "close is already set");
    }
}

/// `taskkill` without `/F` closes the visible windows one by one. A bar that let itself be closed
/// would leave a shell without a bar. Returns `true` when the message is handled.
pub fn quits_on_close(msg: u32) -> bool {
    msg == WM_CLOSE && SHELL_CLOSE.get().is_some_and(|ask| ask())
}

/// RAII guard tracking the currently open transient popup/modal window so clicking a
/// `WS_EX_NOACTIVATE` bar (`TopBar` / `Dock`) OR clicking anywhere outside on the desktop/other apps
/// cleanly closes the popup without requiring foreground focus.
pub struct ActiveModalGuard {
    prev: isize,
    prev_stays: bool,
    prev_hook_hwnd: isize,
    mouse_hook: Option<TransientMouseHook>,
    popup_hwnd: HWND,
    prev_ext_fg: HWND,
    persistent: bool,
    /// This window and the persistent one below, disabled until this one closes.
    blocks_below: Option<(HWND, HWND)>,
}

impl ActiveModalGuard {
    /// Registers a persistent modal window (e.g. Settings) that should NOT auto-close on outside clicks.
    /// Over another persistent window it becomes its child modal. Drop the guard before
    /// `DestroyWindow`, or Windows gives the focus to another app instead of the window below.
    pub fn register(hwnd: HWND) -> Self {
        // Not `..Self::register_overlay(hwnd)`: dropping that temporary would pop the stack again.
        let mut guard = Self::register_overlay(hwnd);
        guard.keep_open_on_system_switch();
        ACTIVE_MODAL_STAYS.store(true, Ordering::SeqCst);
        if guard.prev_stays {
            let below = HWND(guard.prev as *mut _);
            block_window_below(hwnd, below);
            guard.blocks_below = Some((hwnd, below));
        }
        guard
    }

    /// Marks a popup holding unsaved input: system switchers must leave it open, because
    /// `WM_CLOSE` would discard what the user typed.
    pub fn keep_open_on_system_switch(&mut self) {
        if !self.persistent {
            self.persistent = true;
            PERSISTENT_MODALS.fetch_add(1, Ordering::SeqCst);
        }
    }

    /// Registers a temporary full-screen overlay (Launchpad, color picker, screen ruler): no
    /// outside-click dismissal, but system switchers such as `Alt+Tab` may close it.
    pub fn register_overlay(hwnd: HWND) -> Self {
        let prev = ACTIVE_MODAL_HWND.swap(hwnd.0 as isize, Ordering::SeqCst);
        Self {
            prev,
            prev_stays: ACTIVE_MODAL_STAYS.swap(false, Ordering::SeqCst),
            prev_hook_hwnd: 0,
            mouse_hook: None,
            popup_hwnd: HWND::default(),
            prev_ext_fg: HWND::default(),
            persistent: false,
            blocks_below: None,
        }
    }

    /// Registers a transient flyout/popover/ControlCenter that closes immediately when clicking
    /// ANYWHERE outside its window bounds (desktop, other apps, taskbar, etc.).
    pub fn register_transient(hwnd: HWND) -> Self {
        let raw = hwnd.0 as isize;
        let prev = ACTIVE_MODAL_HWND.swap(raw, Ordering::SeqCst);
        let prev_hook_hwnd = TRANSIENT_HOOK_HWND.swap(raw, Ordering::SeqCst);
        let prev_ext_fg = unsafe {
            let fg = GetForegroundWindow();
            if !fg.0.is_null() {
                let mut pid: u32 = 0;
                GetWindowThreadProcessId(fg, Some(&mut pid));
                if pid != 0 && pid != std::process::id() {
                    fg
                } else {
                    HWND::default()
                }
            } else {
                HWND::default()
            }
        };
        let mouse_hook = TransientMouseHook::install();
        Self {
            prev,
            prev_stays: ACTIVE_MODAL_STAYS.swap(false, Ordering::SeqCst),
            prev_hook_hwnd,
            mouse_hook,
            popup_hwnd: hwnd,
            prev_ext_fg,
            persistent: false,
            blocks_below: None,
        }
    }

    /// Prevents `Drop` from restoring the previous foreground window (used when the popup itself
    /// is about to activate a different window or minimize all windows for Show Desktop).
    pub fn suppress_restore_foreground(&mut self) {
        self.prev_ext_fg = HWND::default();
    }

    /// Suppresses foreground restoration when the previous external foreground window covers its
    /// entire monitor (e.g. a borderless/fullscreen game like CS2) so selecting a menu command
    /// such as `Force Quit` never bounces focus back into the game before the confirmation dialog.
    pub fn suppress_restore_if_fullscreen(&mut self) {
        if self.prev_ext_fg.0.is_null() {
            return;
        }
        // SAFETY: Read-only Win32 geometry & class queries on a validated HWND.
        unsafe {
            let hwnd = self.prev_ext_fg;
            if !IsWindow(hwnd).as_bool() {
                self.prev_ext_fg = HWND::default();
                return;
            }
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_err() {
                return;
            }
            let mon = monitor_from_window(hwnd).rect;
            let covers_monitor = rect.left <= mon.left + 2
                && rect.top <= mon.top + 2
                && rect.right >= mon.right - 2
                && rect.bottom >= mon.bottom - 2;
            if covers_monitor {
                let mut cls_buf = [0u16; 64];
                let n = windows::Win32::UI::WindowsAndMessaging::GetClassNameW(hwnd, &mut cls_buf);
                let cls = if n > 0 {
                    String::from_utf16_lossy(&cls_buf[..n as usize])
                } else {
                    String::new()
                };
                if cls != "Progman" && cls != "WorkerW" {
                    self.prev_ext_fg = HWND::default();
                }
            }
        }
    }
}

/// Keeps `hwnd` above `below` and `below` deaf to input: both are topmost, so a click on `below`
/// would cover `hwnd`, whose loop still runs, and then neither could be closed.
fn block_window_below(hwnd: HWND, below: HWND) {
    // SAFETY: both are windows of this thread; a stale handle makes the calls fail, nothing more.
    let owned = unsafe {
        SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, below.0 as isize);
        let _was_disabled = EnableWindow(below, false);
        GetWindow(hwnd, GW_OWNER).is_ok_and(|owner| owner == below)
    };
    if !owned {
        log_msg(
            glass_core::config::LogLevel::Warn,
            "popover",
            "A dialog has no owner: the window below may cover it",
        );
    }
}

/// Undoes `block_window_below`. Must come before `hwnd` is hidden: Windows gives the focus of a
/// hidden dialog to another app while the window below is disabled.
fn unblock_window_below(hwnd: HWND, below: HWND) {
    // SAFETY: both are windows of this thread; a stale handle makes the calls fail, nothing more.
    let focused = unsafe {
        let was_disabled = EnableWindow(below, true).as_bool();
        // Not when the user has already switched to another app.
        !was_disabled || GetForegroundWindow() != hwnd || SetForegroundWindow(below).as_bool()
    };
    if !focused {
        log_msg(
            glass_core::config::LogLevel::Warn,
            "popover",
            "The window below a closed dialog did not get the focus",
        );
    }
}

impl Drop for ActiveModalGuard {
    fn drop(&mut self) {
        drop(self.mouse_hook.take());
        if !self.popup_hwnd.0.is_null() {
            TRANSIENT_HOOK_HWND.store(self.prev_hook_hwnd, Ordering::SeqCst);
            TRANSIENT_HOOK_EXTRA_HWND.store(0, Ordering::SeqCst);
        }
        ACTIVE_MODAL_HWND.store(self.prev, Ordering::SeqCst);
        ACTIVE_MODAL_STAYS.store(self.prev_stays, Ordering::SeqCst);
        // After the stack: the window below reads it when it is activated.
        if let Some((hwnd, below)) = self.blocks_below {
            unblock_window_below(hwnd, below);
        }
        if self.persistent {
            PERSISTENT_MODALS.fetch_sub(1, Ordering::SeqCst);
        }
        if self.prev != 0
            && POST_MODAL_CASCADE.with(|c| c.get())
            && (!persistent_modal_open() || FORCE_DISMISS_MODALS.with(|c| c.get()))
        {
            let _ = dismiss_active_modal();
        }
        if self.prev == 0 {
            POST_MODAL_CASCADE.with(|c| c.set(false));
            FORCE_DISMISS_MODALS.with(|c| c.set(false));
            if let Some((h_raw, msg, wp, lp)) = POST_MODAL_WAKE.with(|c| c.take()) {
                if h_raw != 0 {
                    // SAFETY: Only posts asynchronously to a currently valid HWND on the same
                    // thread after the outermost `ActiveModalGuard` has cleared `ACTIVE_MODAL_HWND`.
                    unsafe {
                        let target = HWND(h_raw as *mut _);
                        if IsWindow(target).as_bool() {
                            let _ = PostMessageW(target, msg, WPARAM(wp), LPARAM(lp));
                        }
                    }
                }
            }
        }
        if !self.prev_ext_fg.0.is_null() {
            unsafe {
                if GetForegroundWindow() == self.popup_hwnd
                    && IsWindow(self.prev_ext_fg).as_bool()
                    && IsWindowVisible(self.prev_ext_fg).as_bool()
                    && !IsIconic(self.prev_ext_fg).as_bool()
                {
                    let _ = SetForegroundWindow(self.prev_ext_fg);
                }
            }
        }
    }
}

/// Returns the HWND of any currently open transient popup/modal, or `0` if none is open.
pub fn active_modal_hwnd() -> isize {
    ACTIVE_MODAL_HWND.load(Ordering::SeqCst)
}

/// Closes any currently open transient popup/flyout (`WM_CLOSE`) and returns `true` if one was active.
pub fn dismiss_active_modal() -> bool {
    let raw = ACTIVE_MODAL_HWND.load(Ordering::SeqCst);
    if raw == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(raw as *mut _);
        if IsWindow(hwnd).as_bool() {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            return true;
        }
    }
    false
}

/// If an active modal/popover is open, dismisses it once and stores `(hwnd, msg, wparam, lparam)`
/// to be posted once via `PostMessageW` after the outermost `ActiveModalGuard` drops.
/// Returns `true` if deferred, or `false` if no modal is currently active.
pub fn defer_until_modal_closed(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
    if ACTIVE_MODAL_HWND.load(Ordering::SeqCst) == 0 {
        return false;
    }
    POST_MODAL_WAKE.with(|c| {
        c.set(Some((hwnd.0 as isize, msg, wparam.0, lparam.0)));
    });
    let _ = dismiss_active_modal();
    true
}

/// Closes the whole modal stack, persistent windows included: the active modal is dismissed
/// now and each guard below it dismisses the one under it. Used when the shell must leave at
/// once (Xbox mode). Returns `true` when a modal was active.
pub fn dismiss_all_modals() -> bool {
    if ACTIVE_MODAL_HWND.load(Ordering::SeqCst) == 0 {
        return false;
    }
    FORCE_DISMISS_MODALS.with(|c| c.set(true));
    POST_MODAL_CASCADE.with(|c| c.set(true));
    let _ = dismiss_active_modal();
    true
}

/// Drops what [`defer_until_modal_closed`] keeps: the window it waited for stays open after all.
pub fn forget_deferred_message() {
    POST_MODAL_WAKE.with(|c| c.set(None));
    POST_MODAL_CASCADE.with(|c| c.set(false));
    FORCE_DISMISS_MODALS.with(|c| c.set(false));
}

/// `true` when the top window of the modal stack is a persistent one (Settings, a dialog): a click
/// that does not need it gone, such as switching apps in the Dock, leaves it open.
pub fn top_modal_stays_open() -> bool {
    ACTIVE_MODAL_STAYS.load(Ordering::SeqCst)
}

/// `true` while a persistent utility window (Settings, About, ...) is anywhere on the modal stack.
pub fn persistent_modal_open() -> bool {
    PERSISTENT_MODALS.load(Ordering::SeqCst) > 0
}

/// Like [`defer_until_modal_closed`], but unwinds the *whole* stack of temporary popups and
/// overlays so the message runs right away instead of waiting behind a parent popup.
/// Returns `false` (and closes nothing) when no modal is open or a persistent window is.
pub fn defer_until_popups_dismissed(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
    if persistent_modal_open() || !defer_until_modal_closed(hwnd, msg, wparam, lparam) {
        return false;
    }
    POST_MODAL_CASCADE.with(|c| c.set(true));
    true
}

#[derive(Debug, Clone)]
pub enum PopoverEntry {
    Item {
        id: usize,
        label: String,
        danger: bool,
    },
    /// Rich System Menu action supporting optional right-aligned monospace shortcut and checkmark.
    Action {
        id: usize,
        label: String,
        shortcut: Option<String>,
        checked: bool,
        danger: bool,
    },
    /// Hover/keyboard cascading submenu (`▸`) rendered as a sibling Liquid Glass System Menu.
    Submenu {
        label: String,
        items: Vec<PopoverEntry>,
    },
    Separator,
}

impl PopoverEntry {
    pub fn action(
        id: usize,
        label: impl Into<String>,
        shortcut: Option<&str>,
        checked: bool,
        danger: bool,
    ) -> Self {
        Self::Action {
            id,
            label: label.into(),
            shortcut: shortcut.map(|s| s.to_string()),
            checked,
            danger,
        }
    }

    pub fn submenu(label: impl Into<String>, items: Vec<PopoverEntry>) -> Self {
        Self::Submenu {
            label: label.into(),
            items,
        }
    }

    /// Moves a shortcut written in the label (`"Copy  (Ctrl+C)"`) into the key hint column.
    /// The two spaces are the marker, so names like `"Microphone (USB)"` stay whole.
    fn with_key_hint(self) -> Self {
        match self {
            Self::Item { id, label, danger } => {
                let hint = label
                    .strip_suffix(')')
                    .and_then(|l| l.split_once("  ("))
                    .map(|(name, keys)| (name.trim_end().to_string(), keys.to_string()));
                match hint {
                    Some((label, keys)) if !label.is_empty() && !keys.is_empty() => Self::Action {
                        id,
                        label,
                        shortcut: Some(keys),
                        checked: false,
                        danger,
                    },
                    _ => Self::Item { id, label, danger },
                }
            }
            Self::Submenu { label, items } => Self::Submenu {
                label,
                items: items.into_iter().map(Self::with_key_hint).collect(),
            },
            other => other,
        }
    }

    pub fn id(&self) -> Option<usize> {
        match self {
            Self::Item { id, .. } | Self::Action { id, .. } => Some(*id),
            Self::Submenu { .. } | Self::Separator => None,
        }
    }

    pub fn label(&self) -> Option<&str> {
        match self {
            Self::Item { label, .. } | Self::Action { label, .. } | Self::Submenu { label, .. } => {
                Some(label.as_str())
            }
            Self::Separator => None,
        }
    }

    pub fn shortcut(&self) -> Option<&str> {
        match self {
            Self::Action { shortcut, .. } => shortcut.as_deref(),
            _ => None,
        }
    }

    pub fn is_checked(&self) -> bool {
        matches!(self, Self::Action { checked: true, .. })
    }

    pub fn is_danger(&self) -> bool {
        matches!(
            self,
            Self::Item { danger: true, .. } | Self::Action { danger: true, .. }
        )
    }

    pub fn is_submenu(&self) -> bool {
        matches!(self, Self::Submenu { .. })
    }

    pub fn is_selectable(&self) -> bool {
        !matches!(self, Self::Separator)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopoverAnchor {
    /// Opens upward above `(anchor_x, anchor_y)` (for Bottom Dock).
    AboveDock,
    /// Opens downward below `(anchor_x, anchor_y)` (for Top Finder Bar).
    BelowTopBar,
}

struct SubmenuState {
    hwnd: HWND,
    comp_blur: Option<RoundedBlurBackdrop>,
    backdrop: Option<GlassBackdropWindow>,
    surface: GfxSurface,
    parent_idx: usize,
    entries: Vec<PopoverEntry>,
    tokens: DesignTokens,
    rtl: bool,
    dpi: f32,
    width_dip: f32,
    height_dip: f32,
    hovered_idx: Option<usize>,
    pressed_idx: Option<usize>,
    focused_idx: Option<usize>,
    kb_nav: bool,
    tracking: bool,
}

impl Drop for SubmenuState {
    fn drop(&mut self) {
        if TRANSIENT_HOOK_EXTRA_HWND.load(Ordering::SeqCst) == self.hwnd.0 as isize {
            TRANSIENT_HOOK_EXTRA_HWND.store(0, Ordering::SeqCst);
        }
        if let Some(ref mut cb) = self.comp_blur {
            cb.set_visible(false);
        }
        if let Some(ref bd) = self.backdrop {
            bd.hide();
        }
        self.comp_blur = None;
        self.backdrop = None;
        unsafe {
            if !self.hwnd.0.is_null() && IsWindow(self.hwnd).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

struct PopoverState {
    hwnd: HWND,
    comp_blur: Option<RoundedBlurBackdrop>,
    backdrop: Option<GlassBackdropWindow>,
    surface: GfxSurface,
    entries: Vec<PopoverEntry>,
    anchor: PopoverAnchor,
    tokens: DesignTokens,
    rtl: bool,
    dpi: f32,
    width_dip: f32,
    height_dip: f32,
    origin_x_dip: f32,
    x_px: i32,
    target_y_px: i32,
    last_win_y_px: i32,
    w_px: i32,
    h_px: i32,
    hovered_idx: Option<usize>,
    pressed_idx: Option<usize>,
    focused_idx: Option<usize>,
    kb_nav: bool,
    selected_id: Option<usize>,
    open_spring: Spring,
    closing: bool,
    animating: bool,
    last_frame: Instant,
    activated: bool,
    opened_at: Instant,
    closed: bool,
    tracking: bool,
    submenu: Option<SubmenuState>,
    submenu_has_focus: bool,
}

thread_local! {
    static POPOVER: RefCell<Option<PopoverState>> = const { RefCell::new(None) };
    static CLASS_REGISTERED: RefCell<bool> = const { RefCell::new(false) };
    static SUBMENU_CLASS_REGISTERED: RefCell<bool> = const { RefCell::new(false) };
}

static POPOVER_OPEN: AtomicBool = AtomicBool::new(false);

const ITEM_H: f32 = 28.0;
const SEP_H: f32 = 9.0;
const PAD_V: f32 = 6.0;
/// Space between the menu and the control that opened it.
const ANCHOR_GAP: f32 = 8.0;

fn system_menu_radius(tokens: &DesignTokens) -> f32 {
    tokens.radii.window.clamp(6.0, 22.0)
}

fn system_menu_fill(tokens: &DesignTokens) -> D2D1_COLOR_F {
    if tokens.effects.high_contrast || !tokens.effects.blur_enabled {
        return tokens.popover_bg;
    }
    let mut c = tokens.popover_glass();
    // Keep pure-typography menus crisp over busy desktops while preserving neutral crystal glass.
    if tokens.dark {
        c.a = c.a.max(0.68);
    }
    c
}

fn system_menu_hairline(tokens: &DesignTokens) -> D2D1_COLOR_F {
    if tokens.effects.high_contrast {
        tokens.divider
    } else if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: HAIRLINE_DARK_ALPHA,
        }
    } else {
        D2D1_COLOR_F {
            r: LIGHT_INK_RGB[0] as f32 / 255.0,
            g: LIGHT_INK_RGB[1] as f32 / 255.0,
            b: LIGHT_INK_RGB[2] as f32 / 255.0,
            a: HAIRLINE_LIGHT_ALPHA,
        }
    }
}

fn system_menu_muted_ink(tokens: &DesignTokens) -> D2D1_COLOR_F {
    if tokens.dark {
        D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 0.48,
        }
    } else {
        D2D1_COLOR_F {
            r: LIGHT_INK_RGB[0] as f32 / 255.0,
            g: LIGHT_INK_RGB[1] as f32 / 255.0,
            b: LIGHT_INK_RGB[2] as f32 / 255.0,
            a: 0.62,
        }
    }
}

fn measure_menu_width(
    surface: &GfxSurface,
    entries: &[PopoverEntry],
    tokens: &DesignTokens,
    rtl: bool,
) -> f32 {
    let has_checks = entries.iter().any(|e| e.is_checked());
    let has_submenu = entries.iter().any(|e| e.is_submenu());
    let check_gutter = if has_checks { 16.0_f32 } else { 0.0 };
    let body_font = surface
        .create_font_ex(
            tokens.typography.body,
            FontWeight::Regular,
            TextAlign::Leading,
            rtl,
        )
        .ok();
    let mono_font = surface
        .create_mono_font(
            (tokens.typography.caption).clamp(10.0, 12.0),
            FontWeight::Medium,
            TextAlign::Trailing,
            false,
        )
        .ok();
    let mut max_row_w = 148.0_f32;
    for e in entries {
        if let Some(lbl) = e.label() {
            let lw = body_font
                .as_ref()
                .map(|f| surface.measure_text_width(lbl, f))
                .unwrap_or(110.0);
            let sw = e
                .shortcut()
                .map(|sc| {
                    let mw = mono_font
                        .as_ref()
                        .map(|mf| surface.measure_text_width(sc, mf))
                        .unwrap_or(sc.len() as f32 * 6.8);
                    mw + 22.0
                })
                .unwrap_or(0.0);
            let arrow_w = if e.is_submenu() {
                18.0
            } else if has_submenu {
                8.0
            } else {
                0.0
            };
            max_row_w = max_row_w.max(lw + sw + arrow_w);
        }
    }
    (max_row_w + check_gutter + 36.0).clamp(196.0, 348.0)
}

#[allow(clippy::too_many_arguments)]
fn draw_menu_entries(
    surface: &GfxSurface,
    entries: &[PopoverEntry],
    top: f32,
    width_dip: f32,
    tokens: &DesignTokens,
    rtl: bool,
    hovered_idx: Option<usize>,
    pressed_idx: Option<usize>,
    focused_idx: Option<usize>,
    kb_nav: bool,
) {
    let ctx = &surface.d2d_ctx;
    let has_checks = entries.iter().any(|e| e.is_checked());
    let check_gutter = if has_checks { 16.0_f32 } else { 0.0 };
    let Ok(font) = surface.create_font_ex(
        tokens.typography.body,
        FontWeight::Regular,
        TextAlign::Leading,
        rtl,
    ) else {
        return;
    };
    let mono_font = surface
        .create_mono_font(
            tokens.typography.caption.clamp(10.0, 12.0),
            FontWeight::Medium,
            TextAlign::Trailing,
            false,
        )
        .ok();
    let Ok(hover_brush) = surface.get_or_create_brush(color_with_alpha(
        tokens.accent,
        if tokens.dark { 0.86 } else { 0.92 },
    )) else {
        return;
    };
    let Ok(pressed_brush) = surface.get_or_create_brush(color_with_alpha(
        tokens.accent_active,
        if tokens.dark { 0.94 } else { 0.96 },
    )) else {
        return;
    };
    let Ok(sep_brush) = surface.get_or_create_brush(system_menu_hairline(tokens)) else {
        return;
    };
    let Ok(text_brush) = surface.get_or_create_brush(tokens.text) else {
        return;
    };
    let Ok(muted_brush) = surface.get_or_create_brush(system_menu_muted_ink(tokens)) else {
        return;
    };
    let Ok(hover_text_brush) = surface.get_or_create_brush(tokens.accent_text) else {
        return;
    };
    let Ok(danger_brush) = surface.get_or_create_brush(tokens.danger) else {
        return;
    };
    let Ok(danger_hover_brush) = surface.get_or_create_brush(color_with_alpha(tokens.danger, 0.88))
    else {
        return;
    };
    unsafe {
        let mut y = top + PAD_V;
        for (i, entry) in entries.iter().enumerate() {
            match entry {
                PopoverEntry::Separator => {
                    let ly = (y + SEP_H * 0.5).round() + 0.5;
                    ctx.DrawLine(
                        D2D_POINT_2F { x: 14.0, y: ly },
                        D2D_POINT_2F {
                            x: width_dip - 14.0,
                            y: ly,
                        },
                        &sep_brush,
                        1.0,
                        None,
                    );
                    y += SEP_H;
                }
                _ => {
                    let Some(label) = entry.label() else {
                        y += ITEM_H;
                        continue;
                    };
                    let danger = entry.is_danger();
                    let checked = entry.is_checked();
                    let is_sub = entry.is_submenu();
                    let shortcut = entry.shortcut();
                    let is_hovered = hovered_idx == Some(i) || (kb_nav && focused_idx == Some(i));
                    let is_pressed = pressed_idx == Some(i) && hovered_idx == Some(i);
                    let press_inset = if is_pressed { 1.2 } else { 0.0 };
                    let row_rect = D2D_RECT_F {
                        left: 7.0 + press_inset,
                        top: y + 1.0 + press_inset * 0.35,
                        right: width_dip - 7.0 - press_inset,
                        bottom: y + ITEM_H - 1.0 - press_inset * 0.35,
                    };
                    let row_r = (tokens.radii.control).clamp(6.0, 12.0);
                    let row_rr = D2D1_ROUNDED_RECT {
                        rect: row_rect,
                        radiusX: row_r,
                        radiusY: row_r,
                    };
                    if is_pressed {
                        ctx.FillRoundedRectangle(
                            &row_rr,
                            if danger {
                                &danger_brush
                            } else {
                                &pressed_brush
                            },
                        );
                    } else if is_hovered {
                        ctx.FillRoundedRectangle(
                            &row_rr,
                            if danger {
                                &danger_hover_brush
                            } else {
                                &hover_brush
                            },
                        );
                    }
                    if kb_nav && focused_idx == Some(i) {
                        crate::components::draw_focus_ring(surface, row_rect, row_r, tokens, 1.0);
                    }

                    let fg_brush = if is_pressed || is_hovered {
                        &hover_text_brush
                    } else if danger {
                        &danger_brush
                    } else {
                        &text_brush
                    };
                    let aux_brush = if is_pressed || is_hovered {
                        &hover_text_brush
                    } else {
                        &muted_brush
                    };

                    if checked {
                        let cx = if rtl { width_dip - 19.0 } else { 19.0 };
                        let cy = y + ITEM_H * 0.5;
                        let _ = crate::draw_vec_check(
                            surface,
                            cx,
                            cy,
                            13.0,
                            crate::brush_ink(fg_brush),
                        );
                    }

                    let mut right_reserve = 16.0_f32;
                    if is_sub {
                        let ax = if rtl { 18.0 } else { width_dip - 18.0 };
                        let ay = y + ITEM_H * 0.5;
                        let ink = crate::brush_ink(aux_brush);
                        let _ = if rtl {
                            crate::draw_vec_chevron_left(surface, ax, ay, 12.0, ink)
                        } else {
                            crate::draw_vec_chevron_right(surface, ax, ay, 12.0, ink)
                        };
                        right_reserve = 28.0;
                    } else if let Some(sc) = shortcut {
                        if let Some(ref mf) = mono_font {
                            let sw = surface.measure_text_width(sc, mf).ceil() + 6.0;
                            let sc_rect = D2D_RECT_F {
                                left: (width_dip - 15.0 - sw).max(16.0),
                                top: y,
                                right: width_dip - 15.0,
                                bottom: y + ITEM_H,
                            };
                            let sw_u16: Vec<u16> = sc.encode_utf16().collect();
                            ctx.DrawText(
                                &sw_u16,
                                mf,
                                &sc_rect,
                                aux_brush,
                                D2D1_DRAW_TEXT_OPTIONS_NONE,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                            right_reserve = sw + 24.0;
                        }
                    }

                    let (text_left, text_right) = if rtl {
                        (right_reserve, width_dip - 16.0 - check_gutter)
                    } else {
                        (16.0 + check_gutter, width_dip - right_reserve)
                    };
                    let text_rect = D2D_RECT_F {
                        left: text_left,
                        top: y,
                        right: text_right.max(text_left + 12.0),
                        bottom: y + ITEM_H,
                    };
                    let wide: Vec<u16> = label.encode_utf16().collect();
                    ctx.DrawText(
                        &wide,
                        &font,
                        &text_rect,
                        fg_brush,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                    y += ITEM_H;
                }
            }
        }
    }
}

impl SubmenuState {
    fn hit_test(&self, y_dip: f32) -> Option<usize> {
        let mut y = 2.0 + PAD_V;
        for (i, entry) in self.entries.iter().enumerate() {
            let h = if entry.is_selectable() { ITEM_H } else { SEP_H };
            if y_dip >= y && y_dip < y + h {
                return entry.is_selectable().then_some(i);
            }
            y += h;
        }
        None
    }

    fn item_indices(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| e.is_selectable().then_some(i))
            .collect()
    }

    fn step_focus(&mut self, delta: i32) {
        let items = self.item_indices();
        if items.is_empty() {
            return;
        }
        let next_pos = match self
            .focused_idx
            .or(self.hovered_idx)
            .and_then(|cur| items.iter().position(|&idx| idx == cur))
        {
            Some(pos) => (pos as i32 + delta).rem_euclid(items.len() as i32) as usize,
            None => {
                if delta >= 0 {
                    0
                } else {
                    items.len() - 1
                }
            }
        };
        self.focused_idx = Some(items[next_pos]);
        self.kb_nav = true;
    }

    fn render(&self) {
        let pop_rad = system_menu_radius(&self.tokens);
        let body = D2D_RECT_F {
            left: 2.0,
            top: 2.0,
            right: self.width_dip - 2.0,
            bottom: self.height_dip - 2.0,
        };
        let frame = self.surface.begin_frame_guard();
        unsafe {
            let ctx = &self.surface.d2d_ctx;
            let reach = crate::theme::ShadowReach {
                side: 0.5,
                top: 1.5,
                bottom: 2.0,
            };
            let shade = if self.tokens.dark { 0.24 } else { 0.12 };
            crate::theme::draw_ambient_shadow(
                &self.surface,
                body,
                pop_rad,
                reach,
                shade,
                &self.tokens,
            );
            if let Ok(bg_b) = self
                .surface
                .get_or_create_brush(system_menu_fill(&self.tokens))
            {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: body,
                        radiusX: pop_rad,
                        radiusY: pop_rad,
                    },
                    &bg_b,
                );
            }
            draw_specular_rim(&self.surface, body, pop_rad, &self.tokens, 0.85);
        }
        draw_menu_entries(
            &self.surface,
            &self.entries,
            2.0,
            self.width_dip,
            &self.tokens,
            self.rtl,
            self.hovered_idx,
            self.pressed_idx,
            self.focused_idx,
            self.kb_nav,
        );
        let _ = frame.finish_immediate(&self.surface);
    }
}

unsafe extern "system" fn submenu_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        submenu_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn submenu_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        crate::device_loss::WM_APP_GFX_DEVICE_LOST => {
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if let Some(ref mut sub) = st.submenu {
                            if sub.surface.recover_from_device_loss(hwnd, "popover") {
                                sub.render();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let _ = SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if let Some(ref mut sub) = st.submenu {
                            if !sub.tracking {
                                let mut tme = TRACKMOUSEEVENT {
                                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                    dwFlags: TME_LEAVE,
                                    hwndTrack: hwnd,
                                    dwHoverTime: 0,
                                };
                                let _ = TrackMouseEvent(&mut tme);
                                sub.tracking = true;
                            }
                            let x_dip = x_px as f32 * 96.0 / sub.dpi;
                            let y_dip = y_px as f32 * 96.0 / sub.dpi;
                            let next = if x_dip >= 2.0 && x_dip <= sub.width_dip - 2.0 {
                                sub.hit_test(y_dip)
                            } else {
                                None
                            };
                            if next != sub.hovered_idx || sub.kb_nav {
                                sub.hovered_idx = next;
                                if next.is_some() {
                                    sub.focused_idx = next;
                                }
                                sub.kb_nav = false;
                                sub.render();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if let Some(ref mut sub) = st.submenu {
                            sub.tracking = false;
                            if sub.hovered_idx.is_some() || sub.pressed_idx.is_some() {
                                sub.hovered_idx = None;
                                sub.pressed_idx = None;
                                sub.render();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_LBUTTONDOWN => {
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut do_capture = false;
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if let Some(ref mut sub) = st.submenu {
                            let y_dip = y_px as f32 * 96.0 / sub.dpi;
                            let hit = sub.hit_test(y_dip);
                            sub.hovered_idx = hit;
                            sub.pressed_idx = hit;
                            do_capture = hit.is_some();
                            sub.render();
                        }
                    }
                }
            });
            if do_capture {
                let _ = SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if let Some(ref mut sub) = st.submenu {
                            if sub.pressed_idx.take().is_some() {
                                sub.render();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut had_pressed = false;
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let mut picked: Option<usize> = None;
                        if let Some(ref mut sub) = st.submenu {
                            let prev_pressed = sub.pressed_idx.take();
                            had_pressed = prev_pressed.is_some();
                            let x_dip = x_px as f32 * 96.0 / sub.dpi;
                            let y_dip = y_px as f32 * 96.0 / sub.dpi;
                            if x_dip >= 2.0 && x_dip <= sub.width_dip - 2.0 {
                                if let Some(idx) = sub.hit_test(y_dip) {
                                    if prev_pressed.is_none() || prev_pressed == Some(idx) {
                                        picked = sub.entries.get(idx).and_then(|e| e.id());
                                    }
                                }
                            }
                            if picked.is_none() {
                                sub.render();
                            }
                        }
                        if let Some(id) = picked {
                            st.selected_id = Some(id);
                            st.closed = true;
                        }
                    }
                }
            });
            if had_pressed {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

impl PopoverState {
    fn body_top(&self) -> f32 {
        match self.anchor {
            PopoverAnchor::AboveDock => 2.0,
            PopoverAnchor::BelowTopBar => ANCHOR_GAP + 2.0,
        }
    }

    fn body_bottom(&self) -> f32 {
        match self.anchor {
            PopoverAnchor::AboveDock => self.height_dip - ANCHOR_GAP - 2.0,
            PopoverAnchor::BelowTopBar => self.height_dip - 2.0,
        }
    }

    fn backdrop_rect_px(&self, cur_y_px: i32) -> (i32, i32, i32, i32) {
        let px = |d: f32| (d * self.dpi / 96.0).round() as i32;
        let pad_px = px(2.0);
        let body_t_px = px(self.body_top());
        let body_h_px = px(self.body_bottom() - self.body_top()).max(2);
        (
            self.x_px + pad_px,
            cur_y_px + body_t_px,
            (self.w_px - pad_px * 2).max(2),
            body_h_px,
        )
    }

    /// Computes inset companion-backdrop rect `(bx, by, bw, bh)` so Win10/fallback `GlassBackdropWindow`
    /// never protrudes past the rounded popover corners.
    fn inset_backdrop_rect_px(&self, cur_y_px: i32) -> (i32, i32, i32, i32) {
        let (bx, by, bw, bh) = self.backdrop_rect_px(cur_y_px);
        let rad_px = (system_menu_radius(&self.tokens) * self.dpi / 96.0).round() as i32;
        let (ix, iy, _) = compute_backdrop_inset_for_os(rad_px, self.dpi, is_windows_11_or_newer());
        (bx + ix, by + iy, (bw - ix * 2).max(2), (bh - iy * 2).max(2))
    }

    /// Synchronizes Win11 single-HWND `RoundedBlurBackdrop` to the exact rounded popover body
    /// (including origin-aware opening/closing scale) so zero corner bleed can ever occur.
    fn sync_comp_blur(&mut self) {
        if self.comp_blur.is_none() {
            return;
        }
        let a = self.open_spring.value.clamp(0.0, 1.0);
        if !self.tokens.effects.blur_enabled || (self.closing && a <= 0.25) || a <= 0.08 {
            if let Some(ref mut cb) = self.comp_blur {
                cb.set_visible(false);
            }
            return;
        }
        let scale_dpi = (self.dpi / 96.0).max(1.0);
        let top = self.body_top();
        let bottom = self.body_bottom();
        let left = 2.0_f32;
        let right = (self.width_dip - 2.0).max(left + 2.0);
        let ax = self.origin_x_dip.clamp(18.0, self.width_dip - 18.0);
        let origin_y = match self.anchor {
            PopoverAnchor::AboveDock => bottom + ANCHOR_GAP,
            PopoverAnchor::BelowTopBar => top - ANCHOR_GAP,
        };
        let anim_scale = self
            .tokens
            .motion
            .enter_scale(crate::motion::WINDOW_ENTER_SCALE, a);
        let sl = ax + (left - ax) * anim_scale;
        let sr = ax + (right - ax) * anim_scale;
        let st = origin_y + (top - origin_y) * anim_scale;
        let sb = origin_y + (bottom - origin_y) * anim_scale;
        let rad_dip = system_menu_radius(&self.tokens) * anim_scale;
        if let Some(ref mut cb) = self.comp_blur {
            if a <= 0.04 {
                cb.set_opacity(0.0);
                cb.set_visible(false);
            } else {
                cb.set_dark(self.tokens.dark);
                cb.update_pill_opacity(
                    sl * scale_dpi + 0.5,
                    st * scale_dpi + 0.5,
                    ((sr - sl) * scale_dpi - 1.0).max(1.0),
                    ((sb - st) * scale_dpi - 1.0).max(1.0),
                    (rad_dip * scale_dpi - 0.5).max(0.0),
                    a,
                );
            }
        }
    }

    fn row_y_dip(&self, target_idx: usize) -> f32 {
        let mut y = self.body_top() + PAD_V;
        for (i, entry) in self.entries.iter().enumerate() {
            if i == target_idx {
                return y;
            }
            y += if entry.is_selectable() { ITEM_H } else { SEP_H };
        }
        y
    }

    fn close_submenu(&mut self) {
        self.submenu_has_focus = false;
        self.submenu = None;
    }

    fn sync_submenu_for_row(&mut self, row_idx: usize, focus_first: bool) {
        let Some(PopoverEntry::Submenu { items, .. }) = self.entries.get(row_idx) else {
            self.close_submenu();
            return;
        };
        if items.is_empty() {
            self.close_submenu();
            return;
        }
        let items_cloned = items.clone();
        if let Some(ref mut sub) = self.submenu {
            if sub.parent_idx == row_idx {
                if focus_first {
                    sub.focused_idx = sub.item_indices().first().copied();
                    sub.kb_nav = true;
                    self.submenu_has_focus = true;
                    sub.render();
                }
                return;
            }
        }
        self.close_submenu();

        let dpi = self.dpi;
        let rtl = self.rtl;
        let tokens = self.tokens;
        let row_top_px = self.target_y_px + (self.row_y_dip(row_idx) * dpi / 96.0).round() as i32;
        let content_h: f32 = items_cloned
            .iter()
            .map(|e| if e.is_selectable() { ITEM_H } else { SEP_H })
            .sum();
        let height_dip = content_h + PAD_V * 2.0 + 4.0;
        let mon = monitor_from_point(POINT {
            x: self.x_px + self.w_px / 2,
            y: row_top_px,
        });
        let margin_px = (8.0 * dpi / 96.0).round() as i32;
        let overlap_px = (4.0 * dpi / 96.0).round() as i32;

        unsafe {
            let Ok(hinstance) = GetModuleHandleW(None) else {
                return;
            };
            SUBMENU_CLASS_REGISTERED.with(|reg| {
                if !*reg.borrow() {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(submenu_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellSubmenu"),
                        ..Default::default()
                    };
                    RegisterClassExW(&wc);
                    *reg.borrow_mut() = true;
                }
            });
            let Ok(sub_hwnd) = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                w!("GlassShellSubmenu"),
                w!(""),
                WS_POPUP,
                0,
                0,
                10,
                10,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            ) else {
                return;
            };
            let Ok(mut surface) = GfxSurface::new(sub_hwnd, 64, 64, dpi) else {
                let _ = DestroyWindow(sub_hwnd);
                return;
            };
            let width_dip = measure_menu_width(&surface, &items_cloned, &tokens, rtl);
            let w_px = (width_dip * dpi / 96.0).round().max(1.0) as i32;
            let h_px = (height_dip * dpi / 96.0).round().max(1.0) as i32;
            let preferred_x = if rtl {
                self.x_px - w_px + overlap_px
            } else {
                self.x_px + self.w_px - overlap_px
            };
            let alt_x = if rtl {
                self.x_px + self.w_px - overlap_px
            } else {
                self.x_px - w_px + overlap_px
            };
            let x_px = if preferred_x + w_px <= mon.work_rect.right - margin_px
                && preferred_x >= mon.work_rect.left + margin_px
            {
                preferred_x
            } else if alt_x >= mon.work_rect.left + margin_px
                && alt_x + w_px <= mon.work_rect.right - margin_px
            {
                alt_x
            } else {
                preferred_x.clamp(
                    mon.work_rect.left + margin_px,
                    (mon.work_rect.right - margin_px - w_px).max(mon.work_rect.left + margin_px),
                )
            };
            let y_px = (row_top_px - (PAD_V * dpi / 96.0).round() as i32).clamp(
                mon.work_rect.top + margin_px,
                (mon.work_rect.bottom - margin_px - h_px).max(mon.work_rect.top + margin_px),
            );
            if surface.resize(w_px as u32, h_px as u32, dpi).is_err() {
                drop(surface);
                let _ = DestroyWindow(sub_hwnd);
                return;
            }
            let (mut comp_blur, backdrop) = if tokens.effects.blur_enabled && has_native_blur() {
                match RoundedBlurBackdrop::new(sub_hwnd, SurfaceRole::FloatingPopover.blur_dip()) {
                    Ok(cb) => (Some(cb), None),
                    Err(_) => (
                        None,
                        GlassBackdropWindow::new_with_blur(
                            tokens.dark,
                            tokens.effects.blur_enabled,
                        ),
                    ),
                }
            } else {
                (
                    None,
                    GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled),
                )
            };
            let rad_dip = system_menu_radius(&tokens);
            let scale_dpi = (dpi / 96.0).max(1.0);
            if let Some(ref mut cb) = comp_blur {
                cb.set_dark(tokens.dark);
                cb.update_pill(
                    2.0 * scale_dpi + 0.5,
                    2.0 * scale_dpi + 0.5,
                    ((width_dip - 4.0) * scale_dpi - 1.0).max(1.0),
                    ((height_dip - 4.0) * scale_dpi - 1.0).max(1.0),
                    (rad_dip * scale_dpi - 0.5).max(0.0),
                );
            }
            let init_focus = if focus_first {
                items_cloned.iter().position(|e| e.is_selectable())
            } else {
                None
            };
            let sub = SubmenuState {
                hwnd: sub_hwnd,
                comp_blur,
                backdrop,
                surface,
                parent_idx: row_idx,
                entries: items_cloned,
                tokens,
                rtl,
                dpi,
                width_dip,
                height_dip,
                hovered_idx: None,
                pressed_idx: None,
                focused_idx: init_focus,
                kb_nav: focus_first,
                tracking: false,
            };
            sub.render();
            if let Some(ref bd) = sub.backdrop {
                if bd.is_blur_enabled() {
                    let rad_px = (rad_dip * dpi / 96.0).round() as i32;
                    let (ix, iy, _) =
                        compute_backdrop_inset_for_os(rad_px, dpi, is_windows_11_or_newer());
                    let pad_px = (2.0 * dpi / 96.0).round() as i32;
                    bd.sync_rounded(
                        sub_hwnd,
                        x_px + pad_px,
                        y_px + pad_px,
                        (w_px - pad_px * 2).max(2),
                        (h_px - pad_px * 2).max(2),
                        rad_px,
                    );
                    defer_window_pos_pair(
                        (
                            sub_hwnd,
                            HWND_TOPMOST,
                            x_px,
                            y_px,
                            w_px,
                            h_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        ),
                        (
                            bd.hwnd,
                            sub_hwnd,
                            x_px + pad_px + ix,
                            y_px + pad_px + iy,
                            (w_px - (pad_px + ix) * 2).max(2),
                            (h_px - (pad_px + iy) * 2).max(2),
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        ),
                    );
                } else {
                    bd.hide();
                    let _ = SetWindowPos(
                        sub_hwnd,
                        HWND_TOPMOST,
                        x_px,
                        y_px,
                        w_px,
                        h_px,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            } else {
                let _ = SetWindowPos(
                    sub_hwnd,
                    HWND_TOPMOST,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            TRANSIENT_HOOK_EXTRA_HWND.store(sub_hwnd.0 as isize, Ordering::SeqCst);
            self.submenu_has_focus = focus_first;
            self.submenu = Some(sub);
        }
    }

    fn hit_test(&self, y_dip: f32) -> Option<usize> {
        let mut y = self.body_top() + PAD_V;
        for (i, entry) in self.entries.iter().enumerate() {
            let h = if entry.is_selectable() { ITEM_H } else { SEP_H };
            if y_dip >= y && y_dip < y + h {
                return entry.is_selectable().then_some(i);
            }
            y += h;
        }
        None
    }

    fn item_indices(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| e.is_selectable().then_some(i))
            .collect()
    }

    fn step_focus(&mut self, delta: i32) {
        let items = self.item_indices();
        if items.is_empty() {
            return;
        }
        let next_pos = match self
            .focused_idx
            .or(self.hovered_idx)
            .and_then(|cur| items.iter().position(|&idx| idx == cur))
        {
            Some(pos) => (pos as i32 + delta).rem_euclid(items.len() as i32) as usize,
            None => {
                if delta >= 0 {
                    0
                } else {
                    items.len() - 1
                }
            }
        };
        self.focused_idx = Some(items[next_pos]);
        self.kb_nav = true;
    }

    fn jump_edge(&mut self, to_end: bool) {
        let items = self.item_indices();
        if items.is_empty() {
            return;
        }
        self.focused_idx = Some(if to_end {
            items[items.len() - 1]
        } else {
            items[0]
        });
        self.kb_nav = true;
    }

    fn request_close(&mut self) {
        if !self.closing {
            self.close_submenu();
            self.closing = true;
            self.open_spring.config = crate::motion::popover_spring(false);
            self.open_spring.set_target(0.0);
            if !self.animating {
                self.last_frame = Instant::now();
            }
            self.animating = true;
        }
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = crate::motion::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
        self.last_frame = now;

        let still = self.tokens.motion.step_presence(&mut self.open_spring, dt);
        let t = self.open_spring.value.clamp(0.0, 1.0);
        if self.closing && t <= 0.05 {
            self.closed = true;
            self.animating = false;
            return;
        }
        let slide_dir = match self.anchor {
            PopoverAnchor::BelowTopBar => -crate::motion::POPOVER_ENTER_SLIDE_DIP,
            PopoverAnchor::AboveDock => crate::motion::POPOVER_ENTER_SLIDE_DIP,
        };
        let slide_y =
            ((1.0 - self.tokens.motion.travel(t)) * slide_dir * self.dpi / 96.0).round() as i32;
        let new_y_px = self.target_y_px + slide_y;
        let moved = new_y_px != self.last_win_y_px;
        if self.closing && t <= 0.25 {
            if let Some(ref mut cb) = self.comp_blur {
                cb.set_visible(false);
            }
            if let Some(ref bd) = self.backdrop {
                bd.hide();
            }
            if moved {
                self.last_win_y_px = new_y_px;
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        self.x_px,
                        new_y_px,
                        self.w_px,
                        self.h_px,
                        SWP_NOACTIVATE,
                    );
                }
            }
        } else if moved {
            self.last_win_y_px = new_y_px;
            if let Some(ref bd) = self.backdrop {
                if bd.is_blur_enabled() {
                    let (bx, by, bw, bh) = self.inset_backdrop_rect_px(new_y_px);
                    unsafe {
                        defer_window_pos_pair(
                            (
                                self.hwnd,
                                HWND_TOPMOST,
                                self.x_px,
                                new_y_px,
                                self.w_px,
                                self.h_px,
                                SWP_NOACTIVATE,
                            ),
                            (bd.hwnd, self.hwnd, bx, by, bw, bh, SWP_NOACTIVATE),
                        );
                    }
                } else {
                    unsafe {
                        let _ = SetWindowPos(
                            self.hwnd,
                            HWND_TOPMOST,
                            self.x_px,
                            new_y_px,
                            self.w_px,
                            self.h_px,
                            SWP_NOACTIVATE,
                        );
                    }
                }
            } else {
                unsafe {
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOPMOST,
                        self.x_px,
                        new_y_px,
                        self.w_px,
                        self.h_px,
                        SWP_NOACTIVATE,
                    );
                }
            }
        }
        self.sync_comp_blur();
        self.render();
        self.animating = still || self.closing;
    }

    fn render(&self) {
        let ctx = &self.surface.d2d_ctx;
        let a = self.open_spring.value.clamp(0.0, 1.0);
        let top = self.body_top();
        let bottom = self.body_bottom();
        let body = D2D_RECT_F {
            left: 2.0,
            top,
            right: self.width_dip - 2.0,
            bottom,
        };

        let frame = self.surface.begin_frame_guard();
        {
            let _opacity_layer = self.surface.push_opacity_layer(
                a,
                D2D_RECT_F {
                    left: -4.0,
                    top: -4.0,
                    right: self.width_dip + 4.0,
                    bottom: self.height_dip + 4.0,
                },
            );
            unsafe {
                let t = &self.tokens;
                let pop_rad = system_menu_radius(t);
                let fill_c = system_menu_fill(t);

                // Origin-aware micro-scale from the trigger (never center, never scale(0))
                let ax = self.origin_x_dip.clamp(18.0, self.width_dip - 18.0);
                let origin_y = match self.anchor {
                    PopoverAnchor::AboveDock => bottom + ANCHOR_GAP,
                    PopoverAnchor::BelowTopBar => top - ANCHOR_GAP,
                };
                let scale = t.motion.enter_scale(crate::motion::WINDOW_ENTER_SCALE, a);
                let origin_xf = if (scale - 1.0).abs() > 0.0005 {
                    let s_xf = Matrix3x2 {
                        M11: scale,
                        M12: 0.0,
                        M21: 0.0,
                        M22: scale,
                        M31: 0.0,
                        M32: 0.0,
                    };
                    Matrix3x2::translation(-ax, -origin_y)
                        * s_xf
                        * Matrix3x2::translation(ax, origin_y)
                } else {
                    Matrix3x2::identity()
                };
                ctx.SetTransform(&origin_xf);

                // Subtle offset outer shadow behind popover body
                let reach = crate::theme::ShadowReach {
                    side: 0.8,
                    top: 1.5,
                    bottom: 2.4,
                };
                let shade = if t.dark { 0.24 } else { 0.12 };
                crate::theme::draw_ambient_shadow(&self.surface, body, pop_rad, reach, shade, t);

                let Ok(fill_brush) = self.surface.get_or_create_brush(fill_c) else {
                    ctx.SetTransform(&Matrix3x2::identity());
                    return;
                };
                let rounded = D2D1_ROUNDED_RECT {
                    rect: body,
                    radiusX: pop_rad,
                    radiusY: pop_rad,
                };
                // Pure single-layer neutral Liquid Glass fill (ZERO top inner white gloss streak).
                ctx.FillRoundedRectangle(&rounded, &fill_brush);
                draw_specular_rim(&self.surface, body, pop_rad, t, 0.85);

                // Pure-typography menu items, checkmarks, right-aligned monospace shortcuts, submenu chevrons.
                draw_menu_entries(
                    &self.surface,
                    &self.entries,
                    top,
                    self.width_dip,
                    t,
                    self.rtl,
                    self.hovered_idx,
                    self.pressed_idx,
                    self.focused_idx,
                    self.kb_nav,
                );
                ctx.SetTransform(&Matrix3x2::identity());
            }
        }
        let _ = frame.finish_immediate(&self.surface);
    }
}

unsafe extern "system" fn popover_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        popover_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn popover_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if crate::is_user_input(msg)
        && POPOVER.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|st| st.as_ref().is_some_and(|st| st.closing || st.closed))
        })
    {
        return crate::ignore_input_while_closing(msg);
    }
    match msg {
        WM_MOUSEACTIVATE if is_quiet_popup(hwnd) => LRESULT(MA_NOACTIVATE as isize),
        crate::device_loss::WM_APP_GFX_DEVICE_LOST => {
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.surface.recover_from_device_loss(hwnd, "popover") {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let _ = SetCursor(LoadCursorW(None, IDC_ARROW).unwrap_or_default());
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if !st.tracking {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                            st.tracking = true;
                        }
                        let x_dip = x_px as f32 * 96.0 / st.dpi;
                        let y_dip = y_px as f32 * 96.0 / st.dpi;
                        let next = if x_dip >= 2.0 && x_dip <= st.width_dip - 2.0 {
                            st.hit_test(y_dip)
                        } else {
                            None
                        };
                        if next != st.hovered_idx || st.kb_nav {
                            st.hovered_idx = next;
                            if next.is_some() {
                                st.focused_idx = next;
                            }
                            st.submenu_has_focus = false;
                            st.kb_nav = false;
                            if let Some(idx) = next {
                                if st.entries.get(idx).map(|e| e.is_submenu()).unwrap_or(false) {
                                    st.sync_submenu_for_row(idx, false);
                                } else {
                                    st.close_submenu();
                                }
                            }
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.tracking = false;
                        // Keep submenu row highlight intact while cursor travels into the open submenu.
                        let keep_sub = st.submenu.is_some();
                        if !keep_sub && (st.hovered_idx.is_some() || st.pressed_idx.is_some()) {
                            st.hovered_idx = None;
                            st.pressed_idx = None;
                            st.render();
                        } else if st.pressed_idx.take().is_some() {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut do_capture = false;
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let y_dip = y_px as f32 * 96.0 / st.dpi;
                        let hit = st.hit_test(y_dip);
                        st.hovered_idx = hit;
                        st.pressed_idx = hit;
                        do_capture = hit.is_some();
                        st.render();
                    }
                }
            });
            if do_capture {
                let _ = SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.pressed_idx.take().is_some() {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut had_pressed = false;
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        let prev_pressed = st.pressed_idx.take();
                        had_pressed = prev_pressed.is_some();
                        let x_dip = x_px as f32 * 96.0 / st.dpi;
                        let y_dip = y_px as f32 * 96.0 / st.dpi;
                        let inside_x = x_dip >= 2.0 && x_dip <= st.width_dip - 2.0;
                        if inside_x {
                            if let Some(idx) = st.hit_test(y_dip) {
                                if prev_pressed.is_none() || prev_pressed == Some(idx) {
                                    if let Some(entry) = st.entries.get(idx) {
                                        if entry.is_submenu() {
                                            st.sync_submenu_for_row(idx, false);
                                            st.render();
                                            return;
                                        }
                                        if let Some(id) = entry.id() {
                                            st.selected_id = Some(id);
                                            st.closed = true;
                                            return;
                                        }
                                    }
                                }
                            }
                        }
                        st.render();
                    }
                }
            });
            if had_pressed {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let shift_held = is_key_down(VK_SHIFT.0);
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if vk == VK_ESCAPE.0 {
                            if st.submenu.is_some() && st.submenu_has_focus {
                                st.close_submenu();
                                st.render();
                            } else {
                                st.request_close();
                            }
                        } else if st.submenu_has_focus && st.submenu.is_some() {
                            let close_sub = vk == VK_LEFT.0;
                            if close_sub {
                                st.close_submenu();
                                st.render();
                            } else if let Some(ref mut sub) = st.submenu {
                                if vk == VK_DOWN.0 || (vk == VK_TAB.0 && !shift_held) {
                                    sub.step_focus(1);
                                    sub.render();
                                } else if vk == VK_UP.0 || (vk == VK_TAB.0 && shift_held) {
                                    sub.step_focus(-1);
                                    sub.render();
                                } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                                    if let Some(sidx) = sub.focused_idx.or(sub.hovered_idx) {
                                        if let Some(id) = sub.entries.get(sidx).and_then(|e| e.id())
                                        {
                                            st.selected_id = Some(id);
                                            st.closed = true;
                                        }
                                    }
                                }
                            }
                        } else if vk == VK_RIGHT.0 {
                            if let Some(idx) = st.focused_idx.or(st.hovered_idx) {
                                if st.entries.get(idx).map(|e| e.is_submenu()).unwrap_or(false) {
                                    st.sync_submenu_for_row(idx, true);
                                }
                            }
                        } else if vk == VK_DOWN.0 || (vk == VK_TAB.0 && !shift_held) {
                            st.step_focus(1);
                            st.render();
                        } else if vk == VK_UP.0 || (vk == VK_TAB.0 && shift_held) {
                            st.step_focus(-1);
                            st.render();
                        } else if vk == VK_HOME.0 {
                            st.jump_edge(false);
                            st.render();
                        } else if vk == VK_END.0 {
                            st.jump_edge(true);
                            st.render();
                        } else if vk == VK_RETURN.0 || vk == VK_SPACE.0 {
                            if let Some(idx) = st.focused_idx.or(st.hovered_idx) {
                                if let Some(entry) = st.entries.get(idx) {
                                    if entry.is_submenu() {
                                        st.sync_submenu_for_row(idx, true);
                                    } else if let Some(id) = entry.id() {
                                        st.selected_id = Some(id);
                                        st.closed = true;
                                    }
                                }
                            } else {
                                st.step_focus(1);
                                st.render();
                            }
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            let other_hwnd = lparam.0;
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if state != WA_INACTIVE {
                            st.activated = true;
                        } else if other_hwnd != 0
                            && (other_hwnd == st.hwnd.0 as isize
                                || st
                                    .submenu
                                    .as_ref()
                                    .map(|s| s.hwnd.0 as isize == other_hwnd)
                                    .unwrap_or(false))
                        {
                            // Focus moved within parent popover / cascading submenu — stay open.
                        } else if st.activated && st.opened_at.elapsed().as_millis() > 140 {
                            st.request_close();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if let Some((new_dpi, suggested)) = dpi_from_wm_dpichanged(wparam, lparam) {
                POPOVER.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.dpi = new_dpi;
                            st.w_px = (st.width_dip * new_dpi / 96.0).round().max(1.0) as i32;
                            st.h_px = (st.height_dip * new_dpi / 96.0).round().max(1.0) as i32;
                            st.x_px = suggested.left;
                            st.target_y_px = suggested.top;
                            st.last_win_y_px = suggested.top;
                            let _ = st.surface.resize(st.w_px as u32, st.h_px as u32, new_dpi);
                            let rad_px =
                                (system_menu_radius(&st.tokens) * new_dpi / 96.0).round() as i32;
                            if let Some(ref bd) = st.backdrop {
                                let (bx, by, bw, bh) = st.backdrop_rect_px(st.target_y_px);
                                bd.sync_rounded(hwnd, bx, by, bw, bh, rad_px);
                                let (ibx, iby, ibw, ibh) =
                                    st.inset_backdrop_rect_px(st.target_y_px);
                                defer_window_pos_pair(
                                    (
                                        hwnd,
                                        HWND_TOPMOST,
                                        st.x_px,
                                        st.target_y_px,
                                        st.w_px,
                                        st.h_px,
                                        SWP_NOACTIVATE,
                                    ),
                                    (bd.hwnd, hwnd, ibx, iby, ibw, ibh, SWP_NOACTIVATE),
                                );
                            } else {
                                let _ = SetWindowPos(
                                    hwnd,
                                    HWND_TOPMOST,
                                    st.x_px,
                                    st.target_y_px,
                                    st.w_px,
                                    st.h_px,
                                    SWP_NOACTIVATE,
                                );
                                st.sync_comp_blur();
                            }
                            st.render();
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_CLOSE | WM_DESTROY => {
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Shows a sleek macOS frosted glass popover menu anchored at screen coordinates `(anchor_x_px, anchor_y_px)`
/// styled with the full [`ThemeConfig`] design tokens.
/// Returns `Some(item_id)` if an item was clicked, or `None` if dismissed.
pub fn show_glass_popover_themed(
    anchor_x_px: i32,
    anchor_y_px: i32,
    anchor: PopoverAnchor,
    theme: &ThemeConfig,
    entries: Vec<PopoverEntry>,
) -> Option<usize> {
    show_glass_popover_themed_rtl(anchor_x_px, anchor_y_px, anchor, theme, false, entries)
}

/// RTL-aware variant of [`show_glass_popover_themed`].
/// Puts new rows into the submenu of the open menu that holds the row `id`, and redraws it if it is
/// on screen. `false` when no such menu is open.
pub fn replace_open_submenu(id: usize, rows: Vec<PopoverEntry>) -> bool {
    POPOVER.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(st) = guard.as_mut().filter(|st| !st.closing && !st.closed) else {
            return false;
        };
        let found = st
            .entries
            .iter_mut()
            .enumerate()
            .find_map(|(i, e)| match e {
                PopoverEntry::Submenu { items, .. } if items.iter().any(|r| r.id() == Some(id)) => {
                    Some((i, items))
                }
                _ => None,
            });
        let Some((row, items)) = found else {
            return false;
        };
        *items = rows;
        if st.submenu.as_ref().is_some_and(|sub| sub.parent_idx == row) {
            let focus = st.submenu_has_focus;
            st.close_submenu();
            st.sync_submenu_for_row(row, focus);
        }
        true
    })
}

pub fn show_glass_popover_themed_rtl(
    anchor_x_px: i32,
    anchor_y_px: i32,
    anchor: PopoverAnchor,
    theme: &ThemeConfig,
    rtl: bool,
    entries: Vec<PopoverEntry>,
) -> Option<usize> {
    if entries.is_empty() {
        return None;
    }
    let entries: Vec<PopoverEntry> = entries
        .into_iter()
        .map(PopoverEntry::with_key_hint)
        .collect();
    let tokens = DesignTokens::from_theme(theme);
    // Prevent nested modal popovers on rapid double right-clicks
    if POPOVER_OPEN.swap(true, Ordering::SeqCst) {
        return None;
    }

    struct OpenGuard;
    impl Drop for OpenGuard {
        fn drop(&mut self) {
            POPOVER_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _open_guard = OpenGuard;

    unsafe {
        let hinstance = GetModuleHandleW(None).ok()?;
        CLASS_REGISTERED.with(|reg| {
            if !*reg.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(popover_wnd_proc),
                    hInstance: hinstance.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpszClassName: w!("GlassShellPopover"),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let content_h: f32 = entries
            .iter()
            .map(|e| if e.is_selectable() { ITEM_H } else { SEP_H })
            .sum();
        let height_dip = content_h + PAD_V * 2.0 + ANCHOR_GAP + 4.0;

        let temp_hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellPopover"),
            w!(""),
            WS_POPUP,
            0,
            0,
            10,
            10,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        )
        .ok()?;

        let mon = monitor_from_point(POINT {
            x: anchor_x_px,
            y: anchor_y_px,
        });
        let dpi = mon.dpi;

        let Ok(mut surface) = GfxSurface::new(temp_hwnd, 64, 64, dpi) else {
            let _ = DestroyWindow(temp_hwnd);
            return None;
        };
        let width_dip = measure_menu_width(&surface, &entries, &tokens, rtl);
        let raw_w_px = (width_dip * dpi / 96.0).round() as i32;
        let raw_h_px = (height_dip * dpi / 96.0).round() as i32;
        let margin_px = (8.0 * dpi / 96.0).round() as i32;
        let align_y = match anchor {
            PopoverAnchor::AboveDock => PopupAlignY::AboveAnchor,
            PopoverAnchor::BelowTopBar => PopupAlignY::BelowAnchor,
        };
        let (x_px, y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            anchor_x_px,
            anchor_y_px,
            raw_w_px,
            raw_h_px,
            mon.work_rect,
            margin_px,
            PopupAlignX::CenterOnAnchor,
            align_y,
        );
        let width_dip = w_px as f32 * 96.0 / dpi;
        let height_dip = h_px as f32 * 96.0 / dpi;

        let origin_x_dip = (anchor_x_px - x_px) as f32 * 96.0 / dpi;

        // Prefer Win11 single-HWND `RoundedBlurBackdrop` (exact geometric corner clip, zero
        // protruding square/8-DIP corners); fall back to `GlassBackdropWindow` on Win10.
        let (comp_blur, backdrop) = if tokens.effects.blur_enabled && has_native_blur() {
            match RoundedBlurBackdrop::new(temp_hwnd, SurfaceRole::FloatingPopover.blur_dip()) {
                Ok(cb) => (Some(cb), None),
                Err(_) => (
                    None,
                    GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled),
                ),
            }
        } else {
            (
                None,
                GlassBackdropWindow::new_with_blur(tokens.dark, tokens.effects.blur_enabled),
            )
        };

        let slide_dir = match anchor {
            PopoverAnchor::BelowTopBar => -crate::motion::POPOVER_ENTER_SLIDE_DIP,
            PopoverAnchor::AboveDock => crate::motion::POPOVER_ENTER_SLIDE_DIP,
        };
        let slide_y0 = if tokens.motion.enabled {
            (slide_dir * dpi / 96.0).round() as i32
        } else {
            0
        };
        // Read once, while the window is still hidden.
        let tokens = DesignTokens::sampled(theme, x_px, y_px, w_px, h_px);
        if let Some(ref bd) = backdrop {
            bd.set_dark_mode(tokens.dark);
        }
        let _ = SetWindowPos(
            temp_hwnd,
            HWND_TOPMOST,
            x_px,
            y_px + slide_y0,
            w_px,
            h_px,
            SWP_NOACTIVATE,
        );

        if surface.resize(w_px as u32, h_px as u32, dpi).is_err() {
            drop(comp_blur);
            if let Some(ref bd) = backdrop {
                bd.hide();
            }
            drop(backdrop);
            drop(surface);
            let _ = DestroyWindow(temp_hwnd);
            return None;
        }

        let mut open_spring = Spring::new(0.0, crate::motion::popover_spring(true));
        open_spring.set_target(1.0);
        let rad_px = (system_menu_radius(&tokens) * dpi / 96.0).round() as i32;
        let mut st = PopoverState {
            hwnd: temp_hwnd,
            comp_blur,
            backdrop,
            surface,
            entries,
            anchor,
            tokens,
            rtl,
            dpi,
            width_dip,
            height_dip,
            origin_x_dip,
            x_px,
            target_y_px: y_px,
            last_win_y_px: y_px + slide_y0,
            w_px,
            h_px,
            hovered_idx: None,
            pressed_idx: None,
            focused_idx: None,
            kb_nav: false,
            selected_id: None,
            open_spring,
            closing: false,
            animating: true,
            last_frame: Instant::now(),
            activated: false,
            opened_at: Instant::now(),
            closed: false,
            tracking: false,
            submenu: None,
            submenu_has_focus: false,
        };
        st.sync_comp_blur();
        st.render();
        let init_bd = st.backdrop_rect_px(y_px + slide_y0);
        let init_inset_bd = st.inset_backdrop_rect_px(y_px + slide_y0);
        POPOVER.with(|c| {
            let mut guard = c.borrow_mut();
            *guard = Some(st);
        });
        let mut modal_guard = ActiveModalGuard::register_transient(temp_hwnd);

        POPOVER.with(|c| {
            if let Some(ref st_ref) = *c.borrow() {
                if let Some(ref bd) = st_ref.backdrop {
                    if bd.is_blur_enabled() {
                        bd.sync_rounded(
                            temp_hwnd, init_bd.0, init_bd.1, init_bd.2, init_bd.3, rad_px,
                        );
                        defer_window_pos_pair(
                            (
                                temp_hwnd,
                                HWND_TOPMOST,
                                x_px,
                                y_px + slide_y0,
                                w_px,
                                h_px,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            ),
                            (
                                bd.hwnd,
                                temp_hwnd,
                                init_inset_bd.0,
                                init_inset_bd.1,
                                init_inset_bd.2,
                                init_inset_bd.3,
                                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                            ),
                        );
                    } else {
                        bd.hide();
                        let _ = SetWindowPos(
                            temp_hwnd,
                            HWND_TOPMOST,
                            x_px,
                            y_px + slide_y0,
                            w_px,
                            h_px,
                            SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                } else {
                    let _ = SetWindowPos(
                        temp_hwnd,
                        HWND_TOPMOST,
                        x_px,
                        y_px + slide_y0,
                        w_px,
                        h_px,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                }
            }
        });
        let quiet = present_popup(temp_hwnd);
        POPOVER.with(|c| {
            if let Some(st) = c.borrow_mut().as_mut() {
                st.last_frame = Instant::now();
            }
        });

        crate::popover::run_modal_frame_loop(
            || {
                POPOVER.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| (s.closed, s.animating)))
                        .unwrap_or((true, false))
                })
            },
            || {
                POPOVER.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if !st.closed {
                                st.step_frame();
                            }
                            return st.animating && !st.closed;
                        }
                    }
                    false
                })
            },
        );

        let result = POPOVER.with(|c| {
            let taken = c.borrow_mut().take();
            taken.and_then(|s| s.selected_id)
        });
        if result.is_some() {
            modal_guard.suppress_restore_if_fullscreen();
        }
        drop(quiet);
        drop(modal_guard);
        let _ = DestroyWindow(temp_hwnd);
        crate::surface::trim_gpu_memory();
        result
    }
}

/// Shows a sleek macOS frosted glass popover menu anchored at screen coordinates `(anchor_x_px, anchor_y_px)`.
/// Returns `Some(item_id)` if an item was clicked, or `None` if dismissed.
pub fn show_glass_popover(
    anchor_x_px: i32,
    anchor_y_px: i32,
    anchor: PopoverAnchor,
    dark_mode: bool,
    entries: Vec<PopoverEntry>,
) -> Option<usize> {
    show_glass_popover_themed(
        anchor_x_px,
        anchor_y_px,
        anchor,
        &ThemeConfig {
            dark_mode,
            ..ThemeConfig::default()
        },
        entries,
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_another_app_in_front_closes_a_quiet_popup() {
        let (owner, other) = (10, 20);
        assert!(is_real_switch(other, owner, false));
        // Changing the wallpaper: nobody, then the owner again.
        assert!(!is_real_switch(0, owner, false));
        assert!(!is_real_switch(owner, owner, false));
        assert!(!is_real_switch(other, owner, true));
    }

    #[test]
    fn only_clicks_wheel_and_keys_count_as_user_input() {
        use super::*;
        for msg in [
            WM_LBUTTONDOWN,
            WM_LBUTTONUP,
            WM_RBUTTONDOWN,
            WM_KEYDOWN,
            0x020A,
            0x0102,
        ] {
            assert!(is_user_input(msg), "{msg:#x}");
        }
        for msg in [WM_MOUSEMOVE, WM_DPICHANGED, WM_SETCURSOR, WM_QUIT] {
            assert!(!is_user_input(msg), "{msg:#x}");
        }
    }

    use super::*;

    /// The modal stack is process-global: tests that touch it must not interleave.
    static MODAL_STACK_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock_modal_stack() -> std::sync::MutexGuard<'static, ()> {
        MODAL_STACK_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn take_posted_close(hwnd: HWND) -> bool {
        let mut msg = MSG::default();
        // SAFETY: Drains only `WM_CLOSE` posted to a window owned by this test thread.
        unsafe { PeekMessageW(&mut msg, hwnd, WM_CLOSE, WM_CLOSE, PM_REMOVE).as_bool() }
    }

    fn message_only_window() -> HWND {
        // SAFETY: Message-only window of a system class, destroyed by the caller.
        unsafe {
            CreateWindowExW(
                Default::default(),
                windows::core::w!("STATIC"),
                windows::core::w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                windows::Win32::UI::WindowsAndMessaging::HWND_MESSAGE,
                HMENU::default(),
                None,
                None,
            )
        }
        .unwrap()
    }

    #[test]
    fn popup_dismissal_unwinds_the_whole_temporary_stack() {
        let _lock = lock_modal_stack();
        POST_MODAL_WAKE.with(|c| c.set(None));
        let outer_hwnd = message_only_window();
        let inner_hwnd = message_only_window();
        let target = HWND(0x2000usize as *mut _);

        let outer = ActiveModalGuard::register_overlay(outer_hwnd);
        let inner = ActiveModalGuard::register_overlay(inner_hwnd);
        assert!(!persistent_modal_open());
        assert!(defer_until_popups_dismissed(
            target,
            0x8200,
            WPARAM(0),
            LPARAM(0)
        ));
        assert!(take_posted_close(inner_hwnd));
        assert!(!take_posted_close(outer_hwnd));

        drop(inner);
        assert!(
            take_posted_close(outer_hwnd),
            "parent popup must be closed too"
        );
        drop(outer);
        assert_eq!(POST_MODAL_WAKE.with(|c| c.get()), None);
        assert!(!POST_MODAL_CASCADE.with(|c| c.get()));
        // SAFETY: Destroys the two windows created above.
        unsafe {
            let _ = DestroyWindow(outer_hwnd);
            let _ = DestroyWindow(inner_hwnd);
        }
    }

    #[test]
    fn dismiss_all_modals_closes_persistent_and_transient_stack() {
        let _lock = lock_modal_stack();
        POST_MODAL_WAKE.with(|c| c.set(None));
        let settings_hwnd = message_only_window();
        let popup_hwnd = message_only_window();

        let settings = ActiveModalGuard::register(settings_hwnd);
        let popup = ActiveModalGuard::register_transient(popup_hwnd);
        assert!(persistent_modal_open());
        assert!(dismiss_all_modals());
        assert!(take_posted_close(popup_hwnd), "top popup closes at once");
        assert!(
            !take_posted_close(settings_hwnd),
            "Settings closes after it"
        );

        drop(popup);
        assert!(
            take_posted_close(settings_hwnd),
            "persistent window below must close too"
        );
        drop(settings);
        assert!(!persistent_modal_open());
        assert_eq!(active_modal_hwnd(), 0);
        assert!(!FORCE_DISMISS_MODALS.with(|c| c.get()));
        assert!(!POST_MODAL_CASCADE.with(|c| c.get()));
        // SAFETY: Destroys the two windows created above.
        unsafe {
            let _ = DestroyWindow(settings_hwnd);
            let _ = DestroyWindow(popup_hwnd);
        }
    }

    #[test]
    fn popup_dismissal_leaves_persistent_windows_open() {
        let _lock = lock_modal_stack();
        POST_MODAL_WAKE.with(|c| c.set(None));
        let settings_hwnd = message_only_window();
        let dropdown_hwnd = message_only_window();
        let target = HWND(0x2000usize as *mut _);

        let settings = ActiveModalGuard::register(settings_hwnd);
        let dropdown = ActiveModalGuard::register_overlay(dropdown_hwnd);
        assert!(persistent_modal_open());
        assert!(!top_modal_stays_open(), "a popup above Settings closes");
        assert!(!defer_until_popups_dismissed(
            target,
            0x8200,
            WPARAM(0),
            LPARAM(0)
        ));
        assert!(!take_posted_close(settings_hwnd));
        assert!(!take_posted_close(dropdown_hwnd));
        assert_eq!(POST_MODAL_WAKE.with(|c| c.get()), None);

        drop(dropdown);
        assert!(top_modal_stays_open());
        drop(settings);
        assert!(!persistent_modal_open());
        assert!(!top_modal_stays_open());

        let mut editor = ActiveModalGuard::register_overlay(settings_hwnd);
        editor.keep_open_on_system_switch();
        editor.keep_open_on_system_switch();
        assert!(!defer_until_popups_dismissed(
            target,
            0x8200,
            WPARAM(0),
            LPARAM(0)
        ));
        drop(editor);
        assert!(!persistent_modal_open(), "marking twice must count once");
        // SAFETY: Destroys the two windows created above.
        unsafe {
            let _ = DestroyWindow(settings_hwnd);
            let _ = DestroyWindow(dropdown_hwnd);
        }
    }

    #[test]
    fn defer_until_modal_closed_returns_false_when_idle() {
        let _lock = lock_modal_stack();
        let _guard_clear = ActiveModalGuard {
            prev: 0,
            prev_stays: false,
            prev_hook_hwnd: 0,
            mouse_hook: None,
            popup_hwnd: HWND::default(),
            prev_ext_fg: HWND::default(),
            persistent: false,
            blocks_below: None,
        };
        drop(_guard_clear);
        POST_MODAL_WAKE.with(|c| c.set(None));
        let dummy = HWND(0x1234usize as *mut _);
        assert!(!defer_until_modal_closed(
            dummy,
            0x8001,
            WPARAM(1),
            LPARAM(2)
        ));
        assert_eq!(POST_MODAL_WAKE.with(|c| c.get()), None);
    }

    #[test]
    fn defer_until_modal_closed_coalesces_and_drains_on_outermost_drop() {
        let _lock = lock_modal_stack();
        POST_MODAL_WAKE.with(|c| c.set(None));
        let outer_hwnd = message_only_window();
        let inner_hwnd = message_only_window();
        let wake_target = HWND(0x2000usize as *mut _);

        let outer = ActiveModalGuard::register(outer_hwnd);
        let inner = ActiveModalGuard::register(inner_hwnd);

        assert!(defer_until_modal_closed(
            wake_target,
            0x8100,
            WPARAM(10),
            LPARAM(20)
        ));
        assert!(defer_until_modal_closed(
            wake_target,
            0x8101,
            WPARAM(30),
            LPARAM(40)
        ));
        // Coalesced to the latest deferred wakeup while modals are active.
        assert_eq!(
            POST_MODAL_WAKE.with(|c| c.get()),
            Some((wake_target.0 as isize, 0x8101, 30, 40))
        );

        // Dropping inner guard must NOT drain the wake slot while outer guard is still active.
        drop(inner);
        assert_eq!(
            POST_MODAL_WAKE.with(|c| c.get()),
            Some((wake_target.0 as isize, 0x8101, 30, 40))
        );
        assert_eq!(active_modal_hwnd(), outer_hwnd.0 as isize);

        // Dropping outermost guard drains the wake slot and resets active modal to 0.
        drop(outer);
        assert_eq!(POST_MODAL_WAKE.with(|c| c.get()), None);
        assert_eq!(active_modal_hwnd(), 0);
        // SAFETY: Destroys the two windows created above.
        unsafe {
            let _ = DestroyWindow(outer_hwnd);
            let _ = DestroyWindow(inner_hwnd);
        }
    }

    #[test]
    fn a_dialog_over_settings_is_owned_by_it_and_blocks_it() {
        use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
        let _lock = lock_modal_stack();
        // Never shown. Not message-only: those have no owner.
        // SAFETY: Hidden windows of a system class, destroyed below.
        let hidden_popup = || unsafe {
            CreateWindowExW(
                Default::default(),
                windows::core::w!("STATIC"),
                windows::core::w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )
            .unwrap()
        };
        let settings_hwnd = hidden_popup();
        let editor_hwnd = hidden_popup();
        let enabled = |hwnd| unsafe { IsWindowEnabled(hwnd).as_bool() };

        let settings = ActiveModalGuard::register(settings_hwnd);
        assert!(enabled(settings_hwnd));
        let editor = ActiveModalGuard::register(editor_hwnd);
        // SAFETY: Read-only query of a live window.
        assert_eq!(
            unsafe { GetWindow(editor_hwnd, GW_OWNER) }.unwrap(),
            settings_hwnd
        );
        assert!(!enabled(settings_hwnd));
        assert!(enabled(editor_hwnd));
        drop(editor);
        assert!(enabled(settings_hwnd), "Settings takes input again");
        drop(settings);
        // SAFETY: Destroys the two windows created above.
        unsafe {
            let _ = DestroyWindow(editor_hwnd);
            let _ = DestroyWindow(settings_hwnd);
        }
    }

    #[test]
    fn background_shell_ticks_stay_active_during_l3_and_pause_only_for_settings() {
        assert!(should_tick_background_in_modal(false, false, true));
        assert!(!should_tick_background_in_modal(true, false, true));
        assert!(!should_tick_background_in_modal(false, true, true));
        assert!(!should_tick_background_in_modal(false, false, false));

        static CALLS: AtomicU64 = AtomicU64::new(0);
        fn mock_anim() -> bool {
            true
        }
        fn mock_step() -> bool {
            CALLS.fetch_add(1, Ordering::Relaxed);
            true
        }
        CALLS.store(0, Ordering::Relaxed);
        register_bg_shell_tick(mock_anim, mock_step);
        set_bg_shell_ticks_paused(false);
        assert!(is_bg_shell_animating());
        assert!(step_bg_shell_frame());
        assert_eq!(CALLS.load(Ordering::Relaxed), 1);

        // Settings-only pause suppresses background ticks without clearing registration.
        set_bg_shell_ticks_paused(true);
        assert!(!is_bg_shell_animating());
        assert!(!step_bg_shell_frame());
        assert_eq!(CALLS.load(Ordering::Relaxed), 1);
        set_bg_shell_ticks_paused(false);

        // Regression: the background shell keeps stepping while the popup itself animates.
        CALLS.store(0, Ordering::Relaxed);
        let popup_frames = std::cell::Cell::new(0_u32);
        run_modal_frame_loop(
            || (popup_frames.get() >= 3, true),
            || {
                popup_frames.set(popup_frames.get() + 1);
                true
            },
        );
        assert_eq!(popup_frames.get(), 3);
        assert_eq!(CALLS.load(Ordering::Relaxed), 3);
        clear_bg_shell_tick();
    }

    #[test]
    fn mouse_move_coalescer_keeps_latest_per_hwnd_and_preserves_event_order() {
        let m = WM_MOUSEMOVE;
        let down = WM_LBUTTONDOWN;
        let up = WM_LBUTTONUP;
        let batch = vec![
            (1, m, 10, 10),
            (1, m, 20, 20),
            (1, m, 30, 30),
            (1, down, 30, 30),
            (1, m, 40, 40),
            (2, m, 5, 5),
            (2, m, 8, 9),
            (1, up, 40, 40),
        ];
        assert_eq!(
            coalesce_mouse_move_batch(&batch),
            vec![
                (1, m, 30, 30),
                (1, down, 30, 30),
                (1, m, 40, 40),
                (2, m, 8, 9),
                (1, up, 40, 40),
            ]
        );
    }

    const TEST_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

    #[test]
    fn hook_thread_stops_and_removes_its_hook() {
        let (removed_tx, removed) = std::sync::mpsc::channel();
        let thread = HookThread::spawn(
            "glass-test-hook",
            TEST_WAIT,
            || Ok(HHOOK::default()),
            move |_| removed_tx.send(()).unwrap(),
        )
        .expect("the thread answers in time");
        thread.stop();
        assert!(removed.try_recv().is_ok(), "stop waits for the removal");
    }

    /// The UI thread must not wait for a thread that starts late, and that thread must not stay
    /// behind with a hook of its own.
    #[test]
    fn late_hook_thread_is_abandoned_and_cleans_up() {
        let (go_tx, go) = std::sync::mpsc::channel::<()>();
        let (removed_tx, removed) = std::sync::mpsc::channel();
        let thread = HookThread::spawn(
            "glass-test-hook",
            std::time::Duration::from_millis(10),
            move || {
                // Installed only after the caller has given up.
                go.recv().unwrap();
                Ok(HHOOK::default())
            },
            move |_| removed_tx.send(()).unwrap(),
        );
        assert!(thread.is_none());
        go_tx.send(()).unwrap();
        assert!(removed.recv_timeout(TEST_WAIT).is_ok());
    }

    #[test]
    fn failed_hook_install_is_reported() {
        let thread = HookThread::spawn(
            "glass-test-hook",
            TEST_WAIT,
            || {
                Err(windows::core::Error::from(
                    windows::Win32::Foundation::E_FAIL,
                ))
            },
            |_| panic!("there is nothing to remove"),
        );
        assert!(thread.is_none());
    }
}
