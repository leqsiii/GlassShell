//! Non-swallowing solo `Win`-key tap detector for opening the GlassShell Start/Launcher Menu.
//!
//! Safety invariants:
//! - Installs `WH_KEYBOARD_LL` ONLY while explicitly enabled (`0` hooks when OFF).
//! - **NEVER swallows `VK_LWIN` / `VK_RWIN` down or up**: `CallNextHookEx` ALWAYS executes, so the
//!   Windows key can never get stuck down and all native chords (`Win+E/R/D/L/Tab/Shift+S/Arrows/
//!   Space/Ctrl+Alt+C`) work 100% natively.
//! - Uses a lock-free atomic state machine (`catch_unwind` -> `CallNextHookEx`).
//! - Checks fast non-RPC fullscreen bounds AND foreground process elevation (UIPI) before sending
//!   the masked `0xE8` cancel tap so elevated apps never produce a double Start + GlassShell menu.

use std::mem::size_of;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{
    OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_CONTROL, VK_LBUTTON, VK_LWIN, VK_MBUTTON, VK_MENU, VK_N, VK_P, VK_RBUTTON,
    VK_RWIN, VK_SHIFT, VK_XBUTTON1, VK_XBUTTON2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, IsWindow, IsZoomed, PostMessageW, GWL_STYLE, HHOOK, KBDLLHOOKSTRUCT,
    LLKHF_INJECTED, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use glass_win_shell::windows_tracker::is_plain_maximized_window;

use crate::input_hooks::{self, HookProc, Slot};

/// Posted asynchronously to the registered target HWND on a confirmed solo physical `Win` tap.
pub const WM_APP_WIN_KEY_MENU: u32 = WM_APP + 255;

/// Sentinel `dwExtraInfo` tag stamped on GlassShell's own `0xE8` Start-Menu suppression tap.
const GLASS_WIN_MASK_TAG: usize = 0x4753_574D;

/// Maximum press-to-release duration (ms) recognized as a solo `Win` tap.
const WIN_TAP_MAX_MS: u32 = 1_200;
/// Minimum interval (ms) between consecutive dispatched solo `Win`-key toggles to absorb hardware bounce.
const WIN_TRIGGER_DEBOUNCE_MS: u32 = 140;

/// Posted to the target HWND when a physical `Win+P` was taken over from Windows.
pub const WM_APP_WIN_P: u32 = WM_APP + 256;
/// The same for `Win+N`.
pub const WM_APP_WIN_N: u32 = WM_APP + 258;

static WIN_MENU_ENABLED: AtomicBool = AtomicBool::new(false);

/// A `Win` chord taken over from Windows.
struct Takeover {
    key: VIRTUAL_KEY,
    msg: u32,
    enabled: AtomicBool,
    /// Whether we can answer at this moment. Called in the hook: must not wait.
    ready: fn() -> bool,
    /// Set between a swallowed press and its release.
    held: AtomicBool,
}

impl Takeover {
    const fn new(key: VIRTUAL_KEY, msg: u32, ready: fn() -> bool) -> Self {
        Self {
            key,
            msg,
            ready,
            enabled: AtomicBool::new(false),
            held: AtomicBool::new(false),
        }
    }
}

static WIN_P: Takeover = Takeover::new(VK_P, WM_APP_WIN_P, || true);
static WIN_N: Takeover = Takeover::new(
    VK_N,
    WM_APP_WIN_N,
    glass_win_shell::notification_bridge_works,
);
static WIN_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static WIN_FULLSCREEN_SUPPRESSED: AtomicBool = AtomicBool::new(false);
static WIN_SESSION_LOCKED: AtomicBool = AtomicBool::new(false);
static WIN_ARMED_VK: AtomicU32 = AtomicU32::new(0);
static WIN_CANCELLED: AtomicBool = AtomicBool::new(false);
static WIN_DOWN_TICK_MS: AtomicU32 = AtomicU32::new(0);
static WIN_LAST_TRIGGER_VALID: AtomicBool = AtomicBool::new(false);
static WIN_LAST_TRIGGER_TICK_MS: AtomicU32 = AtomicU32::new(0);

fn should_accept_trigger_debounced(
    prev_valid: bool,
    prev_ms: u32,
    now_ms: u32,
    min_gap_ms: u32,
) -> bool {
    !prev_valid || now_ms.wrapping_sub(prev_ms) >= min_gap_ms
}

/// Pure state snapshot for unit-testing [`eval_win_key_event`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WinKeyState {
    pub armed_vk: u32,
    pub cancelled: bool,
    pub down_tick_ms: u32,
}

/// Pure event input passed to [`eval_win_key_event`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinKeyEventInput {
    pub vk: u32,
    pub is_down: bool,
    pub is_up: bool,
    pub injected: bool,
    pub extra_info: usize,
    pub time_ms: u32,
    pub other_mod_or_mouse_down: bool,
    pub session_locked: bool,
    pub fullscreen_suppressed: bool,
}

/// Outcome of [`eval_win_key_event`]. The hook always calls `CallNextHookEx` regardless.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinKeyAction {
    PassThrough,
    TriggerMenu,
}

/// Pure, lock-free state transition helper for the solo `Win`-key tap detector.
pub fn eval_win_key_event(state: &mut WinKeyState, ev: WinKeyEventInput) -> WinKeyAction {
    // Immediate pass-through for our own synthetic 0xE8 Start-Menu mask tap.
    if ev.extra_info == GLASS_WIN_MASK_TAG {
        return WinKeyAction::PassThrough;
    }

    let is_win = ev.vk == VK_LWIN.0 as u32 || ev.vk == VK_RWIN.0 as u32;
    if !is_win {
        // Any non-Win key (physical or non-self injected) cancels any pending solo Win tap.
        if state.armed_vk != 0 || ev.is_down {
            state.cancelled = true;
        }
        return WinKeyAction::PassThrough;
    }

    // External injected Win keys must never arm a solo tap; cancel any in-flight tap instead.
    if ev.injected {
        if state.armed_vk != 0 {
            state.cancelled = true;
        }
        return WinKeyAction::PassThrough;
    }

    if ev.is_down {
        if state.armed_vk == ev.vk {
            // Auto-repeat for the same physical Win key: preserve original timestamp & cancel flag.
            return WinKeyAction::PassThrough;
        }
        if state.armed_vk != 0 || ev.other_mod_or_mouse_down {
            // Chorded with the opposite Win key, another modifier, or a mouse button.
            if state.armed_vk == 0 {
                state.armed_vk = ev.vk;
                state.down_tick_ms = ev.time_ms;
            }
            state.cancelled = true;
            return WinKeyAction::PassThrough;
        }
        state.armed_vk = ev.vk;
        state.cancelled = false;
        state.down_tick_ms = ev.time_ms;
        return WinKeyAction::PassThrough;
    }

    if ev.is_up && state.armed_vk == ev.vk {
        let elapsed = ev.time_ms.wrapping_sub(state.down_tick_ms);
        let should_trigger = !state.cancelled
            && elapsed <= WIN_TAP_MAX_MS
            && !ev.session_locked
            && !ev.fullscreen_suppressed
            && !ev.other_mod_or_mouse_down;
        state.armed_vk = 0;
        state.cancelled = false;
        state.down_tick_ms = 0;
        return if should_trigger {
            WinKeyAction::TriggerMenu
        } else {
            WinKeyAction::PassThrough
        };
    }

    WinKeyAction::PassThrough
}

fn reset_tap_state() {
    // A release lost on the secure desktop must not swallow the next `P`.
    WIN_P.held.store(false, Ordering::Release);
    WIN_N.held.store(false, Ordering::Release);
    WIN_ARMED_VK.store(0, Ordering::Release);
    WIN_CANCELLED.store(false, Ordering::Release);
    WIN_DOWN_TICK_MS.store(0, Ordering::Release);
    WIN_LAST_TRIGGER_VALID.store(false, Ordering::Release);
    WIN_LAST_TRIGGER_TICK_MS.store(0, Ordering::Release);
}

#[inline]
unsafe fn vk_down(vk: VIRTUAL_KEY) -> bool {
    (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0
}

unsafe fn any_mod_or_mouse_down() -> bool {
    vk_down(VK_CONTROL)
        || vk_down(VK_MENU)
        || vk_down(VK_SHIFT)
        || vk_down(VK_LBUTTON)
        || vk_down(VK_RBUTTON)
        || vk_down(VK_MBUTTON)
        || vk_down(VK_XBUTTON1)
        || vk_down(VK_XBUTTON2)
}

unsafe fn send_win_menu_mask() {
    let mask_vk = VIRTUAL_KEY(0xE8);
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: mask_vk,
                    dwExtraInfo: GLASS_WIN_MASK_TAG,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: mask_vk,
                    dwFlags: KEYEVENTF_KEYUP,
                    dwExtraInfo: GLASS_WIN_MASK_TAG,
                    ..Default::default()
                },
            },
        },
    ];
    let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
}

/// Fast non-RPC fullscreen check using only cached Win32 window/monitor rects.
unsafe fn is_foreground_fullscreen_fast(fg: HWND) -> bool {
    if fg.0.is_null() {
        return false;
    }
    let mut pid = 0u32;
    GetWindowThreadProcessId(fg, Some(&mut pid));
    if pid == 0 || pid == std::process::id() {
        return false;
    }
    let mut cls_buf = [0u16; 64];
    let n = GetClassNameW(fg, &mut cls_buf);
    if n > 0 {
        let cls = String::from_utf16_lossy(&cls_buf[..n as usize]);
        if matches!(
            cls.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }
    }
    let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
    if hmon.0.is_null() {
        return false;
    }
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
        return false;
    }
    let mut rc = RECT::default();
    if GetWindowRect(fg, &mut rc).is_err() {
        return false;
    }
    let mr = mi.rcMonitor;
    rc.left <= mr.left
        && rc.top <= mr.top
        && rc.right >= mr.right
        && rc.bottom >= mr.bottom
        && !is_plain_maximized_window(
            GetWindowLongW(fg, GWL_STYLE) as u32,
            IsZoomed(fg).as_bool(),
            rc,
            mr,
        )
}

/// Returns `true` when the foreground window belongs to a different process that is elevated
/// (or inaccessible due to UIPI), preventing synthetic `SendInput` mismatch / double Start menus.
pub(crate) unsafe fn is_foreground_elevated_other_process(fg: HWND) -> bool {
    if fg.0.is_null() {
        return false;
    }
    let mut fg_pid = 0u32;
    GetWindowThreadProcessId(fg, Some(&mut fg_pid));
    if fg_pid == 0 || fg_pid == std::process::id() {
        return false;
    }
    let Ok(proc_h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, fg_pid) else {
        return true;
    };
    let mut token = HANDLE::default();
    let tok_ok = OpenProcessToken(proc_h, TOKEN_QUERY, &mut token).is_ok();
    let _ = CloseHandle(proc_h);
    if !tok_ok {
        return true;
    }
    let mut elev = TOKEN_ELEVATION::default();
    let mut ret_len = 0u32;
    let info_ok = GetTokenInformation(
        token,
        TokenElevation,
        Some(&mut elev as *mut TOKEN_ELEVATION as *mut core::ffi::c_void),
        size_of::<TOKEN_ELEVATION>() as u32,
        &mut ret_len,
    )
    .is_ok();
    let _ = CloseHandle(token);
    if !info_ok {
        return true;
    }
    elev.TokenIsElevated != 0
}

/// Takes `chord` (no other modifiers) over from Windows. `true` means "swallow this event":
/// the press, its auto-repeats and the release.
unsafe fn take_chord(chord: &Takeover, kb: &KBDLLHOOKSTRUCT, is_down: bool) -> bool {
    if kb.vkCode != chord.key.0 as u32 || (kb.flags.0 & LLKHF_INJECTED.0) != 0 {
        return false;
    }
    if !is_down {
        return chord.held.swap(false, Ordering::AcqRel);
    }
    if chord.held.load(Ordering::Acquire) {
        return true;
    }
    if !chord.enabled.load(Ordering::Acquire)
        || !(chord.ready)()
        || !(vk_down(VK_LWIN) || vk_down(VK_RWIN))
        || vk_down(VK_CONTROL)
        || vk_down(VK_MENU)
        || vk_down(VK_SHIFT)
        || WIN_SESSION_LOCKED.load(Ordering::Acquire)
        || WIN_FULLSCREEN_SUPPRESSED.load(Ordering::Acquire)
        || is_foreground_fullscreen_fast(GetForegroundWindow())
    {
        return false;
    }
    let target = HWND(WIN_TARGET_HWND.load(Ordering::Acquire) as *mut _);
    if !IsWindow(target).as_bool() || PostMessageW(target, chord.msg, WPARAM(0), LPARAM(0)).is_err()
    {
        return false;
    }
    chord.held.store(true, Ordering::Release);
    // Without another key in between, releasing `Win` would open Start.
    send_win_menu_mask();
    true
}

unsafe extern "system" fn win_key_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let mut swallow = false;
    let _ = catch_unwind(AssertUnwindSafe(|| unsafe {
        if code < 0 || lparam.0 == 0 {
            return;
        }
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let msg = wparam.0 as u32;
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        if !is_down && !is_up {
            return;
        }

        let mut state = WinKeyState {
            armed_vk: WIN_ARMED_VK.load(Ordering::Acquire),
            cancelled: WIN_CANCELLED.load(Ordering::Acquire),
            down_tick_ms: WIN_DOWN_TICK_MS.load(Ordering::Acquire),
        };
        let ev = WinKeyEventInput {
            vk: kb.vkCode,
            is_down,
            is_up,
            injected: (kb.flags.0 & LLKHF_INJECTED.0) != 0,
            extra_info: kb.dwExtraInfo,
            time_ms: kb.time,
            other_mod_or_mouse_down: any_mod_or_mouse_down(),
            session_locked: WIN_SESSION_LOCKED.load(Ordering::Acquire),
            fullscreen_suppressed: WIN_FULLSCREEN_SUPPRESSED.load(Ordering::Acquire),
        };
        let action = eval_win_key_event(&mut state, ev);
        WIN_ARMED_VK.store(state.armed_vk, Ordering::Release);
        WIN_CANCELLED.store(state.cancelled, Ordering::Release);
        WIN_DOWN_TICK_MS.store(state.down_tick_ms, Ordering::Release);

        swallow = take_chord(&WIN_P, kb, is_down) || take_chord(&WIN_N, kb, is_down);

        if action == WinKeyAction::TriggerMenu && WIN_MENU_ENABLED.load(Ordering::Acquire) {
            let prev_valid = WIN_LAST_TRIGGER_VALID.load(Ordering::Acquire);
            let prev_ms = WIN_LAST_TRIGGER_TICK_MS.load(Ordering::Acquire);
            if should_accept_trigger_debounced(
                prev_valid,
                prev_ms,
                kb.time,
                WIN_TRIGGER_DEBOUNCE_MS,
            ) {
                let fg = GetForegroundWindow();
                if !is_foreground_fullscreen_fast(fg) && !is_foreground_elevated_other_process(fg) {
                    let target_raw = WIN_TARGET_HWND.load(Ordering::Acquire);
                    if target_raw != 0 {
                        let target = HWND(target_raw as *mut _);
                        // Posted first: Windows keeps its own Start when the tap cannot reach us.
                        if IsWindow(target).as_bool()
                            && PostMessageW(target, WM_APP_WIN_KEY_MENU, WPARAM(0), LPARAM(0))
                                .is_ok()
                        {
                            WIN_LAST_TRIGGER_VALID.store(true, Ordering::Release);
                            WIN_LAST_TRIGGER_TICK_MS.store(kb.time, Ordering::Release);
                            send_win_menu_mask();
                        }
                    }
                }
            }
        }
    }));
    if swallow {
        return LRESULT(1);
    }
    // INVARIANT: `VK_LWIN`/`VK_RWIN` always pass through, so they can never get stuck down.
    unsafe { CallNextHookEx(HHOOK::default(), code, wparam, lparam) }
}

/// Enables or completely disables the solo `Win`-key tap hook (`0` hooks when OFF).
pub fn set_win_key_menu_enabled(enabled: bool, target_hwnd: isize) {
    WIN_MENU_ENABLED.store(enabled, Ordering::Release);
    sync_win_key_hook(target_hwnd);
}

/// Takes `Win+P` over from Windows, or gives it back.
pub fn set_win_p_enabled(enabled: bool, target_hwnd: isize) {
    WIN_P.enabled.store(enabled, Ordering::Release);
    sync_win_key_hook(target_hwnd);
}

/// Takes `Win+N` over from Windows, or gives it back.
pub fn set_win_n_enabled(enabled: bool, target_hwnd: isize) {
    WIN_N.enabled.store(enabled, Ordering::Release);
    sync_win_key_hook(target_hwnd);
}

/// The hook exists only while one of its features is on.
fn sync_win_key_hook(target_hwnd: isize) {
    let wanted = WIN_MENU_ENABLED.load(Ordering::Acquire)
        || WIN_P.enabled.load(Ordering::Acquire)
        || WIN_N.enabled.load(Ordering::Acquire);
    if !wanted || target_hwnd == 0 {
        destroy_win_key_hook();
        return;
    }
    WIN_TARGET_HWND.store(target_hwnd, Ordering::Release);
    if input_hooks::is_set(Slot::WinKey) {
        return;
    }
    reset_tap_state();
    input_hooks::set(Slot::WinKey, Some(win_key_ll_proc as HookProc));
}

/// Suppresses or re-enables solo `Win`-key menu interception during fullscreen games/apps.
pub fn set_win_key_fullscreen_suppressed(suppressed: bool) {
    WIN_FULLSCREEN_SUPPRESSED.store(suppressed, Ordering::Release);
    if suppressed {
        cancel_pending_win_key_tap();
    }
}

/// Updates session-lock suppression state and resets armed/cancelled tap tracking.
pub fn set_win_key_session_locked(locked: bool) {
    WIN_SESSION_LOCKED.store(locked, Ordering::Release);
    reset_tap_state();
}

/// Cancels any pending solo `Win`-key tap (e.g. when a PowerTools `Win+*` hotkey matches).
pub fn cancel_pending_win_key_tap() {
    WIN_CANCELLED.store(true, Ordering::Release);
}

/// Unhooks the solo `Win`-key keyboard hook and resets all atomic state.
pub fn destroy_win_key_hook() {
    WIN_TARGET_HWND.store(0, Ordering::Release);
    reset_tap_state();
    input_hooks::set(Slot::WinKey, None);
}

#[cfg(test)]
mod tests {
    use super::*;

    const LWIN: u32 = VK_LWIN.0 as u32;
    const RWIN: u32 = VK_RWIN.0 as u32;
    const KEY_E: u32 = b'E' as u32;
    const KEY_L: u32 = b'L' as u32;
    const KEY_S: u32 = b'S' as u32;

    fn ev(vk: u32, down: bool, time_ms: u32) -> WinKeyEventInput {
        WinKeyEventInput {
            vk,
            is_down: down,
            is_up: !down,
            injected: false,
            extra_info: 0,
            time_ms,
            other_mod_or_mouse_down: false,
            session_locked: false,
            fullscreen_suppressed: false,
        }
    }

    #[test]
    fn solo_tap_triggers_menu_for_lwin_and_rwin() {
        let mut st = WinKeyState::default();
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, true, 1000)),
            WinKeyAction::PassThrough
        );
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, false, 1140)),
            WinKeyAction::TriggerMenu
        );

        assert_eq!(
            eval_win_key_event(&mut st, ev(RWIN, true, 2000)),
            WinKeyAction::PassThrough
        );
        assert_eq!(
            eval_win_key_event(&mut st, ev(RWIN, false, 2090)),
            WinKeyAction::TriggerMenu
        );
    }

    #[test]
    fn win_e_and_win_shift_s_cancel_menu_trigger() {
        let mut st = WinKeyState::default();
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, true, 100)),
            WinKeyAction::PassThrough
        );
        assert_eq!(
            eval_win_key_event(&mut st, ev(KEY_E, true, 130)),
            WinKeyAction::PassThrough
        );
        assert_eq!(
            eval_win_key_event(&mut st, ev(KEY_E, false, 180)),
            WinKeyAction::PassThrough
        );
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, false, 210)),
            WinKeyAction::PassThrough
        );

        let mut shift_ev = ev(KEY_S, true, 540);
        shift_ev.other_mod_or_mouse_down = true;
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, true, 500)),
            WinKeyAction::PassThrough
        );
        assert_eq!(
            eval_win_key_event(&mut st, shift_ev),
            WinKeyAction::PassThrough
        );
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, false, 600)),
            WinKeyAction::PassThrough
        );
    }

    #[test]
    fn ctrl_win_and_mouse_chord_do_not_trigger() {
        let mut st = WinKeyState::default();
        let mut down = ev(LWIN, true, 100);
        down.other_mod_or_mouse_down = true;
        assert_eq!(eval_win_key_event(&mut st, down), WinKeyAction::PassThrough);
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, false, 180)),
            WinKeyAction::PassThrough
        );
    }

    #[test]
    fn key_repeat_hold_preserves_down_tick_and_timeout_blocks_trigger() {
        let mut st = WinKeyState::default();
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, true, 1000)),
            WinKeyAction::PassThrough
        );
        // Repeated WM_KEYDOWN while held must NOT reset timestamp.
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, true, 1900)),
            WinKeyAction::PassThrough
        );
        assert_eq!(st.down_tick_ms, 1000);
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, false, 2201)),
            WinKeyAction::PassThrough
        );

        // Exactly at 1200 ms boundary still triggers.
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, true, 3000)),
            WinKeyAction::PassThrough
        );
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, false, 4200)),
            WinKeyAction::TriggerMenu
        );

        // Tick wraparound near u32::MAX works properly.
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, true, u32::MAX - 100)),
            WinKeyAction::PassThrough
        );
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, false, 50)),
            WinKeyAction::TriggerMenu
        );
    }

    #[test]
    fn win_l_lock_reset_and_fullscreen_suppress() {
        let mut st = WinKeyState::default();
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, true, 10)),
            WinKeyAction::PassThrough
        );
        assert_eq!(
            eval_win_key_event(&mut st, ev(KEY_L, true, 30)),
            WinKeyAction::PassThrough
        );
        let mut up_locked = ev(LWIN, false, 80);
        up_locked.session_locked = true;
        assert_eq!(
            eval_win_key_event(&mut st, up_locked),
            WinKeyAction::PassThrough
        );

        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, true, 200)),
            WinKeyAction::PassThrough
        );
        let mut up_fs = ev(LWIN, false, 260);
        up_fs.fullscreen_suppressed = true;
        assert_eq!(
            eval_win_key_event(&mut st, up_fs),
            WinKeyAction::PassThrough
        );
    }

    #[test]
    fn injected_key_cancels_and_self_tag_passes_through_untouched() {
        let mut st = WinKeyState::default();
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, true, 100)),
            WinKeyAction::PassThrough
        );

        // Self-tagged 0xE8 event must NOT disturb state.
        let mut self_ev = ev(0xE8, true, 120);
        self_ev.injected = true;
        self_ev.extra_info = GLASS_WIN_MASK_TAG;
        assert_eq!(
            eval_win_key_event(&mut st, self_ev),
            WinKeyAction::PassThrough
        );
        assert!(!st.cancelled);

        // Non-self injected key cancels pending tap.
        let mut inj = ev(KEY_E, true, 140);
        inj.injected = true;
        assert_eq!(eval_win_key_event(&mut st, inj), WinKeyAction::PassThrough);
        assert_eq!(
            eval_win_key_event(&mut st, ev(LWIN, false, 180)),
            WinKeyAction::PassThrough
        );

        // External injected Win key cannot arm a solo tap.
        let mut inj_win_down = ev(LWIN, true, 300);
        inj_win_down.injected = true;
        assert_eq!(
            eval_win_key_event(&mut st, inj_win_down),
            WinKeyAction::PassThrough
        );
        assert_eq!(st.armed_vk, 0);
        let mut inj_win_up = ev(LWIN, false, 350);
        inj_win_up.injected = true;
        assert_eq!(
            eval_win_key_event(&mut st, inj_win_up),
            WinKeyAction::PassThrough
        );
    }

    #[test]
    fn trigger_debounce_blocks_rapid_bounce_and_handles_wraparound() {
        assert!(should_accept_trigger_debounced(false, 0, 50, 140));
        assert!(!should_accept_trigger_debounced(true, 1000, 1139, 140));
        assert!(should_accept_trigger_debounced(true, 1000, 1140, 140));
        assert!(!should_accept_trigger_debounced(
            true,
            u32::MAX - 50,
            20,
            140
        ));
        assert!(should_accept_trigger_debounced(
            true,
            u32::MAX - 50,
            120,
            140
        ));
    }
}
