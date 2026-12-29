//! Opt-in custom `Alt+Tab` live DWM window switcher (`L4 CommandOverlay`, `R_HERO = 28 DIP`).
//!
//! Safety & zero-idle guarantees:
//! - Default `ON` (`config.powertools.alt_tab_switcher == true`); when turned off -> **zero** hooks, **zero**
//!   threads, **zero** HWNDs, **0 MB** RAM.
//! - When opted in, the `WH_KEYBOARD_LL` hook intercepts `Alt+Tab` across both desktop apps
//!   and borderless/fullscreen games (including CS2 Fullscreen Windowed where Windows DXGI Flip
//!   reports `QUNS_RUNNING_D3D_FULL_SCREEN`), posting messages asynchronously
//!   (`WM_APP_ALT_TAB_OPEN` / `WM_APP_ALT_TAB_COMMIT`) with fast-tap commit tracking so even
//!   sub-30ms taps minimize to `Desktop` or switch windows reliably with zero UI/COM inside the hook.
//! - Uses a clean 3-HWND z-order stack (`overlay_hwnd` -> blur-free `thumb_hwnd` -> `backdrop_hwnd`)
//!   with `DWM_TNP_SOURCECLIENTAREAONLY = true`, `GetClientRect`-first fitting, tight union
//!   `SetWindowRgn`, and `D2D1_PRIMITIVE_BLEND_COPY` cutouts so live DWM previews stay razor-sharp.
//! - Live DWM thumbnails (`DwmRegisterThumbnail`) are unregistered immediately via
//!   `DwmUnregisterThumbnail` on window close or switcher dismiss (`0 MB` idle).
//! - Cleanly cancels and restores prior foreground HWND on `Esc`, `WM_KILLFOCUS`, or
//!   `WM_CAPTURECHANGED`, and activates the selected HWND (or minimizes all via
//!   `show_desktop_native()` when `Desktop` is chosen) strictly outside any `RefCell` borrow.

use crate::input_hooks;
use glass_core::logging::log_msg;
use glass_core::{concentric_radius, LogLevel, Spring, SpringConfig, ThemeConfig, UiLang, R_HERO};
use glass_gfx::{
    active_modal_hwnd, clamp_popup_rect_in_work_area, color_with_alpha, draw_glass_surface,
    draw_specular_rim, draw_vec_close_x, draw_vec_display, force_foreground_window,
    monitor_from_cursor, os_backdrop_tier, ActiveModalGuard, DesignTokens, FontWeight, GfxSurface,
    GlassBackdropWindow, GlassSurfaceLevel, IconBitmap, MotionTokens, OsBackdropTier, PopupAlignX,
    PopupAlignY, RoundedBlurBackdrop, TextAlign, HAIRLINE_DARK, HAIRLINE_LIGHT,
};
use glass_win_shell::{
    close_window, enumerate_app_windows_including_fg, extract_icon_from_hwnd, is_own_window,
    reclaim_topmost, restore_and_focus_window, show_desktop_from_hwnd, switch_window_from_alt_tab,
    yield_topmost_to_foreground, ComApartmentGuard, WindowInfo,
};
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_PRIMITIVE_BLEND_COPY,
    D2D1_PRIMITIVE_BLEND_SOURCE_OVER, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CombineRgn, CreateRoundRectRgn, DeleteObject, EndPaint, SetWindowRgn, HBRUSH, HRGN,
    PAINTSTRUCT, RGN_OR,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DELETE, VK_DOWN,
    VK_END, VK_ESCAPE, VK_HOME, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_MENU, VK_RCONTROL,
    VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_SHIFT, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BeginDeferWindowPos, CallNextHookEx, CreateWindowExW, DefWindowProcW, DeferWindowPos,
    DestroyWindow, EndDeferWindowPos, GetClientRect, GetForegroundWindow, IsIconic, IsWindow,
    LoadCursorW, PostMessageW, RegisterClassExW, SetTimer, SetWindowPos, ShowWindow, HHOOK, HMENU,
    HWND_TOPMOST, IDC_ARROW, KBDLLHOOKSTRUCT, LLKHF_ALTDOWN, LLKHF_INJECTED, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
    WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_PAINT, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

/// Posted asynchronously by the opt-in `Alt+Tab` hook
/// (`wparam` bit `0 = reverse`, bit `1 = sticky Ctrl+Alt+Tab`).
pub const WM_APP_ALT_TAB_OPEN: u32 = WM_APP + 252;
const WM_APP_ALT_TAB_CYCLE: u32 = WM_APP + 253;
const WM_APP_ALT_TAB_COMMIT: u32 = WM_APP + 254;
const WM_APP_ALT_TAB_ICONS: u32 = WM_APP + 255;

/// Commits when the hook missed the release of `Alt` (it went to an elevated window, for example).
const ALT_RELEASE_TIMER_ID: usize = 1;
const ALT_RELEASE_POLL_MS: u32 = 100;

const OUTER_PAD_DIP: f32 = 14.0;
const GRID_GAP_DIP: f32 = 12.0;
const TILE_PAD_DIP: f32 = 10.0;
const TILE_HDR_H_DIP: f32 = 24.0;
const TILE_THUMB_H_DIP: f32 = 106.0;
const TILE_W_DIP: f32 = 216.0;
const TILE_H_DIP: f32 = TILE_PAD_DIP * 2.0 + TILE_HDR_H_DIP + TILE_THUMB_H_DIP;
const MIN_TILE_W_DIP: f32 = 150.0;
const MIN_TILE_H_DIP: f32 = 110.0;
const MAX_ALT_TAB_COLS: usize = 8;
const SCROLL_THUMB_W_DIP: f32 = 3.0;
const WHEEL_NOTCH: i32 = 120;

/// Pure keyboard action produced by [`AltTabState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AltTabAction {
    None,
    ActivateIndex(usize),
    Cancel,
}

/// Final post-dismissal outcome executed strictly outside `RefCell` borrows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AltTabOutcome {
    Cancel,
    ActivateWindow(isize),
    ShowDesktop,
}

/// Entry displayed inside the custom `Alt+Tab` live grid.
#[derive(Debug, Clone)]
pub enum SwitcherEntry {
    Window(WindowInfo),
    Desktop,
}

impl SwitcherEntry {
    pub fn is_desktop(&self) -> bool {
        matches!(self, Self::Desktop)
    }

    pub fn window_hwnd(&self) -> Option<isize> {
        match self {
            Self::Window(w) => Some(w.hwnd),
            Self::Desktop => None,
        }
    }
}

/// Pure, Win32-free state machine for `Alt+Tab` keyboard cycling & grid navigation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AltTabState {
    pub count: usize,
    pub selected: usize,
    pub cols: usize,
    pub active: bool,
    pub sticky: bool,
    /// First grid row on screen; rows above and below it are scrolled out.
    pub first_row: usize,
    pub visible_rows: usize,
}

impl AltTabState {
    pub fn open(count: usize, reverse: bool) -> Self {
        Self::open_ex(count, reverse, false)
    }

    pub fn open_ex(count: usize, reverse: bool, sticky: bool) -> Self {
        let (cols, rows) = compute_grid_dims(count);
        let selected = if count <= 1 {
            0
        } else if reverse {
            count - 1
        } else {
            1
        };
        Self {
            count,
            selected,
            cols: cols.max(1),
            active: count > 0,
            sticky,
            first_row: 0,
            visible_rows: rows.max(1),
        }
    }

    /// Applies the on-screen grid chosen for the monitor and scrolls the selection into view.
    pub fn set_viewport(&mut self, cols: usize, visible_rows: usize) {
        self.cols = cols.max(1);
        self.visible_rows = visible_rows.max(1);
        self.reveal_selected();
    }

    pub fn rows(&self) -> usize {
        self.count.div_ceil(self.cols.max(1))
    }

    fn max_first_row(&self) -> usize {
        self.rows().saturating_sub(self.visible_rows)
    }

    fn reveal_selected(&mut self) {
        let row = self.selected / self.cols.max(1);
        if row < self.first_row {
            self.first_row = row;
        } else if row >= self.first_row + self.visible_rows {
            self.first_row = row + 1 - self.visible_rows;
        }
        self.first_row = self.first_row.min(self.max_first_row());
    }

    /// On-screen grid slot of entry `idx`, or `None` while it is scrolled out.
    pub fn visible_slot(&self, idx: usize) -> Option<usize> {
        let cols = self.cols.max(1);
        let first = self.first_row * cols;
        (idx >= first && idx < first + self.visible_rows * cols && idx < self.count)
            .then(|| idx - first)
    }

    /// On-screen `(column, row)` of the selection.
    fn selected_cell(&self) -> (f32, f32) {
        let cols = self.cols.max(1);
        let row = (self.selected / cols).saturating_sub(self.first_row);
        ((self.selected % cols) as f32, row as f32)
    }

    /// Scrolls by whole rows, keeping the selection on screen. `false` when already at the edge.
    pub fn scroll_rows(&mut self, delta: isize) -> bool {
        let next = self
            .first_row
            .saturating_add_signed(delta)
            .min(self.max_first_row());
        if next == self.first_row {
            return false;
        }
        self.first_row = next;
        let cols = self.cols.max(1);
        let row = (self.selected / cols).clamp(next, next + self.visible_rows - 1);
        self.selected = (row * cols + self.selected % cols).min(self.count.saturating_sub(1));
        true
    }

    pub fn select_first(&mut self) {
        if self.count > 0 {
            self.selected = 0;
            self.reveal_selected();
        }
    }

    pub fn select_last(&mut self) {
        if self.count > 0 {
            self.selected = self.count - 1;
            self.reveal_selected();
        }
    }

    pub fn should_commit_on_alt_release(&self) -> bool {
        self.active && !self.sticky
    }

    pub fn cycle_next(&mut self) {
        if self.count == 0 {
            self.active = false;
            return;
        }
        self.selected = (self.selected + 1) % self.count;
        self.reveal_selected();
    }

    pub fn cycle_prev(&mut self) {
        if self.count == 0 {
            self.active = false;
            return;
        }
        self.selected = if self.selected == 0 {
            self.count - 1
        } else {
            self.selected - 1
        };
        self.reveal_selected();
    }

    pub fn move_dir(&mut self, dx: isize, dy: isize) {
        if self.count <= 1 {
            return;
        }
        let cols = self.cols.max(1) as isize;
        let rows = self.count.div_ceil(self.cols.max(1)) as isize;
        let cur = self.selected as isize;
        let r = cur / cols;
        let c = cur % cols;
        if dx != 0 {
            let next_linear = (cur + dx).rem_euclid(self.count as isize);
            self.selected = next_linear as usize;
        } else if dy != 0 {
            let mut nr = (r + dy).rem_euclid(rows);
            let mut candidate = nr * cols + c;
            if candidate >= self.count as isize {
                nr = (nr + dy).rem_euclid(rows);
                candidate = (nr * cols + c).min(self.count as isize - 1);
            }
            if candidate >= 0 {
                self.selected = candidate as usize;
            }
        }
        self.reveal_selected();
    }

    pub fn confirm(&mut self) -> AltTabAction {
        if !self.active || self.count == 0 {
            self.active = false;
            return AltTabAction::Cancel;
        }
        self.active = false;
        AltTabAction::ActivateIndex(self.selected.min(self.count - 1))
    }

    pub fn cancel(&mut self) -> AltTabAction {
        self.active = false;
        AltTabAction::Cancel
    }

    /// Removes window at `idx`; returns `true` when switcher should stay open.
    pub fn remove_at(&mut self, idx: usize) -> bool {
        if idx >= self.count {
            return self.active;
        }
        self.count -= 1;
        if self.count == 0 {
            self.selected = 0;
            self.active = false;
            return false;
        }
        // The window keeps the size it opened with, so the column count must not change.
        if self.selected >= self.count {
            self.selected = self.count - 1;
        } else if idx < self.selected {
            self.selected -= 1;
        }
        self.reveal_selected();
        true
    }
}

/// Position of the selection highlight in on-screen grid cells. It only follows
/// [`AltTabState::selected`]: what gets activated never waits for it.
struct SelectionGlide {
    col: Spring,
    row: Spring,
    first_row: usize,
}

impl SelectionGlide {
    fn new(state: &AltTabState, config: SpringConfig) -> Self {
        let (col, row) = state.selected_cell();
        Self {
            col: Spring::new(col, config),
            row: Spring::new(row, config),
            first_row: state.first_row,
        }
    }

    /// Glides to the selected tile, or jumps with the tiles when the grid has scrolled.
    fn aim(&mut self, state: &AltTabState) {
        if self.first_row != state.first_row {
            self.jump(state);
            return;
        }
        let (col, row) = state.selected_cell();
        self.col.set_target(col);
        self.row.set_target(row);
    }

    fn jump(&mut self, state: &AltTabState) {
        let (col, row) = state.selected_cell();
        self.first_row = state.first_row;
        self.col.snap(col);
        self.row.snap(row);
    }

    fn step(&mut self, motion: &MotionTokens, dt: f32) -> bool {
        let col = motion.step_spring(&mut self.col, dt);
        let row = motion.step_spring(&mut self.row, dt);
        col || row
    }
}

/// Preferred `(cols, rows)` before the work area is considered: hand-tuned shapes up to 16
/// entries (`2×2` for 4, up to `4×4`), then progressively wider grids.
pub fn compute_grid_dims(count: usize) -> (usize, usize) {
    let n = count.max(1);
    let cols = match n {
        1..=3 => n,
        4 => 2,
        5..=6 => 3,
        7..=16 => 4,
        _ => ((n as f32 * 1.5).sqrt().ceil() as usize).min(MAX_ALT_TAB_COLS),
    };
    (cols, n.div_ceil(cols))
}

/// Grid that fits the monitor: tiles compact first, and rows that still do not fit scroll.
#[derive(Debug, Clone, Copy, PartialEq)]
struct GridFit {
    cols: usize,
    visible_rows: usize,
    tile_w: f32,
    tile_h: f32,
}

fn fit_grid(count: usize, max_w: f32, max_h: f32) -> GridFit {
    let slots = |space: f32, min_tile: f32| {
        let usable = space - OUTER_PAD_DIP * 2.0 + GRID_GAP_DIP;
        ((usable / (min_tile + GRID_GAP_DIP)).floor() as usize).max(1)
    };
    let tile = |space: f32, n: usize, min_tile: f32, max_tile: f32| {
        ((space - OUTER_PAD_DIP * 2.0 - GRID_GAP_DIP * (n as f32 - 1.0)) / n as f32)
            .clamp(min_tile, max_tile)
    };
    let cols = compute_grid_dims(count).0.min(slots(max_w, MIN_TILE_W_DIP));
    let visible_rows = count
        .max(1)
        .div_ceil(cols)
        .min(slots(max_h, MIN_TILE_H_DIP));
    GridFit {
        cols,
        visible_rows,
        tile_w: tile(max_w, cols, MIN_TILE_W_DIP, TILE_W_DIP),
        tile_h: tile(max_h, visible_rows, MIN_TILE_H_DIP, TILE_H_DIP),
    }
}

fn tile_rect_dip(idx: usize, cols: usize, tile_w: f32, tile_h: f32) -> D2D_RECT_F {
    let cols = cols.max(1);
    cell_rect_dip((idx % cols) as f32, (idx / cols) as f32, tile_w, tile_h)
}

/// Rectangle at a grid position that may lie between two tiles.
fn cell_rect_dip(col: f32, row: f32, tile_w: f32, tile_h: f32) -> D2D_RECT_F {
    let left = OUTER_PAD_DIP + col * (tile_w + GRID_GAP_DIP);
    let top = OUTER_PAD_DIP + row * (tile_h + GRID_GAP_DIP);
    D2D_RECT_F {
        left,
        top,
        right: left + tile_w,
        bottom: top + tile_h,
    }
}

fn tile_thumb_rect_dip(tile: D2D_RECT_F) -> D2D_RECT_F {
    D2D_RECT_F {
        left: tile.left + TILE_PAD_DIP,
        top: tile.top + TILE_PAD_DIP + TILE_HDR_H_DIP,
        right: tile.right - TILE_PAD_DIP,
        bottom: tile.bottom - TILE_PAD_DIP,
    }
}

fn tile_close_rect_dip(tile: D2D_RECT_F, rtl: bool) -> D2D_RECT_F {
    let sz = 18.0;
    let top = tile.top + TILE_PAD_DIP + 1.0;
    let left = if rtl {
        tile.left + TILE_PAD_DIP
    } else {
        tile.right - TILE_PAD_DIP - sz
    };
    D2D_RECT_F {
        left,
        top,
        right: left + sz,
        bottom: top + sz,
    }
}

fn fit_aspect_rect(dst: RECT, src: SIZE) -> RECT {
    let dw = (dst.right - dst.left).max(1) as f32;
    let dh = (dst.bottom - dst.top).max(1) as f32;
    if src.cx <= 0 || src.cy <= 0 {
        return dst;
    }
    let scale = (dw / src.cx as f32).min(dh / src.cy as f32);
    let fw = (src.cx as f32 * scale).round().max(1.0) as i32;
    let fh = (src.cy as f32 * scale).round().max(1.0) as i32;
    let ox = dst.left + ((dst.right - dst.left) - fw) / 2;
    let oy = dst.top + ((dst.bottom - dst.top) - fh) / 2;
    RECT {
        left: ox,
        top: oy,
        right: ox + fw,
        bottom: oy + fh,
    }
}

fn point_in(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn alt_tab_app_color(exe_name: &str) -> D2D1_COLOR_F {
    let l = exe_name.to_ascii_lowercase();
    if l.contains("edge") || l.contains("chrome") {
        D2D1_COLOR_F {
            r: 0.04,
            g: 0.52,
            b: 1.0,
            a: 1.0,
        }
    } else if l.contains("spotify") {
        D2D1_COLOR_F {
            r: 0.11,
            g: 0.73,
            b: 0.33,
            a: 1.0,
        }
    } else if l.contains("telegram") {
        D2D1_COLOR_F {
            r: 0.16,
            g: 0.65,
            b: 0.89,
            a: 1.0,
        }
    } else if l.contains("explorer") {
        D2D1_COLOR_F {
            r: 0.96,
            g: 0.68,
            b: 0.12,
            a: 1.0,
        }
    } else {
        D2D1_COLOR_F {
            r: 0.36,
            g: 0.36,
            b: 0.90,
            a: 1.0,
        }
    }
}

struct OwnedThumb {
    handle: isize,
    /// Rectangle, opacity and "minimized" as last sent to DWM; `None` while hidden.
    placed: Cell<Option<(RECT, u8, bool)>>,
}

impl OwnedThumb {
    unsafe fn register(dst_hwnd: HWND, src_hwnd: HWND) -> Option<Self> {
        let h = DwmRegisterThumbnail(dst_hwnd, src_hwnd).ok()?;
        if h == 0 {
            return None;
        }
        Some(Self {
            handle: h,
            placed: Cell::new(None),
        })
    }

    /// Part of `dst` that the picture of the window covers at its own proportions.
    unsafe fn fit(&self, src_hwnd: HWND, dst: RECT) -> RECT {
        let mut client = RECT::default();
        if !IsIconic(src_hwnd).as_bool() && GetClientRect(src_hwnd, &mut client).is_ok() {
            let cx = client.right - client.left;
            let cy = client.bottom - client.top;
            if cx > 0 && cy > 0 {
                return fit_aspect_rect(dst, SIZE { cx, cy });
            }
        }
        DwmQueryThumbnailSourceSize(self.handle)
            .map(|sz| fit_aspect_rect(dst, sz))
            .unwrap_or(dst)
    }

    unsafe fn update(&self, src_hwnd: HWND, target: RECT, opacity: u8) {
        let is_min = IsIconic(src_hwnd).as_bool();
        let placement = Some((target, opacity, is_min));
        if self.placed.replace(placement) == placement {
            return;
        }
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION
                | DWM_TNP_VISIBLE
                | DWM_TNP_OPACITY
                | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: target,
            opacity,
            fVisible: true.into(),
            fSourceClientAreaOnly: (!is_min).into(),
            ..Default::default()
        };
        // Fails only when the source window has just closed; its thumbnail is empty then.
        let _ = DwmUpdateThumbnailProperties(self.handle, &props);
    }

    /// Stops compositing a thumbnail whose tile scrolled out of view.
    unsafe fn hide(&self) {
        if self.placed.take().is_none() {
            return;
        }
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_VISIBLE,
            fVisible: false.into(),
            ..Default::default()
        };
        if let Err(e) = DwmUpdateThumbnailProperties(self.handle, &props) {
            log_msg(
                LogLevel::Warn,
                "alt_tab",
                &format!("hiding a scrolled-out thumbnail failed: {e}"),
            );
        }
    }
}

impl Drop for OwnedThumb {
    fn drop(&mut self) {
        if self.handle != 0 {
            // SAFETY: Paired strictly with `DwmRegisterThumbnail`; releases DWM surface immediately.
            unsafe {
                let _ = DwmUnregisterThumbnail(self.handle);
            }
            self.handle = 0;
        }
    }
}

struct SwitcherItem {
    entry: SwitcherEntry,
    icon: Option<IconBitmap>,
    thumb: Option<OwnedThumb>,
}

struct SwitcherRuntime {
    hwnd: HWND,
    thumb_hwnd: HWND,
    backdrop_hwnd: Option<HWND>,
    comp_blur: Option<RoundedBlurBackdrop>,
    backdrop: Option<GlassBackdropWindow>,
    surface: GfxSurface,
    tokens: DesignTokens,
    desktop_label: String,
    rtl: bool,
    dpi: f32,
    w_dip: f32,
    h_dip: f32,
    size_px: (f32, f32),
    tile_w: f32,
    tile_h: f32,
    /// Pictures that `thumb_hwnd` is clipped to at the moment.
    region_rects: Vec<RECT>,
    items: Vec<SwitcherItem>,
    state: AltTabState,
    hover_idx: Option<usize>,
    hover_close_idx: Option<usize>,
    tracking_mouse: bool,
    last_mouse_pos: Option<(i16, i16)>,
    wheel_accum: i32,
    open_spring: Spring,
    glide: SelectionGlide,
    opened_at: Instant,
    last_frame: Instant,
    animating: bool,
    prev_fg: HWND,
    icons_alive: Arc<AtomicBool>,
    pending_icons: Arc<Mutex<Vec<(isize, Option<(u32, u32, Vec<u8>)>)>>>,
    outcome: AltTabOutcome,
    closed: bool,
    destroyed: bool,
}

static ALT_TAB_ENABLED: AtomicBool = AtomicBool::new(false);
static ALT_TAB_OPEN: AtomicBool = AtomicBool::new(false);
static ALT_TAB_PENDING_OPEN: AtomicBool = AtomicBool::new(false);
static ALT_TAB_EARLY_COMMIT: AtomicBool = AtomicBool::new(false);
static ALT_TAB_PENDING_DELTAS: AtomicIsize = AtomicIsize::new(0);
static ALT_TAB_STICKY: AtomicBool = AtomicBool::new(false);
static ALT_TAB_FS_SUPPRESSED: AtomicBool = AtomicBool::new(false);
static ALT_TAB_TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static ALT_TAB_ACTIVE_HWND: AtomicIsize = AtomicIsize::new(0);

/// What the keyboard hook does with `Alt+Tab`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TabRoute {
    /// Leave the chord to the native Windows switcher.
    PassThrough,
    Cycle,
    Open,
}

fn route_alt_tab(is_open: bool, fs_suppressed: bool) -> TabRoute {
    if fs_suppressed {
        TabRoute::PassThrough
    } else if is_open {
        TabRoute::Cycle
    } else {
        TabRoute::Open
    }
}

/// Drops a queued open request that will never be served, so the next `Alt+Tab` posts again.
pub fn reset_alt_tab_pending_open() {
    ALT_TAB_PENDING_OPEN.store(false, Ordering::Release);
    ALT_TAB_EARLY_COMMIT.store(false, Ordering::Release);
    ALT_TAB_PENDING_DELTAS.store(0, Ordering::Release);
}

/// Applies additional `Tab` / `Shift+Tab` presses queued between `WM_APP_ALT_TAB_OPEN` and UI open.
pub fn apply_pending_alt_tab_deltas(state: &mut AltTabState, delta: isize) {
    if delta > 0 {
        for _ in 0..delta.min(64) {
            state.cycle_next();
        }
    } else if delta < 0 {
        for _ in 0..(-delta).min(64) {
            state.cycle_prev();
        }
    }
}

/// `fg_listed`: entry `0` is the window the user is leaving. From the desktop there is nothing to
/// leave, so the first press picks the top window.
fn initial_alt_tab_state(
    count: usize,
    reverse: bool,
    sticky: bool,
    fg_listed: bool,
) -> AltTabState {
    let mut state = AltTabState::open_ex(count, reverse, sticky);
    if !fg_listed && !reverse {
        state.select_first();
    }
    state
}

/// Our own windows float above other apps: lower them so the picked window is visible.
fn lower_own_windows(windows: &[WindowInfo], own_modal: isize) {
    let own = windows
        .iter()
        .map(|w| w.hwnd)
        .filter(|&h| h != own_modal && is_own_window(h));
    for hwnd in own.chain((own_modal != 0).then_some(own_modal)) {
        yield_topmost_to_foreground(hwnd);
    }
}

/// Switches to the picked window. `own_modal` is our topmost open window or sheet, if any.
fn activate_choice(windows: &[WindowInfo], prev_fg: isize, target: isize, own_modal: isize) {
    switch_window_from_alt_tab(prev_fg, target);
    if !is_own_window(target) {
        lower_own_windows(windows, own_modal);
    } else if own_modal != 0 && own_modal != target {
        // A sheet is open over Settings: it takes the input.
        reclaim_topmost(own_modal);
        restore_and_focus_window(own_modal);
    }
}

fn show_desktop_choice(windows: &[WindowInfo], prev_fg: isize) {
    show_desktop_from_hwnd(prev_fg);
    for w in windows.iter().filter(|w| is_own_window(w.hwnd)) {
        // SAFETY: Asynchronously minimizes a window of this process. The result is only the
        // previous visibility.
        glass_win_shell::window_control::minimize_window(HWND(w.hwnd as *mut _));
    }
}

fn is_alt_physically_down() -> bool {
    unsafe {
        (GetAsyncKeyState(VK_LMENU.0 as i32) as u16 & 0x8000) != 0
            || (GetAsyncKeyState(VK_RMENU.0 as i32) as u16 & 0x8000) != 0
            || (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0
    }
}

thread_local! {
    static ALT_TAB_REG: RefCell<bool> = const { RefCell::new(false) };
    static ALT_TAB_RT: RefCell<Option<SwitcherRuntime>> = const { RefCell::new(None) };
}

/// Updates fullscreen game suppression state so `Alt+Tab` is never swallowed over games.
pub fn set_alt_tab_fullscreen_suppressed(suppressed: bool) {
    ALT_TAB_FS_SUPPRESSED.store(suppressed, Ordering::Release);
    if suppressed {
        reset_alt_tab_pending_open();
    }
    if suppressed && ALT_TAB_OPEN.load(Ordering::Acquire) {
        let active = ALT_TAB_ACTIVE_HWND.load(Ordering::Acquire);
        if active != 0 {
            // SAFETY: Asynchronously cancels open switcher on fullscreen transition.
            unsafe {
                let h = HWND(active as *mut _);
                if IsWindow(h).as_bool() {
                    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        }
    }
}

/// Enables or disables the opt-in custom `Alt+Tab` keyboard hook (`0` hooks when disabled).
pub fn set_alt_tab_switcher_enabled(enabled: bool, target_hwnd: HWND) {
    ALT_TAB_ENABLED.store(enabled, Ordering::Release);
    ALT_TAB_TARGET_HWND.store(target_hwnd.0 as isize, Ordering::Release);
    let need_hook = enabled && !target_hwnd.0.is_null();
    input_hooks::set(
        input_hooks::Slot::AltTab,
        need_hook.then_some(alt_tab_ll_proc as input_hooks::HookProc),
    );
}

/// Tears down the opt-in `Alt+Tab` hook and closes any open switcher cleanly on shutdown.
pub fn destroy_alt_tab_switcher() {
    set_alt_tab_switcher_enabled(false, HWND::default());
    let active = ALT_TAB_ACTIVE_HWND.load(Ordering::Acquire);
    if active != 0 {
        unsafe {
            let h = HWND(active as *mut _);
            if IsWindow(h).as_bool() {
                let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }
}

unsafe extern "system" fn alt_tab_ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if code >= 0 && lparam.0 != 0 && ALT_TAB_ENABLED.load(Ordering::Acquire) {
            let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            if (info.flags.0 & LLKHF_INJECTED.0) == 0 {
                let msg = wparam.0 as u32;
                let vk = info.vkCode;
                let is_open = ALT_TAB_OPEN.load(Ordering::Acquire);

                if (msg == WM_SYSKEYDOWN || msg == WM_KEYDOWN) && vk == VK_TAB.0 as u32 {
                    let alt_down = (info.flags.0 & LLKHF_ALTDOWN.0) != 0
                        || (GetAsyncKeyState(VK_LMENU.0 as i32) as u16 & 0x8000) != 0
                        || (GetAsyncKeyState(VK_RMENU.0 as i32) as u16 & 0x8000) != 0;
                    if alt_down {
                        let route =
                            route_alt_tab(is_open, ALT_TAB_FS_SUPPRESSED.load(Ordering::Acquire));
                        if route == TabRoute::PassThrough {
                            return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
                        }
                        let shift = (GetAsyncKeyState(VK_LSHIFT.0 as i32) as u16 & 0x8000) != 0
                            || (GetAsyncKeyState(VK_RSHIFT.0 as i32) as u16 & 0x8000) != 0;
                        let ctrl = (GetAsyncKeyState(VK_LCONTROL.0 as i32) as u16 & 0x8000) != 0
                            || (GetAsyncKeyState(VK_RCONTROL.0 as i32) as u16 & 0x8000) != 0;
                        let rev = usize::from(shift);
                        let flags = rev | (usize::from(ctrl) << 1);
                        if route == TabRoute::Cycle {
                            let h_raw = ALT_TAB_ACTIVE_HWND.load(Ordering::Acquire);
                            if h_raw == 0 {
                                // The UI thread is still building the switcher: queue the step.
                                let step = if shift { -1 } else { 1 };
                                ALT_TAB_PENDING_DELTAS.fetch_add(step, Ordering::AcqRel);
                            } else {
                                let h = HWND(h_raw as *mut _);
                                if IsWindow(h).as_bool() {
                                    let _ = PostMessageW(
                                        h,
                                        WM_APP_ALT_TAB_CYCLE,
                                        WPARAM(rev),
                                        LPARAM(0),
                                    );
                                }
                            }
                        } else if ALT_TAB_PENDING_OPEN.swap(true, Ordering::AcqRel) {
                            let step = if shift { -1 } else { 1 };
                            ALT_TAB_PENDING_DELTAS.fetch_add(step, Ordering::AcqRel);
                        } else {
                            // The app under the switcher saw `Alt` go down but never the `Tab`;
                            // without a masked key its menu bar would take focus on release.
                            crate::send_modifier_menu_mask();
                            ALT_TAB_EARLY_COMMIT.store(false, Ordering::Release);
                            ALT_TAB_PENDING_DELTAS.store(0, Ordering::Release);
                            ALT_TAB_STICKY.store(ctrl, Ordering::Release);
                            let h_raw = ALT_TAB_TARGET_HWND.load(Ordering::Acquire);
                            if h_raw != 0 {
                                let h = HWND(h_raw as *mut _);
                                if IsWindow(h).as_bool() {
                                    let _ = PostMessageW(
                                        h,
                                        WM_APP_ALT_TAB_OPEN,
                                        WPARAM(flags),
                                        LPARAM(0),
                                    );
                                } else {
                                    ALT_TAB_PENDING_OPEN.store(false, Ordering::Release);
                                }
                            } else {
                                ALT_TAB_PENDING_OPEN.store(false, Ordering::Release);
                            }
                        }
                        return LRESULT(1);
                    }
                } else if (msg == WM_KEYUP || msg == WM_SYSKEYUP)
                    && !ALT_TAB_STICKY.load(Ordering::Acquire)
                    && (vk == VK_LMENU.0 as u32
                        || vk == VK_RMENU.0 as u32
                        || vk == VK_MENU.0 as u32)
                {
                    if is_open {
                        let h_raw = ALT_TAB_ACTIVE_HWND.load(Ordering::Acquire);
                        if h_raw != 0 {
                            let h = HWND(h_raw as *mut _);
                            if IsWindow(h).as_bool() {
                                let _ =
                                    PostMessageW(h, WM_APP_ALT_TAB_COMMIT, WPARAM(0), LPARAM(0));
                            }
                        }
                    } else if ALT_TAB_PENDING_OPEN.load(Ordering::Acquire) {
                        ALT_TAB_EARLY_COMMIT.store(true, Ordering::Release);
                    }
                }
            }
        }
        CallNextHookEx(HHOOK::default(), code, wparam, lparam)
    }))
    .unwrap_or_else(|_| CallNextHookEx(HHOOK::default(), code, wparam, lparam))
}

impl SwitcherRuntime {
    fn hero_radius(&self) -> f32 {
        (R_HERO * self.tokens.radii.scale).clamp(12.0, R_HERO + 6.0)
    }

    fn outcome_for_index(&self, idx: usize) -> AltTabOutcome {
        match self.items.get(idx).map(|it| &it.entry) {
            Some(SwitcherEntry::Window(w)) => AltTabOutcome::ActivateWindow(w.hwnd),
            Some(SwitcherEntry::Desktop) => AltTabOutcome::ShowDesktop,
            None => AltTabOutcome::Cancel,
        }
    }

    /// Rectangle of entry `idx`, or `None` while it is scrolled out.
    fn tile_rect(&self, idx: usize) -> Option<D2D_RECT_F> {
        self.state
            .visible_slot(idx)
            .map(|slot| tile_rect_dip(slot, self.state.cols, self.tile_w, self.tile_h))
    }

    fn tile_at(&self, x: f32, y: f32) -> Option<(usize, D2D_RECT_F)> {
        (0..self.items.len()).find_map(|i| {
            self.tile_rect(i)
                .filter(|r| point_in(*r, x, y))
                .map(|r| (i, r))
        })
    }

    /// Sends the highlight to the new selection. The frame loop paints it.
    fn selection_changed(&mut self) {
        self.glide.aim(&self.state);
        if !self.animating {
            self.last_frame = Instant::now();
            self.animating = true;
        }
    }

    fn thumb_radius(&self) -> f32 {
        let tile_rad = concentric_radius(self.hero_radius(), OUTER_PAD_DIP);
        concentric_radius(tile_rad, TILE_PAD_DIP).max(10.0)
    }

    /// Where the live picture of each entry lies, in pixels; `None` without a picture on screen.
    fn picture_rects(&self) -> Vec<Option<RECT>> {
        let scale = self.dpi / 96.0;
        let picture = |(i, item): (usize, &SwitcherItem)| {
            let src = HWND(item.entry.window_hwnd()? as *mut _);
            let thumb = item.thumb.as_ref()?;
            let tr = tile_thumb_rect_dip(self.tile_rect(i)?);
            let dst = RECT {
                left: (tr.left * scale).round() as i32,
                top: (tr.top * scale).round() as i32,
                right: (tr.right * scale).round() as i32,
                bottom: (tr.bottom * scale).round() as i32,
            };
            // SAFETY: `thumb` is an owned live DWM thumbnail handle; a stale `src` only fails.
            Some(unsafe { thumb.fit(src, dst) })
        };
        self.items.iter().enumerate().map(picture).collect()
    }

    fn draw_scroll_thumb(&self) {
        let rows = self.state.rows();
        if rows <= self.state.visible_rows {
            return;
        }
        let track = self.h_dip - OUTER_PAD_DIP * 2.0;
        let height = track * self.state.visible_rows as f32 / rows as f32;
        let top = OUTER_PAD_DIP + track * self.state.first_row as f32 / rows as f32;
        let inset = (OUTER_PAD_DIP - SCROLL_THUMB_W_DIP) * 0.5;
        let left = if self.rtl {
            inset
        } else {
            self.w_dip - inset - SCROLL_THUMB_W_DIP
        };
        let thumb = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left,
                top,
                right: left + SCROLL_THUMB_W_DIP,
                bottom: top + height,
            },
            radiusX: SCROLL_THUMB_W_DIP * 0.5,
            radiusY: SCROLL_THUMB_W_DIP * 0.5,
        };
        if let Ok(brush) = self.surface.get_or_create_brush(self.tokens.text_secondary) {
            // SAFETY: Called only inside the `render` frame of a valid D2D context.
            unsafe { self.surface.d2d_ctx.FillRoundedRectangle(&thumb, &brush) };
        }
    }

    fn update_thumbnails(&mut self, pictures: &[Option<RECT>]) {
        let scale = self.dpi / 96.0;
        let alpha_u8 = (self.open_spring.value.clamp(0.0, 1.0) * 255.0).round() as u8;
        let thumb_rad_px = (self.thumb_radius() * scale).round() as i32;
        for (item, picture) in self.items.iter().zip(pictures) {
            if let (SwitcherEntry::Window(w), Some(th)) = (&item.entry, &item.thumb) {
                // SAFETY: `th` is an owned live DWM thumbnail handle registered to `self.thumb_hwnd`.
                unsafe {
                    match picture {
                        Some(r) => th.update(HWND(w.hwnd as *mut _), *r, alpha_u8),
                        None => th.hide(),
                    }
                }
            }
        }
        let live_rects: Vec<RECT> = pictures.iter().flatten().copied().collect();
        if live_rects == self.region_rects {
            return;
        }
        // Clip `thumb_hwnd` strictly to the union of live window thumbnail apertures (never Desktop tile!).
        unsafe {
            let mut union_rgn = HRGN::default();
            for r in &live_rects {
                let rw = (r.right - r.left).max(2);
                let rh = (r.bottom - r.top).max(2);
                let er = thumb_rad_px.min(rw / 4).min(rh / 4).max(2);
                let diam = (er * 2 + 1).clamp(2, rw.min(rh));
                let part = CreateRoundRectRgn(r.left, r.top, r.right + 1, r.bottom + 1, diam, diam);
                if !part.is_invalid() {
                    if union_rgn.is_invalid() {
                        union_rgn = part;
                    } else {
                        let _ = CombineRgn(union_rgn, union_rgn, part, RGN_OR);
                        let _ = DeleteObject(part);
                    }
                }
            }
            if !union_rgn.is_invalid() && SetWindowRgn(self.thumb_hwnd, union_rgn, false) == 0 {
                let _ = DeleteObject(union_rgn);
            }
        }
        self.region_rects = live_rects;
    }

    fn drain_ready_icons(&mut self) -> bool {
        let batch = self
            .pending_icons
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        if batch.is_empty() {
            return false;
        }
        let mut any = false;
        for (hwnd_raw, raw_opt) in batch {
            if let Some(item) = self
                .items
                .iter_mut()
                .find(|it| it.entry.window_hwnd() == Some(hwnd_raw))
            {
                if let Some((w, h, px)) = raw_opt {
                    if let Ok(bmp) = self.surface.create_icon_bitmap(w, h, &px) {
                        item.icon = Some(bmp);
                        any = true;
                    }
                }
            }
        }
        any
    }

    fn render(&mut self) {
        let a = self.open_spring.value.clamp(0.0, 1.0);
        let scale = self.dpi / 96.0;
        let hero_px = (self.hero_radius() * scale).round();
        if let Some(ref mut blur) = self.comp_blur {
            // The glass comes up with the content: they are separate windows.
            blur.update_pill_opacity(0.0, 0.0, self.size_px.0, self.size_px.1, hero_px, a);
        }
        let pictures = self.picture_rects();
        let ctx = &self.surface.d2d_ctx;
        let t = &self.tokens;
        let full = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: self.w_dip,
            bottom: self.h_dip,
        };
        let frame = self.surface.begin_frame_guard();
        let _layer = self.surface.push_opacity_layer(a, full);
        // SAFETY: Valid D2D context inside `begin_frame_guard`.
        unsafe {
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let outer_r = D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: self.w_dip - 0.5,
                bottom: self.h_dip - 0.5,
            };
            draw_glass_surface(
                &self.surface,
                outer_r,
                self.hero_radius(),
                GlassSurfaceLevel::Floating,
                t,
                1.0,
            );

            let tile_rad = concentric_radius(self.hero_radius(), OUTER_PAD_DIP);
            let thumb_rad = self.thumb_radius();
            let hairline = if t.dark {
                HAIRLINE_DARK
            } else {
                HAIRLINE_LIGHT
            };
            let title_font = self.surface.create_font_ex(
                t.typography.body,
                FontWeight::SemiBold,
                TextAlign::Leading,
                self.rtl,
            );
            let idle_title_font = self.surface.create_font_ex(
                t.typography.body,
                FontWeight::Medium,
                TextAlign::Leading,
                self.rtl,
            );
            let init_font = self.surface.create_font_ex(
                glass_core::T_CAPTION,
                FontWeight::Bold,
                TextAlign::Center,
                false,
            );

            for i in 0..self.items.len() {
                let Some(tile) = self.tile_rect(i) else {
                    continue;
                };
                let is_hov = self.hover_idx == Some(i) || self.hover_close_idx == Some(i);
                let fill_c = if is_hov && i != self.state.selected {
                    t.surface_hover
                } else if t.dark {
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.065,
                    }
                } else {
                    D2D1_COLOR_F {
                        r: 12.0 / 255.0,
                        g: 14.0 / 255.0,
                        b: 18.0 / 255.0,
                        a: 0.05,
                    }
                };
                let tile_rr = D2D1_ROUNDED_RECT {
                    rect: tile,
                    radiusX: tile_rad,
                    radiusY: tile_rad,
                };
                if let Ok(fb) = self.surface.get_or_create_brush(fill_c) {
                    ctx.FillRoundedRectangle(&tile_rr, &fb);
                }
                if let Ok(hb) = self.surface.get_or_create_brush(hairline) {
                    ctx.DrawRoundedRectangle(&tile_rr, &hb, 0.9, None);
                }
            }

            // Over every tile, under every title and picture, so it passes behind them.
            let highlight = D2D1_ROUNDED_RECT {
                rect: cell_rect_dip(
                    self.glide.col.value,
                    self.glide.row.value,
                    self.tile_w,
                    self.tile_h,
                ),
                radiusX: tile_rad,
                radiusY: tile_rad,
            };
            if let Ok(fb) = self
                .surface
                .get_or_create_brush(color_with_alpha(t.accent, 0.22))
            {
                ctx.FillRoundedRectangle(&highlight, &fb);
            }
            if let Ok(ab) = self
                .surface
                .get_or_create_brush(color_with_alpha(t.accent, 0.72))
            {
                ctx.DrawRoundedRectangle(&highlight, &ab, 1.4, None);
            }

            for (i, item) in self.items.iter().enumerate() {
                let Some(tile) = self.tile_rect(i) else {
                    continue;
                };
                let is_sel = i == self.state.selected;
                let is_hov = self.hover_idx == Some(i) || self.hover_close_idx == Some(i);

                // Header icon + title
                let icon_sz = 17.0;
                let icon_x = if self.rtl {
                    tile.right - TILE_PAD_DIP - icon_sz
                } else {
                    tile.left + TILE_PAD_DIP
                };
                let icon_y = tile.top + TILE_PAD_DIP + 1.0;
                let icon_r = D2D_RECT_F {
                    left: icon_x,
                    top: icon_y,
                    right: icon_x + icon_sz,
                    bottom: icon_y + icon_sz,
                };
                if let Some(ref bmp) = item.icon {
                    let src = D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: bmp.width as f32,
                        bottom: bmp.height as f32,
                    };
                    ctx.DrawBitmap(
                        &bmp.bitmap,
                        Some(&icon_r),
                        1.0,
                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                        Some(&src),
                        None,
                    );
                } else if item.entry.is_desktop() {
                    let _ = draw_vec_display(
                        &self.surface,
                        icon_x + icon_sz * 0.5,
                        icon_y + icon_sz * 0.5,
                        14.0,
                        if is_sel { t.accent } else { t.text },
                    );
                } else if let SwitcherEntry::Window(ref win) = item.entry {
                    let bc = alt_tab_app_color(&win.exe_name);
                    if let Ok(bb) = self.surface.get_or_create_brush(bc) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: icon_x + icon_sz * 0.5,
                                    y: icon_y + icon_sz * 0.5,
                                },
                                radiusX: icon_sz * 0.5,
                                radiusY: icon_sz * 0.5,
                            },
                            &bb,
                        );
                    }
                    if let (Ok(ref inf), Ok(wb)) = (
                        &init_font,
                        self.surface.get_or_create_brush(D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.95,
                        }),
                    ) {
                        let ch: String = win
                            .exe_name
                            .chars()
                            .next()
                            .map(|c| c.to_uppercase().to_string())
                            .unwrap_or_else(|| "W".into());
                        let cw: Vec<u16> = ch.encode_utf16().collect();
                        ctx.DrawText(
                            &cw,
                            inf,
                            &icon_r,
                            &wb,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }

                let is_desktop = item.entry.is_desktop();
                let show_close = !is_desktop && (is_sel || is_hov);
                let close_pad = if show_close { 24.0 } else { 0.0 };
                let title_r = if self.rtl {
                    D2D_RECT_F {
                        left: tile.left + TILE_PAD_DIP + close_pad,
                        top: tile.top + TILE_PAD_DIP - 1.0,
                        right: icon_x - 7.0,
                        bottom: tile.top + TILE_PAD_DIP + 20.0,
                    }
                } else {
                    D2D_RECT_F {
                        left: icon_x + icon_sz + 7.0,
                        top: tile.top + TILE_PAD_DIP - 1.0,
                        right: tile.right - TILE_PAD_DIP - close_pad,
                        bottom: tile.top + TILE_PAD_DIP + 20.0,
                    }
                };
                let tf_opt = if is_sel {
                    &title_font
                } else {
                    &idle_title_font
                };
                let fg_c = if is_sel { t.text } else { t.text_secondary };
                if let (Ok(ref tf), Ok(tb)) = (tf_opt, self.surface.get_or_create_brush(fg_c)) {
                    let lbl: &str = match &item.entry {
                        SwitcherEntry::Window(win) => {
                            if win.title.trim().is_empty() {
                                &win.exe_name
                            } else {
                                &win.title
                            }
                        }
                        SwitcherEntry::Desktop => &self.desktop_label,
                    };
                    let tw: Vec<u16> = lbl.encode_utf16().collect();
                    ctx.DrawText(
                        &tw,
                        tf,
                        &title_r,
                        &tb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                    );
                }

                if show_close {
                    let cr = tile_close_rect_dip(tile, self.rtl);
                    let cx = (cr.left + cr.right) * 0.5;
                    let cy = (cr.top + cr.bottom) * 0.5;
                    let c_fill = if self.hover_close_idx == Some(i) {
                        t.control_pressed
                    } else {
                        t.pill_glass_bg
                    };
                    if let Ok(cb) = self.surface.get_or_create_brush(c_fill) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: cx, y: cy },
                                radiusX: t.radii.control,
                                radiusY: t.radii.control,
                            },
                            &cb,
                        );
                    }
                    let _ = draw_vec_close_x(&self.surface, cx, cy, 8.5, t.text);
                }

                let thumb_r = tile_thumb_rect_dip(tile);
                let thumb_rr = D2D1_ROUNDED_RECT {
                    rect: thumb_r,
                    radiusX: thumb_rad,
                    radiusY: thumb_rad,
                };
                if is_desktop {
                    // Miniature frosted desktop wallpaper preview card.
                    if let Ok(dg) = self.surface.get_or_create_vertical_gradient(
                        D2D1_COLOR_F {
                            r: 0.14,
                            g: 0.28,
                            b: 0.56,
                            a: 0.88,
                        },
                        D2D1_COLOR_F {
                            r: 0.36,
                            g: 0.22,
                            b: 0.48,
                            a: 0.86,
                        },
                        thumb_r.top,
                        thumb_r.bottom,
                    ) {
                        ctx.FillRoundedRectangle(&thumb_rr, &dg);
                    }
                    // Tiny stylized top bar & dock strip inside the Desktop tile
                    let bar_r = D2D_RECT_F {
                        left: thumb_r.left + 8.0,
                        top: thumb_r.top + 6.0,
                        right: thumb_r.right - 8.0,
                        bottom: thumb_r.top + 12.0,
                    };
                    if let Ok(wb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.26,
                    }) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: bar_r,
                                radiusX: 3.0,
                                radiusY: 3.0,
                            },
                            &wb,
                        );
                        let dock_w = (thumb_r.right - thumb_r.left) * 0.46;
                        let dock_cx = (thumb_r.left + thumb_r.right) * 0.5;
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: dock_cx - dock_w * 0.5,
                                    top: thumb_r.bottom - 14.0,
                                    right: dock_cx + dock_w * 0.5,
                                    bottom: thumb_r.bottom - 6.0,
                                },
                                radiusX: 4.0,
                                radiusY: 4.0,
                            },
                            &wb,
                        );
                    }
                    let _ = draw_vec_display(
                        &self.surface,
                        (thumb_r.left + thumb_r.right) * 0.5,
                        (thumb_r.top + thumb_r.bottom) * 0.5 - 2.0,
                        32.0,
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.88,
                        },
                    );
                    draw_specular_rim(&self.surface, thumb_r, thumb_rad, t, 0.55);
                } else if let Some(px) = pictures[i] {
                    let pic = D2D_RECT_F {
                        left: px.left as f32 / scale,
                        top: px.top as f32 / scale,
                        right: px.right as f32 / scale,
                        bottom: px.bottom as f32 / scale,
                    };
                    // Same limit as the window region of the pictures.
                    let pic_rad = thumb_rad
                        .min((pic.right - pic.left) / 4.0)
                        .min((pic.bottom - pic.top) / 4.0);
                    let pic_rr = D2D1_ROUNDED_RECT {
                        rect: pic,
                        radiusX: pic_rad,
                        radiusY: pic_rad,
                    };
                    // Punch a crisp transparent `rgba(0,0,0,0)` concentric rounded aperture so live
                    // DWM pixels on the blur-free `thumb_hwnd` behind `overlay_hwnd` shine through!
                    if let Ok(clear_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.0,
                    }) {
                        ctx.PushAxisAlignedClip(&pic, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                        ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
                        ctx.FillRoundedRectangle(&pic_rr, &clear_b);
                        ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
                        ctx.PopAxisAlignedClip();
                    }
                    draw_specular_rim(&self.surface, pic, pic_rad, t, 0.45);
                }
            }
        }
        self.draw_scroll_thumb();
        drop(_layer);
        let _ = frame.finish_immediate(&self.surface);
        self.update_thumbnails(&pictures);
    }

    fn close_window_at(&mut self, idx: usize) -> Option<isize> {
        let target_hwnd = self.items.get(idx)?.entry.window_hwnd()?;
        // Removing drops `OwnedThumb`, unregistering DWM thumbnail immediately.
        self.items.remove(idx);
        if !self.state.remove_at(idx) {
            self.outcome = AltTabOutcome::Cancel;
            self.closed = true;
            return Some(target_hwnd);
        }
        self.hover_idx = None;
        self.hover_close_idx = None;
        // The tiles close ranks at once, so the highlight does too.
        self.glide.jump(&self.state);
        self.render();
        Some(target_hwnd)
    }
}

unsafe extern "system" fn alt_tab_thumb_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe extern "system" fn alt_tab_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        alt_tab_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn alt_tab_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            ALT_TAB_RT.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.surface.recover_from_device_loss(hwnd, "alt_tab") {
                            // The switcher lives for a moment: rows show their fallback icon.
                            for item in &mut st.items {
                                item.icon = None;
                            }
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_ALT_TAB_ICONS => {
            ALT_TAB_RT.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.drain_ready_icons() {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_APP_ALT_TAB_CYCLE => {
            let reverse = wparam.0 != 0;
            ALT_TAB_RT.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if reverse {
                            st.state.cycle_prev();
                        } else {
                            st.state.cycle_next();
                        }
                        st.selection_changed();
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == ALT_RELEASE_TIMER_ID && is_alt_physically_down() => LRESULT(0),
        WM_APP_ALT_TAB_COMMIT | WM_TIMER => {
            ALT_TAB_RT.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.state.should_commit_on_alt_release() {
                            if let AltTabAction::ActivateIndex(idx) = st.state.confirm() {
                                st.outcome = st.outcome_for_index(idx);
                            }
                            st.closed = true;
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam.0 as u16;
            let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
            let mut to_close: Option<isize> = None;
            ALT_TAB_RT.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if vk == VK_ESCAPE.0 {
                            let _ = st.state.cancel();
                            st.outcome = AltTabOutcome::Cancel;
                            st.closed = true;
                        } else if vk == VK_RETURN.0 {
                            if let AltTabAction::ActivateIndex(idx) = st.state.confirm() {
                                st.outcome = st.outcome_for_index(idx);
                            }
                            st.closed = true;
                        } else if vk == VK_TAB.0 {
                            if shift {
                                st.state.cycle_prev();
                            } else {
                                st.state.cycle_next();
                            }
                            st.selection_changed();
                        } else if vk == VK_HOME.0 {
                            st.state.select_first();
                            st.selection_changed();
                        } else if vk == VK_END.0 {
                            st.state.select_last();
                            st.selection_changed();
                        } else if vk == VK_DELETE.0 {
                            let sel = st.state.selected;
                            to_close = st.close_window_at(sel);
                        } else if vk == VK_LEFT.0 {
                            st.state.move_dir(-1, 0);
                            st.selection_changed();
                        } else if vk == VK_RIGHT.0 {
                            st.state.move_dir(1, 0);
                            st.selection_changed();
                        } else if vk == VK_UP.0 {
                            st.state.move_dir(0, -1);
                            st.selection_changed();
                        } else if vk == VK_DOWN.0 {
                            st.state.move_dir(0, 1);
                            st.selection_changed();
                        }
                    }
                }
            });
            if let Some(target_hwnd) = to_close {
                close_window(target_hwnd);
            }
            LRESULT(0)
        }
        WM_KEYUP | WM_SYSKEYUP => {
            let vk = wparam.0 as u16;
            if vk == VK_MENU.0 || vk == VK_LMENU.0 || vk == VK_RMENU.0 {
                ALT_TAB_RT.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if st.state.should_commit_on_alt_release() {
                                if let AltTabAction::ActivateIndex(idx) = st.state.confirm() {
                                    st.outcome = st.outcome_for_index(idx);
                                }
                                st.closed = true;
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let px_i = (lparam.0 & 0xFFFF) as i16;
            let py_i = ((lparam.0 >> 16) & 0xFFFF) as i16;
            let px = px_i as f32;
            let py = py_i as f32;
            ALT_TAB_RT.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if !st.tracking_mouse {
                            let mut tme = TRACKMOUSEEVENT {
                                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                                dwFlags: TME_LEAVE,
                                hwndTrack: hwnd,
                                dwHoverTime: 0,
                            };
                            let _ = TrackMouseEvent(&mut tme);
                            st.tracking_mouse = true;
                        }
                        match st.last_mouse_pos {
                            None => {
                                st.last_mouse_pos = Some((px_i, py_i));
                                return;
                            }
                            Some((lx, ly)) if lx == px_i && ly == py_i => return,
                            _ => {
                                st.last_mouse_pos = Some((px_i, py_i));
                            }
                        }
                        let x = px * 96.0 / st.dpi;
                        let y = py * 96.0 / st.dpi;
                        let mut nh = None;
                        let mut nc = None;
                        if let Some((i, r)) = st.tile_at(x, y) {
                            nh = Some(i);
                            if !st.items[i].entry.is_desktop()
                                && point_in(tile_close_rect_dip(r, st.rtl), x, y)
                            {
                                nc = Some(i);
                            }
                        }
                        if nh != st.hover_idx || nc != st.hover_close_idx {
                            st.hover_idx = nh;
                            st.hover_close_idx = nc;
                            if let Some(i) = nh {
                                st.state.selected = i;
                            }
                            st.selection_changed();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = i32::from((wparam.0 >> 16) as u16 as i16);
            ALT_TAB_RT.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        // Precision touchpads report fractions of a notch.
                        st.wheel_accum += delta;
                        let notches = st.wheel_accum / WHEEL_NOTCH;
                        st.wheel_accum %= WHEEL_NOTCH;
                        if st.state.scroll_rows(-(notches as isize)) {
                            st.hover_idx = None;
                            st.hover_close_idx = None;
                            st.selection_changed();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            ALT_TAB_RT.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.tracking_mouse = false;
                        if st.hover_idx.is_some() || st.hover_close_idx.is_some() {
                            st.hover_idx = None;
                            st.hover_close_idx = None;
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut to_close: Option<isize> = None;
            ALT_TAB_RT.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let x = px * 96.0 / st.dpi;
                        let y = py * 96.0 / st.dpi;
                        if let Some((i, r)) = st.tile_at(x, y) {
                            let is_desktop = st.items[i].entry.is_desktop();
                            if !is_desktop && point_in(tile_close_rect_dip(r, st.rtl), x, y) {
                                to_close = st.close_window_at(i);
                            } else {
                                st.outcome = st.outcome_for_index(i);
                                st.closed = true;
                            }
                        }
                    }
                }
            });
            if let Some(target_hwnd) = to_close {
                close_window(target_hwnd);
            }
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            let px = (lparam.0 & 0xFFFF) as i16 as f32;
            let py = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut to_close: Option<isize> = None;
            ALT_TAB_RT.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let x = px * 96.0 / st.dpi;
                        let y = py * 96.0 / st.dpi;
                        if let Some((i, _)) = st.tile_at(x, y) {
                            if !st.items[i].entry.is_desktop() {
                                to_close = st.close_window_at(i);
                            }
                        }
                    }
                }
            });
            if let Some(target_hwnd) = to_close {
                close_window(target_hwnd);
            }
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            ALT_TAB_RT.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        // Ignore transient focus bounce during initial handoff from a fullscreen game
                        // while the user is still physically holding Alt.
                        if !st.state.sticky
                            && is_alt_physically_down()
                            && st.opened_at.elapsed().as_millis() < 150
                        {
                            return;
                        }
                        if !st.closed {
                            let _ = st.state.cancel();
                            st.outcome = AltTabOutcome::Cancel;
                            st.closed = true;
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED | WM_CLOSE => {
            ALT_TAB_RT.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if !st.closed {
                            let _ = st.state.cancel();
                            st.outcome = AltTabOutcome::Cancel;
                            st.closed = true;
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            ALT_TAB_RT.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.closed = true;
                        st.destroyed = true;
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Opens the opt-in custom `Alt+Tab` live DWM window switcher on the cursor's active monitor.
pub fn show_alt_tab_switcher(theme: &ThemeConfig, lang: UiLang, reverse: bool, sticky: bool) {
    if !ALT_TAB_ENABLED.load(Ordering::Acquire) || ALT_TAB_FS_SUPPRESSED.load(Ordering::Acquire) {
        ALT_TAB_PENDING_OPEN.store(false, Ordering::Release);
        ALT_TAB_EARLY_COMMIT.store(false, Ordering::Release);
        ALT_TAB_PENDING_DELTAS.store(0, Ordering::Release);
        return;
    }
    if ALT_TAB_OPEN.swap(true, Ordering::AcqRel) {
        ALT_TAB_PENDING_OPEN.store(false, Ordering::Release);
        return;
    }
    ALT_TAB_STICKY.store(sticky, Ordering::Release);
    struct OpenGuard;
    impl Drop for OpenGuard {
        fn drop(&mut self) {
            ALT_TAB_PENDING_OPEN.store(false, Ordering::Release);
            ALT_TAB_EARLY_COMMIT.store(false, Ordering::Release);
            ALT_TAB_PENDING_DELTAS.store(0, Ordering::Release);
            ALT_TAB_STICKY.store(false, Ordering::Release);
            ALT_TAB_ACTIVE_HWND.store(0, Ordering::Release);
            ALT_TAB_OPEN.store(false, Ordering::Release);
        }
    }
    let _open_guard = OpenGuard;

    let prev_fg = unsafe { GetForegroundWindow() };
    let windows: Vec<WindowInfo> = enumerate_app_windows_including_fg(prev_fg.0 as isize)
        .into_iter()
        .filter(|w| {
            !w.title.trim().is_empty()
                && (is_own_window(w.hwnd) || !w.exe_name.eq_ignore_ascii_case("glass_shell"))
        })
        .collect();
    // Always append the dedicated `Desktop` tile so borderless/fullscreen games (e.g. CS2)
    // can be minimized cleanly even when no other application window is open.
    let total_entries = windows.len() + 1;

    let own_modal = active_modal_hwnd();
    let fg_listed = windows.first().is_some_and(|w| {
        w.hwnd == prev_fg.0 as isize || (own_modal != 0 && is_own_window(prev_fg.0 as isize))
    });
    let mut initial_state = initial_alt_tab_state(total_entries, reverse, sticky, fg_listed);
    let queued_deltas = ALT_TAB_PENDING_DELTAS.swap(0, Ordering::AcqRel);
    apply_pending_alt_tab_deltas(&mut initial_state, queued_deltas);
    ALT_TAB_PENDING_OPEN.store(false, Ordering::Release);

    // Fast-tap commit path: if the user already released `Alt` before the UI thread created
    // the switcher window, commit immediately without creating D3D/DWM windows.
    if !sticky && (ALT_TAB_EARLY_COMMIT.swap(false, Ordering::AcqRel) || !is_alt_physically_down())
    {
        let sel = initial_state.selected.min(total_entries.saturating_sub(1));
        if let Some(w) = windows.get(sel) {
            activate_choice(&windows, prev_fg.0 as isize, w.hwnd, own_modal);
        } else {
            show_desktop_choice(&windows, prev_fg.0 as isize);
        }
        return;
    }

    let mon = monitor_from_cursor();
    let dpi = mon.dpi.max(96.0);
    let scale = dpi / 96.0;
    let work_w_dip = mon.work_width() as f32 / scale;
    let work_h_dip = mon.work_height() as f32 / scale;
    let max_grid_w = (work_w_dip - 80.0).max(260.0);
    let max_grid_h = (work_h_dip - 80.0).max(200.0);
    let GridFit {
        cols,
        visible_rows: rows,
        tile_w,
        tile_h,
    } = fit_grid(total_entries, max_grid_w, max_grid_h);
    initial_state.set_viewport(cols, rows);
    let w_dip = OUTER_PAD_DIP * 2.0 + cols as f32 * tile_w + (cols as f32 - 1.0) * GRID_GAP_DIP;
    let h_dip = OUTER_PAD_DIP * 2.0 + rows as f32 * tile_h + (rows as f32 - 1.0) * GRID_GAP_DIP;
    let raw_w = (w_dip * scale).round() as i32;
    let raw_h = (h_dip * scale).round() as i32;
    let margin_px = (12.0 * scale).round() as i32;
    let (x_px, y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
        0,
        0,
        raw_w,
        raw_h,
        mon.work_rect,
        margin_px,
        PopupAlignX::CenterInWorkArea,
        PopupAlignY::CenterInWorkArea,
    );
    // Ink and glass follow what lies under the switcher: black titles on the glass over a dark
    // app could not be read.
    let tokens = DesignTokens::sampled(theme, x_px, y_px, w_px, h_px);

    // SAFETY: Standard UI-thread 3-HWND popup creation, DWM thumbnail registration, and modal loop.
    let (final_outcome, restore_fg) = unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            return;
        };
        ALT_TAB_REG.with(|reg| {
            if let Ok(mut r) = reg.try_borrow_mut() {
                if !*r {
                    let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
                    let wc0 = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(alt_tab_thumb_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: arrow,
                        hbrBackground: HBRUSH::default(),
                        lpszClassName: w!("GlassShellAltTabBackdrop"),
                        ..Default::default()
                    };
                    RegisterClassExW(&wc0);
                    let wc1 = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(alt_tab_thumb_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: arrow,
                        hbrBackground: HBRUSH::default(),
                        lpszClassName: w!("GlassShellAltTabThumbs"),
                        ..Default::default()
                    };
                    RegisterClassExW(&wc1);
                    let wc2 = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(alt_tab_wnd_proc),
                        hInstance: hinstance.into(),
                        hCursor: arrow,
                        hbrBackground: HBRUSH::default(),
                        lpszClassName: w!("GlassShellAltTab"),
                        ..Default::default()
                    };
                    if RegisterClassExW(&wc2) != 0 {
                        *r = true;
                    }
                }
            }
        });

        struct HwndGuard(HWND);
        impl HwndGuard {
            fn take(mut self) -> HWND {
                let h = self.0;
                self.0 = HWND::default();
                h
            }
        }
        impl Drop for HwndGuard {
            fn drop(&mut self) {
                unsafe {
                    if !self.0 .0.is_null() && IsWindow(self.0).as_bool() {
                        let _ = DestroyWindow(self.0);
                    }
                }
            }
        }

        let tier = os_backdrop_tier();
        let mut bd_guard: Option<HwndGuard> = None;
        let mut comp_blur: Option<RoundedBlurBackdrop> = None;
        let mut backdrop: Option<GlassBackdropWindow> = None;
        if matches!(tier, OsBackdropTier::Win11RoundedBlur) && tokens.effects.blur_enabled {
            if let Ok(bh) = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST,
                w!("GlassShellAltTabBackdrop"),
                w!(""),
                WS_POPUP,
                x_px,
                y_px,
                w_px,
                h_px,
                HWND::default(),
                HMENU::default(),
                hinstance,
                None,
            ) {
                if let Ok(cb) = RoundedBlurBackdrop::new(bh, tokens.effects.blur_sigma) {
                    comp_blur = Some(cb);
                    bd_guard = Some(HwndGuard(bh));
                } else {
                    let _ = DestroyWindow(bh);
                }
            }
        }
        if comp_blur.is_none() && tokens.effects.blur_enabled {
            backdrop = GlassBackdropWindow::new_with_blur(tokens.dark, true);
        }

        let Ok(thumb_raw) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST,
            w!("GlassShellAltTabThumbs"),
            w!(""),
            WS_POPUP,
            x_px,
            y_px,
            w_px,
            h_px,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        ) else {
            return;
        };
        let thumb_guard = HwndGuard(thumb_raw);

        let Ok(hwnd_raw) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellAltTab"),
            w!(""),
            WS_POPUP,
            x_px,
            y_px,
            w_px,
            h_px,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        ) else {
            return;
        };
        let hwnd_guard = HwndGuard(hwnd_raw);

        let backdrop_hwnd = bd_guard.map(|g| g.take());
        let thumb_hwnd = thumb_guard.take();
        let hwnd = hwnd_guard.take();
        ALT_TAB_ACTIVE_HWND.store(hwnd.0 as isize, Ordering::Release);

        let Ok(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi) else {
            if let Some(bh) = backdrop_hwnd {
                let _ = DestroyWindow(bh);
            }
            let _ = DestroyWindow(thumb_hwnd);
            let _ = DestroyWindow(hwnd);
            glass_gfx::trim_gpu_memory();
            return;
        };

        let rad_px =
            ((R_HERO * tokens.radii.scale).clamp(12.0, R_HERO + 6.0) * scale).round() as i32;
        if let Some(ref mut cb) = comp_blur {
            cb.set_dark(tokens.dark);
        }
        if let Some(ref bd) = backdrop {
            if tokens.effects.blur_enabled {
                glass_gfx::apply_rounded_window_region(bd.hwnd, w_px, h_px, rad_px);
            } else {
                bd.hide();
            }
        }

        let mut items: Vec<SwitcherItem> = windows
            .iter()
            .map(|w| SwitcherItem {
                entry: SwitcherEntry::Window(w.clone()),
                icon: None,
                thumb: OwnedThumb::register(thumb_hwnd, HWND(w.hwnd as *mut _)),
            })
            .collect();
        items.push(SwitcherItem {
            entry: SwitcherEntry::Desktop,
            icon: None,
            thumb: None,
        });

        let icons_alive = Arc::new(AtomicBool::new(true));
        let pending_icons = Arc::new(Mutex::new(Vec::new()));
        {
            let jobs: Vec<(isize, String)> = windows
                .iter()
                .map(|w| (w.hwnd, w.exe_path.clone()))
                .collect();
            let alive_bg = Arc::clone(&icons_alive);
            let pending_bg = Arc::clone(&pending_icons);
            let notify_hwnd = hwnd.0 as isize;
            let _ = thread::Builder::new()
                .name("glass-alttab-icons".into())
                .spawn(move || {
                    let _com = ComApartmentGuard::init_sta().ok();
                    for (wh, exe) in jobs {
                        if !alive_bg.load(Ordering::Acquire) {
                            break;
                        }
                        let raw = extract_icon_from_hwnd(wh, &exe, 24);
                        if !alive_bg.load(Ordering::Acquire) {
                            break;
                        }
                        if let Ok(mut q) = pending_bg.lock() {
                            q.push((wh, raw));
                        }
                    }
                    if alive_bg.load(Ordering::Acquire) {
                        let target = HWND(notify_hwnd as *mut _);
                        if IsWindow(target).as_bool() {
                            let _ =
                                PostMessageW(target, WM_APP_ALT_TAB_ICONS, WPARAM(0), LPARAM(0));
                        }
                    }
                });
        }

        let anim_on = tokens.motion.enabled;
        let mut open_spring = Spring::new(
            if anim_on { 0.0 } else { 1.0 },
            tokens.motion.snappy_preset(true),
        );
        open_spring.set_target(1.0);
        let mut state = initial_state;
        let late_deltas = ALT_TAB_PENDING_DELTAS.swap(0, Ordering::AcqRel);
        apply_pending_alt_tab_deltas(&mut state, late_deltas);
        let immediate_commit = !sticky
            && (ALT_TAB_EARLY_COMMIT.swap(false, Ordering::AcqRel) || !is_alt_physically_down());
        let glide = SelectionGlide::new(&state, tokens.motion.snappy_preset(true));
        let mut st = SwitcherRuntime {
            hwnd,
            thumb_hwnd,
            backdrop_hwnd,
            comp_blur,
            backdrop,
            surface,
            tokens,
            desktop_label: lang.t("alt_tab.desktop").to_string(),
            rtl: lang.is_rtl(),
            dpi,
            w_dip,
            h_dip,
            size_px: (w_px as f32, h_px as f32),
            tile_w,
            tile_h,
            region_rects: Vec::new(),
            items,
            state,
            hover_idx: None,
            hover_close_idx: None,
            tracking_mouse: false,
            last_mouse_pos: None,
            wheel_accum: 0,
            open_spring,
            glide,
            opened_at: Instant::now(),
            last_frame: Instant::now(),
            animating: anim_on,
            prev_fg,
            icons_alive,
            pending_icons,
            outcome: AltTabOutcome::Cancel,
            closed: false,
            destroyed: false,
        };
        if immediate_commit {
            if let AltTabAction::ActivateIndex(idx) = st.state.confirm() {
                st.outcome = st.outcome_for_index(idx);
            }
            st.closed = true;
        } else {
            st.render();
        }
        let bd_to_show = st
            .backdrop_hwnd
            .or_else(|| st.backdrop.as_ref().map(|b| b.hwnd));
        let show_thumbs = !windows.is_empty();
        ALT_TAB_RT.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(st);
            }
        });
        let mut modal_guard = ActiveModalGuard::register_transient(hwnd);

        // Atomic 3-HWND z-order stack (TOP -> BOTTOM): overlay_hwnd -> thumb_hwnd -> backdrop_hwnd.
        let count = 1 + i32::from(show_thumbs) + i32::from(bd_to_show.is_some());
        let defer_ok = BeginDeferWindowPos(count)
            .and_then(|mut hdwp| {
                hdwp = DeferWindowPos(
                    hdwp,
                    hwnd,
                    HWND_TOPMOST,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                )?;
                let mut z_after = hwnd;
                if show_thumbs {
                    hdwp = DeferWindowPos(
                        hdwp,
                        thumb_hwnd,
                        z_after,
                        x_px,
                        y_px,
                        w_px,
                        h_px,
                        SWP_SHOWWINDOW | SWP_NOACTIVATE,
                    )?;
                    z_after = thumb_hwnd;
                }
                if let Some(bh) = bd_to_show {
                    hdwp = DeferWindowPos(
                        hdwp,
                        bh,
                        z_after,
                        x_px,
                        y_px,
                        w_px,
                        h_px,
                        SWP_SHOWWINDOW | SWP_NOACTIVATE,
                    )?;
                }
                EndDeferWindowPos(hdwp)
            })
            .is_ok();
        if !defer_ok {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                SWP_SHOWWINDOW | SWP_NOACTIVATE,
            );
            let mut z_after = hwnd;
            if show_thumbs {
                let _ = SetWindowPos(
                    thumb_hwnd,
                    z_after,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
                z_after = thumb_hwnd;
            }
            if let Some(bh) = bd_to_show {
                let _ = SetWindowPos(
                    bh,
                    z_after,
                    x_px,
                    y_px,
                    w_px,
                    h_px,
                    SWP_SHOWWINDOW | SWP_NOACTIVATE,
                );
            }
        }
        if !immediate_commit {
            let _ = ShowWindow(hwnd, SW_SHOW);
            force_foreground_window(hwnd);
            if !sticky && SetTimer(hwnd, ALT_RELEASE_TIMER_ID, ALT_RELEASE_POLL_MS, None) == 0 {
                log_msg(
                    LogLevel::Warn,
                    "alt_tab",
                    "Failed to start the Alt release timer",
                );
            }
        }

        glass_gfx::run_modal_frame_loop(
            || {
                ALT_TAB_RT.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| (s.closed, s.animating)))
                        .unwrap_or((true, false))
                })
            },
            || {
                ALT_TAB_RT.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(s) = g.as_mut() {
                            if !s.closed {
                                let now = Instant::now();
                                let dt = glass_gfx::FrameClock::clamp_dt(
                                    (now - s.last_frame).as_secs_f32(),
                                );
                                s.last_frame = now;
                                let motion = s.tokens.motion;
                                let opening = motion.step_spring(&mut s.open_spring, dt);
                                let more = s.glide.step(&motion, dt) || opening;
                                s.render();
                                s.animating = more;
                                return more;
                            }
                        }
                    }
                    false
                })
            },
        );

        let taken = ALT_TAB_RT.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take()));
        let (outcome, prev_fg, destroyed) = if let Some(mut st) = taken {
            st.icons_alive.store(false, Ordering::Release);
            let out = st.outcome;
            let pfg = st.prev_fg;
            let dest = st.destroyed;
            // Unregister ALL DWM thumbnails immediately (`0 MB` idle)!
            st.items.clear();
            if let Some(ref mut cb) = st.comp_blur {
                cb.set_visible(false);
            }
            if let Some(ref bd) = st.backdrop {
                bd.hide();
            }
            st.comp_blur = None;
            st.backdrop = None;
            if let Some(bh) = st.backdrop_hwnd {
                if IsWindow(bh).as_bool() {
                    let _ = DestroyWindow(bh);
                }
            }
            if IsWindow(st.thumb_hwnd).as_bool() {
                let _ = ShowWindow(st.thumb_hwnd, SW_HIDE);
                let _ = DestroyWindow(st.thumb_hwnd);
            }
            let _ = ShowWindow(st.hwnd, SW_HIDE);
            drop(st);
            (out, pfg, dest)
        } else {
            (AltTabOutcome::Cancel, HWND::default(), false)
        };
        if outcome != AltTabOutcome::Cancel {
            modal_guard.suppress_restore_foreground();
        }
        drop(modal_guard);
        if !destroyed && IsWindow(hwnd).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
        glass_gfx::trim_gpu_memory();
        (outcome, prev_fg)
    };

    // Execute final outcome strictly outside RefCell borrows!
    match final_outcome {
        AltTabOutcome::ActivateWindow(target) => {
            activate_choice(&windows, restore_fg.0 as isize, target, own_modal);
        }
        AltTabOutcome::ShowDesktop => show_desktop_choice(&windows, restore_fg.0 as isize),
        AltTabOutcome::Cancel => {
            if !restore_fg.0.is_null() {
                unsafe {
                    if IsWindow(restore_fg).as_bool() {
                        force_foreground_window(restore_fg);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alt_tab_keyboard_cycling_wrap_arrows_and_cancel() {
        // Forward open selects second item (index 1) when multiple windows exist
        let mut st = AltTabState::open(4, false);
        assert_eq!(st.cols, 2);
        assert_eq!(st.selected, 1);

        st.cycle_next();
        assert_eq!(st.selected, 2);
        st.cycle_next();
        assert_eq!(st.selected, 3);
        st.cycle_next();
        assert_eq!(st.selected, 0); // wrap around

        st.cycle_prev();
        assert_eq!(st.selected, 3); // reverse wrap around

        // Arrow navigation inside 2×2 grid
        st.move_dir(0, -1); // 3 -> 1
        assert_eq!(st.selected, 1);
        st.move_dir(-1, 0); // 1 -> 0
        assert_eq!(st.selected, 0);
        st.move_dir(0, 1); // 0 -> 2
        assert_eq!(st.selected, 2);

        // Removing selected item keeps valid index
        assert!(st.remove_at(2));
        assert_eq!(st.count, 3);
        assert!(st.selected < st.count);

        // Confirm activates selected index
        let act = st.confirm();
        assert_eq!(act, AltTabAction::ActivateIndex(st.selected));
        assert!(!st.active);

        // Reverse open selects last window and cancel deactivates
        let mut rev = AltTabState::open(5, true);
        assert_eq!(rev.cols, 3);
        assert_eq!(rev.selected, 4);
        assert_eq!(rev.cancel(), AltTabAction::Cancel);
        assert!(!rev.active);

        // Single-window open selects index 0; removing it closes switcher
        let mut single = AltTabState::open(1, false);
        assert_eq!(single.selected, 0);
        assert!(!single.remove_at(0));
        assert!(!single.active);
    }

    #[test]
    fn alt_tab_grid_dims_adapt_from_one_to_sixteen() {
        assert_eq!(compute_grid_dims(1), (1, 1));
        assert_eq!(compute_grid_dims(2), (2, 1));
        assert_eq!(compute_grid_dims(3), (3, 1));
        assert_eq!(compute_grid_dims(4), (2, 2));
        assert_eq!(compute_grid_dims(6), (3, 2));
        assert_eq!(compute_grid_dims(8), (4, 2));
        assert_eq!(compute_grid_dims(16), (4, 4));
    }

    #[test]
    fn alt_tab_sticky_home_end_and_desktop_tile_semantics() {
        let mut sticky = AltTabState::open_ex(4, false, true);
        assert!(sticky.sticky);
        assert!(!sticky.should_commit_on_alt_release());
        sticky.select_last();
        assert_eq!(sticky.selected, 3);
        sticky.select_first();
        assert_eq!(sticky.selected, 0);
        assert_eq!(sticky.confirm(), AltTabAction::ActivateIndex(0));

        let non_sticky = AltTabState::open_ex(3, false, false);
        assert!(non_sticky.should_commit_on_alt_release());

        let desktop = SwitcherEntry::Desktop;
        assert!(desktop.is_desktop());
        assert_eq!(desktop.window_hwnd(), None);
    }

    #[test]
    fn alt_tab_single_game_preselects_desktop_and_applies_queued_fast_tap_deltas() {
        // When only CS2 is open (`[CS2, Desktop]`, count = 2), first Alt+Tab preselects index 1 (Desktop).
        let st = AltTabState::open_ex(2, false, false);
        assert_eq!(st.selected, 1);

        // Extra rapid Tab presses before window creation advance deterministically.
        let mut multi = AltTabState::open_ex(4, false, false);
        assert_eq!(multi.selected, 1);
        apply_pending_alt_tab_deltas(&mut multi, 2);
        assert_eq!(multi.selected, 3);
        apply_pending_alt_tab_deltas(&mut multi, -1);
        assert_eq!(multi.selected, 2);
    }

    #[test]
    fn alt_tab_lists_every_window_without_a_cap() {
        for count in [16, 17, 24, 40, 100] {
            let (cols, rows) = compute_grid_dims(count);
            assert!(cols * rows >= count, "{count} entries must all have a slot");
            assert!(cols <= MAX_ALT_TAB_COLS);
            assert_eq!(AltTabState::open(count, false).count, count);
        }
        assert_eq!(compute_grid_dims(17), (6, 3));
        assert_eq!(compute_grid_dims(40), (8, 5));
    }

    #[test]
    fn alt_tab_grid_compacts_then_scrolls_inside_the_work_area() {
        let roomy = fit_grid(17, 1840.0, 960.0);
        assert_eq!((roomy.cols, roomy.visible_rows), (6, 3));
        assert_eq!((roomy.tile_w, roomy.tile_h), (TILE_W_DIP, TILE_H_DIP));

        for (count, max_w, max_h) in [(60, 1200.0, 600.0), (100, 1840.0, 960.0), (9, 500.0, 300.0)]
        {
            let fit = fit_grid(count, max_w, max_h);
            assert!(fit.visible_rows < count.div_ceil(fit.cols), "must scroll");
            let w = OUTER_PAD_DIP * 2.0 + fit.cols as f32 * (fit.tile_w + GRID_GAP_DIP);
            let h = OUTER_PAD_DIP * 2.0 + fit.visible_rows as f32 * (fit.tile_h + GRID_GAP_DIP);
            assert!(w - GRID_GAP_DIP <= max_w + 0.5, "{w} > {max_w}");
            assert!(h - GRID_GAP_DIP <= max_h + 0.5, "{h} > {max_h}");
        }
    }

    #[test]
    fn alt_tab_selection_stays_on_screen_while_scrolling() {
        let mut st = AltTabState::open(40, false);
        st.set_viewport(8, 2);
        for _ in 0..80 {
            st.cycle_next();
            assert!(st.visible_slot(st.selected).is_some(), "{}", st.selected);
        }
        st.select_last();
        assert_eq!(st.first_row, 3);
        assert_eq!(st.visible_slot(39), Some(15));
        assert_eq!(st.visible_slot(0), None);
        st.cycle_next(); // wraps to the first window and scrolls back up
        assert_eq!((st.selected, st.first_row), (0, 0));
        st.move_dir(0, -1);
        assert_eq!((st.selected, st.first_row), (32, 3));

        let mut rev = AltTabState::open(40, true);
        rev.set_viewport(8, 2);
        assert_eq!((rev.selected, rev.first_row), (39, 3));
    }

    #[test]
    fn alt_tab_wheel_scrolls_rows_and_removal_keeps_the_columns() {
        let mut st = AltTabState::open(20, false);
        st.set_viewport(8, 2);
        assert!(st.scroll_rows(1));
        assert_eq!(st.first_row, 1);
        assert_eq!(st.selected, 9, "selection follows the view, same column");
        assert!(!st.scroll_rows(1), "already at the last row");
        assert!(st.scroll_rows(-5));
        assert_eq!(st.first_row, 0);

        st.select_last();
        for _ in 0..4 {
            assert!(st.remove_at(st.count - 1));
        }
        assert_eq!((st.cols, st.rows(), st.first_row), (8, 2, 0));
        assert!(st.visible_slot(st.selected).is_some());
    }

    #[test]
    fn alt_tab_highlight_glides_between_tiles_and_jumps_with_a_scroll() {
        let cell = |g: &SelectionGlide| (g.col.value, g.row.value);
        let motion = MotionTokens {
            enabled: true,
            ..glass_gfx::global_motion()
        };
        let mut st = AltTabState::open(40, false);
        st.set_viewport(8, 2);
        let mut glide = SelectionGlide::new(&st, SpringConfig::SPRING_SNAPPY);
        assert_eq!(cell(&glide), (1.0, 0.0), "opens on the selected tile");

        st.cycle_next();
        glide.aim(&st);
        assert!(glide.step(&motion, 0.016));
        assert!(glide.col.value > 1.0 && glide.col.value < 2.0);
        // A quick second press turns it to the new tile from where it is.
        st.cycle_next();
        glide.aim(&st);
        for _ in 0..60 {
            glide.step(&motion, 0.016);
        }
        assert_eq!(cell(&glide), (3.0, 0.0));

        st.select_last(); // scrolls the grid
        glide.aim(&st);
        assert_eq!(cell(&glide), (7.0, 1.0));

        st.move_dir(-1, 0);
        glide.aim(&st);
        let still = MotionTokens {
            enabled: false,
            ..motion
        };
        assert!(!glide.step(&still, 0.016), "Reduced Motion does not glide");
        assert_eq!(cell(&glide), (6.0, 1.0));
    }

    #[test]
    fn alt_tab_hook_passes_through_only_while_suppressed() {
        assert_eq!(route_alt_tab(false, false), TabRoute::Open);
        assert_eq!(route_alt_tab(true, false), TabRoute::Cycle);
        assert_eq!(route_alt_tab(false, true), TabRoute::PassThrough);
        assert_eq!(route_alt_tab(true, true), TabRoute::PassThrough);
    }

    #[test]
    fn alt_tab_from_the_desktop_preselects_the_top_window() {
        assert_eq!(initial_alt_tab_state(4, false, false, true).selected, 1);
        assert_eq!(initial_alt_tab_state(4, false, false, false).selected, 0);
        assert_eq!(initial_alt_tab_state(4, true, false, false).selected, 3);
    }
}
