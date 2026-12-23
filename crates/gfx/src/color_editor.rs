//! Reusable native Liquid Glass **RGB / HSL / HEX Color Editor** popover (`R_POPOVER = 24 DIP`).
//!
//! Designed directly from `docs/design/ColorEditor_Prototype.html` and `DESIGN.md` §4:
//! - Single-layer `SurfaceRole::FloatingPopover` neutral glass backed by `os_backdrop_tier()`.
//! - Cached `128×80` premultiplied BGRA 2D Saturation/Value bitmap (`40,960 B < 64 KB`), rebuilt
//!   only when hue shifts by more than `0.2°`.
//! - Live `RGB | HSL | HEX` precision channels, optional PowerTool Eyedropper hook, live WCAG 2.1
//!   contrast pill (`AccentPalette::from_seed`), and up to 5 MRU `Recent` custom swatches.

use crate::backdrop::{os_backdrop_tier, GlassBackdropWindow, OsBackdropTier};
use crate::components::{draw_focus_ring, draw_segmented_control_animated};
use crate::composition_blur::RoundedBlurBackdrop;
use crate::monitor::{
    clamp_popup_rect_in_work_area, dpi_from_wm_dpichanged, monitor_from_cursor, PopupAlignX,
    PopupAlignY,
};
use crate::popover::{force_foreground_window, ActiveModalGuard};
use crate::surface::{is_device_loss_hr, FontWeight, GfxSurface, IconBitmap, TextAlign};
use crate::theme::{
    color_from_rgba, color_with_alpha, DesignTokens, HAIRLINE_DARK, HAIRLINE_LIGHT,
};
use glass_core::{wcag_contrast_ratio, AccentPalette, Spring, SurfaceRole, ThemeConfig, UiLang};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Instant;
use windows::core::w;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1RenderTarget, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK,
    VK_C, VK_CONTROL, VK_ESCAPE, VK_RETURN, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, LoadCursorW,
    PeekMessageW, PostQuitMessage, RegisterClassExW, SetWindowPos, ShowWindow, TranslateMessage,
    HMENU, HWND_TOPMOST, IDC_ARROW, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SW_SHOW, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_EXITSIZEMOVE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_QUIT, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const EDITOR_W_DIP: f32 = 340.0;
const EDITOR_H_DIP: f32 = 510.0;
const PAD_DIP: f32 = 16.0;
const SV_H_DIP: f32 = 154.0;
const SV_RADIUS_DIP: f32 = 12.0; // concentric with R_POPOVER=24, pad=12..16

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ColorEditorLayout {
    pub width: f32,
    pub height: f32,
    pub header_top: f32,
    pub header_bottom: f32,
    pub sv_top: f32,
    pub sv_bottom: f32,
    pub hue_top: f32,
    pub hue_bottom: f32,
    pub seg_top: f32,
    pub seg_bottom: f32,
    pub ch_top: f32,
    pub ch_bottom: f32,
    pub sep_y: f32,
    pub wcag_top: f32,
    pub wcag_bottom: f32,
    pub recent_top: f32,
    pub recent_bottom: f32,
    pub footer_top: f32,
    pub footer_bottom: f32,
}

pub(crate) fn compute_color_editor_layout() -> ColorEditorLayout {
    let header_top = PAD_DIP; // 16.0
    let header_bottom = header_top + 28.0; // 44.0
    let sv_top = header_bottom + 10.0; // 54.0
    let sv_bottom = sv_top + SV_H_DIP; // 208.0
    let hue_top = sv_bottom + 12.0; // 220.0
    let hue_bottom = hue_top + 26.0; // 246.0
    let seg_top = hue_bottom + 14.0; // 260.0
    let seg_bottom = seg_top + 28.0; // 288.0
    let ch_top = seg_bottom + 12.0; // 300.0
    let ch_bottom = ch_top + 78.0; // 378.0
    let sep_y = ch_bottom + 8.0; // 386.0
    let wcag_top = sep_y + 10.0; // 396.0
    let wcag_bottom = wcag_top + 22.0; // 418.0
    let recent_top = wcag_bottom + 10.0; // 428.0
    let recent_bottom = recent_top + 20.0; // 448.0
    let footer_top = recent_bottom + 14.0; // 462.0
    let footer_bottom = footer_top + 32.0; // 494.0
    ColorEditorLayout {
        width: EDITOR_W_DIP,
        height: footer_bottom + PAD_DIP, // 510.0
        header_top,
        header_bottom,
        sv_top,
        sv_bottom,
        hue_top,
        hue_bottom,
        seg_top,
        seg_bottom,
        ch_top,
        ch_bottom,
        sep_y,
        wcag_top,
        wcag_bottom,
        recent_top,
        recent_bottom,
        footer_top,
        footer_bottom,
    }
}
/// Cached 2D S/V bitmap dimensions: `128 × 80 × 4 = 40,960 bytes` (strictly `< 64 KB`).
pub const SV_BITMAP_W: u32 = 128;
pub const SV_BITMAP_H: u32 = 80;
pub const MAX_RECENT_COLORS: usize = 5;

const CF_UNICODETEXT_FMT: u32 = 13;

/// Registered host eyedropper callback (wired in `crates/app/src/main.rs` to `glass_powertools::color_picker`).
pub type EyedropperFn = fn(&ThemeConfig, UiLang) -> Option<[u8; 3]>;

static EYEDROPPER_HOOK: OnceLock<EyedropperFn> = OnceLock::new();
static COLOR_EDITOR_OPEN: AtomicBool = AtomicBool::new(false);

/// Registers the process-wide screen eyedropper implementation reused by the Color Editor.
pub fn register_eyedropper_fn(f: EyedropperFn) {
    let _ = EYEDROPPER_HOOK.set(f);
}

/// Returns `true` if a screen eyedropper callback has been registered by the host binary.
pub fn has_eyedropper_fn() -> bool {
    EYEDROPPER_HOOK.get().is_some()
}

/// Channel editing mode inside the Color Editor popover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorEditorMode {
    #[default]
    Rgb,
    Hsl,
    Hex,
}

/// Input parameters for [`show_color_editor_popover`].
pub struct ColorEditorOptions<'a> {
    pub initial_rgb: [u8; 3],
    pub recent: &'a [[u8; 3]],
    pub theme: &'a ThemeConfig,
    pub lang: UiLang,
    pub anchor_screen_px: Option<(i32, i32)>,
    pub title: &'a str,
    pub cancel_label: &'a str,
    pub apply_label: &'a str,
}

/// Confirmed result returned by [`show_color_editor_popover`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorEditorResult {
    pub rgb: [u8; 3],
    pub hex: String,
    pub recent: Vec<[u8; 3]>,
}

// ── Pure-Rust Color Conversion & WCAG Helpers (Exhaustively Unit-Testable) ──────────────────

/// Converts 8-bit sRGB `(r, g, b)` to HSV `(hue 0..360, sat 0..=1, val 0..=1)`.
pub fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f32, f32, f32) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let d = max - min;
    let h = if d <= 1e-6 {
        0.0
    } else if (max - rf).abs() <= 1e-6 {
        60.0 * (((gf - bf) / d).rem_euclid(6.0))
    } else if (max - gf).abs() <= 1e-6 {
        60.0 * (((bf - rf) / d) + 2.0)
    } else {
        60.0 * (((rf - gf) / d) + 4.0)
    };
    let s = if max <= 1e-6 { 0.0 } else { d / max };
    (h.rem_euclid(360.0), s.clamp(0.0, 1.0), max.clamp(0.0, 1.0))
}

/// Converts HSV `(hue 0..360, sat 0..=1, val 0..=1)` to 8-bit sRGB `[r, g, b]`.
pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let hue = if h.is_finite() {
        h.rem_euclid(360.0)
    } else {
        0.0
    };
    let sat = if s.is_finite() {
        s.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let val = if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let c = val * sat;
    let x = c * (1.0 - (((hue / 60.0).rem_euclid(2.0)) - 1.0).abs());
    let m = val - c;
    let (r1, g1, b1) = if hue < 60.0 {
        (c, x, 0.0)
    } else if hue < 120.0 {
        (x, c, 0.0)
    } else if hue < 180.0 {
        (0.0, c, x)
    } else if hue < 240.0 {
        (0.0, x, c)
    } else if hue < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    [
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Converts 8-bit sRGB `(r, g, b)` to integer HSL `(H 0..=360, S 0..=100, L 0..=100)`.
pub fn rgb_to_hsl(r: u8, g: u8, b: u8) -> (u16, u8, u8) {
    let rf = r as f32 / 255.0;
    let gf = g as f32 / 255.0;
    let bf = b as f32 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let d = max - min;
    let l = (max + min) * 0.5;
    let (h, s) = if d <= 1e-6 {
        (0.0, 0.0)
    } else {
        let sat = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
        let hue = if (max - rf).abs() <= 1e-6 {
            60.0 * (((gf - bf) / d).rem_euclid(6.0))
        } else if (max - gf).abs() <= 1e-6 {
            60.0 * (((bf - rf) / d) + 2.0)
        } else {
            60.0 * (((rf - gf) / d) + 4.0)
        };
        (hue, sat)
    };
    let h_u16 = (h.round() as i32).rem_euclid(360) as u16;
    (
        h_u16,
        (s * 100.0).round().clamp(0.0, 100.0) as u8,
        (l * 100.0).round().clamp(0.0, 100.0) as u8,
    )
}

/// Converts integer HSL `(H 0..=360, S 0..=100, L 0..=100)` to 8-bit sRGB `[r, g, b]`.
pub fn hsl_to_rgb(h: u16, s: u8, l: u8) -> [u8; 3] {
    let hue = (h as f32).rem_euclid(360.0);
    let sat = (s as f32 / 100.0).clamp(0.0, 1.0);
    let lig = (l as f32 / 100.0).clamp(0.0, 1.0);
    let c = (1.0 - (2.0 * lig - 1.0).abs()) * sat;
    let x = c * (1.0 - (((hue / 60.0).rem_euclid(2.0)) - 1.0).abs());
    let m = lig - c * 0.5;
    let (r1, g1, b1) = if hue < 60.0 {
        (c, x, 0.0)
    } else if hue < 120.0 {
        (x, c, 0.0)
    } else if hue < 180.0 {
        (0.0, c, x)
    } else if hue < 240.0 {
        (0.0, x, c)
    } else if hue < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    [
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

/// Formats `[r, g, b]` as uppercase `#RRGGBB`.
pub fn rgb_to_hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// Parses `#RRGGBB` or `RRGGBB` (case-insensitive, surrounding whitespace ignored).
pub fn parse_hex_rgb(input: &str) -> Option<[u8; 3]> {
    let clean = input.trim().strip_prefix('#').unwrap_or(input.trim());
    if clean.len() != 6 || !clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
    let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
    let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
    Some([r, g, b])
}

/// Computes `(contrast_ratio, uses_dark_ink, pill_label)` via [`AccentPalette::from_seed`].
pub fn wcag_pill_summary(rgb: [u8; 3]) -> (f32, bool, String) {
    wcag_pill_summary_lang(rgb, UiLang::En)
}

/// Localized variant of [`wcag_pill_summary`].
pub fn wcag_pill_summary_lang(rgb: [u8; 3], lang: UiLang) -> (f32, bool, String) {
    let palette = AccentPalette::from_seed(rgb, true);
    let ratio = wcag_contrast_ratio(palette.primary, palette.ink);
    let uses_dark = palette.ink[0] < 0.5;
    let ink_lbl = if uses_dark {
        lang.t("color_ed.dark_ink")
    } else {
        lang.t("color_ed.white_ink")
    };
    (ratio, uses_dark, format!("{ratio:.1}:1 · {ink_lbl}"))
}

/// Inserts `rgb` at the front of `recent`, deduplicating and capping at [`MAX_RECENT_COLORS`].
pub fn push_recent_rgb(recent: &mut Vec<[u8; 3]>, rgb: [u8; 3]) {
    recent.retain(|c| *c != rgb);
    recent.insert(0, rgb);
    recent.truncate(MAX_RECENT_COLORS);
}

/// Generates a premultiplied BGRA pixel buffer for the 2D Saturation/Value square at `hue`.
/// Default `128×80` uses `40,960 bytes` (strictly `< 64 KB`).
pub fn build_sv_bgra(hue: f32, width: u32, height: u32) -> Vec<u8> {
    let w = width.max(1) as usize;
    let h = height.max(1) as usize;
    let mut out = vec![0u8; w.saturating_mul(h).saturating_mul(4)];
    let denom_x = (w.saturating_sub(1)).max(1) as f32;
    let denom_y = (h.saturating_sub(1)).max(1) as f32;
    for y in 0..h {
        let val = 1.0 - (y as f32 / denom_y);
        for x in 0..w {
            let sat = x as f32 / denom_x;
            let [r, g, b] = hsv_to_rgb(hue, sat, val);
            let idx = (y * w + x) * 4;
            out[idx] = b;
            out[idx + 1] = g;
            out[idx + 2] = r;
            out[idx + 3] = 255;
        }
    }
    out
}

fn copy_hex_to_clipboard(text: &str) {
    let utf16: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    let byte_len = utf16.len().saturating_mul(2);
    // SAFETY: Standard Win32 Unicode clipboard write with RAII cleanup on allocation/lock failure.
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, byte_len) {
            let ptr = GlobalLock(hmem) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len());
                let _ = GlobalUnlock(hmem);
                let _ = SetClipboardData(
                    CF_UNICODETEXT_FMT,
                    windows::Win32::Foundation::HANDLE(hmem.0),
                );
            } else {
                let _ = windows::Win32::Foundation::GlobalFree(hmem);
            }
        }
        let _ = CloseClipboard();
    }
}

fn read_clipboard_text() -> Option<String> {
    // SAFETY: Opens clipboard, bounds UTF-16 read strictly by `GlobalSize`, and closes cleanly.
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return None;
        }
        struct ClipGuard;
        impl Drop for ClipGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = CloseClipboard();
                }
            }
        }
        let _guard = ClipGuard;
        let handle = GetClipboardData(CF_UNICODETEXT_FMT).ok()?;
        let hmem = windows::Win32::Foundation::HGLOBAL(handle.0);
        let size_bytes = GlobalSize(hmem);
        if size_bytes < 2 {
            return None;
        }
        let max_u16 = (size_bytes / 2).min(64);
        let ptr = GlobalLock(hmem) as *const u16;
        if ptr.is_null() {
            return None;
        }
        let mut units = Vec::with_capacity(max_u16);
        for i in 0..max_u16 {
            let ch = std::ptr::read_unaligned(ptr.add(i));
            if ch == 0 {
                break;
            }
            units.push(ch);
        }
        let _ = GlobalUnlock(hmem);
        Some(String::from_utf16_lossy(&units))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragKind {
    SvCanvas,
    HueSlider,
    Channel(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HitId {
    Eyedropper,
    CopyHex,
    ModeSeg(usize),
    HexField,
    Recent(usize),
    Cancel,
    Apply,
}

struct ColorEditorState {
    hwnd: HWND,
    surface: Option<GfxSurface>,
    win11_blur: Option<RoundedBlurBackdrop>,
    win10_backdrop: Option<GlassBackdropWindow>,
    sv_bitmap: Option<IconBitmap>,
    sv_bitmap_hue: f32,
    dpi: f32,
    tokens: DesignTokens,
    theme_snapshot: ThemeConfig,
    lang: UiLang,
    title: String,
    cancel_label: String,
    apply_label: String,
    h: f32,
    s: f32,
    v: f32,
    mode: ColorEditorMode,
    hex_text: String,
    hex_focused: bool,
    hex_invalid: bool,
    recent: Vec<[u8; 3]>,
    copied_flash_until: Option<Instant>,
    dragging: Option<DragKind>,
    hovered: Option<HitId>,
    pressed: Option<HitId>,
    sv_rect: D2D_RECT_F,
    hue_rect: D2D_RECT_F,
    ch_rects: [D2D_RECT_F; 3],
    hits: Vec<(D2D_RECT_F, HitId)>,
    open_spring: Spring,
    seg_spring: Spring,
    closing: bool,
    closed: bool,
    applied: bool,
    animating: bool,
    last_frame: Instant,
    tracking_mouse: bool,
    pending_eyedropper: bool,
}

thread_local! {
    static CE_STATE: RefCell<Option<ColorEditorState>> = const { RefCell::new(None) };
    static CE_REG: RefCell<bool> = const { RefCell::new(false) };
}

fn pt_in(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

impl ColorEditorState {
    fn current_rgb(&self) -> [u8; 3] {
        hsv_to_rgb(self.h, self.s, self.v)
    }

    fn set_rgb(&mut self, rgb: [u8; 3]) {
        let (h, s, v) = rgb_to_hsv(rgb[0], rgb[1], rgb[2]);
        self.h = h;
        self.s = s;
        self.v = v;
        self.hex_text = rgb_to_hex(rgb[0], rgb[1], rgb[2]);
        self.hex_invalid = false;
    }

    fn ensure_sv_bitmap(&mut self) {
        let needs_rebuild = self.sv_bitmap.is_none() || (self.sv_bitmap_hue - self.h).abs() > 0.2;
        if !needs_rebuild {
            return;
        }
        let Some(ref surface) = self.surface else {
            return;
        };
        let px = build_sv_bgra(self.h, SV_BITMAP_W, SV_BITMAP_H);
        if let Ok(bmp) = surface.create_icon_bitmap(SV_BITMAP_W, SV_BITMAP_H, &px) {
            self.sv_bitmap = Some(bmp);
            self.sv_bitmap_hue = self.h;
        }
    }

    fn apply_drag(&mut self, kind: DragKind, x: f32, y: f32) {
        match kind {
            DragKind::SvCanvas => {
                let w = (self.sv_rect.right - self.sv_rect.left).max(1.0);
                let h = (self.sv_rect.bottom - self.sv_rect.top).max(1.0);
                self.s = ((x - self.sv_rect.left) / w).clamp(0.0, 1.0);
                self.v = (1.0 - (y - self.sv_rect.top) / h).clamp(0.0, 1.0);
                let rgb = self.current_rgb();
                self.hex_text = rgb_to_hex(rgb[0], rgb[1], rgb[2]);
                self.hex_invalid = false;
            }
            DragKind::HueSlider => {
                let w = (self.hue_rect.right - self.hue_rect.left).max(1.0);
                let t = ((x - self.hue_rect.left) / w).clamp(0.0, 1.0);
                self.h = t * 359.99;
                let rgb = self.current_rgb();
                self.hex_text = rgb_to_hex(rgb[0], rgb[1], rgb[2]);
                self.hex_invalid = false;
            }
            DragKind::Channel(idx) => {
                let tr = self.ch_rects[idx.min(2)];
                let w = (tr.right - tr.left).max(1.0);
                let t = ((x - tr.left) / w).clamp(0.0, 1.0);
                let [r, g, b] = self.current_rgb();
                match self.mode {
                    ColorEditorMode::Rgb => {
                        let v = (t * 255.0).round() as u8;
                        let next = match idx {
                            0 => [v, g, b],
                            1 => [r, v, b],
                            _ => [r, g, v],
                        };
                        self.set_rgb(next);
                    }
                    ColorEditorMode::Hsl => {
                        let (hh, ss, ll) = rgb_to_hsl(r, g, b);
                        let next = match idx {
                            0 => hsl_to_rgb((t * 360.0).round() as u16, ss, ll),
                            1 => hsl_to_rgb(hh, (t * 100.0).round() as u8, ll),
                            _ => hsl_to_rgb(hh, ss, (t * 100.0).round() as u8),
                        };
                        self.set_rgb(next);
                    }
                    ColorEditorMode::Hex => {}
                }
            }
        }
    }

    fn request_close(&mut self, apply: bool) {
        if self.closing {
            return;
        }
        self.applied = apply;
        self.closing = true;
        self.closed = true;
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = crate::motion::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
        self.last_frame = now;
        let mut active = false;
        if self.tokens.motion.step_spring(&mut self.open_spring, dt) {
            active = true;
        }
        if self.tokens.motion.step_spring(&mut self.seg_spring, dt) {
            active = true;
        }
        if let Some(until) = self.copied_flash_until {
            if now >= until {
                self.copied_flash_until = None;
            } else {
                active = true;
            }
        }
        self.animating = active;
        if self.closing && !active {
            self.closed = true;
            return;
        }
        self.render();
    }

    fn draw_circle_icon_btn(
        surface: &GfxSurface,
        rect: D2D_RECT_F,
        hovered: bool,
        pressed: bool,
        disabled: bool,
        tokens: &DesignTokens,
        kind: u8,
    ) {
        let a = if disabled { 0.35 } else { 1.0 };
        let fill = if pressed {
            tokens.control_pressed
        } else if hovered && !disabled {
            if tokens.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.16,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.047,
                    g: 0.055,
                    b: 0.071,
                    a: 0.12,
                }
            }
        } else if tokens.dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.09,
            }
        } else {
            D2D1_COLOR_F {
                r: 0.047,
                g: 0.055,
                b: 0.071,
                a: 0.06,
            }
        };
        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        let rad = (rect.right - rect.left) * 0.5;
        let border = if tokens.dark {
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.16 * a,
            }
        } else {
            D2D1_COLOR_F {
                r: 0.047,
                g: 0.055,
                b: 0.071,
                a: 0.12 * a,
            }
        };
        unsafe {
            let el = D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: rad,
                radiusY: rad,
            };
            if let Ok(fb) = surface.get_or_create_brush(color_with_alpha(fill, a)) {
                surface.d2d_ctx.FillEllipse(&el, &fb);
            }
            if let Ok(bb) = surface.get_or_create_brush(border) {
                surface.d2d_ctx.DrawEllipse(&el, &bb, 0.9, None);
            }
            if let Ok(ib) = surface.get_or_create_brush(color_with_alpha(tokens.text, 0.90 * a)) {
                let st = surface.round_stroke_style();
                if kind == 0 {
                    // Eyedropper glyph
                    surface.d2d_ctx.DrawLine(
                        D2D_POINT_2F {
                            x: cx - 4.5,
                            y: cy + 4.5,
                        },
                        D2D_POINT_2F {
                            x: cx + 2.5,
                            y: cy - 2.5,
                        },
                        &ib,
                        1.45,
                        Some(st),
                    );
                    surface.d2d_ctx.DrawLine(
                        D2D_POINT_2F {
                            x: cx - 0.5,
                            y: cy - 3.0,
                        },
                        D2D_POINT_2F {
                            x: cx + 3.0,
                            y: cy + 0.5,
                        },
                        &ib,
                        1.35,
                        Some(st),
                    );
                    surface.d2d_ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: cx + 3.2,
                                y: cy - 3.2,
                            },
                            radiusX: 2.2,
                            radiusY: 2.2,
                        },
                        &ib,
                    );
                } else {
                    // Copy glyph (two overlapping rounded squares)
                    surface.d2d_ctx.DrawRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: cx - 1.5,
                                top: cy - 1.5,
                                right: cx + 4.8,
                                bottom: cy + 4.8,
                            },
                            radiusX: 1.4,
                            radiusY: 1.4,
                        },
                        &ib,
                        1.25,
                        None,
                    );
                    surface.d2d_ctx.DrawLine(
                        D2D_POINT_2F {
                            x: cx - 4.5,
                            y: cy + 1.8,
                        },
                        D2D_POINT_2F {
                            x: cx - 4.5,
                            y: cy - 4.2,
                        },
                        &ib,
                        1.25,
                        Some(st),
                    );
                    surface.d2d_ctx.DrawLine(
                        D2D_POINT_2F {
                            x: cx - 4.5,
                            y: cy - 4.2,
                        },
                        D2D_POINT_2F {
                            x: cx + 1.6,
                            y: cy - 4.2,
                        },
                        &ib,
                        1.25,
                        Some(st),
                    );
                }
            }
        }
    }

    fn render(&mut self) {
        self.ensure_sv_bitmap();
        let Some(ref surface) = self.surface else {
            return;
        };
        let t = self.tokens;
        let rtl = self.lang.is_rtl();
        let rgb = self.current_rgb();
        let hex = rgb_to_hex(rgb[0], rgb[1], rgb[2]);
        let palette = AccentPalette::from_seed(rgb, t.dark);
        let layout = compute_color_editor_layout();
        let (ratio, _, wcag_txt) = wcag_pill_summary_lang(rgb, self.lang);
        let open_t = self.open_spring.value.clamp(0.0, 1.05);
        let alpha = open_t.clamp(0.0, 1.0);
        let has_eye = has_eyedropper_fn();

        self.hits.clear();
        let frame = surface.begin_frame_guard();
        // SAFETY: Direct2D calls strictly scoped within `frame` (`BeginDraw`..`finish_immediate`).
        unsafe {
            let ctx = &surface.d2d_ctx;
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            let mut prev_xform = Matrix3x2::identity();
            let anim_scale = 0.94 + 0.06 * open_t;
            let anim_dy = -6.0 * (1.0 - alpha);
            let use_xform = (1.0 - open_t).abs() > 0.002;
            if use_xform {
                ctx.GetTransform(&mut prev_xform);
                let cx = layout.width * 0.5;
                let cy = layout.height * 0.5;
                let m = Matrix3x2::translation(-cx, -cy)
                    * Matrix3x2 {
                        M11: anim_scale,
                        M12: 0.0,
                        M21: 0.0,
                        M22: anim_scale,
                        M31: 0.0,
                        M32: 0.0,
                    }
                    * Matrix3x2::translation(cx, cy + anim_dy)
                    * prev_xform;
                ctx.SetTransform(&m);
            }

            crate::draw_dialog_frame(surface, layout.width, layout.height, &t, alpha);

            // Navigation bar: Cancel — Title — Apply. Picker tools live in the footer.
            crate::draw_dialog_nav(
                surface,
                layout.width,
                &self.title,
                Some((&self.cancel_label, self.hovered == Some(HitId::Cancel))),
                Some((&self.apply_label, self.hovered == Some(HitId::Apply))),
                rtl,
                &t,
                alpha,
            );
            let (cancel_r, apply_r) = crate::dialog_nav_rects(layout.width, rtl);
            self.hits.push((cancel_r, HitId::Cancel));
            self.hits.push((apply_r, HitId::Apply));

            // 2D Saturation / Value Canvas (cached < 64 KB bitmap, 12 DIP concentric radius)
            let sv_top = layout.sv_top;
            self.sv_rect = D2D_RECT_F {
                left: PAD_DIP,
                top: sv_top,
                right: layout.width - PAD_DIP,
                bottom: layout.sv_bottom,
            };
            let sv_rr = D2D1_ROUNDED_RECT {
                rect: self.sv_rect,
                radiusX: SV_RADIUS_DIP,
                radiusY: SV_RADIUS_DIP,
            };
            if let Some(ref bmp) = self.sv_bitmap {
                if let Ok(geom) = surface
                    .d2d_ctx
                    .GetFactory()
                    .and_then(|f| f.CreateRoundedRectangleGeometry(&sv_rr))
                {
                    let params = windows::Win32::Graphics::Direct2D::D2D1_LAYER_PARAMETERS1 {
                        contentBounds: self.sv_rect,
                        geometricMask: std::mem::ManuallyDrop::new(Some(geom.into())),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: alpha,
                        layerOptions: windows::Win32::Graphics::Direct2D::D2D1_LAYER_OPTIONS1_NONE,
                        ..Default::default()
                    };
                    if let Ok(layer) = ctx.CreateLayer(None) {
                        ctx.PushLayer(&params, &layer);
                        ctx.DrawBitmap(
                            &bmp.bitmap,
                            Some(&self.sv_rect),
                            1.0,
                            D2D1_INTERPOLATION_MODE_LINEAR,
                            None,
                            None,
                        );
                        ctx.PopLayer();
                    }
                    let mut mask = params.geometricMask;
                    std::mem::ManuallyDrop::drop(&mut mask);
                }
            }
            if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(
                if t.dark {
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.16,
                    }
                } else {
                    D2D1_COLOR_F {
                        r: 0.047,
                        g: 0.055,
                        b: 0.071,
                        a: 0.14,
                    }
                },
                alpha,
            )) {
                ctx.DrawRoundedRectangle(&sv_rr, &bd, 1.0, None);
            }
            // SV thumb ring
            let thumb_r = t.radii.control;
            let thumb_x = (self.sv_rect.left + self.s * (self.sv_rect.right - self.sv_rect.left))
                .clamp(self.sv_rect.left + thumb_r, self.sv_rect.right - thumb_r);
            let thumb_y = (self.sv_rect.top
                + (1.0 - self.v) * (self.sv_rect.bottom - self.sv_rect.top))
                .clamp(self.sv_rect.top + thumb_r, self.sv_rect.bottom - thumb_r);
            let thumb_el = D2D1_ELLIPSE {
                point: D2D_POINT_2F {
                    x: thumb_x,
                    y: thumb_y,
                },
                radiusX: t.radii.control,
                radiusY: t.radii.control,
            };
            if let Ok(sh_b) = surface.get_or_create_brush(D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.55 * alpha,
            }) {
                ctx.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: thumb_x,
                            y: thumb_y + 1.0,
                        },
                        radiusX: t.radii.control,
                        radiusY: t.radii.control,
                    },
                    &sh_b,
                    2.0,
                    None,
                );
            }
            if let Ok(wh_b) = surface.get_or_create_brush(D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: alpha,
            }) {
                ctx.DrawEllipse(&thumb_el, &wh_b, 2.0, None);
            }

            // Hue capsule slider + live preview dot
            let hue_top = layout.hue_top;
            let dot_sz = 26.0_f32;
            let dot_cx = PAD_DIP + dot_sz * 0.5;
            let dot_cy = hue_top + dot_sz * 0.5;
            let preview_col = color_from_rgba(palette.primary, Some(alpha));
            if let Ok(pb) = surface.get_or_create_brush(preview_col) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: dot_cx,
                            y: dot_cy,
                        },
                        radiusX: dot_sz * 0.5,
                        radiusY: dot_sz * 0.5,
                    },
                    &pb,
                );
            }
            if let Ok(rb) = surface.get_or_create_brush(D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.42 * alpha,
            }) {
                ctx.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: dot_cx,
                            y: dot_cy,
                        },
                        radiusX: dot_sz * 0.5,
                        radiusY: dot_sz * 0.5,
                    },
                    &rb,
                    1.3,
                    None,
                );
            }

            let hue_left = PAD_DIP + dot_sz + 10.0;
            let hue_right = EDITOR_W_DIP - PAD_DIP;
            self.hue_rect = D2D_RECT_F {
                left: hue_left,
                top: dot_cy - 7.0,
                right: hue_right,
                bottom: dot_cy + 7.0,
            };
            let hue_stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 0.23,
                        b: 0.19,
                        a: alpha,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0 / 6.0,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 0.80,
                        b: 0.0,
                        a: alpha,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 2.0 / 6.0,
                    color: D2D1_COLOR_F {
                        r: 0.20,
                        g: 0.78,
                        b: 0.35,
                        a: alpha,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 3.0 / 6.0,
                    color: D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.78,
                        b: 0.75,
                        a: alpha,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 4.0 / 6.0,
                    color: D2D1_COLOR_F {
                        r: 0.04,
                        g: 0.52,
                        b: 1.0,
                        a: alpha,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 5.0 / 6.0,
                    color: D2D1_COLOR_F {
                        r: 0.69,
                        g: 0.32,
                        b: 0.87,
                        a: alpha,
                    },
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: D2D1_COLOR_F {
                        r: 1.0,
                        g: 0.18,
                        b: 0.33,
                        a: alpha,
                    },
                },
            ];
            if let Ok(sc) = ID2D1RenderTarget::CreateGradientStopCollection(
                ctx,
                &hue_stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) {
                if let Ok(lg) = ctx.CreateLinearGradientBrush(
                    &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: D2D_POINT_2F {
                            x: hue_left,
                            y: dot_cy,
                        },
                        endPoint: D2D_POINT_2F {
                            x: hue_right,
                            y: dot_cy,
                        },
                    },
                    None,
                    &sc,
                ) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: self.hue_rect,
                            radiusX: self.tokens.radii.control,
                            radiusY: self.tokens.radii.control,
                        },
                        &lg,
                    );
                }
            }
            let h_t = (self.h / 360.0).clamp(0.0, 1.0);
            let h_tx = hue_left + 7.0 + h_t * ((hue_right - hue_left) - 14.0).max(1.0);
            if let Ok(wb) = surface.get_or_create_brush(D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: alpha,
            }) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: h_tx, y: dot_cy },
                        radiusX: self.tokens.radii.control,
                        radiusY: self.tokens.radii.control,
                    },
                    &wb,
                );
            }
            if let Ok(ob) = surface.get_or_create_brush(D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.30 * alpha,
            }) {
                ctx.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: h_tx, y: dot_cy },
                        radiusX: self.tokens.radii.control,
                        radiusY: self.tokens.radii.control,
                    },
                    &ob,
                    1.2,
                    None,
                );
            }

            // Segmented mode bar: RGB | HSL | HEX
            let seg_top = layout.seg_top;
            let seg_r = D2D_RECT_F {
                left: PAD_DIP,
                top: seg_top,
                right: layout.width - PAD_DIP,
                bottom: layout.seg_bottom,
            };
            let sel_mode = match self.mode {
                ColorEditorMode::Rgb => 0,
                ColorEditorMode::Hsl => 1,
                ColorEditorMode::Hex => 2,
            };
            let hov_mode = match self.hovered {
                Some(HitId::ModeSeg(i)) => Some(i),
                _ => None,
            };
            let seg_rects = draw_segmented_control_animated(
                surface,
                seg_r,
                &["RGB", "HSL", "HEX"],
                sel_mode,
                Some(self.seg_spring.value),
                hov_mode,
                false,
                &t,
                alpha,
                false,
            );
            for (i, r) in seg_rects.into_iter().enumerate() {
                self.hits.push((r, HitId::ModeSeg(i)));
            }

            // Channel editor area
            let ch_top = layout.ch_top;
            match self.mode {
                ColorEditorMode::Rgb | ColorEditorMode::Hsl => {
                    let (hh, ss, ll) = rgb_to_hsl(rgb[0], rgb[1], rgb[2]);
                    let defs: [(
                        &str,
                        f32,
                        String,
                        D2D1_COLOR_F,
                        D2D1_COLOR_F,
                        Option<D2D1_COLOR_F>,
                    ); 3] = if self.mode == ColorEditorMode::Rgb {
                        [
                            (
                                "R",
                                rgb[0] as f32 / 255.0,
                                rgb[0].to_string(),
                                D2D1_COLOR_F {
                                    r: 0.0,
                                    g: rgb[1] as f32 / 255.0,
                                    b: rgb[2] as f32 / 255.0,
                                    a: alpha,
                                },
                                D2D1_COLOR_F {
                                    r: 1.0,
                                    g: rgb[1] as f32 / 255.0,
                                    b: rgb[2] as f32 / 255.0,
                                    a: alpha,
                                },
                                None,
                            ),
                            (
                                "G",
                                rgb[1] as f32 / 255.0,
                                rgb[1].to_string(),
                                D2D1_COLOR_F {
                                    r: rgb[0] as f32 / 255.0,
                                    g: 0.0,
                                    b: rgb[2] as f32 / 255.0,
                                    a: alpha,
                                },
                                D2D1_COLOR_F {
                                    r: rgb[0] as f32 / 255.0,
                                    g: 1.0,
                                    b: rgb[2] as f32 / 255.0,
                                    a: alpha,
                                },
                                None,
                            ),
                            (
                                "B",
                                rgb[2] as f32 / 255.0,
                                rgb[2].to_string(),
                                D2D1_COLOR_F {
                                    r: rgb[0] as f32 / 255.0,
                                    g: rgb[1] as f32 / 255.0,
                                    b: 0.0,
                                    a: alpha,
                                },
                                D2D1_COLOR_F {
                                    r: rgb[0] as f32 / 255.0,
                                    g: rgb[1] as f32 / 255.0,
                                    b: 1.0,
                                    a: alpha,
                                },
                                None,
                            ),
                        ]
                    } else {
                        let low_s = hsl_to_rgb(hh, 0, ll);
                        let hi_s = hsl_to_rgb(hh, 100, ll);
                        let mid_l = hsl_to_rgb(hh, ss, 50);
                        [
                            (
                                "H",
                                hh as f32 / 360.0,
                                format!("{hh}°"),
                                D2D1_COLOR_F {
                                    r: 1.0,
                                    g: 0.23,
                                    b: 0.19,
                                    a: alpha,
                                },
                                D2D1_COLOR_F {
                                    r: 1.0,
                                    g: 0.18,
                                    b: 0.33,
                                    a: alpha,
                                },
                                Some(D2D1_COLOR_F {
                                    r: 0.04,
                                    g: 0.52,
                                    b: 1.0,
                                    a: alpha,
                                }),
                            ),
                            (
                                "S",
                                ss as f32 / 100.0,
                                format!("{ss}%"),
                                D2D1_COLOR_F {
                                    r: low_s[0] as f32 / 255.0,
                                    g: low_s[1] as f32 / 255.0,
                                    b: low_s[2] as f32 / 255.0,
                                    a: alpha,
                                },
                                D2D1_COLOR_F {
                                    r: hi_s[0] as f32 / 255.0,
                                    g: hi_s[1] as f32 / 255.0,
                                    b: hi_s[2] as f32 / 255.0,
                                    a: alpha,
                                },
                                None,
                            ),
                            (
                                "L",
                                ll as f32 / 100.0,
                                format!("{ll}%"),
                                D2D1_COLOR_F {
                                    r: 0.0,
                                    g: 0.0,
                                    b: 0.0,
                                    a: alpha,
                                },
                                D2D1_COLOR_F {
                                    r: 1.0,
                                    g: 1.0,
                                    b: 1.0,
                                    a: alpha,
                                },
                                Some(D2D1_COLOR_F {
                                    r: mid_l[0] as f32 / 255.0,
                                    g: mid_l[1] as f32 / 255.0,
                                    b: mid_l[2] as f32 / 255.0,
                                    a: alpha,
                                }),
                            ),
                        ]
                    };
                    let row_step = 26.0_f32;
                    for (idx, (lbl, frac, val_str, c0, c1, mid)) in defs.iter().enumerate() {
                        let ry = ch_top + idx as f32 * row_step;
                        let cy = ry + 11.0;
                        let lbl_r = D2D_RECT_F {
                            left: PAD_DIP,
                            top: ry,
                            right: PAD_DIP + 18.0,
                            bottom: ry + 22.0,
                        };
                        if let (Ok(mf), Ok(mb)) = (
                            surface.create_mono_font(
                                glass_core::T_CAPTION,
                                FontWeight::Medium,
                                TextAlign::Leading,
                                false,
                            ),
                            surface.get_or_create_brush(color_with_alpha(t.text_secondary, alpha)),
                        ) {
                            let lw: Vec<u16> = lbl.encode_utf16().collect();
                            ctx.DrawText(
                                &lw,
                                &mf,
                                &lbl_r,
                                &mb,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        let tr = D2D_RECT_F {
                            left: PAD_DIP + 24.0,
                            top: cy - 3.5,
                            right: EDITOR_W_DIP - PAD_DIP - 52.0,
                            bottom: cy + 3.5,
                        };
                        self.ch_rects[idx] = tr;
                        let stops: Vec<D2D1_GRADIENT_STOP> = if let Some(cm) = *mid {
                            vec![
                                D2D1_GRADIENT_STOP {
                                    position: 0.0,
                                    color: *c0,
                                },
                                D2D1_GRADIENT_STOP {
                                    position: 0.5,
                                    color: cm,
                                },
                                D2D1_GRADIENT_STOP {
                                    position: 1.0,
                                    color: *c1,
                                },
                            ]
                        } else {
                            vec![
                                D2D1_GRADIENT_STOP {
                                    position: 0.0,
                                    color: *c0,
                                },
                                D2D1_GRADIENT_STOP {
                                    position: 1.0,
                                    color: *c1,
                                },
                            ]
                        };
                        if let Ok(sc) = ID2D1RenderTarget::CreateGradientStopCollection(
                            ctx,
                            &stops,
                            D2D1_GAMMA_2_2,
                            D2D1_EXTEND_MODE_CLAMP,
                        ) {
                            if let Ok(lg) = ctx.CreateLinearGradientBrush(
                                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                                    startPoint: D2D_POINT_2F { x: tr.left, y: cy },
                                    endPoint: D2D_POINT_2F { x: tr.right, y: cy },
                                },
                                None,
                                &sc,
                            ) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: tr,
                                        radiusX: 3.5,
                                        radiusY: 3.5,
                                    },
                                    &lg,
                                );
                            }
                        }
                        let tx = tr.left + frac.clamp(0.0, 1.0) * (tr.right - tr.left);
                        if let Ok(wb) = surface.get_or_create_brush(D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: alpha,
                        }) {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: tx, y: cy },
                                    radiusX: t.radii.control,
                                    radiusY: t.radii.control,
                                },
                                &wb,
                            );
                        }
                        if let Ok(ob) = surface.get_or_create_brush(D2D1_COLOR_F {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: 0.35 * alpha,
                        }) {
                            ctx.DrawEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F { x: tx, y: cy },
                                    radiusX: t.radii.control,
                                    radiusY: t.radii.control,
                                },
                                &ob,
                                1.0,
                                None,
                            );
                        }

                        // Numeric pill readout
                        let nr = D2D_RECT_F {
                            left: EDITOR_W_DIP - PAD_DIP - 44.0,
                            top: ry + 1.0,
                            right: EDITOR_W_DIP - PAD_DIP,
                            bottom: ry + 21.0,
                        };
                        let nrr = D2D1_ROUNDED_RECT {
                            rect: nr,
                            radiusX: t.radii.sm,
                            radiusY: t.radii.sm,
                        };
                        let nbg = if t.dark {
                            D2D1_COLOR_F {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: 0.08 * alpha,
                            }
                        } else {
                            D2D1_COLOR_F {
                                r: 0.047,
                                g: 0.055,
                                b: 0.071,
                                a: 0.06 * alpha,
                            }
                        };
                        if let Ok(nb) = surface.get_or_create_brush(nbg) {
                            ctx.FillRoundedRectangle(&nrr, &nb);
                        }
                        surface.draw_tabular_line(
                            val_str,
                            glass_core::T_CAPTION,
                            FontWeight::Medium,
                            TextAlign::Center,
                            false,
                            nr,
                            color_with_alpha(t.text, alpha),
                        );
                    }
                }
                ColorEditorMode::Hex => {
                    let inp_r = D2D_RECT_F {
                        left: PAD_DIP,
                        top: ch_top + 8.0,
                        right: EDITOR_W_DIP - PAD_DIP,
                        bottom: ch_top + 44.0,
                    };
                    let inp_rr = D2D1_ROUNDED_RECT {
                        rect: inp_r,
                        radiusX: t.radii.control,
                        radiusY: t.radii.control,
                    };
                    let bg_c = if t.dark {
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.08 * alpha,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: 0.047,
                            g: 0.055,
                            b: 0.071,
                            a: 0.06 * alpha,
                        }
                    };
                    let bd_c = if self.hex_invalid {
                        color_with_alpha(t.danger, alpha)
                    } else if self.hex_focused {
                        color_from_rgba(palette.primary, Some(0.75 * alpha))
                    } else if t.dark {
                        color_with_alpha(HAIRLINE_DARK, alpha * 2.0)
                    } else {
                        color_with_alpha(HAIRLINE_LIGHT, alpha * 2.0)
                    };
                    if let Ok(ib) = surface.get_or_create_brush(bg_c) {
                        ctx.FillRoundedRectangle(&inp_rr, &ib);
                    }
                    if let Ok(bd) = surface.get_or_create_brush(bd_c) {
                        ctx.DrawRoundedRectangle(
                            &inp_rr,
                            &bd,
                            if self.hex_focused { 1.4 } else { 1.0 },
                            None,
                        );
                    }
                    let disp = if self.hex_focused {
                        format!("{}|", self.hex_text)
                    } else {
                        self.hex_text.clone()
                    };
                    if let (Ok(mf), Ok(tb)) = (
                        surface.create_mono_font(
                            glass_core::T_BODY,
                            FontWeight::Medium,
                            TextAlign::Leading,
                            false,
                        ),
                        surface.get_or_create_brush(color_with_alpha(t.text, alpha)),
                    ) {
                        let tx_r = D2D_RECT_F {
                            left: inp_r.left + 12.0,
                            top: inp_r.top,
                            right: inp_r.right - 12.0,
                            bottom: inp_r.bottom,
                        };
                        let dw: Vec<u16> = disp.encode_utf16().collect();
                        ctx.DrawText(
                            &dw,
                            &mf,
                            &tx_r,
                            &tb,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                    if self.hex_focused {
                        draw_focus_ring(surface, inp_r, 10.0, &t, alpha);
                    }
                    self.hits.push((inp_r, HitId::HexField));
                    if let (Ok(hf), Ok(hb)) = (
                        surface.create_font_ex(
                            glass_core::T_CAPTION,
                            FontWeight::Regular,
                            TextAlign::Leading,
                            rtl,
                        ),
                        surface.get_or_create_brush(color_with_alpha(
                            if self.hex_invalid {
                                t.danger
                            } else {
                                t.text_secondary
                            },
                            alpha,
                        )),
                    ) {
                        let hint = if self.hex_invalid {
                            self.lang.t("color_ed.hex_invalid")
                        } else {
                            self.lang.t("color_ed.hex_hint")
                        };
                        let hw: Vec<u16> = hint.encode_utf16().collect();
                        ctx.DrawText(
                            &hw,
                            &hf,
                            &D2D_RECT_F {
                                left: PAD_DIP + 2.0,
                                top: inp_r.bottom + 6.0,
                                right: EDITOR_W_DIP - PAD_DIP,
                                bottom: inp_r.bottom + 24.0,
                            },
                            &hb,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
            }

            // Hairline separator
            let sep_y = layout.sep_y;
            let hair = if t.dark {
                HAIRLINE_DARK
            } else {
                HAIRLINE_LIGHT
            };
            if let Ok(hb) = surface.get_or_create_brush(color_with_alpha(hair, alpha)) {
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: PAD_DIP,
                        y: sep_y,
                    },
                    D2D_POINT_2F {
                        x: layout.width - PAD_DIP,
                        y: sep_y,
                    },
                    &hb,
                    1.0,
                    None,
                );
            }

            // Live WCAG contrast pill + mono HEX badge
            let wcag_y = layout.wcag_top;
            let wcag_r = D2D_RECT_F {
                left: PAD_DIP,
                top: wcag_y,
                right: PAD_DIP + 158.0,
                bottom: layout.wcag_bottom,
            };
            let wcag_rr = D2D1_ROUNDED_RECT {
                rect: wcag_r,
                radiusX: 11.0,
                radiusY: 11.0,
            };
            let wcag_bg = if t.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.07 * alpha,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.047,
                    g: 0.055,
                    b: 0.071,
                    a: 0.05 * alpha,
                }
            };
            if let Ok(wb) = surface.get_or_create_brush(wcag_bg) {
                ctx.FillRoundedRectangle(&wcag_rr, &wb);
            }
            if let Ok(bd) = surface.get_or_create_brush(color_with_alpha(hair, alpha * 1.8)) {
                ctx.DrawRoundedRectangle(&wcag_rr, &bd, 0.9, None);
            }
            let wcag_txt = if ratio >= 4.5 {
                format!("✓ {wcag_txt}")
            } else {
                wcag_txt
            };
            if let Ok(font) = surface.create_font_ex(
                glass_core::T_CAPTION,
                FontWeight::Medium,
                TextAlign::Center,
                rtl,
            ) {
                let ink = color_with_alpha(t.text, alpha * 0.92);
                crate::draw_symbol_text(surface, &wcag_txt, &font, wcag_r, 11.0, ink, true, rtl);
            }
            let hex_lbl = if self.copied_flash_until.is_some() {
                self.lang.t("color_ed.copied")
            } else {
                &hex
            };
            if let (Ok(mf), Ok(mb)) = (
                surface.create_mono_font(
                    glass_core::T_CAPTION,
                    FontWeight::Medium,
                    TextAlign::Trailing,
                    false,
                ),
                surface.get_or_create_brush(color_with_alpha(t.text_secondary, alpha)),
            ) {
                let hw: Vec<u16> = hex_lbl.encode_utf16().collect();
                ctx.DrawText(
                    &hw,
                    &mf,
                    &D2D_RECT_F {
                        left: wcag_r.right + 8.0,
                        top: wcag_y,
                        right: layout.width - PAD_DIP,
                        bottom: layout.wcag_bottom,
                    },
                    &mb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }

            // Recent custom swatches row (up to 5), positioned strictly above the footer buttons.
            let rec_y = layout.recent_top;
            if let (Ok(rf), Ok(rb)) = (
                surface.create_font_ex(
                    glass_core::T_CAPTION,
                    FontWeight::Medium,
                    TextAlign::Leading,
                    rtl,
                ),
                surface.get_or_create_brush(color_with_alpha(t.text_secondary, alpha)),
            ) {
                let rw: Vec<u16> = self.lang.t("color_ed.recent").encode_utf16().collect();
                ctx.DrawText(
                    &rw,
                    &rf,
                    &D2D_RECT_F {
                        left: PAD_DIP,
                        top: rec_y,
                        right: PAD_DIP + 110.0,
                        bottom: layout.recent_bottom,
                    },
                    &rb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            let dot_d = 18.0_f32;
            let gap = 7.0_f32;
            let n_rec = self.recent.len().min(MAX_RECENT_COLORS);
            let total_dots_w = if n_rec == 0 {
                0.0
            } else {
                n_rec as f32 * dot_d + (n_rec - 1) as f32 * gap
            };
            let start_x = EDITOR_W_DIP - PAD_DIP - total_dots_w;
            for (i, &c) in self.recent.iter().take(MAX_RECENT_COLORS).enumerate() {
                let dx = start_x + i as f32 * (dot_d + gap);
                let dr = D2D_RECT_F {
                    left: dx,
                    top: rec_y + 1.0,
                    right: dx + dot_d,
                    bottom: rec_y + 1.0 + dot_d,
                };
                let cx = dx + dot_d * 0.5;
                let cy = rec_y + 1.0 + dot_d * 0.5;
                let hov = self.hovered == Some(HitId::Recent(i));
                let rr = if hov { dot_d * 0.5 + 1.2 } else { dot_d * 0.5 };
                if let Ok(sb) = surface.get_or_create_brush(D2D1_COLOR_F {
                    r: c[0] as f32 / 255.0,
                    g: c[1] as f32 / 255.0,
                    b: c[2] as f32 / 255.0,
                    a: alpha,
                }) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: rr,
                            radiusY: rr,
                        },
                        &sb,
                    );
                }
                if let Ok(rb) = surface.get_or_create_brush(D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: if c == rgb { 0.85 * alpha } else { 0.30 * alpha },
                }) {
                    ctx.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: rr,
                            radiusY: rr,
                        },
                        &rb,
                        if c == rgb { 1.6 } else { 1.0 },
                        None,
                    );
                }
                self.hits.push((dr, HitId::Recent(i)));
            }

            // Footer: the two picker tools, centred.
            let btn_sz = 32.0_f32;
            let gap = 16.0_f32;
            let top = (layout.footer_top + layout.footer_bottom - btn_sz) * 0.5;
            let tools_w = if has_eye { btn_sz * 2.0 + gap } else { btn_sz };
            let square = |left: f32| D2D_RECT_F {
                left,
                top,
                right: left + btn_sz,
                bottom: top + btn_sz,
            };
            let eye_r = square((layout.width - tools_w) * 0.5);
            let copy_r = square((layout.width + tools_w) * 0.5 - btn_sz);
            if has_eye {
                Self::draw_circle_icon_btn(
                    surface,
                    eye_r,
                    self.hovered == Some(HitId::Eyedropper),
                    self.pressed == Some(HitId::Eyedropper),
                    false,
                    &t,
                    0,
                );
                self.hits.push((eye_r, HitId::Eyedropper));
            }
            Self::draw_circle_icon_btn(
                surface,
                copy_r,
                self.hovered == Some(HitId::CopyHex),
                self.pressed == Some(HitId::CopyHex),
                false,
                &t,
                1,
            );
            self.hits.push((copy_r, HitId::CopyHex));

            if use_xform {
                ctx.SetTransform(&prev_xform);
            }
        }

        if let Err(e) = frame.finish_immediate(surface) {
            if is_device_loss_hr(e.code().0) {
                let hwnd = self.hwnd;
                if let Some(ref mut surf) = self.surface {
                    let _ = surf.recover_if_device_lost(hwnd);
                }
            }
        }
    }
}

/// Brings the dialog in, or takes it away, blur and content together.
fn fade(hwnd: HWND, opening: bool) {
    crate::popover::fade_dialog(hwnd, opening, |frame| {
        CE_STATE.with(|c| {
            // Let go before the next message is pumped.
            if let Some(s) = c.try_borrow_mut().ok().as_mut().and_then(|g| g.as_mut()) {
                frame(crate::popover::DialogLayers {
                    surface: s.surface.as_mut(),
                    blur: s.win11_blur.as_mut(),
                    win10: s.win10_backdrop.as_ref(),
                    animate: s.tokens.motion.enabled,
                });
            }
        });
    });
}

/// Fits the dialog again for the monitor it is on now.
///
/// # Safety
/// `hwnd` is this dialog's window and its state must not be borrowed.
unsafe fn refit(hwnd: HWND) {
    let size = CE_STATE.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|s| (EDITOR_W_DIP, EDITOR_H_DIP, s.dpi)))
    });
    if let Some((w, h, dpi)) = size {
        crate::refit_dialog(hwnd, w, h, dpi);
    }
}

unsafe extern "system" fn ce_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        match msg {
            WM_CLOSE | WM_DESTROY => {
                CE_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.closed = true;
                        }
                    }
                });
                LRESULT(0)
            }
            WM_DISPLAYCHANGE | WM_EXITSIZEMOVE => {
                refit(hwnd);
                LRESULT(0)
            }
            WM_DPICHANGED => {
                if let Some((new_dpi, r)) = dpi_from_wm_dpichanged(wparam, lparam) {
                    CE_STATE.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                let (new_dpi, r) =
                                    crate::fit_dpi_change(new_dpi, r, EDITOR_W_DIP, EDITOR_H_DIP);
                                st.dpi = new_dpi;
                                let w_px = (r.right - r.left).max(1);
                                let h_px = (r.bottom - r.top).max(1);
                                let rad_px = crate::dialog_radius(&st.tokens) * new_dpi / 96.0;
                                if let Some(ref bd) = st.win10_backdrop {
                                    bd.sync_pair_rounded(
                                        hwnd,
                                        HWND_TOPMOST,
                                        r.left,
                                        r.top,
                                        w_px,
                                        h_px,
                                        rad_px.round() as i32,
                                        SWP_NOACTIVATE | SWP_NOZORDER,
                                        st.tokens.effects.blur_enabled,
                                    );
                                } else {
                                    let _ = SetWindowPos(
                                        hwnd,
                                        None,
                                        r.left,
                                        r.top,
                                        w_px,
                                        h_px,
                                        SWP_NOACTIVATE | SWP_NOZORDER,
                                    );
                                }
                                if let Some(ref mut surf) = st.surface {
                                    let _ = surf.resize(w_px as u32, h_px as u32, new_dpi);
                                }
                                if let Some(ref mut blur) = st.win11_blur {
                                    blur.set_dark(st.tokens.dark);
                                    blur.update_pill(0.0, 0.0, w_px as f32, h_px as f32, rad_px);
                                }
                                st.render();
                            }
                        }
                    });
                }
                LRESULT(0)
            }
            WM_MOUSEMOVE => {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                CE_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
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
                            let x = x_px as f32 * 96.0 / st.dpi;
                            let y = y_px as f32 * 96.0 / st.dpi;
                            if let Some(dk) = st.dragging {
                                st.apply_drag(dk, x, y);
                                st.render();
                            } else {
                                let next = st
                                    .hits
                                    .iter()
                                    .rev()
                                    .find(|(r, _)| pt_in(*r, x, y))
                                    .map(|(_, id)| *id);
                                if next != st.hovered {
                                    st.hovered = next;
                                    st.render();
                                }
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                CE_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.tracking_mouse = false;
                            if st.hovered.take().is_some() {
                                st.render();
                            }
                        }
                    }
                });
                LRESULT(0)
            }
            WM_CAPTURECHANGED => {
                CE_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.dragging = None;
                            st.pressed = None;
                        }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut capture = false;
                CE_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            let x = x_px as f32 * 96.0 / st.dpi;
                            let y = y_px as f32 * 96.0 / st.dpi;
                            st.hex_focused = false;
                            if pt_in(st.sv_rect, x, y) {
                                st.dragging = Some(DragKind::SvCanvas);
                                st.apply_drag(DragKind::SvCanvas, x, y);
                                capture = true;
                            } else if pt_in(
                                D2D_RECT_F {
                                    top: st.hue_rect.top - 5.0,
                                    bottom: st.hue_rect.bottom + 5.0,
                                    ..st.hue_rect
                                },
                                x,
                                y,
                            ) {
                                st.dragging = Some(DragKind::HueSlider);
                                st.apply_drag(DragKind::HueSlider, x, y);
                                capture = true;
                            } else if st.mode != ColorEditorMode::Hex {
                                let mut ch_hit = None;
                                for (i, &r) in st.ch_rects.iter().enumerate() {
                                    if pt_in(
                                        D2D_RECT_F {
                                            top: r.top - 7.0,
                                            bottom: r.bottom + 7.0,
                                            ..r
                                        },
                                        x,
                                        y,
                                    ) {
                                        ch_hit = Some(i);
                                        break;
                                    }
                                }
                                if let Some(i) = ch_hit {
                                    st.dragging = Some(DragKind::Channel(i));
                                    st.apply_drag(DragKind::Channel(i), x, y);
                                    capture = true;
                                } else {
                                    let hit = st
                                        .hits
                                        .iter()
                                        .rev()
                                        .find(|(r, _)| pt_in(*r, x, y))
                                        .map(|(_, id)| *id);
                                    st.pressed = hit;
                                    if hit == Some(HitId::HexField) {
                                        st.hex_focused = true;
                                    }
                                    if hit.is_some() {
                                        capture = true;
                                    }
                                }
                            } else {
                                let hit = st
                                    .hits
                                    .iter()
                                    .rev()
                                    .find(|(r, _)| pt_in(*r, x, y))
                                    .map(|(_, id)| *id);
                                st.pressed = hit;
                                if hit == Some(HitId::HexField) {
                                    st.hex_focused = true;
                                }
                                if hit.is_some() {
                                    capture = true;
                                }
                            }
                            st.render();
                        }
                    }
                });
                if capture {
                    let _ = SetCapture(hwnd);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                let x_px = (lparam.0 & 0xFFFF) as i16 as i32;
                let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                let mut had_capture = false;
                let mut run_copy_hex: Option<String> = None;
                CE_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if st.dragging.take().is_some() {
                                had_capture = true;
                                st.render();
                                return;
                            }
                            let pressed = st.pressed.take();
                            had_capture = pressed.is_some();
                            let x = x_px as f32 * 96.0 / st.dpi;
                            let y = y_px as f32 * 96.0 / st.dpi;
                            let hit = st
                                .hits
                                .iter()
                                .rev()
                                .find(|(r, _)| pt_in(*r, x, y))
                                .map(|(_, id)| *id);
                            if let (Some(p), Some(h)) = (pressed, hit) {
                                if p == h {
                                    match h {
                                        HitId::Eyedropper => {
                                            st.pending_eyedropper = true;
                                        }
                                        HitId::CopyHex => {
                                            let rgb = st.current_rgb();
                                            run_copy_hex = Some(rgb_to_hex(rgb[0], rgb[1], rgb[2]));
                                            st.copied_flash_until = Some(
                                                Instant::now()
                                                    + std::time::Duration::from_millis(1200),
                                            );
                                            st.animating = true;
                                        }
                                        HitId::ModeSeg(i) => {
                                            st.mode = match i {
                                                0 => ColorEditorMode::Rgb,
                                                1 => ColorEditorMode::Hsl,
                                                _ => ColorEditorMode::Hex,
                                            };
                                            if st.tokens.motion.enabled {
                                                st.seg_spring.set_target(i as f32);
                                                st.animating = true;
                                            } else {
                                                st.seg_spring.snap(i as f32);
                                            }
                                            if st.mode == ColorEditorMode::Hex {
                                                let rgb = st.current_rgb();
                                                st.hex_text = rgb_to_hex(rgb[0], rgb[1], rgb[2]);
                                                st.hex_invalid = false;
                                                st.hex_focused = true;
                                            } else {
                                                st.hex_focused = false;
                                            }
                                        }
                                        HitId::HexField => {
                                            st.hex_focused = true;
                                        }
                                        HitId::Recent(i) => {
                                            if let Some(&c) = st.recent.get(i) {
                                                st.set_rgb(c);
                                            }
                                        }
                                        HitId::Cancel => {
                                            st.request_close(false);
                                        }
                                        HitId::Apply => {
                                            st.request_close(true);
                                        }
                                    }
                                }
                            }
                            if !st.closed {
                                st.render();
                            }
                        }
                    }
                });
                if had_capture {
                    let _ = ReleaseCapture();
                }
                if let Some(hex) = run_copy_hex {
                    copy_hex_to_clipboard(&hex);
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = wparam.0 as u16;
                let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                let mut copy_hex: Option<String> = None;
                let paste_txt = if ctrl && vk == VK_V.0 {
                    read_clipboard_text()
                } else {
                    None
                };
                CE_STATE.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if vk == VK_ESCAPE.0 {
                                st.request_close(false);
                            } else if vk == VK_RETURN.0 {
                                if st.hex_focused {
                                    if let Some(rgb) = parse_hex_rgb(&st.hex_text) {
                                        st.set_rgb(rgb);
                                        st.request_close(true);
                                    } else {
                                        st.hex_invalid = true;
                                        st.render();
                                    }
                                } else {
                                    st.request_close(true);
                                }
                            } else if ctrl && vk == VK_C.0 {
                                let rgb = st.current_rgb();
                                copy_hex = Some(rgb_to_hex(rgb[0], rgb[1], rgb[2]));
                            } else if let Some(txt) = paste_txt {
                                if let Some(rgb) = parse_hex_rgb(&txt) {
                                    st.set_rgb(rgb);
                                    st.render();
                                }
                            } else if vk == VK_BACK.0 && st.hex_focused {
                                st.hex_text.pop();
                                if let Some(rgb) = parse_hex_rgb(&st.hex_text) {
                                    let (h, s, v) = rgb_to_hsv(rgb[0], rgb[1], rgb[2]);
                                    st.h = h;
                                    st.s = s;
                                    st.v = v;
                                    st.hex_invalid = false;
                                } else {
                                    st.hex_invalid = !st.hex_text.is_empty();
                                }
                                st.render();
                            }
                        }
                    }
                });
                if let Some(hex) = copy_hex {
                    copy_hex_to_clipboard(&hex);
                }
                LRESULT(0)
            }
            WM_CHAR => {
                if let Some(ch) = char::from_u32(wparam.0 as u32) {
                    CE_STATE.with(|c| {
                        if let Ok(mut g) = c.try_borrow_mut() {
                            if let Some(st) = g.as_mut() {
                                if st.hex_focused && (ch == '#' || ch.is_ascii_hexdigit()) {
                                    if ch == '#' && !st.hex_text.is_empty() {
                                        return;
                                    }
                                    if st.hex_text.len() < 7 {
                                        st.hex_text.push(ch.to_ascii_uppercase());
                                        if let Some(rgb) = parse_hex_rgb(&st.hex_text) {
                                            let (h, s, v) = rgb_to_hsv(rgb[0], rgb[1], rgb[2]);
                                            st.h = h;
                                            st.s = s;
                                            st.v = v;
                                            st.hex_invalid = false;
                                        } else {
                                            st.hex_invalid = st.hex_text.len() >= 6;
                                        }
                                        st.render();
                                    }
                                }
                            }
                        }
                    });
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }))
    .unwrap_or_else(|_| unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) })
}

/// Shows the reusable **RGB / HSL / HEX Color Editor** popover (`R_POPOVER = 24 DIP`,
/// `SurfaceRole::FloatingPopover`, `os_backdrop_tier()`, `SPRING_POPOVER`).
/// Returns `Some(ColorEditorResult)` when the user clicks `Apply Accent`.
pub fn show_color_editor_popover(opts: ColorEditorOptions<'_>) -> Option<ColorEditorResult> {
    if COLOR_EDITOR_OPEN.swap(true, Ordering::SeqCst) {
        return None;
    }
    struct OpenGuard;
    impl Drop for OpenGuard {
        fn drop(&mut self) {
            COLOR_EDITOR_OPEN.store(false, Ordering::SeqCst);
        }
    }
    let _open_guard = OpenGuard;

    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            return None;
        };
        CE_REG.with(|reg| {
            if let Ok(mut registered) = reg.try_borrow_mut() {
                if !*registered {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(ce_wnd_proc),
                        hInstance: hinst.into(),
                        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                        lpszClassName: w!("GlassShellColorEditor"),
                        ..Default::default()
                    };
                    if RegisterClassExW(&wc) != 0 {
                        *registered = true;
                    }
                }
            }
        });

        let tokens = DesignTokens::from_theme(opts.theme);
        let mon = monitor_from_cursor();
        let dpi = crate::fit_dpi(mon.dpi.max(96.0), EDITOR_W_DIP, EDITOR_H_DIP, mon.work_rect);
        let scale = dpi / 96.0;
        let want_w = (EDITOR_W_DIP * scale).round() as i32;
        let want_h = (EDITOR_H_DIP * scale).round() as i32;
        let margin_px = (12.0 * scale).round() as i32;
        let (ax, ay, align_x, align_y) = if let Some((px, py)) = opts.anchor_screen_px {
            (
                px,
                py,
                PopupAlignX::CenterOnAnchor,
                PopupAlignY::CenterInWorkArea,
            )
        } else {
            (
                0,
                0,
                PopupAlignX::CenterInWorkArea,
                PopupAlignY::CenterInWorkArea,
            )
        };
        let (x_px, y_px, w_px, h_px) = clamp_popup_rect_in_work_area(
            ax,
            ay,
            want_w,
            want_h,
            mon.work_rect,
            margin_px,
            align_x,
            align_y,
        );

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellColorEditor"),
            w!("Color Editor"),
            WS_POPUP,
            x_px,
            y_px,
            w_px,
            h_px,
            HWND::default(),
            HMENU::default(),
            hinst,
            None,
        ) else {
            return None;
        };

        crate::popover::cloak_dialog(hwnd, true);
        let Ok(surface) = GfxSurface::new(hwnd, w_px as u32, h_px as u32, dpi) else {
            let _ = DestroyWindow(hwnd);
            return None;
        };

        let rad_px = crate::dialog_radius(&tokens) * scale;
        let mut win11_blur = None;
        let mut win10_backdrop = None;
        if tokens.effects.blur_enabled {
            match os_backdrop_tier() {
                OsBackdropTier::Win11RoundedBlur => {
                    if let Ok(mut b) =
                        RoundedBlurBackdrop::new(hwnd, SurfaceRole::FloatingPopover.blur_dip())
                    {
                        b.set_dark(tokens.dark);
                        b.update_pill(0.0, 0.0, w_px as f32, h_px as f32, rad_px);
                        win11_blur = Some(b);
                    }
                }
                OsBackdropTier::Win10ClippedGlass => {
                    win10_backdrop = GlassBackdropWindow::new_with_blur(tokens.dark, true);
                }
                OsBackdropTier::BasicFallback => {}
            }
        }

        let (h, s, v) = rgb_to_hsv(
            opts.initial_rgb[0],
            opts.initial_rgb[1],
            opts.initial_rgb[2],
        );
        let mut open_spring = Spring::new(0.0, tokens.motion.open_spring);
        open_spring.snap(1.0);
        let mut recent: Vec<[u8; 3]> = opts
            .recent
            .iter()
            .copied()
            .take(MAX_RECENT_COLORS)
            .collect();
        recent.dedup();

        // Read once, while the window is still hidden.
        let tokens = DesignTokens::sampled(opts.theme, x_px, y_px, w_px, h_px);
        if let Some(ref bd) = win10_backdrop {
            bd.set_dark_mode(tokens.dark);
        }
        let mut st = ColorEditorState {
            hwnd,
            surface: Some(surface),
            win11_blur,
            win10_backdrop,
            sv_bitmap: None,
            sv_bitmap_hue: -1.0,
            dpi,
            tokens,
            theme_snapshot: opts.theme.clone(),
            lang: opts.lang,
            title: opts.title.to_string(),
            cancel_label: opts.cancel_label.to_string(),
            apply_label: opts.apply_label.to_string(),
            h,
            s,
            v,
            mode: ColorEditorMode::Rgb,
            hex_text: rgb_to_hex(
                opts.initial_rgb[0],
                opts.initial_rgb[1],
                opts.initial_rgb[2],
            ),
            hex_focused: false,
            hex_invalid: false,
            recent,
            copied_flash_until: None,
            dragging: None,
            hovered: None,
            pressed: None,
            sv_rect: D2D_RECT_F::default(),
            hue_rect: D2D_RECT_F::default(),
            ch_rects: [D2D_RECT_F::default(); 3],
            hits: Vec::new(),
            open_spring,
            seg_spring: Spring::new(0.0, tokens.motion.toggle_spring),
            closing: false,
            closed: false,
            applied: false,
            animating: tokens.motion.enabled,
            last_frame: Instant::now(),
            tracking_mouse: false,
            pending_eyedropper: false,
        };
        st.render();
        if let Some(ref bd) = st.win10_backdrop {
            bd.sync_pair_rounded(
                hwnd,
                HWND_TOPMOST,
                x_px,
                y_px,
                w_px,
                h_px,
                rad_px.round() as i32,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
                st.tokens.effects.blur_enabled,
            );
        } else {
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, x_px, y_px, w_px, h_px, SWP_SHOWWINDOW);
        }
        CE_STATE.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(st);
            }
        });
        let _modal_guard = ActiveModalGuard::register(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);
        fade(hwnd, true);

        let mut msg = MSG::default();
        'modal: loop {
            let (closed, animating, want_eye, eye_args) = CE_STATE.with(|c| {
                c.try_borrow_mut()
                    .ok()
                    .and_then(|mut g| {
                        let st = g.as_mut()?;
                        let eye = st.pending_eyedropper;
                        st.pending_eyedropper = false;
                        Some((
                            st.closed,
                            st.animating,
                            eye,
                            (st.theme_snapshot.clone(), st.lang),
                        ))
                    })
                    .unwrap_or((true, false, false, (ThemeConfig::default(), UiLang::En)))
            });
            if closed {
                break;
            }
            if want_eye {
                if let Some(eye_fn) = EYEDROPPER_HOOK.get() {
                    let _ = ShowWindow(hwnd, windows::Win32::UI::WindowsAndMessaging::SW_HIDE);
                    let picked = eye_fn(&eye_args.0, eye_args.1);
                    let _ = ShowWindow(hwnd, SW_SHOW);
                    force_foreground_window(hwnd);
                    if let Some(rgb) = picked {
                        CE_STATE.with(|c| {
                            if let Ok(mut g) = c.try_borrow_mut() {
                                if let Some(st) = g.as_mut() {
                                    st.set_rgb(rgb);
                                    st.render();
                                }
                            }
                        });
                    }
                }
                continue;
            }
            let bg_anim = crate::popover::is_bg_shell_animating();
            if animating || bg_anim {
                let mut pumped = 0u32;
                while pumped < 64
                    && PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool()
                {
                    pumped += 1;
                    if msg.message == WM_QUIT {
                        PostQuitMessage(msg.wParam.0 as i32);
                        break 'modal;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                let still_anim = if animating {
                    CE_STATE.with(|c| {
                        c.try_borrow_mut()
                            .ok()
                            .and_then(|mut g| {
                                let st = g.as_mut()?;
                                if !st.closed {
                                    st.step_frame();
                                }
                                Some(st.animating && !st.closed)
                            })
                            .unwrap_or(false)
                    })
                } else {
                    false
                };
                let bg_still = if !crate::popover::is_bg_shell_ticks_paused()
                    && crate::popover::is_bg_shell_animating()
                {
                    crate::popover::step_bg_shell_frame()
                } else {
                    false
                };
                if animating || still_anim || bg_still {
                    crate::wait_for_vblank_or_fallback();
                }
            } else {
                let ret = GetMessageW(&mut msg, HWND::default(), 0, 0);
                if ret.0 == 0 {
                    PostQuitMessage(msg.wParam.0 as i32);
                    break;
                }
                if ret.0 < 0 {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        fade(hwnd, false);
        let result = CE_STATE.with(|c| {
            c.try_borrow_mut().ok().and_then(|mut g| {
                let st = g.take()?;
                if st.applied {
                    let rgb = st.current_rgb();
                    let mut recent = st.recent;
                    push_recent_rgb(&mut recent, rgb);
                    Some(ColorEditorResult {
                        rgb,
                        hex: rgb_to_hex(rgb[0], rgb[1], rgb[2]),
                        recent,
                    })
                } else {
                    None
                }
            })
        });
        drop(_modal_guard);
        let _ = DestroyWindow(hwnd);
        crate::surface::trim_gpu_memory();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_hsl_hsv_and_hex_round_trip_cleanly() {
        let samples = [
            [0x0A, 0x84, 0xFF],
            [0xFF, 0x37, 0x5F],
            [0x30, 0xD1, 0x58],
            [0xAF, 0x52, 0xDE],
            [0xFF, 0x9F, 0x0A],
            [0x00, 0x00, 0x00],
            [0xFF, 0xFF, 0xFF],
        ];
        for rgb in samples {
            let hex = rgb_to_hex(rgb[0], rgb[1], rgb[2]);
            assert_eq!(parse_hex_rgb(&hex), Some(rgb));
            assert_eq!(parse_hex_rgb(&hex[1..].to_lowercase()), Some(rgb));

            let (hv, sv, vv) = rgb_to_hsv(rgb[0], rgb[1], rgb[2]);
            let back_hsv = hsv_to_rgb(hv, sv, vv);
            for i in 0..3 {
                assert!((back_hsv[i] as i16 - rgb[i] as i16).abs() <= 1);
            }

            let (hh, sh, lh) = rgb_to_hsl(rgb[0], rgb[1], rgb[2]);
            let back_hsl = hsl_to_rgb(hh, sh, lh);
            for i in 0..3 {
                assert!((back_hsl[i] as i16 - rgb[i] as i16).abs() <= 3);
            }
        }
        assert_eq!(parse_hex_rgb("#123"), None);
        assert_eq!(parse_hex_rgb("GGGGGG"), None);
    }

    #[test]
    fn wcag_pill_and_sv_bitmap_budget_match_spec() {
        let (r_rose, dark_rose, lbl_rose) = wcag_pill_summary([0xFF, 0x37, 0x5F]);
        assert!(dark_rose);
        assert!(r_rose >= 4.5);
        assert!(lbl_rose.contains("Dark ink"));

        let (r_graph, dark_graph, lbl_graph) = wcag_pill_summary([0x61, 0x6B, 0x7D]);
        assert!(!dark_graph);
        assert!(r_graph >= 4.5);
        assert!(lbl_graph.contains("White ink"));

        let sv = build_sv_bgra(210.0, SV_BITMAP_W, SV_BITMAP_H);
        assert_eq!(sv.len(), (SV_BITMAP_W * SV_BITMAP_H * 4) as usize);
        assert!(sv.len() < 64 * 1024);
        // Top-left is pure white, bottom-left/bottom-right is pure black.
        assert_eq!(&sv[0..4], &[255, 255, 255, 255]);
        let bl = ((SV_BITMAP_H - 1) * SV_BITMAP_W * 4) as usize;
        assert_eq!(&sv[bl..bl + 4], &[0, 0, 0, 255]);
    }

    #[test]
    fn push_recent_deduplicates_and_caps_at_five() {
        let mut recent = Vec::new();
        for c in [
            [1, 2, 3],
            [4, 5, 6],
            [7, 8, 9],
            [10, 11, 12],
            [13, 14, 15],
            [16, 17, 18],
        ] {
            push_recent_rgb(&mut recent, c);
        }
        assert_eq!(recent.len(), 5);
        assert_eq!(recent[0], [16, 17, 18]);
        push_recent_rgb(&mut recent, [7, 8, 9]);
        assert_eq!(recent[0], [7, 8, 9]);
        assert_eq!(recent.len(), 5);
    }

    #[test]
    fn color_editor_layout_has_zero_vertical_overlaps() {
        let l = compute_color_editor_layout();
        assert!((l.height - EDITOR_H_DIP).abs() < 1e-3);
        assert!(l.header_bottom + 8.0 <= l.sv_top);
        assert!(l.sv_bottom + 10.0 <= l.hue_top);
        assert!(l.hue_bottom + 10.0 <= l.seg_top);
        assert!(l.seg_bottom + 10.0 <= l.ch_top);
        assert!(l.ch_bottom < l.sep_y && l.sep_y < l.wcag_top);
        assert!(
            l.wcag_bottom + 10.0 <= l.recent_top,
            "WCAG pill must clear Recent row by >=10 DIP: {} vs {}",
            l.wcag_bottom,
            l.recent_top
        );
        assert!(
            l.recent_bottom + 10.0 <= l.footer_top,
            "Recent swatches must clear Cancel/Apply buttons by >=10 DIP: {} vs {}",
            l.recent_bottom,
            l.footer_top
        );
        assert!(
            l.footer_bottom + PAD_DIP <= l.height + 1e-3,
            "Footer must fit inside popover with bottom padding"
        );
    }
}
