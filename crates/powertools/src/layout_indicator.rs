//! Zero-idle Keyboard Layout Indicator (flash pill & Always-on-Top click-through badge).
//!
//! - Hook discipline: installs `WH_KEYBOARD_LL` ONLY when `flash_enabled || always_on_top`.
//!   Disabled => 0 hooks, 0 HWNDs, 0 RAM. Early-returns in <1 µs on injected or non-modifier keys.
//! - Zero polling: detects layout switches on `EVENT_SYSTEM_FOREGROUND` and on
//!   `Alt+Shift` / `Ctrl+Shift` / `Win+Space` (including `Win` release commit!) via a single
//!   90 ms one-shot timer that kills itself immediately.
//! - Routing: when `glass_island_enabled` is true, layout switch flashes route straight into
//!   Glass Island instead of spawning a separate flash pill.
//! - Unified Liquid Glass: Win11 `RoundedBlurBackdrop` + Win10 `GlassBackdropWindow`,
//!   `draw_glass_surface(..., Floating, ...)`, shadow padding, `clamp_popup_rect_in_work_area`,
//!   `WM_DPICHANGED`, device-lost recovery, and WCAG AA contrast.

use crate::glass_island::glass_island_flash_layout;
use glass_core::{NotificationBannerPosition, ThemeConfig};
use glass_gfx::{
    clamp_popup_rect_in_work_area, color_with_alpha, dpi_from_wm_dpichanged, draw_glass_surface,
    is_windows_11_or_newer, monitor_from_cursor, monitor_from_window, DesignTokens, FontWeight,
    GfxSurface, GlassBackdropWindow, GlassSurfaceLevel, PopupAlignX, PopupAlignY,
    RoundedBlurBackdrop, TextAlign,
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

const TIMER_LAYOUT_HIDE: usize = 531;
const TIMER_LAYOUT_DEBOUNCE: usize = 532;
const FLASH_DURATION_MS: u32 = 1_350;
const DEBOUNCE_DELAY_MS: u32 = 90;
const BASE_PILL_W_DIP: f32 = 52.0;
const BASE_PILL_H_DIP: f32 = 28.0;
const SHADOW_PAD_X: f32 = 2.0;
const SHADOW_PAD_TOP: f32 = 2.0;
const SHADOW_PAD_BOT: f32 = 4.0;
const EDGE_MARGIN_DIP: f32 = 14.0;
const BANNER_CLEAR_TOP_DIP: f32 = 362.0;
const DOCK_CLEAR_BOTTOM_DIP: f32 = 76.0;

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
    comp_blur: Option<RoundedBlurBackdrop>,
    backdrop: Option<GlassBackdropWindow>,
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
static WIN_SPACE_ARMED: AtomicBool = AtomicBool::new(false);

thread_local! {
    static LAYOUT_HOST: RefCell<Option<LayoutIndicatorHost>> = const { RefCell::new(None) };
    static LAYOUT_CLASS_REG: RefCell<bool> = const { RefCell::new(false) };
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
                            // Arm Win+Space on Space-down while Win is held so releasing Win
                            // commits the layout check reliably after Windows' switcher closes.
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
            WM_DPICHANGED => {
                if let Some((new_dpi, _)) = dpi_from_wm_dpichanged(wparam, lparam) {
                    LAYOUT_HOST.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                st.dpi = new_dpi;
                                if st.should_show_pill() {
                                    st.render_pill();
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
                                    st.flash_active = false;
                                    if !st.should_show_pill() {
                                        st.hide_and_release();
                                    } else {
                                        // Repaint Always-on-Top pill to clear active-flash rim.
                                        st.render_pill();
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

        let extra_top_px = if mon.work_rect.top <= mon.rect.top + 2 {
            (crate::glass_island::glass_island_top_clearance() * scale).round() as i32
        } else {
            0
        };
        let clear_banner_px = (BANNER_CLEAR_TOP_DIP * scale).round() as i32;
        let clear_dock_px = (DOCK_CLEAR_BOTTOM_DIP * scale).round() as i32;

        let (raw_x, raw_y, align_x, align_y) = match self.cfg.banner_position {
            NotificationBannerPosition::TopRight => {
                let y = mon.work_rect.top + (10.0 * scale).round() as i32 + extra_top_px;
                if self.cfg.rtl {
                    let x = mon.work_rect.left + clear_banner_px;
                    (
                        x,
                        y,
                        PopupAlignX::AlignLeftToAnchor,
                        PopupAlignY::BelowAnchor,
                    )
                } else {
                    let x = mon.work_rect.right - clear_banner_px;
                    (
                        x,
                        y,
                        PopupAlignX::AlignRightToAnchor,
                        PopupAlignY::BelowAnchor,
                    )
                }
            }
            NotificationBannerPosition::TopCenter => {
                let work_cx = (mon.work_rect.left + mon.work_rect.right) / 2;
                let y = mon.work_rect.top + (10.0 * scale).round() as i32 + extra_top_px;
                // Offset cleanly beside TopBar Notch / TopCenter banner so they never collide.
                let side_off_px = if self.cfg.glass_island_enabled || self.cfg.always_on_top {
                    (224.0 * scale).round() as i32
                } else {
                    0
                };
                let x = if self.cfg.rtl {
                    work_cx - side_off_px
                } else {
                    work_cx + side_off_px
                };
                (x, y, PopupAlignX::CenterOnAnchor, PopupAlignY::BelowAnchor)
            }
            NotificationBannerPosition::BottomCenter => {
                let work_cx = (mon.work_rect.left + mon.work_rect.right) / 2;
                let y = mon.work_rect.bottom - clear_dock_px;
                (
                    work_cx,
                    y,
                    PopupAlignX::CenterOnAnchor,
                    PopupAlignY::AboveAnchor,
                )
            }
        };

        let (x_px, y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            raw_x,
            raw_y,
            w_px,
            h_px,
            mon.work_rect,
            margin_px,
            align_x,
            align_y,
        );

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

        let rad_dip = self.tokens.radii.pill.min(pill_h_dip * 0.5);
        let pad_x_px = (SHADOW_PAD_X * scale).round();
        let pad_top_px = (SHADOW_PAD_TOP * scale).round();
        let pill_w_px = (pill_w_dip * scale).round();
        let pill_h_px = (pill_h_dip * scale).round();
        let rad_px = (rad_dip * scale).round();

        let blur_on = self.tokens.effects.blur_enabled;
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
        unsafe {
            let ctx = &surface.d2d_ctx;
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let rect = D2D_RECT_F {
                left: SHADOW_PAD_X,
                top: SHADOW_PAD_TOP,
                right: SHADOW_PAD_X + pill_w_dip,
                bottom: SHADOW_PAD_TOP + pill_h_dip,
            };
            draw_glass_surface(
                surface,
                rect,
                rad_dip,
                GlassSurfaceLevel::Floating,
                t,
                if self.cfg.always_on_top && !self.flash_active {
                    0.88
                } else {
                    1.0
                },
            );
            // Accent specular ring when flashing a switch; keep high-contrast `t.text` for WCAG AA!
            if self.flash_active {
                if let Ok(ab) = surface.get_or_create_brush(color_with_alpha(t.accent, 0.82)) {
                    ctx.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect,
                            radiusX: rad_dip,
                            radiusY: rad_dip,
                        },
                        &ab,
                        1.25,
                        None,
                    );
                }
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
        if let Err(e) = frame.finish_immediate(surface) {
            if let Some(ref mut s) = self.surface {
                let _ = s.recover_after_error(self.pill_hwnd, e.code().0);
            }
        }
    }

    fn sync_hook(&mut self) {
        let want = self.cfg.flash_enabled || self.cfg.always_on_top;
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
                    let _ = SetTimer(st.coord_hwnd, TIMER_LAYOUT_HIDE, FLASH_DURATION_MS, None);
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
                comp_blur: None,
                backdrop: None,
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
            if !cfg.flash_enabled || cfg.glass_island_enabled {
                st.flash_active = false;
                unsafe {
                    let _ = KillTimer(st.coord_hwnd, TIMER_LAYOUT_HIDE);
                }
            }
            st.cfg = cfg;
        }
        if let Some(st) = g.as_mut() {
            st.sync_hook();
            if st.should_show_pill() {
                st.render_pill();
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
