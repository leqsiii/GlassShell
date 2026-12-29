//! Brightness and volume sliders.

use super::*;

impl ControlCenterState {
    pub(super) unsafe fn render_sliders(&self, layout: &CcLayout, paint: &CcPaint) {
        let CcPaint {
            ctx,
            t,
            a,
            rtl,
            txt_scale,
            tile_hover_c,
            text_c,
            text_sec_c,
            pressed_c,
            circle_btn_fill,
            circle_btn_border,
            lerp_c,
            scale_rect,
            ..
        } = *paint;
        // 3. SLIDERS SECTION: Symmetric Hero Spatial Sliders directly on shell (Main view only!)
        if let Some(div_y) = layout.sliders_divider_y {
            draw_hairline_h(&self.surface, 0.0, self.width, div_y, t, a);
        }
        if layout.sliders_visible {
            let b_sr = layout.bright_slider_rect;
            let b_supported = matches!(self.snap.brightness_state, BrightnessState::Supported(_));
            let b_val = if b_supported { self.bright_disp } else { 0.0 };
            draw_hero_spatial_slider(&self.surface, b_sr, b_val, b_supported, t, a, false, false);
            let b_pct_txt = if b_supported {
                format!("{}%", (self.bright_disp * 100.0).round() as i32)
            } else {
                "—".to_string()
            };
            self.surface.draw_tabular_line(
                &b_pct_txt,
                glass_core::T_SECONDARY * txt_scale,
                FontWeight::Medium,
                TextAlign::Trailing,
                rtl,
                layout.bright_pct_rect,
                text_c,
            );

            // Symmetric Display DDC/CI drill-down pill `[🖥 >]`
            let disp_hov = self.hovered_target == Some(CcHitTarget::DisplayOpen);
            let disp_press = self.pressed_target == Some(CcHitTarget::DisplayOpen) && disp_hov;
            let dr = scale_rect(layout.display_drill_rect, disp_press);
            let dr_rad = (dr.bottom - dr.top) * 0.5;
            let dr_rr = D2D1_ROUNDED_RECT {
                rect: dr,
                radiusX: dr_rad,
                radiusY: dr_rad,
            };
            if let Ok(db) = self.surface.get_or_create_brush(if disp_press {
                pressed_c
            } else {
                lerp_c(
                    circle_btn_fill,
                    tile_hover_c,
                    self.hover_fade.borrow().level(CcHitTarget::DisplayOpen),
                )
            }) {
                ctx.FillRoundedRectangle(&dr_rr, &db);
            }
            if let Ok(dbb) = self.surface.get_or_create_brush(circle_btn_border) {
                ctx.DrawRoundedRectangle(&dr_rr, &dbb, 0.85, None);
            }
            let _ = draw_vec_display(
                &self.surface,
                dr.left + 15.0,
                (dr.top + dr.bottom) * 0.5,
                13.0,
                text_c,
            );
            let _ = draw_vec_chevron_right(
                &self.surface,
                dr.right - 9.5,
                (dr.top + dr.bottom) * 0.5,
                9.0,
                text_sec_c,
            );

            // Volume Hero Spatial Slider + tabular % + symmetric `[🎚 >]` drill-down
            let v_sr = layout.vol_slider_rect;
            draw_hero_spatial_slider(
                &self.surface,
                v_sr,
                self.vol_disp,
                true,
                t,
                a,
                true,
                self.snap.muted,
            );
            let v_pct_txt = if self.snap.muted {
                "0%".to_string()
            } else {
                format!("{}%", (self.vol_disp * 100.0).round() as i32)
            };
            self.surface.draw_tabular_line(
                &v_pct_txt,
                glass_core::T_SECONDARY * txt_scale,
                FontWeight::Medium,
                TextAlign::Trailing,
                rtl,
                layout.vol_pct_rect,
                text_c,
            );

            let mix_hov = self.hovered_target == Some(CcHitTarget::VolumeMixer);
            let mix_press = self.pressed_target == Some(CcHitTarget::VolumeMixer) && mix_hov;
            let mix_r = scale_rect(layout.vol_mixer_rect, mix_press);
            let mix_rad = (mix_r.bottom - mix_r.top) * 0.5;
            let mix_rr = D2D1_ROUNDED_RECT {
                rect: mix_r,
                radiusX: mix_rad,
                radiusY: mix_rad,
            };
            if let Ok(mb) = self.surface.get_or_create_brush(if mix_press {
                pressed_c
            } else {
                lerp_c(
                    circle_btn_fill,
                    tile_hover_c,
                    self.hover_fade.borrow().level(CcHitTarget::VolumeMixer),
                )
            }) {
                ctx.FillRoundedRectangle(&mix_rr, &mb);
            }
            if let Ok(mbb) = self.surface.get_or_create_brush(circle_btn_border) {
                ctx.DrawRoundedRectangle(&mix_rr, &mbb, 0.85, None);
            }
            let _ = draw_vec_mixer_sliders(
                &self.surface,
                mix_r.left + 15.0,
                (mix_r.top + mix_r.bottom) * 0.5,
                13.0,
                text_c,
            );
            let _ = draw_vec_chevron_right(
                &self.surface,
                mix_r.right - 9.5,
                (mix_r.top + mix_r.bottom) * 0.5,
                9.0,
                text_sec_c,
            );
        }
    }
}
