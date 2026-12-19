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
//! - Hook discipline: installs `WH_KEYBOARD_LL` ONLY when `flash_enabled == true`.
//!   Disabled => 0 hooks, 0 timers, 0 HWNDs, 0 RAM.
//! - Routing: when `glass_island_enabled` is true, layout switch flashes route straight into
//!   Glass Island instead of spawning a separate flash pill.

use crate::glass_island::glass_island_flash_layout;
use glass_core::{NotificationBannerPosition, Spring, ThemeConfig};
use glass_gfx::{
    color_with_alpha, dpi_from_wm_dpichanged, draw_glass_surface, is_windows_11_or_newer,
    monitor_from_cursor, monitor_from_window, DesignTokens, FontWeight, GfxSurface,
    GlassBackdropWindow, GlassSurfaceLevel, RoundedBlurBackdrop, TextAlign,
};
use glass_win_shell::get_keyboard_layout_code;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL,
    VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetForegroundWindow, IsWindow,
    KillTimer, PostMessageW, RegisterClassExW, SetTimer, SetWindowPos, SetWindowsHookExW,
    ShowWindow, UnhookWindowsHookEx, HHOOK, HMENU, HWND_TOPMOST, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WH_KEYBOARD_LL, WM_APP,
    WM_DPICHANGED, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

/// Async notification posted from the low-level hook when a layout-switch chord completes.
pub const WM_APP_CHECK_LAYOUT: u32 = WM_APP + 246;
/// Async notification posted when an active Notification or Media banner changes bounds.
pub const WM_APP_LAYOUT_OBSTACLES: u32 = WM_APP + 247;

const TIMER_LAYOUT_HIDE: usize = 531;
const TIMER_LAYOUT_DEBOUNCE: usize = 532;
const TIMER_LAYOUT_ANIM: usize = 533;
const FLASH_DURATION_MS: u32 = 1_350;
const DEBOUNCE_DELAY_MS: u32 = 90;
const ANIM_INTERVAL_MS: u32 = 16;
const BASE_PILL_W_DIP: f32 = 52.0;
const BASE_PILL_H_DIP: f32 = 28.0;
const SHADOW_PAD_X: f32 = 2.0;
const SHADOW_PAD_TOP: f32 = 2.0;
const SHADOW_PAD_BOT: f32 = 4.0;
const EDGE_MARGIN_DIP: f32 = 14.0;
const OBSTACLE_GAP_DIP: f32 = 10.0;
const DOCK_CLEAR_BOTTOM_DIP: f32 = 76.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerObstacleSource {
    NotificationBanner,
    MediaBanner,
}

#[derive(Debug, Clone)]
pub struct LayoutIndicatorConfig {
    pub flash_enabled: bool,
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
    last_code: String,
    fullscreen_hidden: bool,
    flash_active: bool,
    was_visible: bool,
    pos_x: Spring,
    pos_y: Spring,
    opacity: Spring,
    pos_initialized: bool,
    last_anim_tick: Option<Instant>,
    anim_timer_armed: bool,
    hook: HHOOK,
}

static LAYOUT_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static LAYOUT_HOOK_ENABLED: AtomicBool = AtomicBool::new(false);
static WIN_SPACE_ARMED: AtomicBool = AtomicBool::new(false);
static BANNER_OBSTACLES: Mutex<[Option<RECT>; 2]> = Mutex::new([None, None]);

thread_local! {
    static LAYOUT_HOST: RefCell<Option<LayoutIndicatorHost>> = const { RefCell::new(None) };
    static LAYOUT_CLASS_REG: RefCell<bool> = const { RefCell::new(false) };
}

/// Reports the live screen bounds of an active banner so the layout pill smoothly dodges it.
/// Never borrows `LAYOUT_HOST` synchronously; wakes the UI coordinator via `PostMessageW`.
pub fn report_banner_obstacle(source: BannerObstacleSource, rect: Option<RECT>) {
    let idx = match source {
        BannerObstacleSource::NotificationBanner => 0,
        BannerObstacleSource::MediaBanner => 1,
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

fn current_obstacles() -> Vec<RECT> {
    let mut out = Vec::with_capacity(2);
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

unsafe extern "system" fn layout_kb_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if code >= 0 && lparam.0 != 0 && LAYOUT_HOOK_ENABLED.load(Ordering::Relaxed) {
            let msg = wparam.0 as u32;
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
            if is_down || is_up {
                let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
                if (info.flags.0 & LLKHF_INJECTED.0) == 0 {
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
                    TIMER_LAYOUT_ANIM => {
                        LAYOUT_HOST.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    st.step_animation();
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
        let dock_clear_px = (DOCK_CLEAR_BOTTOM_DIP * scale).round() as i32;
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
            return false;
        }
        !self.pos_x.is_settled() || !self.pos_y.is_settled() || !self.opacity.is_settled()
    }

    fn sync_anim_timer(&mut self) {
        let want = self.should_show_pill() && self.has_active_anim();
        if want && !self.anim_timer_armed {
            self.last_anim_tick = Some(Instant::now());
            unsafe {
                let _ = SetTimer(self.coord_hwnd, TIMER_LAYOUT_ANIM, ANIM_INTERVAL_MS, None);
            }
            self.anim_timer_armed = true;
        } else if !want && self.anim_timer_armed {
            unsafe {
                let _ = KillTimer(self.coord_hwnd, TIMER_LAYOUT_ANIM);
            }
            self.anim_timer_armed = false;
            self.last_anim_tick = None;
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
        if !motion.enabled {
            self.opacity.snap(1.0);
        } else if !self.was_visible {
            self.opacity.snap(0.0);
            self.opacity.set_target(1.0);
        } else {
            self.opacity.set_target(1.0);
        }
        self.was_visible = true;
        self.flash_active = true;
        self.render_pill();
        self.sync_anim_timer();
        unsafe {
            let _ = SetTimer(self.coord_hwnd, TIMER_LAYOUT_HIDE, FLASH_DURATION_MS, None);
        }
    }

    fn begin_hide(&mut self) {
        self.flash_active = false;
        let motion = self.tokens.motion;
        if !motion.enabled || !self.was_visible {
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

    fn step_animation(&mut self) {
        if !self.should_show_pill() {
            self.hide_and_release();
            return;
        }
        let now = Instant::now();
        let dt = self
            .last_anim_tick
            .map(|prev| now.duration_since(prev).as_secs_f32())
            .unwrap_or(1.0 / 60.0)
            .clamp(0.0002, 0.05);
        self.last_anim_tick = Some(now);

        let motion = self.tokens.motion;
        let _ = motion.step_spring(&mut self.pos_x, dt);
        let _ = motion.step_spring(&mut self.pos_y, dt);
        let _ = motion.step_spring(&mut self.opacity, dt);

        if !self.flash_active && self.opacity.value <= 0.02 {
            self.hide_and_release();
            return;
        }
        self.render_pill();
        self.sync_anim_timer();
    }

    fn hide_and_release(&mut self) {
        self.flash_active = false;
        self.was_visible = false;
        self.pos_initialized = false;
        self.opacity.snap(0.0);
        if self.anim_timer_armed {
            unsafe {
                let _ = KillTimer(self.coord_hwnd, TIMER_LAYOUT_ANIM);
            }
            self.anim_timer_armed = false;
            self.last_anim_tick = None;
        }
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
        if self.surface.take().is_some() {
            glass_gfx::trim_gpu_memory();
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
        if !self.should_show_pill() {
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
        let rad_dip = self.tokens.radii.pill.min(pill_h_dip * 0.5);
        let pad_x_px = (SHADOW_PAD_X * scale).round();
        let pad_top_px = (SHADOW_PAD_TOP * scale).round();
        let pill_w_px = (pill_w_dip * scale).round();
        let pill_h_px = (pill_h_dip * scale).round();
        let rad_px = (rad_dip * scale).round();

        let blur_on = self.tokens.effects.blur_enabled && (self.flash_active || alpha > 0.25);
        let use_win11_blur = blur_on && self.comp_blur.is_some();
        if let Some(ref mut cb) = self.comp_blur {
            if use_win11_blur {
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

        let Some(ref surface) = self.surface else {
            return;
        };
        let t = &self.tokens;
        let frame = surface.begin_frame_guard();
        let full_bounds = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: win_w_dip,
            bottom: win_h_dip,
        };
        let _op_layer = surface.push_opacity_layer(alpha, full_bounds);
        unsafe {
            let ctx = &surface.d2d_ctx;
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let rect = D2D_RECT_F {
                left: SHADOW_PAD_X,
                top: SHADOW_PAD_TOP,
                right: SHADOW_PAD_X + pill_w_dip,
                bottom: SHADOW_PAD_TOP + pill_h_dip,
            };
            draw_glass_surface(surface, rect, rad_dip, GlassSurfaceLevel::Floating, t, 1.0);
            if let Ok(ab) = surface.get_or_create_brush(color_with_alpha(t.accent, 0.80)) {
                ctx.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect,
                        radiusX: rad_dip,
                        radiusY: rad_dip,
                    },
                    &ab,
                    1.2,
                    None,
                );
            }
            if let (Ok(font), Ok(tb)) = (
                surface.create_font_ex(
                    t.typography.badge.max(11.0),
                    FontWeight::Bold,
                    TextAlign::Center,
                    self.cfg.rtl,
                ),
                surface.get_or_create_brush(t.text),
            ) {
                let code_w: Vec<u16> = self.last_code.encode_utf16().collect();
                ctx.DrawText(
                    &code_w,
                    &font,
                    &rect,
                    &tb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
        drop(_op_layer);
        if let Err(e) = frame.finish_immediate(surface) {
            if let Some(ref mut s) = self.surface {
                let _ = s.recover_after_error(self.pill_hwnd, e.code().0);
            }
        }
    }

    fn sync_hook(&mut self) {
        let want = self.cfg.flash_enabled;
        LAYOUT_HOOK_ENABLED.store(want, Ordering::Release);
        if want && self.hook.0.is_null() {
            unsafe {
                let hinst = GetModuleHandleW(None).unwrap_or_default();
                if let Ok(h) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(layout_kb_ll_proc), hinst, 0)
                {
                    self.hook = h;
                }
            }
        } else if !want && !self.hook.0.is_null() {
            WIN_SPACE_ARMED.store(false, Ordering::Relaxed);
            unsafe {
                let _ = UnhookWindowsHookEx(self.hook);
            }
            self.hook = HHOOK::default();
        }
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

fn poll_and_update_layout_inner() {
    let code = get_keyboard_layout_code();
    LAYOUT_HOST.with(|c| {
        let Ok(mut g) = c.try_borrow_mut() else {
            return;
        };
        let Some(st) = g.as_mut() else {
            return;
        };
        let changed = !code.is_empty() && code != st.last_code;
        if !code.is_empty() {
            st.last_code = code.clone();
        }
        let allow_fs = !st.fullscreen_hidden || st.cfg.show_over_fullscreen;
        if changed && st.cfg.flash_enabled && allow_fs {
            if st.cfg.glass_island_enabled {
                glass_island_flash_layout(&code, &st.cfg.theme, st.cfg.rtl);
                st.hide_and_release();
            } else {
                st.begin_flash();
            }
        }
    });
}

/// Applies layout indicator settings (creates or tears down the hook and badge immediately).
pub fn apply_layout_indicator_config(cfg: LayoutIndicatorConfig) {
    if !cfg.flash_enabled {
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
                last_anim_tick: None,
                anim_timer_armed: false,
                hook: HHOOK::default(),
            });
        } else if let Some(st) = g.as_mut() {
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
    WIN_SPACE_ARMED.store(false, Ordering::Relaxed);
    LAYOUT_TARGET_HWND.store(0, Ordering::Release);
    LAYOUT_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(mut st) = g.take() {
                st.hide_and_release();
                st.comp_blur = None;
                st.backdrop = None;
                unsafe {
                    let _ = KillTimer(st.coord_hwnd, TIMER_LAYOUT_DEBOUNCE);
                    let _ = KillTimer(st.coord_hwnd, TIMER_LAYOUT_HIDE);
                    let _ = KillTimer(st.coord_hwnd, TIMER_LAYOUT_ANIM);
                    if !st.hook.0.is_null() {
                        let _ = UnhookWindowsHookEx(st.hook);
                    }
                    if !st.pill_hwnd.0.is_null() && IsWindow(st.pill_hwnd).as_bool() {
                        let _ = DestroyWindow(st.pill_hwnd);
                    }
                    if !st.coord_hwnd.0.is_null() && IsWindow(st.coord_hwnd).as_bool() {
                        let _ = DestroyWindow(st.coord_hwnd);
                    }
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
            show_over_fullscreen,
            hide_fullscreen: true,
            glass_island_enabled: false,
            banner_position: NotificationBannerPosition::TopCenter,
            theme: ThemeConfig::default(),
            rtl: false,
        }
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
