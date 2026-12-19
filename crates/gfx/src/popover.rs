use crate::backdrop::{
    compute_backdrop_inset_for_os, defer_window_pos_pair, is_windows_11_or_newer,
    GlassBackdropWindow,
};
use crate::composition_blur::RoundedBlurBackdrop;
use crate::monitor::{
    clamp_popup_rect_in_work_area, dpi_from_wm_dpichanged, monitor_from_point, PopupAlignX,
    PopupAlignY,
};
use crate::surface::{FontWeight, GfxSurface, TextAlign};
use crate::theme::{color_with_alpha, draw_specular_rim, DesignTokens};
use glass_core::{Spring, ThemeConfig};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ROUNDED_RECT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE,
    TRACKMOUSEEVENT, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_RETURN, VK_SHIFT, VK_SPACE, VK_TAB,
    VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, LoadCursorW, PeekMessageW, PostMessageW, PostQuitMessage,
    RegisterClassExW, SetCursor, SetForegroundWindow, SetWindowPos, SetWindowsHookExW, ShowWindow,
    TranslateMessage, UnhookWindowsHookEx, WaitMessage, HHOOK, HMENU, HTCLIENT, HWND_TOPMOST,
    IDC_ARROW, MSG, MSLLHOOKSTRUCT, PM_REMOVE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_SHOW,
    WA_INACTIVE, WH_MOUSE_LL, WM_ACTIVATE, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_DPICHANGED,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_QUIT,
    WM_RBUTTONDOWN, WM_SETCURSOR, WNDCLASSEXW, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

static ACTIVE_MODAL_HWND: AtomicIsize = AtomicIsize::new(0);
static TRANSIENT_HOOK_HWND: AtomicIsize = AtomicIsize::new(0);
static LAST_OUTSIDE_DISMISS_MS: AtomicU64 = AtomicU64::new(0);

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
                if raw != 0 && lparam.0 != 0 {
                    let hwnd = HWND(raw as *mut _);
                    if IsWindow(hwnd).as_bool() && GetCapture() != hwnd {
                        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
                        let mut rect = RECT::default();
                        if GetWindowRect(hwnd, &mut rect).is_ok() {
                            let inside = info.pt.x >= rect.left
                                && info.pt.x <= rect.right
                                && info.pt.y >= rect.top
                                && info.pt.y <= rect.bottom;
                            if !inside {
                                LAST_OUTSIDE_DISMISS_MS.store(now_epoch_ms(), Ordering::SeqCst);
                                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                            }
                        }
                    }
                }
            }
        }
        CallNextHookEx(HHOOK::default(), code, wparam, lparam)
    }))
    .unwrap_or_else(|_| CallNextHookEx(HHOOK::default(), code, wparam, lparam))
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

/// RAII guard tracking the currently open transient popup/modal window so clicking a
/// `WS_EX_NOACTIVATE` bar (`TopBar` / `Dock`) OR clicking anywhere outside on the desktop/other apps
/// cleanly closes the popup without requiring foreground focus.
pub struct ActiveModalGuard {
    prev: isize,
    prev_hook_hwnd: isize,
    mouse_hook: HHOOK,
    popup_hwnd: HWND,
    prev_ext_fg: HWND,
}

impl ActiveModalGuard {
    /// Registers a persistent modal window (e.g. Settings) that should NOT auto-close on outside clicks.
    pub fn register(hwnd: HWND) -> Self {
        let prev = ACTIVE_MODAL_HWND.swap(hwnd.0 as isize, Ordering::SeqCst);
        Self {
            prev,
            prev_hook_hwnd: 0,
            mouse_hook: HHOOK::default(),
            popup_hwnd: HWND::default(),
            prev_ext_fg: HWND::default(),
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
        let mouse_hook = unsafe {
            SetWindowsHookExW(WH_MOUSE_LL, Some(outside_click_mouse_proc), None, 0)
                .unwrap_or_default()
        };
        Self {
            prev,
            prev_hook_hwnd,
            mouse_hook,
            popup_hwnd: hwnd,
            prev_ext_fg,
        }
    }
}

impl Drop for ActiveModalGuard {
    fn drop(&mut self) {
        if !self.mouse_hook.0.is_null() {
            unsafe {
                let _ = UnhookWindowsHookEx(self.mouse_hook);
            }
        }
        if !self.popup_hwnd.0.is_null() {
            TRANSIENT_HOOK_HWND.store(self.prev_hook_hwnd, Ordering::SeqCst);
        }
        ACTIVE_MODAL_HWND.store(self.prev, Ordering::SeqCst);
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

#[derive(Debug, Clone)]
pub enum PopoverEntry {
    Item {
        id: usize,
        label: String,
        danger: bool,
    },
    Separator,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopoverAnchor {
    /// Opens upward above `(anchor_x, anchor_y)` with downward pointer arrow `▼` (for Bottom Dock).
    AboveDock,
    /// Opens downward below `(anchor_x, anchor_y)` with upward pointer arrow `▲` (for Top Finder Bar).
    BelowTopBar,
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
    arrow_x_dip: f32,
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
}

thread_local! {
    static POPOVER: RefCell<Option<PopoverState>> = const { RefCell::new(None) };
    static CLASS_REGISTERED: RefCell<bool> = const { RefCell::new(false) };
}

static POPOVER_OPEN: AtomicBool = AtomicBool::new(false);

const ITEM_H: f32 = 28.0;
const SEP_H: f32 = 9.0;
const PAD_V: f32 = 6.0;
const ARROW_H: f32 = 8.0;

impl PopoverState {
    fn body_top(&self) -> f32 {
        match self.anchor {
            PopoverAnchor::AboveDock => 2.0,
            PopoverAnchor::BelowTopBar => ARROW_H + 2.0,
        }
    }

    fn body_bottom(&self) -> f32 {
        match self.anchor {
            PopoverAnchor::AboveDock => self.height_dip - ARROW_H - 2.0,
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
        let rad_px = (self.tokens.radii.popover * self.dpi / 96.0).round() as i32;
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
        let ax = self.arrow_x_dip.clamp(18.0, self.width_dip - 18.0);
        let origin_y = match self.anchor {
            PopoverAnchor::AboveDock => bottom + ARROW_H,
            PopoverAnchor::BelowTopBar => top - ARROW_H,
        };
        let anim_scale = if self.tokens.motion.enabled {
            0.96 + 0.04 * a
        } else {
            1.0
        };
        let sl = ax + (left - ax) * anim_scale;
        let sr = ax + (right - ax) * anim_scale;
        let st = origin_y + (top - origin_y) * anim_scale;
        let sb = origin_y + (bottom - origin_y) * anim_scale;
        let rad_dip = self.tokens.radii.popover * anim_scale;
        if let Some(ref mut cb) = self.comp_blur {
            cb.update_pill(
                sl * scale_dpi + 0.5,
                st * scale_dpi + 0.5,
                ((sr - sl) * scale_dpi - 1.0).max(1.0),
                ((sb - st) * scale_dpi - 1.0).max(1.0),
                (rad_dip * scale_dpi - 0.5).max(0.0),
            );
        }
    }

    fn hit_test(&self, y_dip: f32) -> Option<usize> {
        let mut y = self.body_top() + PAD_V;
        for (i, entry) in self.entries.iter().enumerate() {
            let h = match entry {
                PopoverEntry::Item { .. } => ITEM_H,
                PopoverEntry::Separator => SEP_H,
            };
            if y_dip >= y && y_dip < y + h {
                if matches!(entry, PopoverEntry::Item { .. }) {
                    return Some(i);
                }
                return None;
            }
            y += h;
        }
        None
    }

    fn item_indices(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| matches!(e, PopoverEntry::Item { .. }).then_some(i))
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
            self.closing = true;
            if !self.tokens.motion.enabled {
                self.closed = true;
                self.animating = false;
                if let Some(ref mut cb) = self.comp_blur {
                    cb.set_visible(false);
                }
                if let Some(ref bd) = self.backdrop {
                    bd.hide();
                }
                return;
            }
            self.open_spring.config = self.tokens.motion.close_spring;
            self.open_spring.set_target(0.0);
            if !self.animating {
                self.last_frame = Instant::now();
            }
            self.animating = true;
        }
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().clamp(0.0002, 0.018);
        self.last_frame = now;

        let still = self.tokens.motion.step_spring(&mut self.open_spring, dt);
        let t = self.open_spring.value.clamp(0.0, 1.0);
        if self.closing && t <= 0.05 {
            self.closed = true;
            self.animating = false;
            return;
        }
        let slide_dir = match self.anchor {
            PopoverAnchor::BelowTopBar => -8.0,
            PopoverAnchor::AboveDock => 8.0,
        };
        let slide_y = ((1.0 - t) * slide_dir * self.dpi / 96.0).round() as i32;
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
                let pop_rad = t.radii.popover;
                let top_c = t.surface_elevated;
                let bot_c = t.surface_glass;
                let arrow_c = match self.anchor {
                    PopoverAnchor::AboveDock => bot_c,
                    PopoverAnchor::BelowTopBar => top_c,
                };
                let outer_hairline_c = D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: if t.dark { 0.32 } else { 0.14 },
                };
                let hover_color = color_with_alpha(t.accent, if t.dark { 0.86 } else { 0.92 });
                let pressed_color =
                    color_with_alpha(t.accent_active, if t.dark { 0.94 } else { 0.96 });
                let sep_color = t.divider;
                let text_color = t.text;
                let hover_text_color = t.accent_text;
                let danger_color = t.danger;

                // Origin-aware micro-scale from trigger arrow tip (never center, never scale(0))
                let ax = self.arrow_x_dip.clamp(18.0, self.width_dip - 18.0);
                let origin_y = match self.anchor {
                    PopoverAnchor::AboveDock => bottom + ARROW_H,
                    PopoverAnchor::BelowTopBar => top - ARROW_H,
                };
                let scale = if t.motion.enabled {
                    0.96 + 0.04 * a
                } else {
                    1.0
                };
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
                if let Ok(sh_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: if t.dark { 0.20 } else { 0.11 },
                }) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: body.left - 1.0,
                                top: body.top + 1.2,
                                right: body.right + 1.0,
                                bottom: body.bottom + 2.4,
                            },
                            radiusX: pop_rad + 0.5,
                            radiusY: pop_rad + 0.5,
                        },
                        &sh_b,
                    );
                }

                let Ok(arrow_brush) = self.surface.get_or_create_brush(arrow_c) else {
                    ctx.SetTransform(&Matrix3x2::identity());
                    return;
                };
                let Ok(outer_hairline) = self.surface.get_or_create_brush(outer_hairline_c) else {
                    ctx.SetTransform(&Matrix3x2::identity());
                    return;
                };
                let Ok(hover_brush) = self.surface.get_or_create_brush(hover_color) else {
                    ctx.SetTransform(&Matrix3x2::identity());
                    return;
                };
                let Ok(pressed_brush) = self.surface.get_or_create_brush(pressed_color) else {
                    ctx.SetTransform(&Matrix3x2::identity());
                    return;
                };
                let Ok(sep_brush) = self.surface.get_or_create_brush(sep_color) else {
                    ctx.SetTransform(&Matrix3x2::identity());
                    return;
                };
                let Ok(text_brush) = self.surface.get_or_create_brush(text_color) else {
                    ctx.SetTransform(&Matrix3x2::identity());
                    return;
                };
                let Ok(hover_text_brush) = self.surface.get_or_create_brush(hover_text_color)
                else {
                    ctx.SetTransform(&Matrix3x2::identity());
                    return;
                };
                let Ok(danger_brush) = self.surface.get_or_create_brush(danger_color) else {
                    ctx.SetTransform(&Matrix3x2::identity());
                    return;
                };
                let Ok(font) = self.surface.create_font_ex(
                    t.typography.body,
                    FontWeight::Regular,
                    TextAlign::Leading,
                    self.rtl,
                ) else {
                    ctx.SetTransform(&Matrix3x2::identity());
                    return;
                };

                let rounded = D2D1_ROUNDED_RECT {
                    rect: body,
                    radiusX: pop_rad,
                    radiusY: pop_rad,
                };
                if let Ok(grad_brush) = self.surface.get_or_create_vertical_gradient(
                    top_c,
                    bot_c,
                    body.top,
                    body.bottom,
                ) {
                    ctx.FillRoundedRectangle(&rounded, &grad_brush);
                } else {
                    ctx.FillRoundedRectangle(&rounded, &arrow_brush);
                }
                if t.effects.blur_enabled && !t.effects.high_contrast {
                    let sheen_bot = body.top + ((body.bottom - body.top) * 0.32).clamp(10.0, 64.0);
                    if let Ok(sb) = self.surface.get_or_create_vertical_gradient(
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: if t.dark { 0.065 } else { 0.16 },
                        },
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.0,
                        },
                        body.top,
                        sheen_bot,
                    ) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: body.left + 1.0,
                                    top: body.top + 0.8,
                                    right: (body.right - 1.0).max(body.left + 1.0),
                                    bottom: sheen_bot,
                                },
                                radiusX: (pop_rad - 1.0).max(0.0),
                                radiusY: (pop_rad - 1.0).max(0.0),
                            },
                            &sb,
                        );
                    }
                }
                let _ = outer_hairline;
                draw_specular_rim(&self.surface, body, pop_rad, t, 0.78);

                // Pointer arrow (▼ for dock, ▲ for topbar) — cached path geometry translated to (ax, edge_y)
                match self.anchor {
                    PopoverAnchor::AboveDock => {
                        if let Ok(geom) =
                            self.surface
                                .get_or_create_path_geometry(0x504F_0001, |sink| {
                                    sink.BeginFigure(
                                        D2D_POINT_2F { x: -7.5, y: -1.5 },
                                        D2D1_FIGURE_BEGIN_FILLED,
                                    );
                                    sink.AddLine(D2D_POINT_2F {
                                        x: 0.0,
                                        y: ARROW_H - 0.5,
                                    });
                                    sink.AddLine(D2D_POINT_2F { x: 7.5, y: -1.5 });
                                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                                    Ok(())
                                })
                        {
                            ctx.SetTransform(&(Matrix3x2::translation(ax, bottom) * origin_xf));
                            ctx.FillGeometry(&geom, &arrow_brush, None);
                            ctx.SetTransform(&origin_xf);
                        }
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: ax - 7.5,
                                y: bottom,
                            },
                            D2D_POINT_2F {
                                x: ax,
                                y: bottom + ARROW_H - 0.5,
                            },
                            &outer_hairline,
                            0.9,
                            None,
                        );
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: ax,
                                y: bottom + ARROW_H - 0.5,
                            },
                            D2D_POINT_2F {
                                x: ax + 7.5,
                                y: bottom,
                            },
                            &outer_hairline,
                            0.9,
                            None,
                        );
                    }
                    PopoverAnchor::BelowTopBar => {
                        if let Ok(geom) =
                            self.surface
                                .get_or_create_path_geometry(0x504F_0002, |sink| {
                                    sink.BeginFigure(
                                        D2D_POINT_2F { x: -7.5, y: 1.5 },
                                        D2D1_FIGURE_BEGIN_FILLED,
                                    );
                                    sink.AddLine(D2D_POINT_2F {
                                        x: 0.0,
                                        y: -ARROW_H + 0.5,
                                    });
                                    sink.AddLine(D2D_POINT_2F { x: 7.5, y: 1.5 });
                                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                                    Ok(())
                                })
                        {
                            ctx.SetTransform(&(Matrix3x2::translation(ax, top) * origin_xf));
                            ctx.FillGeometry(&geom, &arrow_brush, None);
                            ctx.SetTransform(&origin_xf);
                        }
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: ax - 7.5,
                                y: top,
                            },
                            D2D_POINT_2F {
                                x: ax,
                                y: top - ARROW_H + 0.5,
                            },
                            &outer_hairline,
                            0.9,
                            None,
                        );
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: ax,
                                y: top - ARROW_H + 0.5,
                            },
                            D2D_POINT_2F {
                                x: ax + 7.5,
                                y: top,
                            },
                            &outer_hairline,
                            0.9,
                            None,
                        );
                    }
                }

                // Menu items
                let mut y = top + PAD_V;
                for (i, entry) in self.entries.iter().enumerate() {
                    match entry {
                        PopoverEntry::Separator => {
                            let ly = y + SEP_H * 0.5;
                            ctx.DrawLine(
                                D2D_POINT_2F { x: 14.0, y: ly },
                                D2D_POINT_2F {
                                    x: self.width_dip - 14.0,
                                    y: ly,
                                },
                                &sep_brush,
                                0.85,
                                None,
                            );
                            y += SEP_H;
                        }
                        PopoverEntry::Item { label, danger, .. } => {
                            let is_hovered = self.hovered_idx == Some(i)
                                || (self.kb_nav && self.focused_idx == Some(i));
                            let is_pressed =
                                self.pressed_idx == Some(i) && self.hovered_idx == Some(i);
                            let press_inset = if is_pressed { 1.4 } else { 0.0 };
                            let row_rect = D2D_RECT_F {
                                left: 7.0 + press_inset,
                                top: y + 1.0 + press_inset * 0.4,
                                right: self.width_dip - 7.0 - press_inset,
                                bottom: y + ITEM_H - 1.0 - press_inset * 0.4,
                            };
                            let row_rr = D2D1_ROUNDED_RECT {
                                rect: row_rect,
                                radiusX: t.radii.control,
                                radiusY: t.radii.control,
                            };
                            if is_pressed {
                                ctx.FillRoundedRectangle(
                                    &row_rr,
                                    if *danger {
                                        &danger_brush
                                    } else {
                                        &pressed_brush
                                    },
                                );
                            } else if is_hovered {
                                if *danger {
                                    if let Ok(dh) = self
                                        .surface
                                        .get_or_create_brush(color_with_alpha(t.danger, 0.88))
                                    {
                                        ctx.FillRoundedRectangle(&row_rr, &dh);
                                    }
                                } else {
                                    ctx.FillRoundedRectangle(&row_rr, &hover_brush);
                                }
                            }
                            if self.kb_nav && self.focused_idx == Some(i) {
                                crate::components::draw_focus_ring(
                                    &self.surface,
                                    row_rect,
                                    t.radii.control,
                                    t,
                                    1.0,
                                );
                            }
                            let text_rect = D2D_RECT_F {
                                left: 16.0,
                                top: y,
                                right: self.width_dip - 16.0,
                                bottom: y + ITEM_H,
                            };
                            let wide: Vec<u16> = label.encode_utf16().collect();
                            let brush = if is_pressed || is_hovered {
                                &hover_text_brush
                            } else if *danger {
                                &danger_brush
                            } else {
                                &text_brush
                            };
                            ctx.DrawText(
                                &wide,
                                &font,
                                &text_rect,
                                brush,
                                D2D1_DRAW_TEXT_OPTIONS_NONE,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                            y += ITEM_H;
                        }
                    }
                }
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
    match msg {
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
                            st.kb_nav = false;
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
                        if st.hovered_idx.is_some() || st.pressed_idx.is_some() {
                            st.hovered_idx = None;
                            st.pressed_idx = None;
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
                                    if let PopoverEntry::Item { id, .. } = st.entries[idx] {
                                        st.selected_id = Some(id);
                                        st.closed = true;
                                        return;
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
            let shift_held = unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if vk == VK_ESCAPE.0 {
                            st.request_close();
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
                                if let Some(PopoverEntry::Item { id, .. }) = st.entries.get(idx) {
                                    st.selected_id = Some(*id);
                                    st.closed = true;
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
            POPOVER.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if state != WA_INACTIVE {
                            st.activated = true;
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
                            let rad_px = (st.tokens.radii.popover * new_dpi / 96.0).round() as i32;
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
            .map(|e| match e {
                PopoverEntry::Item { .. } => ITEM_H,
                PopoverEntry::Separator => SEP_H,
            })
            .sum();
        let height_dip = content_h + PAD_V * 2.0 + ARROW_H + 4.0;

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
        let measured_max_w = surface
            .create_font_ex(
                tokens.typography.body,
                FontWeight::Regular,
                TextAlign::Leading,
                rtl,
            )
            .ok()
            .map(|f| {
                entries
                    .iter()
                    .filter_map(|e| match e {
                        PopoverEntry::Item { label, .. } => {
                            Some(surface.measure_text_width(label, &f))
                        }
                        PopoverEntry::Separator => None,
                    })
                    .fold(0.0_f32, f32::max)
            })
            .unwrap_or(145.0);
        let width_dip = (measured_max_w + 38.0).clamp(192.0, 312.0);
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

        let arrow_x_dip = (anchor_x_px - x_px) as f32 * 96.0 / dpi;

        // Prefer Win11 single-HWND `RoundedBlurBackdrop` (exact geometric corner clip, zero
        // protruding square/8-DIP corners); fall back to `GlassBackdropWindow` on Win10.
        let (comp_blur, backdrop) = if tokens.effects.blur_enabled && is_windows_11_or_newer() {
            match RoundedBlurBackdrop::new(temp_hwnd, 26.0) {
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
            PopoverAnchor::BelowTopBar => -8.0,
            PopoverAnchor::AboveDock => 8.0,
        };
        let slide_y0 = if tokens.motion.enabled {
            (slide_dir * dpi / 96.0).round() as i32
        } else {
            0
        };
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

        let mut open_spring = Spring::new(0.0, tokens.motion.open_spring);
        if tokens.motion.enabled {
            open_spring.set_target(1.0);
        } else {
            open_spring.snap(1.0);
        }
        let rad_px = (tokens.radii.popover * dpi / 96.0).round() as i32;
        let anim_on = tokens.motion.enabled;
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
            arrow_x_dip,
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
            animating: anim_on,
            last_frame: Instant::now(),
            activated: false,
            opened_at: Instant::now(),
            closed: false,
            tracking: false,
        };
        st.sync_comp_blur();
        st.render();
        let init_bd = st.backdrop_rect_px(y_px + slide_y0);
        let init_inset_bd = st.inset_backdrop_rect_px(y_px + slide_y0);
        POPOVER.with(|c| {
            let mut guard = c.borrow_mut();
            *guard = Some(st);
        });
        let _modal_guard = ActiveModalGuard::register_transient(temp_hwnd);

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
                                SWP_SHOWWINDOW,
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
        let _ = ShowWindow(temp_hwnd, SW_SHOW);
        force_foreground_window(temp_hwnd);
        POPOVER.with(|c| {
            if let Some(st) = c.borrow_mut().as_mut() {
                st.last_frame = Instant::now();
            }
        });

        let mut msg = MSG::default();
        let mut quit_received = false;
        loop {
            let (is_closed, animating) = POPOVER.with(|c| {
                c.borrow()
                    .as_ref()
                    .map(|s| (s.closed, s.animating))
                    .unwrap_or((true, false))
            });
            if is_closed {
                break;
            }
            if animating {
                while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        PostQuitMessage(msg.wParam.0 as i32);
                        quit_received = true;
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    let closed_now = POPOVER.with(|c| {
                        c.try_borrow()
                            .ok()
                            .and_then(|g| g.as_ref().map(|s| s.closed))
                            .unwrap_or(true)
                    });
                    if closed_now {
                        break;
                    }
                }
                if quit_received {
                    break;
                }
                let still_anim = POPOVER.with(|c| {
                    if let Ok(mut guard) = c.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if !st.closed {
                                st.step_frame();
                            }
                            return st.animating && !st.closed;
                        }
                    }
                    false
                });
                if still_anim {
                    crate::wait_for_vblank_or_fallback();
                }
            } else {
                let _ = WaitMessage();
                while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        PostQuitMessage(msg.wParam.0 as i32);
                        quit_received = true;
                        break;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                    let closed_now = POPOVER.with(|c| {
                        c.try_borrow()
                            .ok()
                            .and_then(|g| g.as_ref().map(|s| s.closed))
                            .unwrap_or(true)
                    });
                    if closed_now {
                        break;
                    }
                }
                if quit_received {
                    break;
                }
            }
        }

        let result = POPOVER.with(|c| {
            let taken = c.borrow_mut().take();
            taken.and_then(|s| s.selected_id)
        });
        drop(_modal_guard);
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
