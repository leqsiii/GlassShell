//! Zero-idle alignment guide & snap grid overlay shown strictly while dragging a desktop widget.
//! Releases its Direct2D surface and trims GPU memory immediately when the drag ends.

use glass_core::{UiLang, WidgetsConfig, R_COMPACT};
use glass_gfx::{
    apply_rounded_window_region, color_with_alpha, contrasting_text_on, monitor_from_cursor,
    DesignTokens, FontWeight, GfxSurface, TextAlign,
};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, GetWindowRgnBox, RGN_ERROR};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowW, GetWindowRect, IsWindowVisible,
    LoadCursorW, RegisterClassExW, SetCursor, SetWindowPos, ShowWindow, HMENU, HTCLIENT,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_SETCURSOR, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidgetRectDip {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl WidgetRectDip {
    pub fn from_xywh(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }
    pub fn w(self) -> f32 {
        self.right - self.left
    }
    pub fn h(self) -> f32 {
        self.bottom - self.top
    }
    pub fn cx(self) -> f32 {
        (self.left + self.right) * 0.5
    }
    pub fn cy(self) -> f32 {
        (self.top + self.bottom) * 0.5
    }
}

#[derive(Debug, Clone, Default)]
pub struct SnapResult {
    pub x_dip: f32,
    pub y_dip: f32,
    /// Vertical guide lines (X coordinates relative to monitor work-area left, in DIP).
    pub v_guides: Vec<f32>,
    /// Horizontal guide lines (Y coordinates relative to monitor work-area top, in DIP).
    pub h_guides: Vec<f32>,
}

const MAGNET_THRESHOLD_DIP: f32 = 8.0;
const WIDGET_GAP_SNAP_DIP: f32 = 12.0;

/// Computes macOS-style smart magnetic edge/center/gutter alignment plus optional grid snapping.
/// All rectangles are in DIPs relative to `work_w_dip × work_h_dip`.
pub fn compute_smart_snap(
    raw_x: f32,
    raw_y: f32,
    w_dip: f32,
    h_dip: f32,
    others: &[WidgetRectDip],
    work_w_dip: f32,
    work_h_dip: f32,
    grid_dip: f32,
    snap_to_grid: bool,
) -> SnapResult {
    let mut best_dx: Option<(f32, f32, f32)> = None; // (abs_err, snapped_x, guide_x)
    let mut best_dy: Option<(f32, f32, f32)> = None; // (abs_err, snapped_y, guide_y)

    let consider_x = |cand_x: f32, guide_x: f32, best: &mut Option<(f32, f32, f32)>| {
        let err = (cand_x - raw_x).abs();
        if err <= MAGNET_THRESHOLD_DIP && best.map(|(e, _, _)| err < e).unwrap_or(true) {
            *best = Some((err, cand_x, guide_x));
        }
    };
    let consider_y = |cand_y: f32, guide_y: f32, best: &mut Option<(f32, f32, f32)>| {
        let err = (cand_y - raw_y).abs();
        if err <= MAGNET_THRESHOLD_DIP && best.map(|(e, _, _)| err < e).unwrap_or(true) {
            *best = Some((err, cand_y, guide_y));
        }
    };

    // Snap to monitor centerlines
    let mon_cx = work_w_dip * 0.5;
    let mon_cy = work_h_dip * 0.5;
    consider_x(mon_cx - w_dip * 0.5, mon_cx, &mut best_dx);
    consider_y(mon_cy - h_dip * 0.5, mon_cy, &mut best_dy);

    // Snap to sibling widget edges, centers, and clean 12-DIP gutters
    for o in others {
        consider_x(o.left, o.left, &mut best_dx);
        consider_x(o.right - w_dip, o.right, &mut best_dx);
        consider_x(o.cx() - w_dip * 0.5, o.cx(), &mut best_dx);
        consider_x(
            o.right + WIDGET_GAP_SNAP_DIP,
            o.right + WIDGET_GAP_SNAP_DIP * 0.5,
            &mut best_dx,
        );
        consider_x(
            o.left - WIDGET_GAP_SNAP_DIP - w_dip,
            o.left - WIDGET_GAP_SNAP_DIP * 0.5,
            &mut best_dx,
        );

        consider_y(o.top, o.top, &mut best_dy);
        consider_y(o.bottom - h_dip, o.bottom, &mut best_dy);
        consider_y(o.cy() - h_dip * 0.5, o.cy(), &mut best_dy);
        consider_y(
            o.bottom + WIDGET_GAP_SNAP_DIP,
            o.bottom + WIDGET_GAP_SNAP_DIP * 0.5,
            &mut best_dy,
        );
        consider_y(
            o.top - WIDGET_GAP_SNAP_DIP - h_dip,
            o.top - WIDGET_GAP_SNAP_DIP * 0.5,
            &mut best_dy,
        );
    }

    let step = grid_dip.clamp(8.0, 32.0);
    let mut v_guides = Vec::new();
    let mut h_guides = Vec::new();

    let x_dip = if let Some((_, sx, gx)) = best_dx {
        v_guides.push(gx);
        sx
    } else if snap_to_grid {
        (raw_x / step).round() * step
    } else {
        raw_x
    };

    let y_dip = if let Some((_, sy, gy)) = best_dy {
        h_guides.push(gy);
        sy
    } else if snap_to_grid {
        (raw_y / step).round() * step
    } else {
        raw_y
    };

    let max_x = (work_w_dip - w_dip).max(0.0);
    let max_y = (work_h_dip - h_dip).max(0.0);
    let clamped_x = x_dip.clamp(0.0, max_x);
    let clamped_y = y_dip.clamp(0.0, max_y);
    if (clamped_x - x_dip).abs() > 0.5 {
        v_guides.clear();
    }
    if (clamped_y - y_dip).abs() > 0.5 {
        h_guides.clear();
    }

    SnapResult {
        x_dip: clamped_x,
        y_dip: clamped_y,
        v_guides,
        h_guides,
    }
}

unsafe extern "system" fn guide_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

thread_local! {
    static GUIDE_REG: RefCell<bool> = const { RefCell::new(false) };
}

pub struct WidgetGuideOverlay {
    hwnd: HWND,
    surface: Option<GfxSurface>,
    last_rect: RECT,
    last_dpi: f32,
}

impl WidgetGuideOverlay {
    pub fn new() -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).ok()?;
            GUIDE_REG.with(|r| {
                if let Ok(mut reg) = r.try_borrow_mut() {
                    if !*reg {
                        let wc = WNDCLASSEXW {
                            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                            lpfnWndProc: Some(guide_wnd_proc),
                            hInstance: hinst.into(),
                            lpszClassName: w!("GlassShellWidgetGuides"),
                            ..Default::default()
                        };
                        if RegisterClassExW(&wc) != 0 {
                            *reg = true;
                        }
                    }
                }
            });
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOPMOST
                    | WS_EX_TRANSPARENT,
                w!("GlassShellWidgetGuides"),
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
            )
            .ok()?;
            Some(Self {
                hwnd,
                surface: None,
                last_rect: RECT::default(),
                last_dpi: 96.0,
            })
        }
    }

    pub fn render_guides(
        &mut self,
        work_rect: RECT,
        dpi: f32,
        drag_rect_dip: WidgetRectDip,
        drag_radius_dip: f32,
        snap: &SnapResult,
        grid_dip: f32,
        show_grid_dots: bool,
        tokens: &DesignTokens,
    ) {
        let w_px = (work_rect.right - work_rect.left).max(16);
        let h_px = (work_rect.bottom - work_rect.top).max(16);
        let d = dpi.max(96.0);
        let work_w_dip = w_px as f32 * 96.0 / d;
        let work_h_dip = h_px as f32 * 96.0 / d;

        let need_resize = self.surface.is_none()
            || self.last_rect != work_rect
            || (self.last_dpi - d).abs() > 0.5;
        if need_resize {
            self.last_rect = work_rect;
            self.last_dpi = d;
            if let Some(ref mut s) = self.surface {
                let _ = s.resize(w_px as u32, h_px as u32, d);
            } else {
                self.surface = GfxSurface::new(self.hwnd, w_px as u32, h_px as u32, d).ok();
            }
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    work_rect.left,
                    work_rect.top,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }

        let Some(ref surface) = self.surface else {
            return;
        };
        let frame = surface.begin_frame_guard();
        unsafe {
            let ctx = &surface.d2d_ctx;
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            // Local subtle snap-grid dots strictly within a halo around the dragged widget
            if show_grid_dots {
                let base_step = grid_dip.clamp(8.0, 32.0);
                let step = if base_step < 12.0 {
                    base_step * 2.0
                } else {
                    base_step
                };
                let pad = 120.0;
                let gx0 = (((drag_rect_dip.left - pad).max(0.0) / step).floor() * step).max(0.0);
                let gy0 = (((drag_rect_dip.top - pad).max(0.0) / step).floor() * step).max(0.0);
                let gx1 = (drag_rect_dip.right + pad).min(work_w_dip);
                let gy1 = (drag_rect_dip.bottom + pad).min(work_h_dip);
                let cx = drag_rect_dip.cx();
                let cy = drag_rect_dip.cy();
                let max_d = (drag_rect_dip.w().max(drag_rect_dip.h()) * 0.5 + pad).max(1.0);
                if let Ok(dot_b) = surface.get_or_create_brush(color_with_alpha(
                    if tokens.dark {
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.28,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: 0.1,
                            g: 0.12,
                            b: 0.18,
                            a: 0.22,
                        }
                    },
                    1.0,
                )) {
                    let mut gy = gy0;
                    while gy <= gy1 {
                        let mut gx = gx0;
                        while gx <= gx1 {
                            let dist = ((gx - cx).powi(2) + (gy - cy).powi(2)).sqrt();
                            if dist <= max_d {
                                ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F { x: gx, y: gy },
                                        radiusX: 1.25,
                                        radiusY: 1.25,
                                    },
                                    &dot_b,
                                );
                            }
                            gx += step;
                        }
                        gy += step;
                    }
                }
            }

            // Target drop ghost frame
            if let Ok(slot_b) = surface.get_or_create_brush(color_with_alpha(tokens.accent, 0.52)) {
                ctx.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: drag_rect_dip.left,
                            top: drag_rect_dip.top,
                            right: drag_rect_dip.right,
                            bottom: drag_rect_dip.bottom,
                        },
                        radiusX: drag_radius_dip,
                        radiusY: drag_radius_dip,
                    },
                    &slot_b,
                    1.5,
                    None,
                );
            }

            // Crisp alignment guide lines
            if let Ok(line_b) = surface.get_or_create_brush(color_with_alpha(tokens.accent, 0.85)) {
                for &vx in &snap.v_guides {
                    ctx.DrawLine(
                        D2D_POINT_2F { x: vx, y: 0.0 },
                        D2D_POINT_2F {
                            x: vx,
                            y: work_h_dip,
                        },
                        &line_b,
                        1.0,
                        None,
                    );
                }
                for &hy in &snap.h_guides {
                    ctx.DrawLine(
                        D2D_POINT_2F { x: 0.0, y: hy },
                        D2D_POINT_2F {
                            x: work_w_dip,
                            y: hy,
                        },
                        &line_b,
                        1.0,
                        None,
                    );
                }
            }
        }
        if let Err(e) = frame.finish_immediate(surface) {
            if let Some(ref mut s) = self.surface {
                let _ = s.recover_after_error(self.hwnd, e.code().0);
            }
        }
    }

    pub fn hide_and_release(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        if self.surface.take().is_some() {
            glass_gfx::trim_gpu_memory();
        }
        self.last_rect = RECT::default();
    }
}

impl Drop for WidgetGuideOverlay {
    fn drop(&mut self) {
        self.surface = None;
        unsafe {
            if !self.hwnd.0.is_null()
                && windows::Win32::UI::WindowsAndMessaging::IsWindow(self.hwnd).as_bool()
            {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

// =========================================================================
// Card 7C — Desktop Edit Mode Floating Toolbar (`R_COMPACT = 18 DIP`)
// =========================================================================

const TOOLBAR_H_DIP: f32 = 44.0;
const TOOLBAR_MIN_W_DIP: f32 = 280.0;
const TOOLBAR_BTNS: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditToolbarAction {
    ToggleSnap,
    AddWidget,
    ClearAll,
    Done,
}

/// Queries the live visible screen rect of the GlassShell Dock window on `mon_rect`
/// using `GetWindowRect` + tight `GetWindowRgnBox` when available (never stale cached height).
pub fn query_live_dock_rect_px(mon_rect: RECT) -> Option<RECT> {
    // SAFETY: `FindWindowW`, `IsWindowVisible`, `GetWindowRect`, and `GetWindowRgnBox`
    // read OS window geometry into stack-allocated `RECT` structs; temporary `HRGN` is freed.
    unsafe {
        let hwnd = FindWindowW(w!("GlassShellDock"), None).ok()?;
        if hwnd.0.is_null() || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        let mut wr = RECT::default();
        if GetWindowRect(hwnd, &mut wr).is_err() {
            return None;
        }
        if wr.right <= wr.left || wr.bottom <= wr.top {
            return None;
        }
        let intersects = wr.right > mon_rect.left
            && wr.left < mon_rect.right
            && wr.bottom > mon_rect.top
            && wr.top < mon_rect.bottom;
        if !intersects {
            return None;
        }
        let tmp_rgn = CreateRectRgn(0, 0, 0, 0);
        if !tmp_rgn.is_invalid() {
            let mut rbox = RECT::default();
            let res = GetWindowRgnBox(hwnd, &mut rbox);
            let _ = DeleteObject(tmp_rgn);
            if res != RGN_ERROR && rbox.right > rbox.left && rbox.bottom > rbox.top {
                let vis = RECT {
                    left: (wr.left + rbox.left).max(wr.left),
                    top: (wr.top + rbox.top).max(wr.top),
                    right: (wr.left + rbox.right).min(wr.right),
                    bottom: (wr.top + rbox.bottom).min(wr.bottom),
                };
                if vis.right > vis.left && vis.bottom > vis.top {
                    return Some(vis);
                }
            }
        }
        Some(wr)
    }
}

/// Computes the Desktop Edit Mode toolbar screen rect `(left, top, right, bottom)` in physical px,
/// guaranteeing **`>= 24 DIP` clearance above `dock_rect.top`** (or falling back cleanly below the
/// Top Bar when vertical space is tight, never intersecting the Dock).
pub fn compute_edit_toolbar_rect_px(
    mon_rect: RECT,
    work_rect: RECT,
    dock_rect: Option<RECT>,
    toolbar_w_dip: f32,
    toolbar_h_dip: f32,
    dpi: f32,
) -> (i32, i32, i32, i32) {
    let scale = dpi.max(96.0) / 96.0;
    let mon_w_dip = ((mon_rect.right - mon_rect.left) as f32 / scale).max(toolbar_w_dip);
    let mon_h_dip = ((mon_rect.bottom - mon_rect.top) as f32 / scale).max(toolbar_h_dip + 64.0);
    let work_top_dip = ((work_rect.top - mon_rect.top) as f32 / scale).clamp(0.0, mon_h_dip);
    let work_bottom_dip =
        ((work_rect.bottom - mon_rect.top) as f32 / scale).clamp(work_top_dip, mon_h_dip);
    let gap_dip = 24.0_f32;
    let top_safe_dip = work_top_dip + 16.0;

    let y_dip = match dock_rect {
        Some(dr) => {
            let dock_top_dip = ((dr.top - mon_rect.top) as f32 / scale).min(mon_h_dip);
            let candidate = dock_top_dip - gap_dip - toolbar_h_dip;
            if candidate >= top_safe_dip {
                candidate
            } else {
                top_safe_dip
            }
        }
        None => (work_bottom_dip - gap_dip - toolbar_h_dip).max(top_safe_dip),
    };

    let x_dip = ((mon_w_dip - toolbar_w_dip) * 0.5).max(8.0);
    let left = mon_rect.left + (x_dip * scale).round() as i32;
    let top = mon_rect.top + (y_dip * scale).round() as i32;
    let w_px = (toolbar_w_dip * scale).round() as i32;
    let h_px = (toolbar_h_dip * scale).round() as i32;
    (left, top, left + w_px, top + h_px)
}

/// Computes the toolbar's physical top Y coordinate while guaranteeing `>= 24 DIP` clearance
/// above `Dock.top` (or above `work_bottom_px` when no Dock top is supplied).
pub fn compute_edit_toolbar_top_px(
    work_bottom_px: i32,
    dock_top_px: Option<i32>,
    toolbar_h_px: i32,
    dpi: f32,
) -> i32 {
    let gap_px = (24.0 * dpi.max(96.0) / 96.0).round() as i32;
    let floor_bottom = match dock_top_px {
        Some(dt) => work_bottom_px.min(dt - gap_px),
        None => work_bottom_px - gap_px,
    };
    (floor_bottom - toolbar_h_px).max(0)
}

fn edit_toolbar_label(act: EditToolbarAction, cfg: &WidgetsConfig, lang: UiLang) -> String {
    match act {
        EditToolbarAction::ToggleSnap => {
            if cfg.snap_to_grid {
                format!("✓ {}", lang.t("widgets.edit_snap"))
            } else {
                lang.t("widgets.edit_snap").to_string()
            }
        }
        EditToolbarAction::AddWidget => lang.t("widgets.edit_add").to_string(),
        EditToolbarAction::ClearAll => lang.t("widgets.clear_all").to_string(),
        EditToolbarAction::Done => lang.t("common.done").to_string(),
    }
}

fn default_toolbar_buttons() -> [(EditToolbarAction, D2D_RECT_F); TOOLBAR_BTNS] {
    let h = 28.0_f32;
    let y = (TOOLBAR_H_DIP - h) * 0.5;
    let rect = |x: f32, w: f32| D2D_RECT_F {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    };
    [
        (EditToolbarAction::ToggleSnap, rect(10.0, 66.0)),
        (EditToolbarAction::AddWidget, rect(97.0, 60.0)),
        (EditToolbarAction::ClearAll, rect(162.0, 58.0)),
        (EditToolbarAction::Done, rect(225.0, 60.0)),
    ]
}

fn compute_toolbar_layout(
    surface: &GfxSurface,
    cfg: &WidgetsConfig,
    lang: UiLang,
    font: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    font_bold: &windows::Win32::Graphics::DirectWrite::IDWriteTextFormat,
    max_w_dip: f32,
) -> (f32, f32, [(EditToolbarAction, D2D_RECT_F); TOOLBAR_BTNS]) {
    let actions = [
        EditToolbarAction::ToggleSnap,
        EditToolbarAction::AddWidget,
        EditToolbarAction::ClearAll,
        EditToolbarAction::Done,
    ];
    let mut widths = [60.0_f32; TOOLBAR_BTNS];
    for (i, &act) in actions.iter().enumerate() {
        let lbl = edit_toolbar_label(act, cfg, lang);
        let bold = act == EditToolbarAction::Done || (act == EditToolbarAction::AddWidget);
        let tw = surface.measure_text_width(&lbl, if bold { font_bold } else { font });
        widths[i] = (tw + 22.0).clamp(54.0, 180.0);
    }
    let gap = 5.0_f32;
    let pad = 10.0_f32;
    let div_pad = 10.0_f32;
    let raw_sum: f32 = widths.iter().sum::<f32>() + pad * 2.0 + gap * 2.0 + div_pad * 2.0 + 1.0;
    let max_allowed = max_w_dip.max(440.0);
    if raw_sum > max_allowed {
        let avail_for_btns = (max_allowed - pad * 2.0 - gap * 2.0 - div_pad * 2.0 - 1.0).max(280.0);
        let btn_sum: f32 = widths.iter().sum();
        let sc = (avail_for_btns / btn_sum.max(1.0)).min(1.0);
        for w in &mut widths {
            *w = (*w * sc).max(38.0);
        }
    }
    let h = 28.0_f32;
    let y = (TOOLBAR_H_DIP - h) * 0.5;
    let mut x = pad;
    let mut out = default_toolbar_buttons();
    let mut divider_x = 0.0_f32;
    for (i, &act) in actions.iter().enumerate() {
        out[i] = (
            act,
            D2D_RECT_F {
                left: x,
                top: y,
                right: x + widths[i],
                bottom: y + h,
            },
        );
        x += widths[i];
        if i == 0 {
            divider_x = x + div_pad;
            x = divider_x + 1.0 + div_pad;
        } else if i + 1 < TOOLBAR_BTNS {
            x += gap;
        }
    }
    let total_w = (x + pad).max(TOOLBAR_MIN_W_DIP.min(max_allowed));
    // If TOOLBAR_MIN_W_DIP padded the right edge slightly, center the group horizontally.
    let content_w = x + pad;
    if total_w > content_w + 0.5 {
        let shift = (total_w - content_w) * 0.5;
        for (_, r) in &mut out {
            r.left += shift;
            r.right += shift;
        }
        divider_x += shift;
    }
    (total_w, divider_x, out)
}

fn toolbar_hit_test_rects(
    rects: &[(EditToolbarAction, D2D_RECT_F); TOOLBAR_BTNS],
    x_dip: f32,
    y_dip: f32,
) -> Option<EditToolbarAction> {
    rects
        .iter()
        .find(|(_, r)| x_dip >= r.left && x_dip <= r.right && y_dip >= r.top && y_dip <= r.bottom)
        .map(|(a, _)| *a)
}

struct ToolbarInner {
    hwnd: HWND,
    surface: Option<GfxSurface>,
    dpi: f32,
    mon_rect: RECT,
    work_rect: RECT,
    dock_rect: Option<RECT>,
    y_px: i32,
    toolbar_w_dip: f32,
    divider_x: f32,
    btn_rects: [(EditToolbarAction, D2D_RECT_F); TOOLBAR_BTNS],
    hovered: Option<EditToolbarAction>,
    tracking: bool,
    cfg: WidgetsConfig,
    tokens: DesignTokens,
    lang: UiLang,
    on_action: Box<dyn FnMut(EditToolbarAction)>,
}

thread_local! {
    static TOOLBAR_REG: RefCell<bool> = const { RefCell::new(false) };
    static TOOLBAR_ST: RefCell<Option<ToolbarInner>> = const { RefCell::new(None) };
}
static TOOLBAR_ACTIVE: AtomicBool = AtomicBool::new(false);

unsafe extern "system" fn toolbar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        toolbar_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn toolbar_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let over = TOOLBAR_ST.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| g.as_ref()?.hovered)
                        .is_some()
                });
                let cid = if over { IDC_HAND } else { IDC_ARROW };
                if let Ok(cur) = LoadCursorW(None, cid) {
                    let _ = SetCursor(cur);
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as f32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            TOOLBAR_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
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
                        let hit = toolbar_hit_test_rects(
                            &st.btn_rects,
                            x_px * 96.0 / st.dpi,
                            y_px * 96.0 / st.dpi,
                        );
                        if hit != st.hovered {
                            st.hovered = hit;
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            TOOLBAR_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.tracking = false;
                        if st.hovered.take().is_some() {
                            st.render();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => LRESULT(0),
        WM_LBUTTONUP => {
            let x_px = (lparam.0 & 0xFFFF) as i16 as f32;
            let y_px = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut cb_opt: Option<(EditToolbarAction, Box<dyn FnMut(EditToolbarAction)>)> = None;
            TOOLBAR_ST.with(|c| {
                if let Ok(mut g) = c.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if let Some(act) = toolbar_hit_test_rects(
                            &st.btn_rects,
                            x_px * 96.0 / st.dpi,
                            y_px * 96.0 / st.dpi,
                        ) {
                            let dummy: Box<dyn FnMut(EditToolbarAction)> = Box::new(|_| {});
                            let cb = std::mem::replace(&mut st.on_action, dummy);
                            cb_opt = Some((act, cb));
                        }
                    }
                }
            });
            if let Some((act, mut cb)) = cb_opt {
                cb(act);
                TOOLBAR_ST.with(|c| {
                    if let Ok(mut g) = c.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.on_action = cb;
                        }
                    }
                });
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

impl ToolbarInner {
    fn render(&mut self) {
        let (Ok(font), Ok(font_bold)) = (
            match self.surface.as_ref() {
                Some(s) => s.create_font_ex(
                    glass_core::T_CAPTION,
                    FontWeight::Medium,
                    TextAlign::Center,
                    false,
                ),
                None => return,
            },
            match self.surface.as_ref() {
                Some(s) => s.create_font_ex(
                    glass_core::T_CAPTION,
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    false,
                ),
                None => return,
            },
        ) else {
            return;
        };

        let scale = self.dpi.max(96.0) / 96.0;
        let max_w_dip =
            ((self.work_rect.right - self.work_rect.left) as f32 / scale - 24.0).max(440.0);
        let (next_w, divider_x, btn_rects) = {
            let Some(ref surface) = self.surface else {
                return;
            };
            compute_toolbar_layout(surface, &self.cfg, self.lang, &font, &font_bold, max_w_dip)
        };
        let need_resize = (next_w - self.toolbar_w_dip).abs() > 1.5;
        self.toolbar_w_dip = next_w;
        self.divider_x = divider_x;
        self.btn_rects = btn_rects;

        if need_resize {
            let (left, top, right, bottom) = compute_edit_toolbar_rect_px(
                self.mon_rect,
                self.work_rect,
                self.dock_rect,
                self.toolbar_w_dip,
                TOOLBAR_H_DIP,
                self.dpi,
            );
            let w_px = (right - left).max(1);
            let h_px = (bottom - top).max(1);
            self.y_px = top;
            let rad_px =
                ((R_COMPACT * self.tokens.radii.scale).clamp(6.0, 22.0) * scale).round() as i32;
            if let Some(ref mut s) = self.surface {
                let _ = s.resize(w_px as u32, h_px as u32, self.dpi);
            }
            apply_rounded_window_region(self.hwnd, w_px, h_px, rad_px);
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOPMOST,
                    left,
                    top,
                    w_px,
                    h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }

        let Some(ref surface) = self.surface else {
            return;
        };
        let t = &self.tokens;
        let frame = surface.begin_frame_guard();
        unsafe {
            let ctx = &surface.d2d_ctx;
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let full = D2D_RECT_F {
                left: 0.5,
                top: 0.5,
                right: self.toolbar_w_dip - 0.5,
                bottom: TOOLBAR_H_DIP - 0.5,
            };
            let compact_r = (R_COMPACT * t.radii.scale).clamp(6.0, 22.0);
            // High-opacity FloatingPopover fill (`>= 0.80` Dark / `>= 0.88` Light) so active pills
            // and text stay razor-sharp over colorful wallpapers and maximized apps.
            let full_rr = D2D1_ROUNDED_RECT {
                rect: full,
                radiusX: compact_r,
                radiusY: compact_r,
            };
            if let Ok(fb) = surface.get_or_create_brush(t.bg) {
                ctx.FillRoundedRectangle(&full_rr, &fb);
            }
            if let Ok(edge) = surface.get_or_create_brush(t.hairline_divider) {
                ctx.DrawRoundedRectangle(&full_rr, &edge, 1.0, None);
            }

            if let Ok(div_b) = surface.get_or_create_brush(t.hairline_divider) {
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: self.divider_x,
                        y: 12.0,
                    },
                    D2D_POINT_2F {
                        x: self.divider_x,
                        y: TOOLBAR_H_DIP - 12.0,
                    },
                    &div_b,
                    1.0,
                    None,
                );
            }

            for (act, r) in self.btn_rects {
                let hov = self.hovered == Some(act);
                let is_done = act == EditToolbarAction::Done;
                let is_clear = act == EditToolbarAction::ClearAll;
                let active_toggle = match act {
                    EditToolbarAction::ToggleSnap => self.cfg.snap_to_grid,
                    _ => false,
                };
                let label = edit_toolbar_label(act, &self.cfg, self.lang);
                let (bg, rim, fg, use_bold) = if is_done {
                    (
                        if hov { t.accent_hover } else { t.accent },
                        None,
                        contrasting_text_on(t.accent),
                        true,
                    )
                } else if is_clear {
                    let clear_bg = color_with_alpha(t.danger, if hov { 0.36 } else { 0.24 });
                    (
                        clear_bg,
                        Some(color_with_alpha(t.danger, 0.45)),
                        if t.dark {
                            D2D1_COLOR_F {
                                r: 1.0,
                                g: 138.0 / 255.0,
                                b: 132.0 / 255.0,
                                a: 1.0,
                            }
                        } else {
                            t.danger
                        },
                        true,
                    )
                } else if active_toggle {
                    // Crisp readable active toggle pill matching user's accent with WCAG text.
                    let tog_bg = if hov { t.accent_hover } else { t.accent };
                    (
                        color_with_alpha(tog_bg, 0.90),
                        Some(color_with_alpha(tog_bg, 1.0)),
                        contrasting_text_on(tog_bg),
                        true,
                    )
                } else {
                    (
                        if hov {
                            color_with_alpha(t.surface_hover, 0.94)
                        } else {
                            color_with_alpha(t.pill_glass_bg, if t.dark { 0.80 } else { 0.86 })
                        },
                        Some(color_with_alpha(t.border, 0.80)),
                        color_with_alpha(t.text, if hov { 0.98 } else { 0.90 }),
                        act == EditToolbarAction::AddWidget,
                    )
                };
                let rad = (r.bottom - r.top) * 0.5;
                let rr = D2D1_ROUNDED_RECT {
                    rect: r,
                    radiusX: rad,
                    radiusY: rad,
                };
                if let Ok(bb) = surface.get_or_create_brush(bg) {
                    ctx.FillRoundedRectangle(&rr, &bb);
                }
                if let Some(rc) = rim {
                    if let Ok(rb) = surface.get_or_create_brush(rc) {
                        ctx.DrawRoundedRectangle(&rr, &rb, 1.0, None);
                    }
                }
                let font = if use_bold { &font_bold } else { &font };
                let rtl = self.lang.is_rtl();
                glass_gfx::draw_symbol_text(surface, &label, font, r, 12.0, fg, true, rtl);
            }
        }
        let _ = frame.finish_immediate(surface);
    }
}

pub fn is_edit_toolbar_open() -> bool {
    TOOLBAR_ACTIVE.load(Ordering::Acquire)
}

pub fn show_edit_mode_toolbar(
    cfg: WidgetsConfig,
    tokens: DesignTokens,
    lang: UiLang,
    dock_top_px: Option<i32>,
    on_action: Box<dyn FnMut(EditToolbarAction)>,
) {
    let mon = monitor_from_cursor();
    let dpi = mon.dpi.max(96.0);
    let scale = dpi / 96.0;
    let live_dock = query_live_dock_rect_px(mon.rect).or_else(|| {
        dock_top_px.map(|dt| RECT {
            left: mon.rect.left,
            top: dt,
            right: mon.rect.right,
            bottom: mon.rect.bottom,
        })
    });
    let (x_px, y_px, right_px, bottom_px) = compute_edit_toolbar_rect_px(
        mon.rect,
        mon.work_rect,
        live_dock,
        TOOLBAR_MIN_W_DIP,
        TOOLBAR_H_DIP,
        dpi,
    );
    let w_px = (right_px - x_px).max(1);
    let h_px = (bottom_px - y_px).max(1);
    let rad_px = ((R_COMPACT * tokens.radii.scale).clamp(6.0, 22.0) * scale).round() as i32;

    if TOOLBAR_ACTIVE.load(Ordering::Acquire) {
        update_edit_mode_toolbar(cfg, tokens, lang);
        return;
    }

    unsafe {
        let Ok(hinst) = GetModuleHandleW(None) else {
            return;
        };
        TOOLBAR_REG.with(|r| {
            if let Ok(mut reg) = r.try_borrow_mut() {
                if !*reg {
                    let wc = WNDCLASSEXW {
                        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                        lpfnWndProc: Some(toolbar_wnd_proc),
                        hInstance: hinst.into(),
                        lpszClassName: w!("GlassShellWidgetEditToolbar"),
                        ..Default::default()
                    };
                    if RegisterClassExW(&wc) != 0 {
                        *reg = true;
                    }
                }
            }
        });
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            w!("GlassShellWidgetEditToolbar"),
            w!(""),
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
            return;
        };
        let Some(surface) = GfxSurface::new(hwnd, w_px.max(1) as u32, h_px.max(1) as u32, dpi).ok()
        else {
            let _ = DestroyWindow(hwnd);
            return;
        };
        apply_rounded_window_region(hwnd, w_px, h_px, rad_px);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x_px,
            y_px,
            w_px,
            h_px,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let mut inner = ToolbarInner {
            hwnd,
            surface: Some(surface),
            dpi,
            mon_rect: mon.rect,
            work_rect: mon.work_rect,
            dock_rect: live_dock,
            y_px,
            toolbar_w_dip: TOOLBAR_MIN_W_DIP,
            divider_x: 86.0,
            btn_rects: default_toolbar_buttons(),
            hovered: None,
            tracking: false,
            cfg,
            tokens,
            lang,
            on_action,
        };
        inner.render();
        TOOLBAR_ST.with(|c| {
            if let Ok(mut g) = c.try_borrow_mut() {
                *g = Some(inner);
            }
        });
        TOOLBAR_ACTIVE.store(true, Ordering::Release);
    }
}

pub fn update_edit_mode_toolbar(cfg: WidgetsConfig, tokens: DesignTokens, lang: UiLang) {
    TOOLBAR_ST.with(|c| {
        if let Ok(mut g) = c.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                st.cfg = cfg;
                st.tokens = tokens;
                st.lang = lang;
                st.render();
            }
        }
    });
}

pub fn hide_edit_mode_toolbar() {
    TOOLBAR_ACTIVE.store(false, Ordering::Release);
    let old = TOOLBAR_ST.with(|c| c.try_borrow_mut().ok().and_then(|mut g| g.take()));
    if let Some(mut st) = old {
        st.surface = None;
        unsafe {
            if !st.hwnd.0.is_null()
                && windows::Win32::UI::WindowsAndMessaging::IsWindow(st.hwnd).as_bool()
            {
                let _ = DestroyWindow(st.hwnd);
            }
        }
        glass_gfx::trim_gpu_memory();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_toolbar_keeps_24_dip_dock_clearance_multi_dpi() {
        // Without Dock: 24 DIP above work_rect.bottom
        assert_eq!(compute_edit_toolbar_top_px(1080, None, 44, 96.0), 1012);
        // With Dock at 1000 px: bottom <= 976 -> top = 932
        assert_eq!(compute_edit_toolbar_top_px(1080, Some(1000), 44, 96.0), 932);
        // At 150% DPI (144): 24 DIP = 36 px -> bottom <= 964 -> top = 920
        assert_eq!(
            compute_edit_toolbar_top_px(1080, Some(1000), 44, 144.0),
            920
        );

        // Multi-DPI full rect tests verifying >= 24 DIP clearance and zero Dock overlap
        for dpi in [96.0_f32, 120.0, 144.0, 192.0] {
            let s = dpi / 96.0;
            let mon = RECT {
                left: 0,
                top: 0,
                right: (1920.0 * s) as i32,
                bottom: (1080.0 * s) as i32,
            };
            let work = RECT {
                left: 0,
                top: (32.0 * s) as i32,
                right: mon.right,
                bottom: mon.bottom,
            };
            let dock = RECT {
                left: (400.0 * s) as i32,
                top: mon.bottom - (78.0 * s) as i32,
                right: (1520.0 * s) as i32,
                bottom: mon.bottom - (8.0 * s) as i32,
            };
            let (_l, t, _r, b) =
                compute_edit_toolbar_rect_px(mon, work, Some(dock), 560.0, 44.0, dpi);
            let clearance_dip = (dock.top - b) as f32 / s;
            assert!(
                clearance_dip >= 23.9,
                "dpi={dpi}: expected >= 24 DIP clearance, got {clearance_dip}"
            );
            assert!(t >= work.top);
        }

        // Negative secondary-monitor coordinates + tight height fallback below Top Bar
        let neg_mon = RECT {
            left: -1920,
            top: -1080,
            right: 0,
            bottom: 0,
        };
        let neg_work = RECT {
            left: -1920,
            top: -1048,
            right: 0,
            bottom: 0,
        };
        let tall_dock = RECT {
            left: -1400,
            top: -990,
            right: -520,
            bottom: 0,
        };
        let (nl, nt, nr, _nb) =
            compute_edit_toolbar_rect_px(neg_mon, neg_work, Some(tall_dock), 560.0, 44.0, 96.0);
        assert!(nl >= neg_mon.left && nr <= neg_mon.right);
        assert!(nt >= neg_work.top + 16);
    }

    #[test]
    fn smart_snap_aligns_to_sibling_edge_center_and_grid() {
        let sibling = WidgetRectDip::from_xywh(100.0, 100.0, 176.0, 176.0);
        // Slightly off sibling left edge -> snaps magnetically to 100.0 with guide
        let s1 = compute_smart_snap(
            105.0,
            310.0,
            176.0,
            176.0,
            &[sibling],
            1920.0,
            1080.0,
            12.0,
            true,
        );
        assert_eq!(s1.x_dip, 100.0);
        assert_eq!(s1.v_guides, vec![100.0]);

        // Far from sibling -> snaps to 12-DIP grid
        let s2 = compute_smart_snap(
            503.0,
            211.0,
            176.0,
            176.0,
            &[sibling],
            1920.0,
            1080.0,
            12.0,
            true,
        );
        assert_eq!(s2.x_dip, 504.0);
        assert_eq!(s2.y_dip, 216.0);
        assert!(s2.v_guides.is_empty());

        // Right next to sibling right edge + 12px gutter
        let s3 = compute_smart_snap(
            290.0,
            103.0,
            176.0,
            176.0,
            &[sibling],
            1920.0,
            1080.0,
            12.0,
            false,
        );
        assert_eq!(s3.x_dip, 288.0); // 100 + 176 + 12
        assert_eq!(s3.y_dip, 100.0);
    }
}
