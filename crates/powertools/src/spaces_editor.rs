//! Interactive Desktop Spaces Grid Visual Zone Editor.
//! Opens a translucent Liquid Glass overlay directly over the active monitor's work area so the
//! user can split, add, delete, move, and drag-resize window-snap zones in real time, then save
//! them as a new template or replace an existing preset.

use glass_core::{
    SpaceZoneRect, Spring, ThemeConfig, UiLang, MAX_ZONES_PER_TEMPLATE, MIN_ZONE_SPAN, R_COMPACT,
};
use glass_gfx::{
    color_with_alpha, draw_button, draw_glass_surface, force_foreground_window,
    monitor_from_cursor, ActiveModalGuard, ButtonVariant, ControlState, DesignTokens, FontWeight,
    GfxSurface, GlassSurfaceLevel, TextAlign, HAIRLINE_DARK, HAIRLINE_LIGHT,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ROUNDED_RECT};
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_MEASURING_MODE_NATURAL};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_BACK, VK_CONTROL, VK_DELETE, VK_ESCAPE, VK_H,
    VK_RETURN, VK_SHIFT, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, LoadCursorW, RegisterClassExW,
    SetCursor, SetWindowPos, ShowWindow, HMENU, HWND_TOPMOST, IDC_ARROW, IDC_SIZEALL, IDC_SIZENS,
    IDC_SIZEWE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_SHOW, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_SETCURSOR, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const EDGE_HIT_DIP: f32 = 10.0;
const COUPLE_EPS: f32 = 0.015;
const ZONE_INSET_DIP: f32 = 5.0;
const TOOLBAR_TOP_DIP: f32 = 16.0;
const TOOLBAR_H_DIP: f32 = 48.0;
const TOOL_BTN_DIP: f32 = 34.0;
/// Gap between the drawing tools and the save/cancel buttons.
const TOOLBAR_GROUP_GAP_DIP: f32 = 18.0;

#[derive(Debug, Clone, PartialEq)]
pub enum SpacesEditorOutcome {
    ReplaceTemplate {
        id: u64,
        name: String,
        zones: Vec<SpaceZoneRect>,
    },
    SaveAsNew {
        name: String,
        zones: Vec<SpaceZoneRect>,
    },
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragHandle {
    Move,
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolbarBtn {
    SplitVertical,
    SplitHorizontal,
    AddZone,
    DeleteZone,
    Reset5050,
    SaveNew,
    SavePrimary,
    Cancel,
}

impl ToolbarBtn {
    /// Tools are icons; their name and key appear in the bottom pill on hover.
    fn is_tool(self) -> bool {
        self.shortcut().is_some()
    }

    fn shortcut(self) -> Option<&'static str> {
        match self {
            Self::SplitVertical => Some("V"),
            Self::SplitHorizontal => Some("H"),
            Self::DeleteZone => Some("Del"),
            Self::AddZone | Self::Reset5050 => Some(""),
            Self::SaveNew | Self::SavePrimary | Self::Cancel => None,
        }
    }
}

#[derive(Debug, Clone)]
struct DragSession {
    zone_idx: usize,
    handle: DragHandle,
    orig_cursor: (f32, f32),
    orig_zones: Vec<SpaceZoneRect>,
}

struct EditorState {
    surface: GfxSurface,
    f_hint: IDWriteTextFormat,
    tokens: DesignTokens,
    lang: UiLang,
    rtl: bool,
    dpi: f32,
    origin_x: i32,
    origin_y: i32,
    sw_dip: f32,
    sh_dip: f32,
    editing_id: Option<u64>,
    editing_name: String,
    zones: Vec<SpaceZoneRect>,
    /// Zones as drawn: they spring to `zones` after a split, delete or reset.
    shown: Vec<[Spring; 4]>,
    /// Entrance of the whole overlay, `0.0..=1.0`; runs back to zero before the window closes.
    enter: Spring,
    closing: bool,
    animating: bool,
    last_frame: Instant,
    selected: usize,
    hovered_zone: Option<(usize, DragHandle)>,
    hovered_btn: Option<ToolbarBtn>,
    pressed_btn: Option<ToolbarBtn>,
    buttons: Vec<(D2D_RECT_F, ToolbarBtn)>,
    toolbar_rect: D2D_RECT_F,
    drag: Option<DragSession>,
    outcome: SpacesEditorOutcome,
    closed: bool,
    destroyed: bool,
}

thread_local! {
    static EDITOR: RefCell<Option<EditorState>> = const { RefCell::new(None) };
    static EDITOR_REG: RefCell<bool> = const { RefCell::new(false) };
}
static EDITOR_OPEN: AtomicBool = AtomicBool::new(false);

/// Snaps a normalized coordinate `[0.0..=1.0]` to the nearest `5%` grid line.
pub fn snap_norm_05(v: f32) -> f32 {
    if !v.is_finite() {
        return 0.0;
    }
    ((v * 20.0).round() / 20.0).clamp(0.0, 1.0)
}

/// Splits `zones[idx]` side-by-side vertically (`|`) and returns the newly created zone index.
pub fn split_zone_vertical(zones: &mut Vec<SpaceZoneRect>, idx: usize) -> Option<usize> {
    if zones.len() >= MAX_ZONES_PER_TEMPLATE || idx >= zones.len() {
        return None;
    }
    let z = zones[idx];
    if z.w < MIN_ZONE_SPAN * 2.0 {
        return None;
    }
    let half = z.w * 0.5;
    let left = SpaceZoneRect {
        x: z.x,
        y: z.y,
        w: half,
        h: z.h,
    };
    let right = SpaceZoneRect {
        x: z.x + half,
        y: z.y,
        w: z.w - half,
        h: z.h,
    };
    zones[idx] = left;
    zones.push(right);
    Some(zones.len() - 1)
}

/// Splits `zones[idx]` top-and-bottom horizontally (`—`) and returns the newly created zone index.
pub fn split_zone_horizontal(zones: &mut Vec<SpaceZoneRect>, idx: usize) -> Option<usize> {
    if zones.len() >= MAX_ZONES_PER_TEMPLATE || idx >= zones.len() {
        return None;
    }
    let z = zones[idx];
    if z.h < MIN_ZONE_SPAN * 2.0 {
        return None;
    }
    let half = z.h * 0.5;
    let top = SpaceZoneRect {
        x: z.x,
        y: z.y,
        w: z.w,
        h: half,
    };
    let bottom = SpaceZoneRect {
        x: z.x,
        y: z.y + half,
        w: z.w,
        h: z.h - half,
    };
    zones[idx] = top;
    zones.push(bottom);
    Some(zones.len() - 1)
}

/// Adds a new floating zone offset cleanly within `[0.0..=1.0]`.
pub fn add_floating_zone(zones: &mut Vec<SpaceZoneRect>) -> Option<usize> {
    if zones.len() >= MAX_ZONES_PER_TEMPLATE {
        return None;
    }
    let step = (zones.len() % 5) as f32 * 0.04;
    let mut z = SpaceZoneRect {
        x: (0.28 + step).min(0.60),
        y: (0.18 + step).min(0.50),
        w: 0.36,
        h: 0.44,
    };
    z.clamp_normalized();
    zones.push(z);
    Some(zones.len() - 1)
}

/// Deletes `zones[idx]` while always keeping at least one zone in the template.
pub fn delete_zone(zones: &mut Vec<SpaceZoneRect>, idx: usize) -> Option<usize> {
    if zones.len() <= 1 || idx >= zones.len() {
        return None;
    }
    zones.remove(idx);
    Some(idx.min(zones.len() - 1))
}

fn spans_overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> bool {
    a0.max(b0) + 0.01 < a1.min(b1)
}

/// Applies an interactive drag operation to `zones[idx]`.
/// When `coupled` is `true`, neighboring zones sharing the dragged edge move their touching edge
/// smoothly in tandem while respecting `MIN_ZONE_SPAN`.
#[allow(clippy::too_many_arguments)]
pub fn apply_zone_drag(
    zones: &mut [SpaceZoneRect],
    orig_zones: &[SpaceZoneRect],
    idx: usize,
    handle: DragHandle,
    cursor_norm: (f32, f32),
    orig_cursor: (f32, f32),
    snap: bool,
    coupled: bool,
) {
    if idx >= zones.len() || idx >= orig_zones.len() {
        return;
    }
    zones.copy_from_slice(&orig_zones[..zones.len()]);
    let o = orig_zones[idx];
    let dx = cursor_norm.0 - orig_cursor.0;
    let dy = cursor_norm.1 - orig_cursor.1;
    let maybe_snap = |v: f32| if snap { snap_norm_05(v) } else { v };

    match handle {
        DragHandle::Move => {
            let nx = maybe_snap(o.x + dx).clamp(0.0, (1.0 - o.w).max(0.0));
            let ny = maybe_snap(o.y + dy).clamp(0.0, (1.0 - o.h).max(0.0));
            zones[idx].x = nx;
            zones[idx].y = ny;
        }
        DragHandle::Left => {
            let mut min_l = 0.0_f32;
            let max_l = (o.x + o.w - MIN_ZONE_SPAN).max(0.0);
            if coupled {
                for (j, nj) in orig_zones.iter().enumerate() {
                    if j == idx {
                        continue;
                    }
                    if ((nj.x + nj.w) - o.x).abs() <= COUPLE_EPS
                        && spans_overlap(nj.y, nj.y + nj.h, o.y, o.y + o.h)
                    {
                        min_l = min_l.max(nj.x + MIN_ZONE_SPAN);
                    }
                }
            }
            let new_l = maybe_snap(o.x + dx).clamp(min_l.min(max_l), max_l);
            zones[idx].x = new_l;
            zones[idx].w = (o.x + o.w - new_l).max(MIN_ZONE_SPAN);
            if coupled {
                for (j, nj) in orig_zones.iter().enumerate() {
                    if j == idx || j >= zones.len() {
                        continue;
                    }
                    if ((nj.x + nj.w) - o.x).abs() <= COUPLE_EPS
                        && spans_overlap(nj.y, nj.y + nj.h, o.y, o.y + o.h)
                    {
                        zones[j].w = (new_l - nj.x).max(MIN_ZONE_SPAN);
                    }
                }
            }
        }
        DragHandle::Right => {
            let min_r = (o.x + MIN_ZONE_SPAN).min(1.0);
            let mut max_r = 1.0_f32;
            let orig_r = o.x + o.w;
            if coupled {
                for (j, nj) in orig_zones.iter().enumerate() {
                    if j == idx {
                        continue;
                    }
                    if (nj.x - orig_r).abs() <= COUPLE_EPS
                        && spans_overlap(nj.y, nj.y + nj.h, o.y, o.y + o.h)
                    {
                        max_r = max_r.min(nj.x + nj.w - MIN_ZONE_SPAN);
                    }
                }
            }
            let new_r = maybe_snap(orig_r + dx).clamp(min_r, max_r.max(min_r));
            zones[idx].w = (new_r - o.x).max(MIN_ZONE_SPAN);
            if coupled {
                for (j, nj) in orig_zones.iter().enumerate() {
                    if j == idx || j >= zones.len() {
                        continue;
                    }
                    if (nj.x - orig_r).abs() <= COUPLE_EPS
                        && spans_overlap(nj.y, nj.y + nj.h, o.y, o.y + o.h)
                    {
                        let n_end = nj.x + nj.w;
                        zones[j].x = new_r;
                        zones[j].w = (n_end - new_r).max(MIN_ZONE_SPAN);
                    }
                }
            }
        }
        DragHandle::Top => {
            let mut min_t = 0.0_f32;
            let max_t = (o.y + o.h - MIN_ZONE_SPAN).max(0.0);
            if coupled {
                for (j, nj) in orig_zones.iter().enumerate() {
                    if j == idx {
                        continue;
                    }
                    if ((nj.y + nj.h) - o.y).abs() <= COUPLE_EPS
                        && spans_overlap(nj.x, nj.x + nj.w, o.x, o.x + o.w)
                    {
                        min_t = min_t.max(nj.y + MIN_ZONE_SPAN);
                    }
                }
            }
            let new_t = maybe_snap(o.y + dy).clamp(min_t.min(max_t), max_t);
            zones[idx].y = new_t;
            zones[idx].h = (o.y + o.h - new_t).max(MIN_ZONE_SPAN);
            if coupled {
                for (j, nj) in orig_zones.iter().enumerate() {
                    if j == idx || j >= zones.len() {
                        continue;
                    }
                    if ((nj.y + nj.h) - o.y).abs() <= COUPLE_EPS
                        && spans_overlap(nj.x, nj.x + nj.w, o.x, o.x + o.w)
                    {
                        zones[j].h = (new_t - nj.y).max(MIN_ZONE_SPAN);
                    }
                }
            }
        }
        DragHandle::Bottom => {
            let min_b = (o.y + MIN_ZONE_SPAN).min(1.0);
            let mut max_b = 1.0_f32;
            let orig_b = o.y + o.h;
            if coupled {
                for (j, nj) in orig_zones.iter().enumerate() {
                    if j == idx {
                        continue;
                    }
                    if (nj.y - orig_b).abs() <= COUPLE_EPS
                        && spans_overlap(nj.x, nj.x + nj.w, o.x, o.x + o.w)
                    {
                        max_b = max_b.min(nj.y + nj.h - MIN_ZONE_SPAN);
                    }
                }
            }
            let new_b = maybe_snap(orig_b + dy).clamp(min_b, max_b.max(min_b));
            zones[idx].h = (new_b - o.y).max(MIN_ZONE_SPAN);
            if coupled {
                for (j, nj) in orig_zones.iter().enumerate() {
                    if j == idx || j >= zones.len() {
                        continue;
                    }
                    if (nj.y - orig_b).abs() <= COUPLE_EPS
                        && spans_overlap(nj.x, nj.x + nj.w, o.x, o.x + o.w)
                    {
                        let n_end = nj.y + nj.h;
                        zones[j].y = new_b;
                        zones[j].h = (n_end - new_b).max(MIN_ZONE_SPAN);
                    }
                }
            }
        }
    }
    for z in zones.iter_mut() {
        z.clamp_normalized();
    }
}

fn zone_dip_rect(z: SpaceZoneRect, sw: f32, sh: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: z.x * sw + ZONE_INSET_DIP,
        top: z.y * sh + ZONE_INSET_DIP,
        right: (z.x + z.w) * sw - ZONE_INSET_DIP,
        bottom: (z.y + z.h) * sh - ZONE_INSET_DIP,
    }
}

/// Hit-tests zone edge resize handles (10 DIP band) and interior move bodies, prioritizing the
/// currently selected zone first, then topmost drawn zones.
pub fn hit_test_zone_handle(
    zones: &[SpaceZoneRect],
    selected: usize,
    x_dip: f32,
    y_dip: f32,
    canvas_w: f32,
    canvas_h: f32,
) -> Option<(usize, DragHandle)> {
    let probe = |idx: usize| -> Option<DragHandle> {
        let r = zone_dip_rect(zones[idx], canvas_w, canvas_h);
        if x_dip < r.left - EDGE_HIT_DIP * 0.6
            || x_dip > r.right + EDGE_HIT_DIP * 0.6
            || y_dip < r.top - EDGE_HIT_DIP * 0.6
            || y_dip > r.bottom + EDGE_HIT_DIP * 0.6
        {
            return None;
        }
        let near_l = (x_dip - r.left).abs() <= EDGE_HIT_DIP;
        let near_r = (x_dip - r.right).abs() <= EDGE_HIT_DIP;
        let near_t = (y_dip - r.top).abs() <= EDGE_HIT_DIP;
        let near_b = (y_dip - r.bottom).abs() <= EDGE_HIT_DIP;
        if near_l && r.left > ZONE_INSET_DIP + 4.0 {
            return Some(DragHandle::Left);
        }
        if near_r && r.right < canvas_w - ZONE_INSET_DIP - 4.0 {
            return Some(DragHandle::Right);
        }
        if near_t && r.top > ZONE_INSET_DIP + 4.0 {
            return Some(DragHandle::Top);
        }
        if near_b && r.bottom < canvas_h - ZONE_INSET_DIP - 4.0 {
            return Some(DragHandle::Bottom);
        }
        if x_dip >= r.left && x_dip <= r.right && y_dip >= r.top && y_dip <= r.bottom {
            return Some(DragHandle::Move);
        }
        None
    };

    if selected < zones.len() {
        if let Some(h) = probe(selected) {
            return Some((selected, h));
        }
    }
    for idx in (0..zones.len()).rev() {
        if idx == selected {
            continue;
        }
        if let Some(h) = probe(idx) {
            return Some((idx, h));
        }
    }
    None
}

fn format_auto_template_name(zones: &[SpaceZoneRect]) -> String {
    if zones.len() == 2 && (zones[0].y - zones[1].y).abs() < 0.05 && zones[0].h > 0.85 {
        let a = (zones[0].w * 100.0).round() as i32;
        let b = (zones[1].w * 100.0).round() as i32;
        return format!("{a} / {b}");
    }
    let mut parts: Vec<String> = zones
        .iter()
        .take(4)
        .map(|z| format!("{}", (z.w * 100.0).round() as i32))
        .collect();
    if zones.len() > 4 {
        parts.push("…".into());
    }
    format!("Custom {}× ({})", zones.len(), parts.join("/"))
}

fn pt_in_rect(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

/// Computes the bottom floating hint pill bounds `(left, top, right, bottom)` in DIPs,
/// strictly clamping it **`>= 16 DIP` above `Dock.top`** (never colliding with Dock!).
pub fn compute_editor_hint_rect(
    sw_dip: f32,
    sh_dip: f32,
    hint_w: f32,
    hint_h: f32,
    dock_clearance_dip: f32,
) -> (f32, f32, f32, f32) {
    let bottom_pad = 16.0_f32.max(dock_clearance_dip.max(0.0) + 16.0);
    let max_bottom = (sh_dip - bottom_pad).max(TOOLBAR_TOP_DIP + TOOLBAR_H_DIP + hint_h + 8.0);
    let bottom = max_bottom.min(sh_dip - 16.0);
    let top = (bottom - hint_h).max(TOOLBAR_TOP_DIP + TOOLBAR_H_DIP + 8.0);
    let w = hint_w.clamp(96.0, (sw_dip - 32.0).max(96.0));
    let left = (sw_dip - w) * 0.5;
    (left, top, left + w, top + hint_h)
}

impl EditorState {
    fn toolbar_spec(&self) -> Vec<(ToolbarBtn, &str, ButtonVariant, bool)> {
        let can_split_v = self.zones.len() < MAX_ZONES_PER_TEMPLATE
            && self
                .zones
                .get(self.selected)
                .map(|z| z.w >= MIN_ZONE_SPAN * 2.0)
                .unwrap_or(false);
        let can_split_h = self.zones.len() < MAX_ZONES_PER_TEMPLATE
            && self
                .zones
                .get(self.selected)
                .map(|z| z.h >= MIN_ZONE_SPAN * 2.0)
                .unwrap_or(false);
        let can_add = self.zones.len() < MAX_ZONES_PER_TEMPLATE;
        let can_del = self.zones.len() > 1;

        let mut items = vec![
            (
                ToolbarBtn::SplitVertical,
                self.lang.t("spaces.editor_split_v"),
                ButtonVariant::Secondary,
                !can_split_v,
            ),
            (
                ToolbarBtn::SplitHorizontal,
                self.lang.t("spaces.editor_split_h"),
                ButtonVariant::Secondary,
                !can_split_h,
            ),
            (
                ToolbarBtn::AddZone,
                self.lang.t("spaces.editor_add"),
                ButtonVariant::Secondary,
                !can_add,
            ),
            (
                ToolbarBtn::DeleteZone,
                self.lang.t("common.delete"),
                ButtonVariant::Secondary,
                !can_del,
            ),
            (
                ToolbarBtn::Reset5050,
                "50/50",
                ButtonVariant::Secondary,
                false,
            ),
        ];
        if self.editing_id.is_some() {
            items.push((
                ToolbarBtn::SaveNew,
                self.lang.t("spaces.editor_save_new"),
                ButtonVariant::Secondary,
                false,
            ));
            items.push((
                ToolbarBtn::SavePrimary,
                self.lang.t("spaces.editor_replace"),
                ButtonVariant::Primary,
                false,
            ));
        } else {
            items.push((
                ToolbarBtn::SavePrimary,
                self.lang.t("common.save"),
                ButtonVariant::Primary,
                false,
            ));
        }
        items.push((
            ToolbarBtn::Cancel,
            self.lang.t("common.cancel"),
            ButtonVariant::Secondary,
            false,
        ));
        items
    }

    fn compute_toolbar_layout(&mut self) {
        let specs = self.toolbar_spec();
        let pad_x = 8.0;
        let gap = 6.0;
        let btn_h = 32.0;
        let max_total_w = (self.sw_dip - 40.0).max(320.0);
        let widths: Vec<f32> = specs
            .iter()
            .map(|(btn, lbl, _, _)| {
                if btn.is_tool() {
                    TOOL_BTN_DIP
                } else {
                    (self.surface.measure_text_width(lbl, &self.f_hint) + 28.0).clamp(72.0, 200.0)
                }
            })
            .collect();
        let btns: Vec<ToolbarBtn> = specs.iter().map(|(b, _, _, _)| *b).collect();
        let raw_w: f32 = widths.iter().sum::<f32>()
            + gap * (widths.len().saturating_sub(1)) as f32
            + TOOLBAR_GROUP_GAP_DIP
            + pad_x * 2.0;
        let scale = if raw_w > max_total_w {
            (max_total_w - pad_x * 2.0) / (raw_w - pad_x * 2.0).max(1.0)
        } else {
            1.0
        };
        let total_w = raw_w.min(max_total_w);
        let tb_l = ((self.sw_dip - total_w) * 0.5).max(12.0);
        let tb_t = TOOLBAR_TOP_DIP;
        self.toolbar_rect = D2D_RECT_F {
            left: tb_l,
            top: tb_t,
            right: tb_l + total_w,
            bottom: tb_t + TOOLBAR_H_DIP,
        };
        let btn_top = tb_t + (TOOLBAR_H_DIP - btn_h) * 0.5;
        self.buttons.clear();
        let mut x = if self.rtl {
            self.toolbar_rect.right - pad_x
        } else {
            self.toolbar_rect.left + pad_x
        };
        let mut prev_tool = true;
        for (btn, w_raw) in btns.into_iter().zip(widths) {
            let bw = (w_raw * scale).max(28.0);
            if prev_tool && !btn.is_tool() {
                x += if self.rtl {
                    -TOOLBAR_GROUP_GAP_DIP
                } else {
                    TOOLBAR_GROUP_GAP_DIP
                };
            }
            prev_tool = btn.is_tool();
            let r = if self.rtl {
                let rect = D2D_RECT_F {
                    left: x - bw,
                    top: btn_top,
                    right: x,
                    bottom: btn_top + btn_h,
                };
                x -= bw + gap;
                rect
            } else {
                let rect = D2D_RECT_F {
                    left: x,
                    top: btn_top,
                    right: x + bw,
                    bottom: btn_top + btn_h,
                };
                x += bw + gap;
                rect
            };
            self.buttons.push((r, btn));
        }
    }

    fn zone_target(z: SpaceZoneRect) -> [f32; 4] {
        [z.x, z.y, z.x + z.w, z.y + z.h]
    }

    /// Matches the drawn zones to `zones`. `from` is where a newly added zone grows out of.
    fn sync_shown(&mut self, animate: bool, from: Option<[f32; 4]>) {
        let animate = animate && self.tokens.motion.enabled;
        self.shown.truncate(self.zones.len());
        for (i, z) in self.zones.iter().enumerate() {
            let target = Self::zone_target(*z);
            if i >= self.shown.len() {
                let start = from.filter(|_| animate).unwrap_or(target);
                self.shown.push(start.map(|v| {
                    let mut s = Spring::new(v, glass_gfx::morph_spring(true));
                    s.snap(v);
                    s
                }));
            }
            for (s, v) in self.shown[i].iter_mut().zip(target) {
                if animate {
                    s.set_target(v);
                } else {
                    s.snap(v);
                }
            }
        }
        if animate {
            self.start_animating();
        }
    }

    fn shown_rect(&self, idx: usize) -> SpaceZoneRect {
        match self.shown.get(idx) {
            Some([l, t, r, b]) => SpaceZoneRect {
                x: l.value,
                y: t.value,
                w: (r.value - l.value).max(0.0),
                h: (b.value - t.value).max(0.0),
            },
            None => self.zones[idx],
        }
    }

    fn start_animating(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
        }
        self.animating = true;
    }

    /// Leaves with the overlay fading out; closes at once when motion is off.
    fn finish(&mut self) {
        if !self.tokens.motion.enabled {
            self.closed = true;
            return;
        }
        self.closing = true;
        self.enter.config = glass_gfx::popover_spring(false);
        self.enter.set_target(0.0);
        self.start_animating();
    }

    fn step_frame(&mut self) {
        let now = Instant::now();
        let dt = glass_gfx::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
        self.last_frame = now;
        let motion = self.tokens.motion;
        let mut moving = motion.step_spring(&mut self.enter, dt);
        for s in self.shown.iter_mut().flatten() {
            moving |= motion.step_spring(s, dt);
        }
        if self.closing && self.enter.value <= 0.02 {
            self.closed = true;
            return;
        }
        self.animating = moving;
        self.render();
    }

    fn execute_button(&mut self, btn: ToolbarBtn) {
        if self.closing {
            return;
        }
        let origin = self.zones.get(self.selected).copied();
        let victim = self.selected;
        let before = self.zones.len();
        self.apply_button(btn);
        if btn == ToolbarBtn::DeleteZone && self.zones.len() < before && victim < self.shown.len() {
            self.shown.remove(victim);
        }
        if btn.is_tool() {
            let from = match btn {
                ToolbarBtn::AddZone => self.zones.last().map(|z| {
                    let (cx, cy) = (z.x + z.w * 0.5, z.y + z.h * 0.5);
                    [
                        cx - z.w * 0.46,
                        cy - z.h * 0.46,
                        cx + z.w * 0.46,
                        cy + z.h * 0.46,
                    ]
                }),
                _ => origin.map(Self::zone_target),
            };
            self.sync_shown(true, from);
        }
    }

    fn apply_button(&mut self, btn: ToolbarBtn) {
        match btn {
            ToolbarBtn::SplitVertical => {
                if let Some(new_idx) = split_zone_vertical(&mut self.zones, self.selected) {
                    self.selected = new_idx;
                }
            }
            ToolbarBtn::SplitHorizontal => {
                if let Some(new_idx) = split_zone_horizontal(&mut self.zones, self.selected) {
                    self.selected = new_idx;
                }
            }
            ToolbarBtn::AddZone => {
                if let Some(new_idx) = add_floating_zone(&mut self.zones) {
                    self.selected = new_idx;
                }
            }
            ToolbarBtn::DeleteZone => {
                if let Some(next_sel) = delete_zone(&mut self.zones, self.selected) {
                    self.selected = next_sel;
                }
            }
            ToolbarBtn::Reset5050 => {
                self.zones = vec![
                    SpaceZoneRect {
                        x: 0.0,
                        y: 0.0,
                        w: 0.5,
                        h: 1.0,
                    },
                    SpaceZoneRect {
                        x: 0.5,
                        y: 0.0,
                        w: 0.5,
                        h: 1.0,
                    },
                ];
                self.selected = 0;
            }
            ToolbarBtn::SaveNew => {
                self.outcome = SpacesEditorOutcome::SaveAsNew {
                    name: format_auto_template_name(&self.zones),
                    zones: self.zones.clone(),
                };
                self.finish();
            }
            ToolbarBtn::SavePrimary => {
                if let Some(id) = self.editing_id {
                    self.outcome = SpacesEditorOutcome::ReplaceTemplate {
                        id,
                        name: if self.editing_name.trim().is_empty() {
                            format_auto_template_name(&self.zones)
                        } else {
                            self.editing_name.clone()
                        },
                        zones: self.zones.clone(),
                    };
                } else {
                    self.outcome = SpacesEditorOutcome::SaveAsNew {
                        name: format_auto_template_name(&self.zones),
                        zones: self.zones.clone(),
                    };
                }
                self.finish();
            }
            ToolbarBtn::Cancel => {
                self.outcome = SpacesEditorOutcome::Cancelled;
                self.finish();
            }
        }
    }

    fn render(&mut self) {
        self.compute_toolbar_layout();
        let specs = self.toolbar_spec();
        let t = &self.tokens;
        let ctx = &self.surface.d2d_ctx;
        let frame = self.surface.begin_frame_guard();
        let enter = self.enter.value.clamp(0.0, 1.0);
        // SAFETY: Valid D2D1 device context between begin_frame_guard and finish_immediate.
        unsafe {
            let _fade = (enter < 0.999).then(|| {
                self.surface.push_opacity_layer(
                    enter,
                    D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: self.sw_dip,
                        bottom: self.sh_dip,
                    },
                )
            });
            let veil_color = if t.effects.high_contrast {
                color_with_alpha(t.bg, 0.80)
            } else if t.dark {
                D2D1_COLOR_F {
                    r: 0.03,
                    g: 0.04,
                    b: 0.07,
                    a: 0.42,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.90,
                    g: 0.92,
                    b: 0.96,
                    a: 0.34,
                }
            };
            if let Ok(vb) = self.surface.get_or_create_brush(veil_color) {
                ctx.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: self.sw_dip,
                        bottom: self.sh_dip,
                    },
                    &vb,
                );
            }

            // Subtle 5% magnetic alignment grid while dragging a zone or divider
            if self.drag.is_some() {
                let grid_col = if t.effects.high_contrast {
                    color_with_alpha(t.rim, 0.35)
                } else if t.dark {
                    D2D1_COLOR_F {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 0.11,
                    }
                } else {
                    D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.10,
                    }
                };
                if let Ok(gb) = self.surface.get_or_create_brush(grid_col) {
                    for step in 1..20 {
                        let frac = step as f32 / 20.0;
                        let gx = frac * self.sw_dip;
                        let gy = frac * self.sh_dip;
                        let sw = if step % 5 == 0 { 1.25 } else { 0.75 };
                        ctx.DrawLine(
                            D2D_POINT_2F { x: gx, y: 0.0 },
                            D2D_POINT_2F {
                                x: gx,
                                y: self.sh_dip,
                            },
                            &gb,
                            sw,
                            None,
                        );
                        ctx.DrawLine(
                            D2D_POINT_2F { x: 0.0, y: gy },
                            D2D_POINT_2F {
                                x: self.sw_dip,
                                y: gy,
                            },
                            &gb,
                            sw,
                            None,
                        );
                    }
                }
            }

            // Draw zones (unselected first, selected last so handles sit on top)
            let order: Vec<usize> = (0..self.zones.len())
                .filter(|&i| i != self.selected)
                .chain(std::iter::once(self.selected).filter(|&i| i < self.zones.len()))
                .collect();

            let rad = t.radii.window;
            for idx in order {
                let z = self.zones[idx];
                let rect = zone_dip_rect(self.shown_rect(idx), self.sw_dip, self.sh_dip);
                let is_sel = idx == self.selected;
                let is_hov = self.hovered_zone.map(|(hi, _)| hi == idx).unwrap_or(false);
                let fill_col = if t.effects.high_contrast {
                    if is_sel {
                        color_with_alpha(t.accent_soft, 0.90)
                    } else {
                        color_with_alpha(t.bg, 0.86)
                    }
                } else if is_sel {
                    color_with_alpha(t.accent, 0.22)
                } else if is_hov {
                    color_with_alpha(t.surface_glass, if t.dark { 0.52 } else { 0.60 })
                } else {
                    color_with_alpha(t.surface_glass, if t.dark { 0.36 } else { 0.44 })
                };
                let border_col = if is_sel || (t.effects.high_contrast && is_hov) {
                    color_with_alpha(t.accent, 0.86)
                } else if is_hov {
                    color_with_alpha(t.rim, 0.72)
                } else if t.dark {
                    HAIRLINE_DARK
                } else {
                    HAIRLINE_LIGHT
                };
                let rr = D2D1_ROUNDED_RECT {
                    rect,
                    radiusX: rad,
                    radiusY: rad,
                };
                if let Ok(fb) = self.surface.get_or_create_brush(fill_col) {
                    ctx.FillRoundedRectangle(&rr, &fb);
                }
                if let Ok(sb) = self.surface.get_or_create_brush(border_col) {
                    ctx.DrawRoundedRectangle(&rr, &sb, if is_sel { 1.5 } else { 1.0 }, None);
                }
                if !t.effects.high_contrast {
                    glass_gfx::draw_glass_sheen(&self.surface, rect, rad, t, false, 0.6);
                }

                // Visible edge drag pills on the selected zone
                if is_sel {
                    if let Ok(pill_b) = self.surface.get_or_create_brush(t.accent) {
                        let cx = (rect.left + rect.right) * 0.5;
                        let cy = (rect.top + rect.bottom) * 0.5;
                        let len_h = 32.0_f32.min((rect.right - rect.left) * 0.35).max(12.0);
                        let len_v = 32.0_f32.min((rect.bottom - rect.top) * 0.35).max(12.0);
                        if rect.left > ZONE_INSET_DIP + 4.0 {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: rect.left - 2.5,
                                        top: cy - len_v * 0.5,
                                        right: rect.left + 2.5,
                                        bottom: cy + len_v * 0.5,
                                    },
                                    radiusX: 2.5,
                                    radiusY: 2.5,
                                },
                                &pill_b,
                            );
                        }
                        if rect.right < self.sw_dip - ZONE_INSET_DIP - 4.0 {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: rect.right - 2.5,
                                        top: cy - len_v * 0.5,
                                        right: rect.right + 2.5,
                                        bottom: cy + len_v * 0.5,
                                    },
                                    radiusX: 2.5,
                                    radiusY: 2.5,
                                },
                                &pill_b,
                            );
                        }
                        if rect.top > ZONE_INSET_DIP + 4.0 {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: cx - len_h * 0.5,
                                        top: rect.top - 2.5,
                                        right: cx + len_h * 0.5,
                                        bottom: rect.top + 2.5,
                                    },
                                    radiusX: 2.5,
                                    radiusY: 2.5,
                                },
                                &pill_b,
                            );
                        }
                        if rect.bottom < self.sh_dip - ZONE_INSET_DIP - 4.0 {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: cx - len_h * 0.5,
                                        top: rect.bottom - 2.5,
                                        right: cx + len_h * 0.5,
                                        bottom: rect.bottom + 2.5,
                                    },
                                    radiusX: 2.5,
                                    radiusY: 2.5,
                                },
                                &pill_b,
                            );
                        }
                    }
                }

                // Zone index & live percentage readout using OpenType tabular numerals (Card 4E)
                let cy = (rect.top + rect.bottom) * 0.5;
                let summary = format!(
                    "{}% × {}%",
                    (z.w * 100.0).round() as i32,
                    (z.h * 100.0).round() as i32
                );
                let fg = if is_sel { t.text } else { t.text_secondary };
                self.surface.draw_tabular_line(
                    &summary,
                    glass_core::T_TITLE * t.text_scale.clamp(0.85, 1.3),
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    false,
                    D2D_RECT_F {
                        left: rect.left + 8.0,
                        top: cy - 12.0,
                        right: rect.right - 8.0,
                        bottom: cy + 12.0,
                    },
                    fg,
                );
            }

            // Floating Liquid Glass toolbar (R_COMPACT = 18 DIP)
            draw_glass_surface(
                &self.surface,
                self.toolbar_rect,
                (R_COMPACT * t.radii.scale).clamp(10.0, R_COMPACT + 4.0),
                GlassSurfaceLevel::Floating,
                t,
                1.0,
            );
            for (&(br, btn), (_, lbl, var, disabled)) in self.buttons.iter().zip(specs.iter()) {
                draw_button(
                    &self.surface,
                    br,
                    if btn.is_tool() { "" } else { lbl },
                    *var,
                    ControlState {
                        hovered: self.hovered_btn == Some(btn),
                        pressed: self.pressed_btn == Some(btn),
                        disabled: *disabled,
                        ..ControlState::normal()
                    },
                    t,
                    1.0,
                    self.rtl,
                );
                if btn.is_tool() {
                    draw_tool_icon(
                        &self.surface,
                        btn,
                        D2D_POINT_2F {
                            x: (br.left + br.right) * 0.5,
                            y: (br.top + br.bottom) * 0.5,
                        },
                        color_with_alpha(t.text, if *disabled { 0.36 } else { 0.92 }),
                    );
                }
            }

            // Bottom floating hint pill clamped >= 16 DIP above Dock.top (ARCHITECTURE.md §4)
            // The pill explains the tool under the cursor, else how dragging works.
            let hint = match self
                .hovered_btn
                .and_then(|b| Some((b, b.shortcut()?)))
                .and_then(|(b, key)| {
                    let (_, label, _, _) = specs.iter().find(|(s, _, _, _)| *s == b)?;
                    Some((*label, key))
                }) {
                Some((label, key)) => {
                    let name = label.trim_matches(['|', '—', '+', ' ']);
                    if key.is_empty() {
                        name.to_string()
                    } else {
                        format!("{name} · {key}")
                    }
                }
                None => self
                    .lang
                    .t("spaces.editor_hint")
                    .split(" · ")
                    .take(3)
                    .collect::<Vec<_>>()
                    .join(" · "),
            };
            let hw = (self.surface.measure_text_width(&hint, &self.f_hint) + 28.0)
                .clamp(96.0, (self.sw_dip - 40.0).max(96.0));
            let hh = 30.0;
            let dock_clr = crate::glass_island::glass_island_dock_clearance();
            let (hl, ht, hri, hb_y) =
                compute_editor_hint_rect(self.sw_dip, self.sh_dip, hw, hh, dock_clr);
            let hr = D2D_RECT_F {
                left: hl,
                top: ht,
                right: hri,
                bottom: hb_y,
            };
            draw_glass_surface(
                &self.surface,
                hr,
                hh * 0.5,
                GlassSurfaceLevel::Floating,
                t,
                1.0,
            );
            let hvec: Vec<u16> = hint.encode_utf16().collect();
            if let Ok(hb) = self.surface.get_or_create_brush(t.text) {
                ctx.DrawText(
                    &hvec,
                    &self.f_hint,
                    &D2D_RECT_F {
                        left: hr.left + 10.0,
                        top: hr.top,
                        right: hr.right - 10.0,
                        bottom: hr.bottom,
                    },
                    &hb,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
        let _ = frame.finish_immediate(&self.surface);
    }

    fn px_to_dip(&self, px: POINT) -> (f32, f32) {
        (
            (px.x - self.origin_x) as f32 * 96.0 / self.dpi,
            (px.y - self.origin_y) as f32 * 96.0 / self.dpi,
        )
    }

    fn px_to_norm(&self, px: POINT) -> (f32, f32) {
        let (dx, dy) = self.px_to_dip(px);
        (
            (dx / self.sw_dip.max(1.0)).clamp(0.0, 1.0),
            (dy / self.sh_dip.max(1.0)).clamp(0.0, 1.0),
        )
    }
}

/// Zone tools drawn as small window layouts, in the project's 1.5 DIP round stroke.
fn draw_tool_icon(surface: &GfxSurface, btn: ToolbarBtn, c: D2D_POINT_2F, color: D2D1_COLOR_F) {
    let Ok(brush) = surface.get_or_create_brush(color) else {
        return;
    };
    let ctx = &surface.d2d_ctx;
    let line = |x0: f32, y0: f32, x1: f32, y1: f32| {
        // SAFETY: called inside the surface's active draw session.
        unsafe {
            ctx.DrawLine(
                D2D_POINT_2F {
                    x: c.x + x0,
                    y: c.y + y0,
                },
                D2D_POINT_2F {
                    x: c.x + x1,
                    y: c.y + y1,
                },
                &brush,
                1.5,
                None,
            );
        }
    };
    let frame = |half_w: f32, half_h: f32| {
        // SAFETY: called inside the surface's active draw session.
        unsafe {
            ctx.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: c.x - half_w,
                        top: c.y - half_h,
                        right: c.x + half_w,
                        bottom: c.y + half_h,
                    },
                    radiusX: 2.5,
                    radiusY: 2.5,
                },
                &brush,
                1.5,
                None,
            );
        }
    };
    match btn {
        ToolbarBtn::SplitVertical => {
            frame(8.0, 6.5);
            line(0.0, -6.5, 0.0, 6.5);
        }
        ToolbarBtn::SplitHorizontal => {
            frame(8.0, 6.5);
            line(-8.0, 0.0, 8.0, 0.0);
        }
        ToolbarBtn::AddZone => {
            line(-6.0, 0.0, 6.0, 0.0);
            line(0.0, -6.0, 0.0, 6.0);
        }
        ToolbarBtn::DeleteZone => {
            line(-6.5, -4.5, 6.5, -4.5);
            line(-2.0, -6.8, 2.0, -6.8);
            line(-4.8, -4.5, -4.0, 6.5);
            line(4.8, -4.5, 4.0, 6.5);
            line(-4.0, 6.5, 4.0, 6.5);
        }
        ToolbarBtn::Reset5050 => {
            let _ = glass_gfx::draw_vec_refresh(surface, c.x, c.y, 14.0, color, 0.0);
        }
        ToolbarBtn::SaveNew | ToolbarBtn::SavePrimary | ToolbarBtn::Cancel => {}
    }
}

unsafe fn set_cursor_for_handle(handle: Option<DragHandle>) {
    let id = match handle {
        Some(DragHandle::Left | DragHandle::Right) => IDC_SIZEWE,
        Some(DragHandle::Top | DragHandle::Bottom) => IDC_SIZENS,
        Some(DragHandle::Move) => IDC_SIZEALL,
        None => IDC_ARROW,
    };
    if let Ok(cur) = LoadCursorW(None, id) {
        let _ = SetCursor(cur);
    }
}

unsafe extern "system" fn editor_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        editor_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn editor_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if glass_gfx::is_user_input(msg)
        && EDITOR.with(|cell| {
            cell.try_borrow()
                .is_ok_and(|st| st.as_ref().is_some_and(|st| st.closing || st.closed))
        })
    {
        return glass_gfx::ignore_input_while_closing(msg);
    }
    match msg {
        glass_gfx::WM_APP_GFX_DEVICE_LOST => {
            EDITOR.with(|c| {
                if let Ok(mut guard) = c.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.surface.recover_from_device_loss(hwnd, "spaces") {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let active_handle = EDITOR.with(|c| {
                c.try_borrow().ok().and_then(|g| {
                    let st = g.as_ref()?;
                    if st.hovered_btn.is_some() {
                        return None;
                    }
                    st.drag
                        .as_ref()
                        .map(|d| d.handle)
                        .or_else(|| st.hovered_zone.map(|(_, h)| h))
                })
            });
            set_cursor_for_handle(active_handle);
            LRESULT(1)
        }
        WM_LBUTTONDOWN => {
            let mut need_capture = false;
            EDITOR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let mut pt = POINT::default();
                        if st.closing {
                            return;
                        }
                        let _ = GetCursorPos(&mut pt);
                        let (xd, yd) = st.px_to_dip(pt);
                        if pt_in_rect(st.toolbar_rect, xd, yd) {
                            let hit = st
                                .buttons
                                .iter()
                                .find(|(r, _)| pt_in_rect(*r, xd, yd))
                                .map(|(_, b)| *b);
                            st.pressed_btn = hit;
                            if hit.is_some() {
                                need_capture = true;
                            }
                            st.render();
                            return;
                        }
                        if let Some((idx, handle)) = hit_test_zone_handle(
                            &st.zones,
                            st.selected,
                            xd,
                            yd,
                            st.sw_dip,
                            st.sh_dip,
                        ) {
                            st.selected = idx;
                            st.drag = Some(DragSession {
                                zone_idx: idx,
                                handle,
                                orig_cursor: st.px_to_norm(pt),
                                orig_zones: st.zones.clone(),
                            });
                            need_capture = true;
                            st.render();
                        }
                    }
                }
            });
            if need_capture {
                SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            EDITOR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        if let Some(drag) = st.drag.clone() {
                            let cur_n = st.px_to_norm(pt);
                            let shift_down = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                            let ctrl_down = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                            apply_zone_drag(
                                &mut st.zones,
                                &drag.orig_zones,
                                drag.zone_idx,
                                drag.handle,
                                cur_n,
                                drag.orig_cursor,
                                !shift_down,
                                !ctrl_down,
                            );
                            st.sync_shown(false, None);
                            st.render();
                            return;
                        }
                        let (xd, yd) = st.px_to_dip(pt);
                        let new_btn = if pt_in_rect(st.toolbar_rect, xd, yd) {
                            st.buttons
                                .iter()
                                .find(|(r, _)| pt_in_rect(*r, xd, yd))
                                .map(|(_, b)| *b)
                        } else {
                            None
                        };
                        let new_zone = if new_btn.is_none() && !pt_in_rect(st.toolbar_rect, xd, yd)
                        {
                            hit_test_zone_handle(
                                &st.zones,
                                st.selected,
                                xd,
                                yd,
                                st.sw_dip,
                                st.sh_dip,
                            )
                        } else {
                            None
                        };
                        if new_btn != st.hovered_btn || new_zone != st.hovered_zone {
                            st.hovered_btn = new_btn;
                            st.hovered_zone = new_zone;
                            set_cursor_for_handle(new_zone.map(|(_, h)| h));
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let mut had_capture = false;
            EDITOR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.drag.take().is_some() {
                            had_capture = true;
                            st.render();
                        } else if let Some(pressed) = st.pressed_btn.take() {
                            had_capture = true;
                            let mut pt = POINT::default();
                            let _ = GetCursorPos(&mut pt);
                            let (xd, yd) = st.px_to_dip(pt);
                            let hit = st
                                .buttons
                                .iter()
                                .find(|(r, _)| pt_in_rect(*r, xd, yd))
                                .map(|(_, b)| *b);
                            if hit == Some(pressed) {
                                st.execute_button(pressed);
                            }
                            if !st.closed {
                                st.render();
                            }
                        }
                    }
                }
            });
            // Release capture strictly outside RefCell borrow so synchronous WM_CAPTURECHANGED
            // cannot trigger re-entrant borrow conflicts.
            if had_capture {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            EDITOR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.drag.take().is_some() || st.pressed_btn.take().is_some() {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            EDITOR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if vk == VK_ESCAPE.0 {
                            st.execute_button(ToolbarBtn::Cancel);
                        } else if vk == VK_RETURN.0 {
                            st.execute_button(ToolbarBtn::SavePrimary);
                        } else if vk == VK_V.0 {
                            st.execute_button(ToolbarBtn::SplitVertical);
                            st.render();
                        } else if vk == VK_H.0 {
                            st.execute_button(ToolbarBtn::SplitHorizontal);
                            st.render();
                        } else if vk == VK_DELETE.0 || vk == VK_BACK.0 {
                            st.execute_button(ToolbarBtn::DeleteZone);
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CLOSE => {
            EDITOR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.outcome = SpacesEditorOutcome::Cancelled;
                        st.closed = true;
                    }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            EDITOR.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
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

/// Opens the interactive Desktop Spaces Grid Visual Zone Editor on the cursor's monitor.
pub fn show_spaces_grid_editor(
    theme: &ThemeConfig,
    lang: UiLang,
    editing_template: Option<(u64, String, Vec<SpaceZoneRect>)>,
) -> SpacesEditorOutcome {
    if EDITOR_OPEN.swap(true, Ordering::AcqRel) {
        return SpacesEditorOutcome::Cancelled;
    }
    struct OpenGuard;
    impl Drop for OpenGuard {
        fn drop(&mut self) {
            EDITOR_OPEN.store(false, Ordering::Release);
        }
    }
    let _open_guard = OpenGuard;

    // SAFETY: Standard Win32 modal window creation and message loop on the UI thread;
    // window class registered once, GfxSurface dropped and GPU memory trimmed before returning.
    unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default();
        EDITOR_REG.with(|reg| {
            if !*reg.borrow() {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(editor_wnd_proc),
                    hInstance: hinstance.into(),
                    lpszClassName: w!("GlassShellSpacesEditor"),
                    ..Default::default()
                };
                let _ = RegisterClassExW(&wc);
                *reg.borrow_mut() = true;
            }
        });

        let mon = monitor_from_cursor();
        let wa = mon.work_rect;
        let ox = wa.left;
        let oy = wa.top;
        let sw = (wa.right - wa.left).max(200);
        let sh = (wa.bottom - wa.top).max(200);
        let dpi = mon.dpi.max(96.0);
        // Opaque panels, like Settings; only the veil over the desktop stays see-through.
        let tokens = DesignTokens::solid_window(theme);

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("GlassShellSpacesEditor"),
            w!(""),
            WS_POPUP,
            ox,
            oy,
            sw,
            sh,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        ) else {
            return SpacesEditorOutcome::Cancelled;
        };

        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            ox,
            oy,
            sw,
            sh,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let Ok(surface) = GfxSurface::new(hwnd, sw as u32, sh as u32, dpi) else {
            let _ = DestroyWindow(hwnd);
            glass_gfx::trim_gpu_memory();
            return SpacesEditorOutcome::Cancelled;
        };
        let ts = tokens.text_scale.clamp(0.85, 1.3);
        let Ok(f_hint) = surface.create_font_ex(
            glass_core::T_SECONDARY * ts,
            FontWeight::Medium,
            TextAlign::Center,
            lang.is_rtl(),
        ) else {
            drop(surface);
            let _ = DestroyWindow(hwnd);
            glass_gfx::trim_gpu_memory();
            return SpacesEditorOutcome::Cancelled;
        };

        let (editing_id, editing_name, mut zones) = match editing_template {
            Some((id, name, zs)) if !zs.is_empty() => (Some(id), name, zs),
            _ => (
                None,
                String::new(),
                vec![
                    SpaceZoneRect {
                        x: 0.0,
                        y: 0.0,
                        w: 0.5,
                        h: 1.0,
                    },
                    SpaceZoneRect {
                        x: 0.5,
                        y: 0.0,
                        w: 0.5,
                        h: 1.0,
                    },
                ],
            ),
        };
        zones.truncate(MAX_ZONES_PER_TEMPLATE);
        for z in &mut zones {
            z.clamp_normalized();
        }

        let mut st = EditorState {
            surface,
            f_hint,
            tokens,
            lang,
            rtl: lang.is_rtl(),
            dpi,
            origin_x: ox,
            origin_y: oy,
            sw_dip: sw as f32 * 96.0 / dpi,
            sh_dip: sh as f32 * 96.0 / dpi,
            editing_id,
            editing_name,
            zones,
            shown: Vec::new(),
            enter: Spring::new(0.0, glass_gfx::space_spring(true)),
            closing: false,
            animating: false,
            last_frame: Instant::now(),
            selected: 0,
            hovered_zone: None,
            hovered_btn: None,
            pressed_btn: None,
            buttons: Vec::new(),
            toolbar_rect: D2D_RECT_F::default(),
            drag: None,
            outcome: SpacesEditorOutcome::Cancelled,
            closed: false,
            destroyed: false,
        };
        st.sync_shown(false, None);
        if st.tokens.motion.enabled {
            st.enter.set_target(1.0);
            st.start_animating();
        } else {
            st.enter.snap(1.0);
        }
        st.render();
        EDITOR.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register(hwnd);

        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);

        glass_gfx::run_modal_frame_loop(
            || {
                EDITOR.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| (s.closed, s.animating)))
                        .unwrap_or((true, false))
                })
            },
            || {
                EDITOR.with(|c| {
                    let Ok(mut g) = c.try_borrow_mut() else {
                        return false;
                    };
                    let Some(st) = g.as_mut() else {
                        return false;
                    };
                    st.step_frame();
                    st.animating && !st.closed
                })
            },
        );

        let (outcome, already_destroyed) = EDITOR.with(|c| {
            c.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.take())
                .map(|s| (s.outcome, s.destroyed))
                .unwrap_or((SpacesEditorOutcome::Cancelled, false))
        });
        drop(_modal_guard);
        if !already_destroyed {
            let _ = DestroyWindow(hwnd);
        }
        glass_gfx::trim_gpu_memory();
        outcome
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snap_and_split_operations_keep_normalized_bounds() {
        assert!((snap_norm_05(0.48) - 0.50).abs() < 1e-5);
        assert!((snap_norm_05(0.02) - 0.00).abs() < 1e-5);
        assert!((snap_norm_05(f32::NAN) - 0.0).abs() < 1e-5);

        let mut zones = vec![SpaceZoneRect {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        }];
        let r = split_zone_vertical(&mut zones, 0).unwrap();
        assert_eq!(zones.len(), 2);
        assert!((zones[0].w - 0.5).abs() < 1e-4);
        assert!((zones[r].x - 0.5).abs() < 1e-4);

        let b = split_zone_horizontal(&mut zones, r).unwrap();
        assert_eq!(zones.len(), 3);
        assert!((zones[r].h - 0.5).abs() < 1e-4);
        assert!((zones[b].y - 0.5).abs() < 1e-4);

        // Cannot delete the final remaining zone
        assert!(delete_zone(&mut zones, 0).is_some());
        assert!(delete_zone(&mut zones, 0).is_some());
        assert_eq!(zones.len(), 1);
        assert!(delete_zone(&mut zones, 0).is_none());
    }

    #[test]
    fn coupled_divider_drag_resizes_adjacent_zone_and_clamps_min_span() {
        let orig = vec![
            SpaceZoneRect {
                x: 0.0,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            },
            SpaceZoneRect {
                x: 0.5,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            },
        ];
        let mut zones = orig.clone();
        apply_zone_drag(
            &mut zones,
            &orig,
            0,
            DragHandle::Right,
            (0.66, 0.5),
            (0.5, 0.5),
            true,
            true,
        );
        assert!((zones[0].w - 0.65).abs() < 1e-4);
        assert!((zones[1].x - 0.65).abs() < 1e-4);
        assert!((zones[1].w - 0.35).abs() < 1e-4);

        // Pushing past right edge clamps neighbor to MIN_ZONE_SPAN
        apply_zone_drag(
            &mut zones,
            &orig,
            0,
            DragHandle::Right,
            (0.99, 0.5),
            (0.5, 0.5),
            false,
            true,
        );
        assert!(zones[1].w >= MIN_ZONE_SPAN - 1e-4);
        assert!((zones[0].w + zones[1].w - 1.0).abs() < 1e-4);
    }

    #[test]
    fn move_drag_and_edge_hit_test_work_accurately() {
        let orig = vec![
            SpaceZoneRect {
                x: 0.0,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            },
            SpaceZoneRect {
                x: 0.5,
                y: 0.0,
                w: 0.5,
                h: 1.0,
            },
        ];
        assert_eq!(
            hit_test_zone_handle(&orig, 0, 500.0 - 6.0, 300.0, 1000.0, 600.0),
            Some((0, DragHandle::Right))
        );
        assert_eq!(
            hit_test_zone_handle(&orig, 0, 200.0, 300.0, 1000.0, 600.0),
            Some((0, DragHandle::Move))
        );
        let mut moved = orig.clone();
        apply_zone_drag(
            &mut moved,
            &orig,
            0,
            DragHandle::Move,
            (0.9, 0.5),
            (0.25, 0.5),
            true,
            false,
        );
        assert!((moved[0].x - 0.5).abs() < 1e-4);
    }

    #[test]
    fn editor_hint_pill_stays_at_least_16dip_above_dock() {
        // Dock hidden (0 DIP clearance): sits 16 DIP above screen bottom.
        let (_, top0, _, bot0) = compute_editor_hint_rect(1280.0, 720.0, 320.0, 30.0, 0.0);
        assert!((720.0 - bot0 - 16.0).abs() < 0.01);
        assert!((bot0 - top0 - 30.0).abs() < 0.01);

        // Dock visible (72 DIP clearance): bottom <= dock_top - 16 DIP = 720 - 72 - 16 = 632.
        let (_, top1, _, bot1) = compute_editor_hint_rect(1280.0, 720.0, 320.0, 30.0, 72.0);
        let dock_top = 720.0 - 72.0;
        assert!(dock_top - bot1 >= 16.0 - 0.01);
        assert!((bot1 - top1 - 30.0).abs() < 0.01);

        // Compact screen height still keeps hint below top toolbar.
        let (_, top2, _, bot2) = compute_editor_hint_rect(800.0, 180.0, 320.0, 30.0, 96.0);
        assert!(top2 >= TOOLBAR_TOP_DIP + TOOLBAR_H_DIP + 8.0 - 0.01);
        assert!(bot2 <= 180.0 - 16.0 + 0.01);
    }
}
