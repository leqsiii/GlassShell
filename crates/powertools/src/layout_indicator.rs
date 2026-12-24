//! Zero-idle transient Keyboard Layout Indicator (click-through topmost pill).
//!
//! - Strictly transient: NEVER stays permanently lit on screen. Flashes on layout switches
//!   (`Alt+Shift` / `Ctrl+Shift` / `Win+Space` / foreground switch) for ~1.35 s, fading cleanly
//!   with macOS spring physics and releasing its `GfxSurface` + trimming GPU memory on hide.
//! - Click-through over ALL windows: `WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE`.
//!   When `show_over_fullscreen` is enabled (persisted via legacy TOML key `layout_always_on_top`),
//!   flashes appear even above Launchpad and fullscreen games/apps.
//! - Notification-zone anchoring & live banner dodging: rests at the exact notification zone
//!   (`TopRight`, `TopCenter`, or `BottomCenter`) and smoothly spring-glides out of the way
//!   whenever a Notification Banner or Media Banner is visible, gliding back once it dismisses.
//! - Hook discipline: installs `WH_KEYBOARD_LL` ONLY for the flash or the switch assist.
//!   Both off => 0 hooks, 0 timers, 0 HWNDs, 0 RAM.
//! - Switch assist (`switch_assist`): after the layout shortcut chosen in Windows it checks that
//!   the layout changed and asks for the switch itself when Windows missed it.
//! - Routing: when `glass_island_enabled` is true, layout switch flashes route straight into
//!   Glass Island instead of spawning a separate flash pill.

use crate::glass_island::glass_island_flash_layout;
use crate::input_hooks;
use crate::layout_chord::{self, ChordKey, ChordStep, ChordTracker};
use crate::toast::{
    current_routing_context, emit_system_status, resolve_notification_route,
    wake_overlay_frame_clock, NotificationChannel, NotificationRouteTarget, StatusEventKind,
    StatusNoticePayload,
};
use glass_core::logging::log_msg;
use glass_core::{LogLevel, NotificationBannerPosition, SemanticBadgeTone, Spring, ThemeConfig};
use glass_gfx::{
    color_with_alpha, dpi_from_wm_dpichanged, draw_specular_rim, draw_vec_keyboard,
    floating_card_palette, is_windows_11_or_newer, monitor_from_cursor, monitor_from_window,
    semantic_icon_badge_colors, DesignTokens, FontWeight, FrameClock, GfxSurface,
    GlassBackdropWindow, RoundedBlurBackdrop, TextAlign, REDUCED_MOTION_FADE_MS,
};
use glass_win_shell::get_keyboard_layout_code;
use glass_win_shell::keyboard_layout::{
    foreground_input_target, hides_its_layout, next_keyboard_layout, request_keyboard_layout,
    InputTarget, LayoutChord, LayoutHotkeys,
};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ROUNDED_RECT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL,
    VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetForegroundWindow, IsWindow,
    IsWindowVisible, KillTimer, PostMessageW, RegisterClassExW, SetTimer, SetWindowPos, ShowWindow,
    HMENU, HWND_TOPMOST, KBDLLHOOKSTRUCT, LLKHF_INJECTED, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE,
    SW_SHOWNOACTIVATE, WM_APP, WM_DPICHANGED, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

/// Async notification posted from the low-level hook when a layout-switch chord completes.
pub const WM_APP_CHECK_LAYOUT: u32 = WM_APP + 246;
/// Async notification posted when an active Notification banner, Media banner, or Floating Island changes bounds.
pub const WM_APP_LAYOUT_OBSTACLES: u32 = WM_APP + 248;
/// Posted from the low-level hook with a finished layout shortcut: `pack_chord` and the layout
/// (`HKL`) that was active before it.
const WM_APP_LAYOUT_CHORD: u32 = WM_APP + 257;

const TIMER_LAYOUT_HIDE: usize = 531;
const TIMER_LAYOUT_DEBOUNCE: usize = 532;
const TIMER_LAYOUT_COOLDOWN: usize = 533;
const TIMER_LAYOUT_ASSIST: usize = 534;
/// The first request goes to the focused control, the second to its window.
const ASSIST_ATTEMPTS: u8 = 2;
/// Scan code of the key left of `1`; its virtual key depends on the layout.
const GRAVE_SCAN_CODE: u32 = 0x29;
const FLASH_DURATION_MS: u32 = 1_350;
const DEBOUNCE_DELAY_MS: u32 = 90;
const LAYOUT_COOLDOWN_MS: u32 = 12_000;
const BASE_PILL_W_DIP: f32 = 74.0;
const BASE_PILL_H_DIP: f32 = 34.0;
const SHADOW_PAD_X: f32 = 4.0;
const SHADOW_PAD_TOP: f32 = 4.0;
const SHADOW_PAD_BOT: f32 = 6.0;
const EDGE_MARGIN_DIP: f32 = 14.0;
const OBSTACLE_GAP_DIP: f32 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerObstacleSource {
    NotificationBanner,
    MediaBanner,
    GlassIsland,
}

#[derive(Debug, Clone)]
pub struct LayoutIndicatorConfig {
    pub flash_enabled: bool,
    /// Repeats the switch when Windows missed its layout shortcut.
    pub switch_assist: bool,
    /// When `true`, flashes the click-through pill above fullscreen apps, Launchpad, and games.
    pub show_over_fullscreen: bool,
    pub hide_fullscreen: bool,
    pub glass_island_enabled: bool,
    pub banner_position: NotificationBannerPosition,
    pub theme: ThemeConfig,
    pub rtl: bool,
}

struct LayoutIndicatorHost {
    coord_hwnd: HWND,
    pill_hwnd: HWND,
    comp_blur: Option<RoundedBlurBackdrop>,
    backdrop: Option<GlassBackdropWindow>,
    surface: Option<GfxSurface>,
    dpi: f32,
    cfg: LayoutIndicatorConfig,
    tokens: DesignTokens,
    backdrop_luma: Option<glass_core::BackdropLuma>,
    theme: ThemeConfig,
    last_code: String,
    fullscreen_hidden: bool,
    flash_active: bool,
    was_visible: bool,
    pos_x: Spring,
    pos_y: Spring,
    opacity: Spring,
    pos_initialized: bool,
    frame_clock: FrameClock,
}

static LAYOUT_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static LAYOUT_HOOK_ENABLED: AtomicBool = AtomicBool::new(false);
static WIN_SPACE_ARMED: AtomicBool = AtomicBool::new(false);
static LAYOUT_ASSIST_ENABLED: AtomicBool = AtomicBool::new(false);
/// Window that had the focus when the shortcut went down; written before its message is posted.
static CHORD_WINDOW: AtomicIsize = AtomicIsize::new(0);
static BANNER_OBSTACLES: Mutex<[Option<RECT>; 3]> = Mutex::new([None, None, None]);
static LAYOUT_CHANGE_CB: Mutex<Option<Box<dyn Fn() + Send + Sync>>> = Mutex::new(None);

/// Registers an async callback fired whenever a keyboard layout switch is detected,
/// allowing the Top Bar layout badge to update immediately without background polling.
pub fn set_layout_change_callback(cb: Option<Box<dyn Fn() + Send + Sync>>) {
    if let Ok(mut g) = LAYOUT_CHANGE_CB.lock() {
        *g = cb;
    }
}

thread_local! {
    static LAYOUT_HOST: RefCell<Option<LayoutIndicatorHost>> = const { RefCell::new(None) };
    static LAYOUT_CLASS_REG: RefCell<bool> = const { RefCell::new(false) };
    /// Hook thread: the shortcut being pressed and where it started.
    static CHORD: Cell<(ChordTracker, Option<InputTarget>)> =
        const { Cell::new((ChordTracker::new(), None)) };
    /// UI thread: the switch waiting for its check.
    static PENDING_SWITCH: Cell<Option<PendingSwitch>> = const { Cell::new(None) };
}

/// Reports the live screen bounds of an active banner so the layout pill smoothly dodges it.
/// Never borrows `LAYOUT_HOST` synchronously; wakes the UI coordinator via `PostMessageW`.
pub fn report_banner_obstacle(source: BannerObstacleSource, rect: Option<RECT>) {
    let idx = match source {
        BannerObstacleSource::NotificationBanner => 0,
        BannerObstacleSource::MediaBanner => 1,
        BannerObstacleSource::GlassIsland => 2,
    };
    let changed = if let Ok(mut g) = BANNER_OBSTACLES.lock() {
        let prev = g[idx];
        let same = match (prev, rect) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.left == b.left && a.top == b.top && a.right == b.right && a.bottom == b.bottom
            }
            _ => false,
        };
        if !same {
            g[idx] = rect;
        }
        !same
    } else {
        false
    };
    if changed {
        let raw = LAYOUT_TARGET_HWND.load(Ordering::Acquire);
        if raw != 0 {
            let hwnd = HWND(raw as *mut _);
            unsafe {
                if IsWindow(hwnd).as_bool() {
                    let _ = PostMessageW(hwnd, WM_APP_LAYOUT_OBSTACLES, WPARAM(0), LPARAM(0));
                }
            }
        }
    }
}

/// Returns the live screen bounding rects of all active banner obstacles (Island, MediaBanner,
/// NotificationBanner) so floating banners never collide with one another.
pub fn current_banner_obstacles() -> Vec<RECT> {
    current_obstacles()
}

pub(crate) fn current_obstacles_excluding(exclude: BannerObstacleSource) -> Vec<RECT> {
    let skip = exclude as usize;
    let mut out = Vec::with_capacity(2);
    if let Ok(g) = BANNER_OBSTACLES.lock() {
        for (i, slot) in g.iter().enumerate() {
            if i != skip {
                if let Some(rc) = slot {
                    out.push(*rc);
                }
            }
        }
    }
    out
}

fn current_obstacles() -> Vec<RECT> {
    let mut out = Vec::with_capacity(3);
    if let Ok(g) = BANNER_OBSTACLES.lock() {
        for slot in g.iter().flatten() {
            out.push(*slot);
        }
    }
    out
}

pub(crate) fn should_show_layout_pill(
    cfg: &LayoutIndicatorConfig,
    fullscreen_hidden: bool,
    flash_active: bool,
    opacity: f32,
) -> bool {
    if !cfg.flash_enabled || cfg.glass_island_enabled {
        return false;
    }
    if fullscreen_hidden && !cfg.show_over_fullscreen {
        return false;
    }
    flash_active || opacity > 0.02
}

#[inline]
fn rects_intersect_expanded(ax: i32, ay: i32, aw: i32, ah: i32, b: RECT, gap: i32) -> bool {
    ax < b.right + gap && ax + aw > b.left - gap && ay < b.bottom + gap && ay + ah > b.top - gap
}

/// Computes the exact notification-zone anchor for the layout pill, dodging any active
/// Notification or Media banner with at least `gap_px` clearance and clamping strictly inside
/// `work_rect`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_layout_pill_target_px(
    work_rect: RECT,
    pill_w: i32,
    pill_h: i32,
    margin_px: i32,
    extra_top_px: i32,
    dock_clear_px: i32,
    gap_px: i32,
    pos: NotificationBannerPosition,
    rtl: bool,
    obstacles: &[RECT],
) -> (i32, i32) {
    let min_x = work_rect.left + margin_px;
    let max_x = (work_rect.right - margin_px - pill_w).max(min_x);
    let min_y = work_rect.top + margin_px;
    let max_y = (work_rect.bottom - margin_px - pill_h).max(min_y);
    let clamp_pt = |x: i32, y: i32| (x.clamp(min_x, max_x), y.clamp(min_y, max_y));

    let work_cx = (work_rect.left + work_rect.right) / 2;
    let base = match pos {
        NotificationBannerPosition::TopRight => {
            let y = work_rect.top + margin_px + extra_top_px;
            if rtl {
                (work_rect.left + margin_px, y)
            } else {
                (work_rect.right - margin_px - pill_w, y)
            }
        }
        NotificationBannerPosition::TopCenter => (
            work_cx - pill_w / 2,
            work_rect.top + margin_px + extra_top_px,
        ),
        NotificationBannerPosition::BottomRight => (
            work_rect.right - margin_px - pill_w,
            work_rect.bottom - dock_clear_px - pill_h,
        ),
        NotificationBannerPosition::BottomLeft => (
            work_rect.left + margin_px,
            work_rect.bottom - dock_clear_px - pill_h,
        ),
        NotificationBannerPosition::BottomCenter => (
            work_cx - pill_w / 2,
            work_rect.bottom - dock_clear_px - pill_h,
        ),
    };
    let (bx, by) = clamp_pt(base.0, base.1);

    let collides_any = |x: i32, y: i32| -> bool {
        obstacles
            .iter()
            .any(|&ob| rects_intersect_expanded(x, y, pill_w, pill_h, ob, gap_px))
    };

    if !collides_any(bx, by) {
        return (bx, by);
    }

    let mut u_left = i32::MAX;
    let mut u_top = i32::MAX;
    let mut u_right = i32::MIN;
    let mut u_bottom = i32::MIN;
    for &ob in obstacles {
        if rects_intersect_expanded(bx, by, pill_w, pill_h, ob, gap_px) {
            u_left = u_left.min(ob.left);
            u_top = u_top.min(ob.top);
            u_right = u_right.max(ob.right);
            u_bottom = u_bottom.max(ob.bottom);
        }
    }
    if u_left == i32::MAX {
        return (bx, by);
    }

    // Vertically align side-dodge neatly with the top card center of the active banner stack.
    let card_h = (u_bottom - u_top).clamp(pill_h, (pill_h * 5) / 2);
    let side_y = (u_top + (card_h - pill_h) / 2).clamp(min_y, max_y);

    let right_of = clamp_pt(u_right + gap_px, side_y);
    let left_of = clamp_pt(u_left - gap_px - pill_w, side_y);
    let below = clamp_pt(bx, u_bottom + gap_px);
    let above = clamp_pt(bx, u_top - gap_px - pill_h);

    let candidates = match pos {
        NotificationBannerPosition::TopCenter => {
            if rtl {
                [left_of, right_of, below]
            } else {
                [right_of, left_of, below]
            }
        }
        NotificationBannerPosition::TopRight => {
            if rtl {
                [right_of, below, left_of]
            } else {
                [left_of, below, right_of]
            }
        }
        NotificationBannerPosition::BottomRight => [left_of, above, right_of],
        NotificationBannerPosition::BottomLeft => [right_of, above, left_of],
        NotificationBannerPosition::BottomCenter => {
            if rtl {
                [left_of, right_of, above]
            } else {
                [right_of, left_of, above]
            }
        }
    };

    for &(cx, cy) in &candidates {
        if !collides_any(cx, cy) {
            return (cx, cy);
        }
    }
    candidates[2]
}

#[inline]
unsafe fn vk_down(vk: VIRTUAL_KEY) -> bool {
    (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0
}

#[inline]
fn is_layout_chord_vk(vk: u16) -> bool {
    vk == VK_LSHIFT.0
        || vk == VK_RSHIFT.0
        || vk == VK_LMENU.0
        || vk == VK_RMENU.0
        || vk == VK_LCONTROL.0
        || vk == VK_RCONTROL.0
        || vk == VK_LWIN.0
        || vk == VK_RWIN.0
        || vk == VK_SPACE.0
}

/// A shortcut whose effect is checked once Windows had time to act on it.
#[derive(Debug, Clone, Copy)]
struct PendingSwitch {
    window: isize,
    before: isize,
    chord: LayoutChord,
    backward: bool,
    target: Option<isize>,
    attempts: u8,
}

fn pack_chord(chord: layout_chord::Chord) -> usize {
    let kind = match chord.kind {
        LayoutChord::LeftAltShift => 0,
        LayoutChord::CtrlShift => 1,
        LayoutChord::Grave => 2,
    };
    kind << 1 | usize::from(chord.backward)
}

fn unpack_chord(raw: usize) -> Option<layout_chord::Chord> {
    let kind = match raw >> 1 {
        0 => LayoutChord::LeftAltShift,
        1 => LayoutChord::CtrlShift,
        2 => LayoutChord::Grave,
        _ => return None,
    };
    Some(layout_chord::Chord {
        kind,
        backward: raw & 1 != 0,
    })
}

const MODIFIER_KEYS: [(VIRTUAL_KEY, u8); 8] = [
    (VK_LSHIFT, layout_chord::SHIFT_L),
    (VK_RSHIFT, layout_chord::SHIFT_R),
    (VK_LMENU, layout_chord::ALT_L),
    (VK_RMENU, layout_chord::ALT_R),
    (VK_LCONTROL, layout_chord::CTRL_L),
    (VK_RCONTROL, layout_chord::CTRL_R),
    (VK_LWIN, layout_chord::WIN),
    (VK_RWIN, layout_chord::WIN),
];

/// Hook thread: reports a finished layout shortcut to the UI thread. Never swallows a key.
unsafe fn track_layout_chord(info: &KBDLLHOOKSTRUCT, down: bool) {
    let modifier = MODIFIER_KEYS
        .iter()
        .find(|(vk, _)| u32::from(vk.0) == info.vkCode);
    let key = match modifier {
        Some(&(_, bit)) => ChordKey::Modifier(bit),
        None if info.scanCode == GRAVE_SCAN_CODE => ChordKey::Grave,
        None => ChordKey::Other,
    };
    // The async state does not hold this event yet.
    let held = MODIFIER_KEYS
        .iter()
        .filter(|(vk, _)| vk_down(*vk))
        .fold(0, |held, (_, bit)| held | bit);
    let (mut tracker, mut start) = CHORD.get();
    let step = tracker.on_key(key, down, held);
    match step {
        ChordStep::None => {}
        ChordStep::Armed => start = foreground_input_target(),
        ChordStep::Done(chord) => {
            let raw = LAYOUT_TARGET_HWND.load(Ordering::Acquire);
            if let Some(from) = start.take().filter(|_| raw != 0) {
                CHORD_WINDOW.store(from.window, Ordering::Release);
                // Fails only while the feature is being switched off.
                let _ = PostMessageW(
                    HWND(raw as *mut _),
                    WM_APP_LAYOUT_CHORD,
                    WPARAM(pack_chord(chord)),
                    LPARAM(from.hkl),
                );
            }
        }
    }
    CHORD.set((tracker, start));
}

/// Did the layout change after the shortcut? If not, asks for the layout Windows should have
/// picked. The request names a layout, so a late switch by Windows ends at the same one.
fn check_pending_switch(coord_hwnd: HWND) {
    let Some(mut pending) = PENDING_SWITCH.take() else {
        return;
    };
    let Some(now) = foreground_input_target() else {
        return;
    };
    if now.window != pending.window || now.hkl != pending.before || hides_its_layout(now.window) {
        return;
    }
    if pending.target.is_none() {
        pending.target = LayoutHotkeys::read()
            .step_for(pending.chord)
            .and_then(|step| next_keyboard_layout(pending.before, step, pending.backward));
    }
    let Some(target) = pending.target else {
        return;
    };
    let warn = |text: &str| log_msg(LogLevel::Warn, "layout", text);
    if pending.attempts >= ASSIST_ATTEMPTS {
        warn("The window in use did not accept the layout switch");
        return;
    }
    let to = if pending.attempts == 0 {
        now.focus
    } else {
        now.window
    };
    if let Err(e) = request_keyboard_layout(to, target) {
        warn(&format!(
            "Cannot switch the layout of the window in use: {e}"
        ));
        return;
    }
    pending.attempts += 1;
    PENDING_SWITCH.set(Some(pending));
    // SAFETY: `coord_hwnd` is our live window on this thread.
    unsafe {
        if SetTimer(coord_hwnd, TIMER_LAYOUT_ASSIST, DEBOUNCE_DELAY_MS, None) == 0 {
            warn("No timer for the second layout check");
        }
        let _ = SetTimer(coord_hwnd, TIMER_LAYOUT_DEBOUNCE, DEBOUNCE_DELAY_MS, None);
    }
}

unsafe extern "system" fn layout_kb_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if code >= 0 && lparam.0 != 0 && LAYOUT_HOOK_ENABLED.load(Ordering::Relaxed) {
            let msg = wparam.0 as u32;
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            if is_down || is_up {
                let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
                if (info.flags.0 & LLKHF_INJECTED.0) == 0 {
                    if LAYOUT_ASSIST_ENABLED.load(Ordering::Relaxed) {
                        track_layout_chord(info, is_down);
                    }
                    let vk = info.vkCode as u16;
                    if is_layout_chord_vk(vk) {
                        if is_down {
                            if vk == VK_SPACE.0 && (vk_down(VK_LWIN) || vk_down(VK_RWIN)) {
                                WIN_SPACE_ARMED.store(true, Ordering::Relaxed);
                            }
                        } else {
                            let shift_vk = vk == VK_LSHIFT.0 || vk == VK_RSHIFT.0;
                            let alt_vk = vk == VK_LMENU.0 || vk == VK_RMENU.0;
                            let ctrl_vk = vk == VK_LCONTROL.0 || vk == VK_RCONTROL.0;
                            let win_vk = vk == VK_LWIN.0 || vk == VK_RWIN.0;
                            let space_vk = vk == VK_SPACE.0;

                            // Filter AltGr (synthesized LCtrl+RAlt on EU/RU/UA layouts).
                            let lctrl = vk_down(VK_LCONTROL);
                            let rctrl = vk_down(VK_RCONTROL);
                            let ralt = vk_down(VK_RMENU);
                            let is_altgr = (ralt || vk == VK_RMENU.0) && lctrl && !rctrl;

                            let chord = if win_vk && WIN_SPACE_ARMED.swap(false, Ordering::Relaxed)
                            {
                                true
                            } else if space_vk && (vk_down(VK_LWIN) || vk_down(VK_RWIN)) {
                                WIN_SPACE_ARMED.store(true, Ordering::Relaxed);
                                true
                            } else if is_altgr {
                                false
                            } else if shift_vk {
                                vk_down(VK_LMENU) || ralt || lctrl || rctrl
                            } else if alt_vk || ctrl_vk {
                                vk_down(VK_LSHIFT) || vk_down(VK_RSHIFT)
                            } else {
                                false
                            };

                            if chord {
                                let raw = LAYOUT_TARGET_HWND.load(Ordering::Acquire);
                                if raw != 0 {
                                    let hwnd = HWND(raw as *mut _);
                                    if IsWindow(hwnd).as_bool() {
                                        let _ = PostMessageW(
                                            hwnd,
                                            WM_APP_CHECK_LAYOUT,
                                            WPARAM(0),
                                            LPARAM(0),
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }))
    .unwrap_or_else(|_| CallNextHookEx(None, code, wparam, lparam))
}

unsafe extern "system" fn layout_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        match msg {
            WM_APP_CHECK_LAYOUT => {
                let _ = SetTimer(hwnd, TIMER_LAYOUT_DEBOUNCE, DEBOUNCE_DELAY_MS, None);
                LRESULT(0)
            }
            WM_APP_LAYOUT_CHORD => {
                PENDING_SWITCH.set(unpack_chord(wparam.0).map(|chord| PendingSwitch {
                    window: CHORD_WINDOW.load(Ordering::Acquire),
                    before: lparam.0,
                    chord: chord.kind,
                    backward: chord.backward,
                    target: None,
                    attempts: 0,
                }));
                if SetTimer(hwnd, TIMER_LAYOUT_ASSIST, DEBOUNCE_DELAY_MS, None) == 0 {
                    log_msg(LogLevel::Warn, "layout", "No timer for the layout check");
                }
                LRESULT(0)
            }
            WM_APP_LAYOUT_OBSTACLES => {
                LAYOUT_HOST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.retarget_for_obstacles();
                        }
                    }
                });
                LRESULT(0)
            }
            WM_DPICHANGED => {
                if let Some((new_dpi, _)) = dpi_from_wm_dpichanged(wparam, lparam) {
                    LAYOUT_HOST.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                st.dpi = new_dpi;
                                if st.should_show_pill() {
                                    st.retarget_for_obstacles();
                                }
                            }
                        }
                    });
                }
                LRESULT(0)
            }
            WM_TIMER => {
                match wparam.0 {
                    TIMER_LAYOUT_DEBOUNCE => {
                        let _ = KillTimer(hwnd, TIMER_LAYOUT_DEBOUNCE);
                        poll_and_update_layout_inner();
                    }
                    TIMER_LAYOUT_ASSIST => {
                        let _ = KillTimer(hwnd, TIMER_LAYOUT_ASSIST);
                        check_pending_switch(hwnd);
                    }
                    TIMER_LAYOUT_HIDE => {
                        let _ = KillTimer(hwnd, TIMER_LAYOUT_HIDE);
                        LAYOUT_HOST.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    st.begin_hide();
                                }
                            }
                        });
                    }
                    TIMER_LAYOUT_COOLDOWN => {
                        let _ = KillTimer(hwnd, TIMER_LAYOUT_COOLDOWN);
                        LAYOUT_HOST.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    if !st.should_show_pill() && st.surface.take().is_some() {
                                        glass_gfx::trim_gpu_memory();
                                    }
                                }
                            }
                        });
                    }
                    _ => {}
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

impl LayoutIndicatorHost {
    fn should_show_pill(&self) -> bool {
        should_show_layout_pill(
            &self.cfg,
            self.fullscreen_hidden,
            self.flash_active,
            self.opacity.value,
        )
    }

    fn compute_metrics_and_target(&self) -> (f32, f32, f32, f32, f32, i32, i32, i32, i32) {
        let fg = unsafe { GetForegroundWindow() };
        let mon = if !fg.0.is_null() {
            monitor_from_window(fg)
        } else {
            monitor_from_cursor()
        };
        let dpi = mon.dpi.max(96.0);
        let scale = dpi / 96.0;
        let ts = self.tokens.text_scale.clamp(0.85, 1.25);
        let pill_w_dip = (BASE_PILL_W_DIP * ts).round();
        let pill_h_dip = (BASE_PILL_H_DIP * ts).round();
        let win_w_dip = pill_w_dip + SHADOW_PAD_X * 2.0;
        let win_h_dip = pill_h_dip + SHADOW_PAD_TOP + SHADOW_PAD_BOT;
        let w_px = (win_w_dip * scale).round().max(16.0) as i32;
        let h_px = (win_h_dip * scale).round().max(16.0) as i32;
        let margin_px = (EDGE_MARGIN_DIP * scale).round() as i32;
        let gap_px = (OBSTACLE_GAP_DIP * scale).round() as i32;
        let extra_top_px = if mon.work_rect.top <= mon.rect.top + 2 {
            (crate::glass_island::glass_island_top_clearance() * scale).round() as i32
        } else {
            0
        };
        let dock_clear_px =
            (crate::glass_island::glass_island_dock_clearance() * scale).round() as i32;
        let obstacles = current_obstacles();
        let (tx, ty) = compute_layout_pill_target_px(
            mon.work_rect,
            w_px,
            h_px,
            margin_px,
            extra_top_px,
            dock_clear_px,
            gap_px,
            self.cfg.banner_position,
            self.cfg.rtl,
            &obstacles,
        );
        (
            dpi, scale, pill_w_dip, pill_h_dip, win_w_dip, w_px, h_px, tx, ty,
        )
    }

    fn has_active_anim(&self) -> bool {
        if !self.tokens.motion.enabled {
            return (self.opacity.target - self.opacity.value).abs() > 0.005;
        }
        !self.pos_x.is_settled() || !self.pos_y.is_settled() || !self.opacity.is_settled()
    }

    fn sync_anim_timer(&mut self) {
        let want = self.should_show_pill() && self.has_active_anim();
        if want {
            if !self.frame_clock.is_armed() {
                self.frame_clock.arm(Instant::now());
            }
            wake_overlay_frame_clock();
        } else {
            self.frame_clock.disarm();
        }
    }

    fn begin_flash(&mut self) {
        let (dpi, scale, _, _, _, _, _, tx, ty) = self.compute_metrics_and_target();
        self.dpi = dpi;
        let motion = self.tokens.motion;
        if !self.pos_initialized || !motion.enabled || !self.was_visible {
            self.pos_x.snap(tx as f32);
            if motion.enabled && !self.was_visible {
                self.pos_y.snap((ty - (6.0 * scale).round() as i32) as f32);
                self.pos_y.config = motion.pill_spring;
                self.pos_y.set_target(ty as f32);
            } else {
                self.pos_y.snap(ty as f32);
            }
            self.pos_initialized = true;
        } else {
            self.pos_x.config = motion.pill_spring;
            self.pos_y.config = motion.pill_spring;
            self.pos_x.set_target(tx as f32);
            self.pos_y.set_target(ty as f32);
        }
        self.opacity.config = motion.snappy_spring;
        if !self.was_visible {
            self.opacity.snap(if motion.enabled { 0.18 } else { 0.0 });
        }
        self.opacity.set_target(1.0);
        self.was_visible = true;
        self.flash_active = true;
        unsafe {
            let _ = KillTimer(self.coord_hwnd, TIMER_LAYOUT_COOLDOWN);
        }
        self.render_pill();
        self.sync_anim_timer();
        unsafe {
            let _ = SetTimer(self.coord_hwnd, TIMER_LAYOUT_HIDE, FLASH_DURATION_MS, None);
        }
    }

    fn begin_hide(&mut self) {
        self.flash_active = false;
        let motion = self.tokens.motion;
        if !self.was_visible {
            self.hide_and_release();
            return;
        }
        self.opacity.config = motion.close_spring;
        self.opacity.set_target(0.0);
        self.sync_anim_timer();
    }

    fn retarget_for_obstacles(&mut self) {
        if !self.should_show_pill() {
            return;
        }
        let (dpi, _, _, _, _, _, _, tx, ty) = self.compute_metrics_and_target();
        self.dpi = dpi;
        let motion = self.tokens.motion;
        if !motion.enabled || !self.pos_initialized {
            self.pos_x.snap(tx as f32);
            self.pos_y.snap(ty as f32);
            self.pos_initialized = true;
        } else {
            self.pos_x.config = motion.pill_spring;
            self.pos_y.config = motion.pill_spring;
            self.pos_x.set_target(tx as f32);
            self.pos_y.set_target(ty as f32);
        }
        self.render_pill();
        self.sync_anim_timer();
    }

    fn step_animation(&mut self) -> bool {
        if !self.should_show_pill() {
            self.hide_and_release();
            return false;
        }
        let Some(dt) = self.frame_clock.tick(Instant::now()) else {
            if self.frame_clock.take_watchdog_tripped() {
                self.pos_x.snap(if self.pos_x.target.is_finite() {
                    self.pos_x.target
                } else {
                    0.0
                });
                self.pos_y.snap(if self.pos_y.target.is_finite() {
                    self.pos_y.target
                } else {
                    0.0
                });
                let op_t = if self.opacity.target.is_finite() {
                    self.opacity.target.clamp(0.0, 1.0)
                } else {
                    0.0
                };
                self.opacity.snap(op_t);
                if !self.flash_active || op_t <= 0.02 {
                    self.hide_and_release();
                } else {
                    self.render_pill();
                }
            }
            return false;
        };

        let motion = self.tokens.motion;
        if motion.enabled {
            let _ = motion.step_spring(&mut self.pos_x, dt);
            let _ = motion.step_spring(&mut self.pos_y, dt);
            let _ = motion.step_spring(&mut self.opacity, dt);
        } else {
            // Reduced Motion: short clean opacity-only fade (~105 ms) with zero slides.
            self.pos_x.snap(self.pos_x.target);
            self.pos_y.snap(self.pos_y.target);
            let step_a = (dt * 1000.0) / REDUCED_MOTION_FADE_MS.max(1.0);
            let diff = self.opacity.target - self.opacity.value;
            if diff.abs() <= step_a {
                self.opacity.snap(self.opacity.target);
            } else {
                self.opacity.value = (self.opacity.value + diff.signum() * step_a).clamp(0.0, 1.0);
                self.opacity.velocity = 0.0;
            }
        }

        if !self.flash_active && self.opacity.value <= 0.02 {
            self.hide_and_release();
            return false;
        }
        self.render_pill();
        let still = self.has_active_anim();
        if !still {
            self.frame_clock.disarm();
        }
        still
    }

    fn hide_and_release(&mut self) {
        self.flash_active = false;
        self.was_visible = false;
        self.pos_initialized = false;
        self.opacity.snap(0.0);
        self.frame_clock.disarm();
        if !self.pill_hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(self.coord_hwnd, TIMER_LAYOUT_HIDE);
                let _ = ShowWindow(self.pill_hwnd, SW_HIDE);
            }
        }
        if let Some(ref mut cb) = self.comp_blur {
            cb.set_visible(false);
        }
        if let Some(ref mut bd) = self.backdrop {
            bd.hide();
        }
        if self.surface.is_some() && !self.coord_hwnd.0.is_null() {
            // Defer full GPU release/trim to a one-shot 12 s idle cooldown so rapid layout
            // switches never pay swapchain teardown/recreation stutter while idle RAM stays low.
            unsafe {
                let _ = SetTimer(
                    self.coord_hwnd,
                    TIMER_LAYOUT_COOLDOWN,
                    LAYOUT_COOLDOWN_MS,
                    None,
                );
            }
        }
    }

    fn ensure_pill_window(&mut self) -> bool {
        if !self.pill_hwnd.0.is_null() {
            return true;
        }
        unsafe {
            let Ok(hinst) = GetModuleHandleW(None) else {
                return false;
            };
            let Ok(hwnd) = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TRANSPARENT
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW
                    | WS_EX_TOPMOST,
                w!("GlassShellLayoutPill"),
                w!(""),
                WS_POPUP,
                0,
                0,
                16,
                16,
                HWND::default(),
                HMENU::default(),
                hinst,
                None,
            ) else {
                return false;
            };
            self.pill_hwnd = hwnd;
            if is_windows_11_or_newer() {
                self.comp_blur =
                    RoundedBlurBackdrop::new(hwnd, self.tokens.effects.blur_sigma).ok();
            }
            if self.comp_blur.is_none() {
                self.backdrop = GlassBackdropWindow::new_with_blur(
                    self.tokens.dark,
                    self.tokens.effects.blur_enabled,
                );
            }
            true
        }
    }

    fn render_pill(&mut self) {
        if !self.should_show_pill() || self.last_code.trim().is_empty() {
            self.hide_and_release();
            return;
        }
        if !self.ensure_pill_window() {
            return;
        }

        let (dpi, scale, pill_w_dip, pill_h_dip, win_w_dip, w_px, h_px, tx, ty) =
            self.compute_metrics_and_target();
        if !self.pos_initialized {
            self.pos_x.snap(tx as f32);
            self.pos_y.snap(ty as f32);
            self.pos_initialized = true;
        }
        let x_px = self.pos_x.value.round() as i32;
        let y_px = self.pos_y.value.round() as i32;
        // Read while the pill is still hidden; the flag survives token rebuilds.
        // SAFETY: querying a window this struct owns.
        if !unsafe { IsWindowVisible(self.pill_hwnd) }.as_bool() {
            self.backdrop_luma = glass_gfx::backdrop_luma::sample_screen(x_px, y_px, w_px, h_px);
        }
        self.tokens = DesignTokens::over_backdrop(&self.theme, self.backdrop_luma);
        let win_h_dip = pill_h_dip + SHADOW_PAD_TOP + SHADOW_PAD_BOT;

        // Resize existing GfxSurface safely; drop BEFORE recreating to avoid
        // DCOMPOSITION_ERROR_WINDOW_ALREADY_COMPOSED!
        self.dpi = dpi;
        let recreate = match self.surface {
            None => true,
            Some(ref s) => s.is_device_lost(),
        };
        if recreate {
            self.surface = None;
            self.surface = GfxSurface::new(self.pill_hwnd, w_px as u32, h_px as u32, dpi).ok();
        } else if let Some(ref mut s) = self.surface {
            if s.resize(w_px as u32, h_px as u32, dpi).is_err() {
                self.surface = None;
                self.surface = GfxSurface::new(self.pill_hwnd, w_px as u32, h_px as u32, dpi).ok();
            }
        }

        let alpha = self.opacity.value.clamp(0.0, 1.0);
        let rad_dip = pill_h_dip * 0.5;
        let pad_x_px = (SHADOW_PAD_X * scale).round();
        let pad_top_px = (SHADOW_PAD_TOP * scale).round();
        let pill_w_px = (pill_w_dip * scale).round();
        let pill_h_px = (pill_h_dip * scale).round();
        let rad_px = (rad_dip * scale).round();

        // Paint & Present Frame FIRST before revealing the HWND or backdrop blur (zero blank card flash).
        let Some(ref surface) = self.surface else {
            return;
        };
        let t = &self.tokens;
        let pal = floating_card_palette(t);
        let frame = surface.begin_frame_guard();
        let full_bounds = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: win_w_dip,
            bottom: win_h_dip,
        };
        let _op_layer = surface.push_opacity_layer(alpha, full_bounds);
        let rect = D2D_RECT_F {
            left: SHADOW_PAD_X,
            top: SHADOW_PAD_TOP,
            right: SHADOW_PAD_X + pill_w_dip,
            bottom: SHADOW_PAD_TOP + pill_h_dip,
        };
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: rad_dip,
            radiusY: rad_dip,
        };
        let badge_sz = (pill_h_dip - 12.0).clamp(20.0, 26.0);
        let pad_lead = ((pill_h_dip - badge_sz) * 0.5).max(5.0);
        let pad_trail = t.space.md;
        let gap = 7.5_f32;
        let badge_x = if self.cfg.rtl {
            rect.right - pad_lead - badge_sz
        } else {
            rect.left + pad_lead
        };
        let badge_cy = (rect.top + rect.bottom) * 0.5;
        let badge_y = badge_cy - badge_sz * 0.5;
        let badge_rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: badge_x,
                top: badge_y,
                right: badge_x + badge_sz,
                bottom: badge_y + badge_sz,
            },
            radiusX: badge_sz * 0.5,
            radiusY: badge_sz * 0.5,
        };
        let (badge_col, glyph_ink) = semantic_icon_badge_colors(SemanticBadgeTone::Neutral, t);

        // SAFETY: Active D2D draw session inside `begin_frame_guard`.
        unsafe {
            let ctx = &surface.d2d_ctx;
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            if !t.effects.high_contrast {
                let sh_mult = if t.dark { 0.65 } else { 0.40 };
                let sh_a = (t.effects.shadow_opacity * sh_mult).clamp(0.0, 0.36);
                let reach = glass_gfx::theme::ShadowReach {
                    side: 0.5,
                    top: 1.4,
                    bottom: 3.0,
                };
                glass_gfx::theme::draw_ambient_shadow(surface, rect, rad_dip, reach, sh_a, t);
            }
            if let Ok(bg_b) = surface.get_or_create_brush(pal.fill) {
                ctx.FillRoundedRectangle(&rr, &bg_b);
            }
            if let Ok(bb) = surface.get_or_create_brush(badge_col) {
                ctx.FillRoundedRectangle(&badge_rr, &bb);
            }
            if !t.effects.high_contrast {
                let rim_col = color_with_alpha(t.border, if t.dark { 0.55 } else { 0.45 });
                if let Ok(rb) = surface.get_or_create_brush(rim_col) {
                    ctx.DrawRoundedRectangle(&badge_rr, &rb, 0.75, None);
                }
            }
        }
        draw_specular_rim(surface, rect, rad_dip, t, 1.0);
        let _ = draw_vec_keyboard(
            surface,
            badge_x + badge_sz * 0.5,
            badge_cy,
            (badge_sz * 0.60).clamp(12.0, 15.0),
            glyph_ink,
        );
        let (text_left, text_right) = if self.cfg.rtl {
            (
                rect.left + pad_trail,
                (badge_x - gap).max(rect.left + pad_trail + 10.0),
            )
        } else {
            (
                badge_x + badge_sz + gap,
                (rect.right - pad_trail).max(badge_x + badge_sz + gap + 10.0),
            )
        };
        if let (Ok(font), Ok(tb)) = (
            surface.create_font_ex(
                t.typography.body,
                FontWeight::SemiBold,
                TextAlign::Leading,
                self.cfg.rtl,
            ),
            surface.get_or_create_brush(pal.title_ink),
        ) {
            surface.draw_text_single_line_centered_ellipsis(
                &self.last_code,
                &font,
                D2D_RECT_F {
                    left: text_left,
                    top: rect.top,
                    right: text_right,
                    bottom: rect.bottom,
                },
                &tb,
            );
        }
        drop(_op_layer);
        if let Err(e) = frame.finish_immediate(surface) {
            if let Some(ref mut s) = self.surface {
                let _ = s.recover_after_error(self.pill_hwnd, e.code().0);
            }
            return;
        }

        let blur_on = self.tokens.effects.blur_enabled && alpha > 0.02;
        let use_win11_blur = blur_on && self.comp_blur.is_some();
        if let Some(ref mut cb) = self.comp_blur {
            if use_win11_blur {
                cb.set_opacity(alpha);
                cb.set_dark(self.tokens.dark);
                cb.update_pill(pad_x_px, pad_top_px, pill_w_px, pill_h_px, rad_px);
            } else {
                cb.set_visible(false);
            }
        }
        let mut positioned = false;
        if let Some(ref mut bd) = self.backdrop {
            bd.set_blur_enabled(blur_on && !use_win11_blur, self.tokens.dark);
            if blur_on && !use_win11_blur {
                bd.sync_pair_rounded(
                    self.pill_hwnd,
                    HWND_TOPMOST,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    rad_px as i32,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    true,
                );
                positioned = true;
            } else {
                bd.hide();
            }
        }
        unsafe {
            if !positioned {
                let _ = SetWindowPos(
                    self.pill_hwnd,
                    HWND_TOPMOST,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
            let _ = ShowWindow(self.pill_hwnd, SW_SHOWNOACTIVATE);
        }
    }

    fn sync_hook(&mut self) {
        let want = self.cfg.flash_enabled || self.cfg.switch_assist;
        LAYOUT_ASSIST_ENABLED.store(self.cfg.switch_assist, Ordering::Release);
        LAYOUT_HOOK_ENABLED.store(want, Ordering::Release);
        if !want {
            WIN_SPACE_ARMED.store(false, Ordering::Relaxed);
        }
        input_hooks::set(
            input_hooks::Slot::Layout,
            want.then_some(layout_kb_ll_proc as input_hooks::HookProc),
        );
    }
}

fn ensure_class_registered() {
    LAYOUT_CLASS_REG.with(|r| {
        if let Ok(mut reg) = r.try_borrow_mut() {
            if !*reg {
                unsafe {
                    if let Ok(hinst) = GetModuleHandleW(None) {
                        let wc = WNDCLASSEXW {
                            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                            lpfnWndProc: Some(layout_wnd_proc),
                            hInstance: hinst.into(),
                            lpszClassName: w!("GlassShellLayoutPill"),
                            ..Default::default()
                        };
                        if RegisterClassExW(&wc) != 0 {
                            *reg = true;
                        }
                    }
                }
            }
        }
    });
}

enum LayoutFlashDispatch {
    Island(ThemeConfig, bool),
    BannerStatus(ThemeConfig, bool),
}

fn poll_and_update_layout_inner() {
    let code = get_keyboard_layout_code();
    let mut notify_cb = false;
    let dispatch = LAYOUT_HOST.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else {
            return None;
        };
        let st = g.as_mut()?;
        let changed = !code.is_empty() && code != st.last_code;
        if !code.is_empty() {
            st.last_code = code.clone();
        }
        if changed {
            notify_cb = true;
        }
        let allow_fs = !st.fullscreen_hidden || st.cfg.show_over_fullscreen;
        if changed && st.cfg.flash_enabled && allow_fs {
            if st.cfg.glass_island_enabled {
                st.hide_and_release();
                return Some(LayoutFlashDispatch::Island(
                    st.cfg.theme.clone(),
                    st.cfg.rtl,
                ));
            }
            // When not forcing over a fullscreen app and Glass Banners are enabled, route into
            // the Channel 1 replaceable single status slot in the top-right Glass Banner stack.
            let ctx = current_routing_context(false, false);
            let route = resolve_notification_route(
                NotificationChannel::SystemStatus,
                StatusEventKind::Layout,
                ctx,
            );
            if !st.fullscreen_hidden && route == NotificationRouteTarget::BannerStatusSlot {
                st.hide_and_release();
                return Some(LayoutFlashDispatch::BannerStatus(
                    st.cfg.theme.clone(),
                    st.cfg.rtl,
                ));
            }
            st.begin_flash();
        }
        None
    });
    // Fire cross-module Island / Banner events strictly after releasing `LAYOUT_HOST` borrow.
    match dispatch {
        Some(LayoutFlashDispatch::Island(theme, rtl)) => {
            glass_island_flash_layout(&code, &theme, rtl);
        }
        Some(LayoutFlashDispatch::BannerStatus(theme, rtl)) => {
            let _ = emit_system_status(StatusNoticePayload {
                kind: StatusEventKind::Layout,
                title: &code,
                subtitle: "",
                dwell_ms: FLASH_DURATION_MS,
                theme: &theme,
                rtl,
                suppressed: false,
            });
        }
        None => {}
    }
    if notify_cb {
        if let Ok(g) = LAYOUT_CHANGE_CB.lock() {
            if let Some(ref cb) = *g {
                cb();
            }
        }
    }
}

/// Returns `true` ONLY while the standalone layout pill has an active animation.
pub fn is_layout_indicator_animating() -> bool {
    LAYOUT_HOST.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|st| st.frame_clock.is_armed()))
            .unwrap_or(false)
    })
}

/// Advances the layout pill animation by one display-synced frame (`FrameClock` monotonic `dt`).
pub fn step_layout_indicator_frame() -> bool {
    LAYOUT_HOST.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else {
            return false;
        };
        let Some(st) = g.as_mut() else {
            return false;
        };
        st.step_animation()
    })
}

/// Applies layout indicator settings (creates or tears down the hook and badge immediately).
pub fn apply_layout_indicator_config(cfg: LayoutIndicatorConfig) {
    if !cfg.flash_enabled && !cfg.switch_assist {
        destroy_layout_indicator();
        return;
    }
    ensure_class_registered();
    LAYOUT_HOST.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else {
            return;
        };
        if g.is_none() {
            let Ok(hinst) = (unsafe { GetModuleHandleW(None) }) else {
                return;
            };
            let Ok(coord_hwnd) = (unsafe {
                CreateWindowExW(
                    Default::default(),
                    w!("GlassShellLayoutPill"),
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    windows::Win32::UI::WindowsAndMessaging::HWND_MESSAGE,
                    HMENU::default(),
                    hinst,
                    None,
                )
            }) else {
                return;
            };
            LAYOUT_TARGET_HWND.store(coord_hwnd.0 as isize, Ordering::Release);
            let tokens = DesignTokens::from_theme(&cfg.theme);
            let pill_cfg = tokens.motion.pill_spring;
            let snappy_cfg = tokens.motion.snappy_spring;
            *g = Some(LayoutIndicatorHost {
                backdrop_luma: None,
                theme: cfg.theme.clone(),
                coord_hwnd,
                pill_hwnd: HWND::default(),
                comp_blur: None,
                backdrop: None,
                surface: None,
                dpi: 96.0,
                cfg,
                tokens,
                last_code: get_keyboard_layout_code(),
                fullscreen_hidden: false,
                flash_active: false,
                was_visible: false,
                pos_x: Spring::new(0.0, pill_cfg),
                pos_y: Spring::new(0.0, pill_cfg),
                opacity: Spring::new(0.0, snappy_cfg),
                pos_initialized: false,
                frame_clock: FrameClock::new(),
            });
        } else if let Some(st) = g.as_mut() {
            st.theme = cfg.theme.clone();
            st.tokens = DesignTokens::from_theme(&cfg.theme);
            if cfg.glass_island_enabled {
                st.hide_and_release();
            }
            st.cfg = cfg;
        }
        if let Some(st) = g.as_mut() {
            st.sync_hook();
            if st.should_show_pill() {
                st.retarget_for_obstacles();
            } else {
                st.hide_and_release();
            }
        }
    });
}

/// Schedules a single 90 ms one-shot check after a foreground change or layout-switch chord.
pub fn schedule_layout_check() {
    LAYOUT_HOST.with(|c| {
        if let Ok(g) = c.try_borrow() {
            if let Some(st) = g.as_ref() {
                unsafe {
                    let _ = SetTimer(
                        st.coord_hwnd,
                        TIMER_LAYOUT_DEBOUNCE,
                        DEBOUNCE_DELAY_MS,
                        None,
                    );
                }
            }
        }
    });
}

/// Updates fullscreen suppression state (hidden unless `show_over_fullscreen` is enabled).
pub fn set_layout_indicator_fullscreen_hidden(hidden: bool) {
    LAYOUT_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                if st.fullscreen_hidden != hidden {
                    st.fullscreen_hidden = hidden;
                    if !st.should_show_pill() {
                        st.hide_and_release();
                    }
                }
            }
        }
    });
}

/// Cleanly removes the keyboard hook, releases GPU surfaces, and destroys owned HWNDs.
pub fn destroy_layout_indicator() {
    LAYOUT_HOOK_ENABLED.store(false, Ordering::Release);
    LAYOUT_ASSIST_ENABLED.store(false, Ordering::Release);
    PENDING_SWITCH.set(None);
    WIN_SPACE_ARMED.store(false, Ordering::Relaxed);
    LAYOUT_TARGET_HWND.store(0, Ordering::Release);
    input_hooks::set(input_hooks::Slot::Layout, None);
    LAYOUT_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(mut st) = g.take() {
                st.hide_and_release();
                let had_surface = st.surface.take().is_some();
                st.comp_blur = None;
                st.backdrop = None;
                unsafe {
                    let _ = KillTimer(st.coord_hwnd, TIMER_LAYOUT_DEBOUNCE);
                    let _ = KillTimer(st.coord_hwnd, TIMER_LAYOUT_HIDE);
                    let _ = KillTimer(st.coord_hwnd, TIMER_LAYOUT_COOLDOWN);
                    let _ = KillTimer(st.coord_hwnd, TIMER_LAYOUT_ASSIST);
                    if !st.pill_hwnd.0.is_null() && IsWindow(st.pill_hwnd).as_bool() {
                        let _ = DestroyWindow(st.pill_hwnd);
                    }
                    if !st.coord_hwnd.0.is_null() && IsWindow(st.coord_hwnd).as_bool() {
                        let _ = DestroyWindow(st.coord_hwnd);
                    }
                }
                if had_surface {
                    glass_gfx::trim_gpu_memory();
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_cfg(flash_enabled: bool, show_over_fullscreen: bool) -> LayoutIndicatorConfig {
        LayoutIndicatorConfig {
            flash_enabled,
            switch_assist: false,
            show_over_fullscreen,
            hide_fullscreen: true,
            glass_island_enabled: false,
            banner_position: NotificationBannerPosition::TopCenter,
            theme: ThemeConfig::default(),
            rtl: false,
        }
    }

    #[test]
    fn a_chord_survives_the_message_to_the_ui_thread() {
        for kind in [
            LayoutChord::LeftAltShift,
            LayoutChord::CtrlShift,
            LayoutChord::Grave,
        ] {
            for backward in [false, true] {
                let chord = layout_chord::Chord { kind, backward };
                assert_eq!(unpack_chord(pack_chord(chord)), Some(chord));
            }
        }
        assert_eq!(unpack_chord(usize::MAX), None);
    }

    #[test]
    fn layout_pill_is_strictly_transient_and_respects_fullscreen_override() {
        let normal = test_cfg(true, false);
        assert!(!should_show_layout_pill(&normal, false, false, 0.0));
        assert!(should_show_layout_pill(&normal, false, true, 0.0));
        assert!(!should_show_layout_pill(&normal, true, true, 1.0));

        let over_fs = test_cfg(true, true);
        assert!(!should_show_layout_pill(&over_fs, false, false, 0.0));
        assert!(!should_show_layout_pill(&over_fs, true, false, 0.0));
        assert!(should_show_layout_pill(&over_fs, true, true, 0.0));
        assert!(should_show_layout_pill(&over_fs, true, false, 0.5));

        let disabled = test_cfg(false, true);
        assert!(!should_show_layout_pill(&disabled, false, true, 1.0));
    }

    #[test]
    fn resting_anchor_matches_exact_notification_zone() {
        let wr = RECT {
            left: 0,
            top: 28,
            right: 1920,
            bottom: 1080,
        };
        let (tr_x, tr_y) = compute_layout_pill_target_px(
            wr,
            56,
            34,
            14,
            0,
            76,
            10,
            NotificationBannerPosition::TopRight,
            false,
            &[],
        );
        assert_eq!((tr_x, tr_y), (1920 - 14 - 56, 28 + 14));

        let (rtl_x, rtl_y) = compute_layout_pill_target_px(
            wr,
            56,
            34,
            14,
            0,
            76,
            10,
            NotificationBannerPosition::TopRight,
            true,
            &[],
        );
        assert_eq!((rtl_x, rtl_y), (14, 28 + 14));

        let (tc_x, tc_y) = compute_layout_pill_target_px(
            wr,
            56,
            34,
            14,
            0,
            76,
            10,
            NotificationBannerPosition::TopCenter,
            false,
            &[],
        );
        assert_eq!((tc_x, tc_y), (960 - 28, 28 + 14));

        let (bc_x, bc_y) = compute_layout_pill_target_px(
            wr,
            56,
            34,
            14,
            0,
            76,
            10,
            NotificationBannerPosition::BottomCenter,
            false,
            &[],
        );
        assert_eq!((bc_x, bc_y), (960 - 28, 1080 - 76 - 34));

        let (br_x, br_y) = compute_layout_pill_target_px(
            wr,
            56,
            34,
            14,
            0,
            76,
            10,
            NotificationBannerPosition::BottomRight,
            false,
            &[],
        );
        assert_eq!((br_x, br_y), (1920 - 14 - 56, 1080 - 76 - 34));

        let (bl_x, bl_y) = compute_layout_pill_target_px(
            wr,
            56,
            34,
            14,
            0,
            76,
            10,
            NotificationBannerPosition::BottomLeft,
            false,
            &[],
        );
        assert_eq!((bl_x, bl_y), (14, 1080 - 76 - 34));

        let br_banner = RECT {
            left: 1920 - 14 - 340,
            top: 1080 - 76 - 80,
            right: 1920 - 14,
            bottom: 1080 - 76,
        };
        let (brd_x, brd_y) = compute_layout_pill_target_px(
            wr,
            56,
            34,
            14,
            0,
            76,
            10,
            NotificationBannerPosition::BottomRight,
            false,
            &[br_banner],
        );
        assert!(brd_x + 56 <= br_banner.left - 10);
        assert!(!rects_intersect_expanded(
            brd_x, brd_y, 56, 34, br_banner, 10
        ));
    }

    #[test]
    fn pill_dodges_active_banner_with_clearance_and_narrow_fallback() {
        let wr = RECT {
            left: 0,
            top: 28,
            right: 1920,
            bottom: 1080,
        };
        let center_banner = RECT {
            left: 808,
            top: 40,
            right: 1112,
            bottom: 96,
        };
        let (dx, dy) = compute_layout_pill_target_px(
            wr,
            56,
            34,
            14,
            0,
            76,
            10,
            NotificationBannerPosition::TopCenter,
            false,
            &[center_banner],
        );
        assert!(dx >= center_banner.right + 10);
        assert!(!rects_intersect_expanded(dx, dy, 56, 34, center_banner, 10));

        let (rtl_dx, rtl_dy) = compute_layout_pill_target_px(
            wr,
            56,
            34,
            14,
            0,
            76,
            10,
            NotificationBannerPosition::TopCenter,
            true,
            &[center_banner],
        );
        assert!(rtl_dx + 56 <= center_banner.left - 10);
        assert!(!rects_intersect_expanded(
            rtl_dx,
            rtl_dy,
            56,
            34,
            center_banner,
            10
        ));

        // Narrow monitor: wide banner leaves no side room, so pill must dodge vertically below.
        let narrow = RECT {
            left: 0,
            top: 28,
            right: 380,
            bottom: 800,
        };
        let wide_banner = RECT {
            left: 20,
            top: 40,
            right: 360,
            bottom: 116,
        };
        let (nx, ny) = compute_layout_pill_target_px(
            narrow,
            56,
            34,
            14,
            0,
            76,
            10,
            NotificationBannerPosition::TopCenter,
            false,
            &[wide_banner],
        );
        assert!(ny >= wide_banner.bottom + 10);
        assert!(nx >= 14 && nx + 56 <= 380 - 14);
        assert!(ny + 34 <= 800 - 14);
    }
}
