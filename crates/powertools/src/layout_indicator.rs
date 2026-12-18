//! Zero-idle Keyboard Layout Indicator (flash pill & Always-on-Top click-through badge).
//!
//! - Hook discipline: installs a lightweight `WH_KEYBOARD_LL` hook ONLY when
//!   `layout_flash_enabled || layout_always_on_top` is true. Disabled => 0 hooks, 0 HWNDs, 0 RAM.
//! - Zero polling: detects layout switches on `EVENT_SYSTEM_FOREGROUND` and on
//!   `Alt+Shift` / `Ctrl+Shift` / `Win+Space` key-up chords via a single 90 ms one-shot timer
//!   that kills itself immediately.
//! - Routing: when `glass_island_enabled` is true, layout switch flashes route straight into
//!   Glass Island instead of spawning a separate flash pill.
//! - Always-on-Top badge is strictly `WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST`
//!   (100% click-through) and respects `layout_hide_fullscreen`.

use crate::glass_island::glass_island_flash_layout;
use glass_core::{NotificationBannerPosition, ThemeConfig};
use glass_gfx::{
    color_with_alpha, draw_glass_surface, monitor_from_cursor, DesignTokens, FontWeight,
    GlassSurfaceLevel, GfxSurface, TextAlign,
};
use glass_win_shell::get_keyboard_layout_code;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VIRTUAL_KEY, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU,
    VK_RSHIFT, VK_RWIN, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow, IsWindow, KillTimer,
    PostMessageW, RegisterClassExW, SetTimer, SetWindowPos, SetWindowsHookExW, ShowWindow,
    UnhookWindowsHookEx, HHOOK, HMENU, HWND_TOPMOST, KBDLLHOOKSTRUCT, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WH_KEYBOARD_LL, WM_APP, WM_KEYUP, WM_SYSKEYUP, WM_TIMER, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

/// Async notification posted from the low-level hook when a layout-switch chord completes.
pub const WM_APP_CHECK_LAYOUT: u32 = WM_APP + 246;

const TIMER_LAYOUT_HIDE: usize = 531;
const TIMER_LAYOUT_DEBOUNCE: usize = 532;
const FLASH_DURATION_MS: u32 = 1_350;
const DEBOUNCE_DELAY_MS: u32 = 90;
const PILL_W_DIP: f32 = 52.0;
const PILL_H_DIP: f32 = 28.0;
const EDGE_MARGIN_DIP: f32 = 14.0;
const BANNER_CLEAR_TOP_DIP: f32 = 362.0;

#[derive(Debug, Clone)]
pub struct LayoutIndicatorConfig {
    pub flash_enabled: bool,
    pub always_on_top: bool,
    pub hide_fullscreen: bool,
    pub glass_island_enabled: bool,
    pub banner_position: NotificationBannerPosition,
    pub theme: ThemeConfig,
    pub rtl: bool,
}

struct LayoutIndicatorHost {
    coord_hwnd: HWND,
    pill_hwnd: HWND,
    surface: Option<GfxSurface>,
    dpi: f32,
    cfg: LayoutIndicatorConfig,
    tokens: DesignTokens,
    last_code: String,
    fullscreen_hidden: bool,
    flash_active: bool,
    hook: HHOOK,
}

static LAYOUT_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static LAYOUT_HOOK_ENABLED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static LAYOUT_HOST: RefCell<Option<LayoutIndicatorHost>> = const { RefCell::new(None) };
    static LAYOUT_CLASS_REG: RefCell<bool> = const { RefCell::new(false) };
}

#[inline]
unsafe fn vk_down(vk: VIRTUAL_KEY) -> bool {
    (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0
}

unsafe extern "system" fn layout_kb_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if code >= 0 && lparam.0 != 0 && LAYOUT_HOOK_ENABLED.load(Ordering::Relaxed) {
            let msg = wparam.0 as u32;
            if msg == WM_KEYUP || msg == WM_SYSKEYUP {
                let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
                let vk = info.vkCode as u16;
                let shift_vk = vk == VK_LSHIFT.0 || vk == VK_RSHIFT.0;
                let alt_vk = vk == VK_LMENU.0 || vk == VK_RMENU.0;
                let ctrl_vk = vk == VK_LCONTROL.0 || vk == VK_RCONTROL.0;
                let win_vk = vk == VK_LWIN.0 || vk == VK_RWIN.0;
                let space_vk = vk == VK_SPACE.0;

                let alt_down = vk_down(VK_LMENU) || vk_down(VK_RMENU);
                let shift_down = vk_down(VK_LSHIFT) || vk_down(VK_RSHIFT);
                let ctrl_down = vk_down(VK_LCONTROL) || vk_down(VK_RCONTROL);
                let win_down = vk_down(VK_LWIN) || vk_down(VK_RWIN);

                let chord = (shift_vk && (alt_down || ctrl_down))
                    || (alt_vk && shift_down)
                    || (ctrl_vk && shift_down)
                    || (space_vk && win_down)
                    || (win_vk && vk_down(VK_SPACE));

                if chord {
                    let raw = LAYOUT_TARGET_HWND.load(Ordering::Acquire);
                    if raw != 0 {
                        let hwnd = HWND(raw as *mut _);
                        if IsWindow(hwnd).as_bool() {
                            let _ = PostMessageW(hwnd, WM_APP_CHECK_LAYOUT, WPARAM(0), LPARAM(0));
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
        if msg == WM_APP_CHECK_LAYOUT {
            let _ = SetTimer(hwnd, TIMER_LAYOUT_DEBOUNCE, DEBOUNCE_DELAY_MS, None);
            return LRESULT(0);
        }
        if msg == WM_TIMER {
            match wparam.0 {
                TIMER_LAYOUT_DEBOUNCE => {
                    let _ = KillTimer(hwnd, TIMER_LAYOUT_DEBOUNCE);
                    poll_and_update_layout_inner();
                    return LRESULT(0);
                }
                TIMER_LAYOUT_HIDE => {
                    let _ = KillTimer(hwnd, TIMER_LAYOUT_HIDE);
                    LAYOUT_HOST.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                st.flash_active = false;
                                if !st.should_show_pill() {
                                    st.hide_and_release();
                                }
                            }
                        }
                    });
                    return LRESULT(0);
                }
                _ => {}
            }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

impl LayoutIndicatorHost {
    fn should_show_pill(&self) -> bool {
        if self.fullscreen_hidden && self.cfg.hide_fullscreen {
            return false;
        }
        if self.cfg.always_on_top {
            return true;
        }
        self.flash_active && !self.cfg.glass_island_enabled && self.cfg.flash_enabled
    }

    fn hide_and_release(&mut self) {
        if !self.pill_hwnd.0.is_null() {
            unsafe {
                let _ = KillTimer(self.coord_hwnd, TIMER_LAYOUT_HIDE);
                let _ = ShowWindow(self.pill_hwnd, SW_HIDE);
            }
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

        let mon = monitor_from_cursor();
        let dpi = mon.dpi;
        let scale = dpi / 96.0;
        let w_px = (PILL_W_DIP * scale).round().max(1.0) as i32;
        let h_px = (PILL_H_DIP * scale).round().max(1.0) as i32;
        let margin_px = (EDGE_MARGIN_DIP * scale).round() as i32;

        // Place neatly at the selected corner (never colliding with banners or TopBar).
        let extra_top_px = if mon.work_rect.top <= mon.rect.top + 2 {
            (crate::glass_island::glass_island_top_clearance() * scale).round() as i32
        } else {
            0
        };
        let (x_px, y_px) = match self.cfg.banner_position {
            NotificationBannerPosition::TopRight => {
                let x = if self.cfg.rtl {
                    mon.work_rect.left + margin_px
                } else if self.cfg.always_on_top {
                    mon.work_rect.right - w_px - margin_px
                } else {
                    (mon.work_rect.right - (BANNER_CLEAR_TOP_DIP * scale).round() as i32 - w_px)
                        .max(mon.work_rect.left + margin_px)
                };
                let y = mon.work_rect.top + (10.0 * scale).round() as i32 + extra_top_px;
                (x, y)
            }
            NotificationBannerPosition::TopCenter => {
                let work_w = mon.work_rect.right - mon.work_rect.left;
                let x = mon.work_rect.left + (work_w - w_px) / 2;
                let y = mon.work_rect.top + (10.0 * scale).round() as i32 + extra_top_px;
                (x, y)
            }
            NotificationBannerPosition::BottomCenter => {
                let work_w = mon.work_rect.right - mon.work_rect.left;
                let x = mon.work_rect.left + (work_w - w_px) / 2;
                let y = mon.work_rect.bottom - h_px - margin_px;
                (x, y)
            }
        };

        let need_new_surface = self.surface.is_none() || (self.dpi - dpi).abs() > 0.5;
        if need_new_surface {
            self.dpi = dpi;
            self.surface = GfxSurface::new(self.pill_hwnd, w_px as u32, h_px as u32, dpi).ok();
        }
        unsafe {
            let _ = SetWindowPos(
                self.pill_hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            let _ = ShowWindow(self.pill_hwnd, SW_SHOWNOACTIVATE);
        }

        let Some(ref surface) = self.surface else {
            return;
        };
        let t = &self.tokens;
        let frame = surface.begin_frame_guard();
        unsafe {
            let ctx = &surface.d2d_ctx;
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let rect = D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: PILL_W_DIP - 0.5,
                bottom: PILL_H_DIP - 0.5,
            };
            draw_glass_surface(
                surface,
                rect,
                t.radii.pill.min(PILL_H_DIP * 0.5),
                GlassSurfaceLevel::Floating,
                t,
                if self.cfg.always_on_top && !self.flash_active {
                    0.86
                } else {
                    1.0
                },
            );
            // Subtle accent outline when actively flashing a switch
            if self.flash_active {
                if let Ok(ab) = surface.get_or_create_brush(color_with_alpha(t.accent, 0.72)) {
                    ctx.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect,
                            radiusX: t.radii.pill.min(PILL_H_DIP * 0.5),
                            radiusY: t.radii.pill.min(PILL_H_DIP * 0.5),
                        },
                        &ab,
                        1.0,
                        None,
                    );
                }
            }
            if let (Ok(font), Ok(tb)) = (
                surface.create_font_ex(
                    t.typography.caption.max(11.0),
                    FontWeight::Bold,
                    TextAlign::Center,
                    self.cfg.rtl,
                ),
                surface.get_or_create_brush(if self.flash_active { t.accent } else { t.text }),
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
        let _ = frame.finish_immediate(surface);
    }

    fn sync_hook(&mut self) {
        let want = self.cfg.flash_enabled || self.cfg.always_on_top;
        LAYOUT_HOOK_ENABLED.store(want, Ordering::Release);
        if want && self.hook.0.is_null() {
            unsafe {
                let hinst = GetModuleHandleW(None).unwrap_or_default();
                if let Ok(h) =
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(layout_kb_ll_proc), hinst, 0)
                {
                    self.hook = h;
                }
            }
        } else if !want && !self.hook.0.is_null() {
            unsafe {
                let _ = UnhookWindowsHookEx(self.hook);
            }
            self.hook = HHOOK::default();
        }
    }
}

fn ensure_class_registered() {
    LAYOUT_CLASS_REG.with(|r| {
        if !*r.borrow() {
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
                        *r.borrow_mut() = true;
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
        if changed && st.cfg.flash_enabled && !(st.fullscreen_hidden && st.cfg.hide_fullscreen) {
            if st.cfg.glass_island_enabled {
                glass_island_flash_layout(&code, &st.cfg.theme, st.cfg.rtl);
                if st.cfg.always_on_top {
                    st.render_pill();
                } else {
                    st.hide_and_release();
                }
            } else {
                st.flash_active = true;
                st.render_pill();
                unsafe {
                    let _ = SetTimer(
                        st.coord_hwnd,
                        TIMER_LAYOUT_HIDE,
                        FLASH_DURATION_MS,
                        None,
                    );
                }
            }
        } else if changed && st.cfg.always_on_top {
            st.render_pill();
        }
    });
}

/// Applies layout indicator settings (creates or tears down the hook and badge immediately).
pub fn apply_layout_indicator_config(cfg: LayoutIndicatorConfig) {
    let want_any = cfg.flash_enabled || cfg.always_on_top;
    if !want_any {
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
            *g = Some(LayoutIndicatorHost {
                coord_hwnd,
                pill_hwnd: HWND::default(),
                surface: None,
                dpi: 96.0,
                cfg,
                tokens,
                last_code: get_keyboard_layout_code(),
                fullscreen_hidden: false,
                flash_active: false,
                hook: HHOOK::default(),
            });
        } else if let Some(st) = g.as_mut() {
            st.tokens = DesignTokens::from_theme(&cfg.theme);
            st.cfg = cfg;
        }
        if let Some(st) = g.as_mut() {
            st.sync_hook();
            if st.cfg.always_on_top {
                st.render_pill();
            } else if !st.flash_active {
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
                    let _ = SetTimer(st.coord_hwnd, TIMER_LAYOUT_DEBOUNCE, DEBOUNCE_DELAY_MS, None);
                }
            }
        }
    });
}

/// Updates fullscreen suppression state (hides click-through badge and flashes when in games).
pub fn set_layout_indicator_fullscreen_hidden(hidden: bool) {
    LAYOUT_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                if st.fullscreen_hidden != hidden {
                    st.fullscreen_hidden = hidden;
                    if st.should_show_pill() {
                        st.render_pill();
                    } else {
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
    LAYOUT_TARGET_HWND.store(0, Ordering::Release);
    LAYOUT_HOST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(mut st) = g.take() {
                st.hide_and_release();
                unsafe {
                    let _ = KillTimer(st.coord_hwnd, TIMER_LAYOUT_DEBOUNCE);
                    let _ = KillTimer(st.coord_hwnd, TIMER_LAYOUT_HIDE);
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
