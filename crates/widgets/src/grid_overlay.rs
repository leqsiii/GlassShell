//! Zero-idle alignment guide & snap grid overlay shown strictly while dragging a desktop widget.
//! Releases its Direct2D surface and trims GPU memory immediately when the drag ends.

use glass_gfx::{color_with_alpha, DesignTokens, GfxSurface};
use std::cell::RefCell;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_POINT_2F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassExW, SetWindowPos, ShowWindow,
    HMENU, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WNDCLASSEXW, WS_EX_NOACTIVATE,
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

#[cfg(test)]
mod tests {
    use super::*;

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
