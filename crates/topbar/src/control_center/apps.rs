//! Row of quick-launch apps.

use super::*;

impl ControlCenterState {
    pub(super) unsafe fn render_apps(&self, layout: &CcLayout, paint: &CcPaint) {
        let CcPaint {
            ctx,
            t,
            a,
            tile_hover_c,
            pressed_c,
            inactive_tile_fill,
            circle_btn_fill,
            text_b,
            text_sec_b,
            font_title,
            font_badge,
            lerp_c,
            scale_rect,
            ..
        } = *paint;
        // 3b. Optional Quick-Launch Custom Apps row directly on shell (separated by hairline!)
        if let Some(div_y) = layout.apps_divider_y {
            draw_hairline_h(&self.surface, 0.0, self.width, div_y, t, a);
            for &(app_idx, raw_br, lbl_r) in &layout.custom_app_rects {
                let ht = CcHitTarget::CustomApp(app_idx);
                let hov = self.hovered_target == Some(ht);
                let press = self.pressed_target == Some(ht) && hov;
                let br = scale_rect(raw_br, press);
                let br_rad = 12.0;
                let br_rr = D2D1_ROUNDED_RECT {
                    rect: br,
                    radiusX: br_rad,
                    radiusY: br_rad,
                };
                if let Ok(ab) = self.surface.get_or_create_brush(if press {
                    pressed_c
                } else if hov {
                    tile_hover_c
                } else {
                    inactive_tile_fill
                }) {
                    ctx.FillRoundedRectangle(&br_rr, &ab);
                }
                if let Some(Some(bmp)) = self.custom_app_icons.get(app_idx) {
                    let ir = D2D_RECT_F {
                        left: br.left + 7.0,
                        top: br.top + 7.0,
                        right: br.right - 7.0,
                        bottom: br.bottom - 7.0,
                    };
                    ctx.DrawBitmap(
                        &bmp.bitmap,
                        Some(&ir),
                        a,
                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                        None,
                        None,
                    );
                } else if let Some(app) = self.cc_cfg.custom_apps.get(app_idx) {
                    let ch = app
                        .name
                        .chars()
                        .next()
                        .unwrap_or('A')
                        .to_uppercase()
                        .to_string();
                    let cw: Vec<u16> = ch.encode_utf16().collect();
                    ctx.DrawText(
                        &cw,
                        font_title,
                        &br,
                        text_b,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                if let Some(app) = self.cc_cfg.custom_apps.get(app_idx) {
                    let lw: Vec<u16> = app.name.encode_utf16().collect();
                    ctx.DrawText(
                        &lw,
                        font_badge,
                        &lbl_r,
                        if hov { text_b } else { text_sec_b },
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            }
            if let Some(raw_ar) = layout.add_app_rect {
                let hov = self.hovered_target == Some(CcHitTarget::AddCustomApp);
                let press = self.pressed_target == Some(CcHitTarget::AddCustomApp) && hov;
                let ar = scale_rect(raw_ar, press);
                let ar_rad = (ar.bottom - ar.top) * 0.5;
                if let Ok(ab) = self.surface.get_or_create_brush(if press {
                    pressed_c
                } else {
                    lerp_c(
                        circle_btn_fill,
                        tile_hover_c,
                        self.hover_fade.borrow().level(CcHitTarget::AddCustomApp),
                    )
                }) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: ar,
                            radiusX: ar_rad,
                            radiusY: ar_rad,
                        },
                        &ab,
                    );
                }
                let cx = (ar.left + ar.right) * 0.5;
                let cy = (ar.top + ar.bottom) * 0.5;
                let pb = if hov { text_b } else { text_sec_b };
                ctx.DrawLine(
                    D2D_POINT_2F { x: cx - 5.5, y: cy },
                    D2D_POINT_2F { x: cx + 5.5, y: cy },
                    pb,
                    1.5,
                    None,
                );
                ctx.DrawLine(
                    D2D_POINT_2F { x: cx, y: cy - 5.5 },
                    D2D_POINT_2F { x: cx, y: cy + 5.5 },
                    pb,
                    1.5,
                    None,
                );
            }
        }
    }
}
