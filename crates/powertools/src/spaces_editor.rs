//! Interactive Desktop Spaces Grid Visual Zone Editor.
//! Opens a translucent Liquid Glass overlay directly over the active monitor's work area so the
//! user can split, add, delete, move, and drag-resize window-snap zones in real time, then save
//! them as a new template or replace an existing preset.

use glass_core::{SpaceZoneRect, ThemeConfig, UiLang, MAX_ZONES_PER_TEMPLATE, MIN_ZONE_SPAN};
use glass_gfx::{
    color_with_alpha, draw_button, draw_glass_surface, force_foreground_window,
    monitor_from_cursor, ActiveModalGuard, ButtonVariant, ControlState, DesignTokens, FontWeight,
    GfxSurface, GlassSurfaceLevel, TextAlign,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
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
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW,
    LoadCursorW, PostQuitMessage, RegisterClassExW, SetCursor, SetWindowPos, ShowWindow,
    TranslateMessage, HMENU, HWND_TOPMOST, IDC_ARROW, IDC_SIZEALL, IDC_SIZENS, IDC_SIZEWE, MSG,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_SHOW, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_SETCURSOR, WNDCLASSEXW,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const EDGE_HIT_DIP: f32 = 10.0;
const COUPLE_EPS: f32 = 0.015;
const ZONE_INSET_DIP: f32 = 5.0;
const TOOLBAR_TOP_DIP: f32 = 16.0;
const TOOLBAR_H_DIP: f32 = 44.0;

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

#[derive(Debug, Clone)]
struct DragSession {
    zone_idx: usize,
    handle: DragHandle,
    orig_cursor: (f32, f32),
    orig_zones: Vec<SpaceZoneRect>,
}

struct EditorState {
    surface: GfxSurface,
    f_num: IDWriteTextFormat,
    f_dim: IDWriteTextFormat,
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
                ButtonVariant::Danger,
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
        let pad_x = 10.0;
        let gap = 6.0;
        let btn_h = 30.0;
        let max_total_w = (self.sw_dip - 40.0).max(320.0);
        let widths: Vec<f32> = specs
            .iter()
            .map(|(_, lbl, _, _)| {
                (self.surface.measure_text_width(lbl, &self.f_hint) + 22.0).clamp(58.0, 160.0)
            })
            .collect();
        let btns: Vec<ToolbarBtn> = specs.iter().map(|(b, _, _, _)| *b).collect();
        let raw_w: f32 = widths.iter().sum::<f32>()
            + gap * (widths.len().saturating_sub(1)) as f32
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
        for (btn, w_raw) in btns.into_iter().zip(widths) {
            let bw = (w_raw * scale).max(40.0);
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

    fn execute_button(&mut self, btn: ToolbarBtn) {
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
                self.closed = true;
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
                self.closed = true;
            }
            ToolbarBtn::Cancel => {
                self.outcome = SpacesEditorOutcome::Cancelled;
                self.closed = true;
            }
        }
    }

    fn render(&mut self) {
        self.compute_toolbar_layout();
        let specs = self.toolbar_spec();
        let t = &self.tokens;
        let ctx = &self.surface.d2d_ctx;
        let frame = self.surface.begin_frame_guard();
        // SAFETY: Valid D2D1 device context between begin_frame_guard and finish_immediate.
        unsafe {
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

            let rad = t.radii.window.max(10.0);
            for idx in order {
                let z = self.zones[idx];
                let rect = zone_dip_rect(z, self.sw_dip, self.sh_dip);
                let is_sel = idx == self.selected;
                let is_hov = self.hovered_zone.map(|(hi, _)| hi == idx).unwrap_or(false);
                let fill_col = if t.effects.high_contrast {
                    if is_sel {
                        color_with_alpha(t.accent_soft, 0.90)
                    } else {
                        color_with_alpha(t.bg, 0.86)
                    }
                } else if is_sel {
                    color_with_alpha(t.accent_soft, if t.dark { 0.56 } else { 0.62 })
                } else if is_hov {
                    color_with_alpha(t.surface_glass, if t.dark { 0.52 } else { 0.60 })
                } else {
                    color_with_alpha(t.surface_glass, if t.dark { 0.36 } else { 0.44 })
                };
                let border_col = if is_sel || (t.effects.high_contrast && is_hov) {
                    color_with_alpha(t.accent, 0.96)
                } else if is_hov {
                    color_with_alpha(t.rim, 0.82)
                } else {
                    color_with_alpha(t.border, 0.68)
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
                    ctx.DrawRoundedRectangle(&rr, &sb, if is_sel { 2.2 } else { 1.2 }, None);
                }
                // Crisp specular top highlight inside each zone card
                let spec_col = color_with_alpha(
                    t.specular_top,
                    if t.effects.high_contrast {
                        0.0
                    } else if is_sel {
                        0.55
                    } else {
                        0.30
                    },
                );
                if spec_col.a > 0.01 {
                    if let Ok(hl) = self.surface.get_or_create_brush(spec_col) {
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: rect.left + rad,
                                y: rect.top + 1.0,
                            },
                            D2D_POINT_2F {
                                x: rect.right - rad,
                                y: rect.top + 1.0,
                            },
                            &hl,
                            1.0,
                            None,
                        );
                    }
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

                // Zone index and live percentage dimensions
                let cy = (rect.top + rect.bottom) * 0.5;
                let num_s = format!("{}", idx + 1);
                let nw: Vec<u16> = num_s.encode_utf16().collect();
                let fg = if is_sel { t.text } else { t.text_secondary };
                if let Ok(nb) = self.surface.get_or_create_brush(fg) {
                    ctx.DrawText(
                        &nw,
                        &self.f_num,
                        &D2D_RECT_F {
                            left: rect.left + 8.0,
                            top: cy - 34.0,
                            right: rect.right - 8.0,
                            bottom: cy + 6.0,
                        },
                        &nb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                let dim_s = format!(
                    "{}% × {}%",
                    (z.w * 100.0).round() as i32,
                    (z.h * 100.0).round() as i32
                );
                let dw: Vec<u16> = dim_s.encode_utf16().collect();
                if let Ok(db) = self.surface.get_or_create_brush(t.text_secondary) {
                    ctx.DrawText(
                        &dw,
                        &self.f_dim,
                        &D2D_RECT_F {
                            left: rect.left + 8.0,
                            top: cy + 8.0,
                            right: rect.right - 8.0,
                            bottom: cy + 32.0,
                        },
                        &db,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }

            // Floating Liquid Glass toolbar
            draw_glass_surface(
                &self.surface,
                self.toolbar_rect,
                t.radii.pill.min(TOOLBAR_H_DIP * 0.5),
                GlassSurfaceLevel::Floating,
                t,
                1.0,
            );
            for (&(br, btn), (_, lbl, var, disabled)) in self.buttons.iter().zip(specs.iter()) {
                draw_button(
                    &self.surface,
                    br,
                    lbl,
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
            }

            // Bottom floating hint pill
            let hint = self.lang.t("spaces.editor_hint");
            let hw = (self.surface.measure_text_width(hint, &self.f_hint) + 28.0)
                .clamp(220.0, (self.sw_dip - 40.0).max(220.0));
            let hh = 30.0;
            let hr = D2D_RECT_F {
                left: (self.sw_dip - hw) * 0.5,
                top: self.sh_dip - hh - 18.0,
                right: (self.sw_dip + hw) * 0.5,
                bottom: self.sh_dip - 18.0,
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
    match msg {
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
                            st.outcome = SpacesEditorOutcome::Cancelled;
                            st.closed = true;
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
        let tokens = DesignTokens::from_theme(theme);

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
        let (Ok(f_num), Ok(f_dim), Ok(f_hint)) = (
            surface.create_font_ex(34.0 * ts, FontWeight::Bold, TextAlign::Center, false),
            surface.create_font_ex(13.0 * ts, FontWeight::SemiBold, TextAlign::Center, false),
            surface.create_font_ex(
                12.0 * ts,
                FontWeight::Medium,
                TextAlign::Center,
                lang.is_rtl(),
            ),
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
            f_num,
            f_dim,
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
        st.render();
        EDITOR.with(|c| *c.borrow_mut() = Some(st));
        let _modal_guard = ActiveModalGuard::register(hwnd);

        let _ = ShowWindow(hwnd, SW_SHOW);
        force_foreground_window(hwnd);

        let mut msg = MSG::default();
        loop {
            let closed = EDITOR.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| s.closed))
                    .unwrap_or(true)
            });
            if closed {
                break;
            }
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

        drop(_modal_guard);
        let (outcome, already_destroyed) = EDITOR.with(|c| {
            c.try_borrow_mut()
                .ok()
                .and_then(|mut g| g.take())
                .map(|s| (s.outcome, s.destroyed))
                .unwrap_or((SpacesEditorOutcome::Cancelled, false))
        });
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
}
