//! Battery pill and the round buttons.

use super::*;

impl ControlCenterState {
    pub(super) unsafe fn render_footer(&self, layout: &CcLayout, paint: &CcPaint) {
        let CcPaint {
            ctx,
            t,
            a,
            rtl,
            txt_scale,
            tile_hover_c,
            text_c,
            accent_c,
            on_accent_c,
            text_sec_c,
            pressed_c,
            circle_btn_fill,
            circle_btn_border,
            font_badge,
            lerp_c,
            scale_rect,
            ..
        } = *paint;
        // 4. FOOTER (`1 DIP` hairline; battery pill left [auto-hidden on Desktop PCs!]; 3 circular 28x28 buttons right)
        draw_hairline_h(
            &self.surface,
            0.0,
            self.width,
            layout.footer_divider_y,
            t,
            a,
        );
        if let Some(raw_br) = layout.battery_pill_rect {
            let bat_hov = self.hovered_target == Some(CcHitTarget::BatteryPill);
            let bat_press = self.pressed_target == Some(CcHitTarget::BatteryPill) && bat_hov;
            let br = scale_rect(raw_br, bat_press);
            let br_rad = (br.bottom - br.top) * 0.5;
            let br_rr = D2D1_ROUNDED_RECT {
                rect: br,
                radiusX: br_rad,
                radiusY: br_rad,
            };
            if let Ok(bb) = self.surface.get_or_create_brush(if bat_press {
                pressed_c
            } else {
                lerp_c(
                    circle_btn_fill,
                    tile_hover_c,
                    self.hover_fade.borrow().level(CcHitTarget::BatteryPill),
                )
            }) {
                ctx.FillRoundedRectangle(&br_rr, &bb);
            }
            if let Ok(bbb) = self.surface.get_or_create_brush(circle_btn_border) {
                ctx.DrawRoundedRectangle(&br_rr, &bbb, 0.85, None);
            }
            let cy = (br.top + br.bottom) * 0.5;
            // Icon and text are one group, centered in the capsule.
            const ICON_W: f32 = 23.8;
            const ICON_GAP: f32 = 5.0;
            let pct_txt = format!("{}%", self.snap.battery_pct);
            let pct_size = glass_core::T_CAPTION * txt_scale;
            let pct_w = self
                .surface
                .create_font_ex(pct_size, FontWeight::SemiBold, TextAlign::Leading, rtl)
                .map(|font| self.surface.measure_text_width(&pct_txt, &font).ceil())
                .unwrap_or(26.0);
            let group_left = (br.left + br.right - ICON_W - ICON_GAP - pct_w) * 0.5;
            let _ = draw_vec_battery_status(
                &self.surface,
                group_left,
                cy,
                self.snap.battery_pct,
                self.snap.battery_charging,
                self.snap.energy_saver,
                text_c,
            );
            let text_left = group_left + ICON_W + ICON_GAP;
            self.surface.draw_tabular_line(
                &pct_txt,
                pct_size,
                FontWeight::SemiBold,
                TextAlign::Center,
                rtl,
                D2D_RECT_F {
                    left: text_left - 2.0,
                    top: br.top,
                    right: text_left + pct_w + 2.0,
                    bottom: br.bottom,
                },
                text_c,
            );
        }

        // `✎` circular button (Main / subpages) OR ONE Primary Accent `Done` pill (Customize)
        let ed_hov = self.hovered_target == Some(CcHitTarget::EditControlsBtn);
        let ed_press = self.pressed_target == Some(CcHitTarget::EditControlsBtn) && ed_hov;
        let ed_active = self.view == CcView::Customize;
        let er = scale_rect(layout.edit_controls_rect, ed_press);
        let er_rad = (er.bottom - er.top) * 0.5;
        let er_rr = D2D1_ROUNDED_RECT {
            rect: er,
            radiusX: er_rad,
            radiusY: er_rad,
        };
        if let Ok(eb) = self.surface.get_or_create_brush(if ed_active {
            accent_c
        } else if ed_press {
            pressed_c
        } else {
            lerp_c(
                circle_btn_fill,
                tile_hover_c,
                self.hover_fade.borrow().level(CcHitTarget::EditControlsBtn),
            )
        }) {
            ctx.FillRoundedRectangle(&er_rr, &eb);
        }
        if !ed_active {
            if let Ok(ebb) = self.surface.get_or_create_brush(circle_btn_border) {
                ctx.DrawRoundedRectangle(&er_rr, &ebb, 0.85, None);
            }
            let _ = draw_vec_pencil(
                &self.surface,
                (er.left + er.right) * 0.5,
                (er.top + er.bottom) * 0.5,
                13.0,
                if ed_hov { text_c } else { text_sec_c },
            );
        } else {
            let done_w: Vec<u16> = self.lang.t("common.done").encode_utf16().collect();
            if let Ok(db) = self.surface.get_or_create_brush(on_accent_c) {
                ctx.DrawText(
                    &done_w,
                    font_badge,
                    &er,
                    &db,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }

        let pwr_hov = self.hovered_target == Some(CcHitTarget::PowerBtn);
        let pwr_press = self.pressed_target == Some(CcHitTarget::PowerBtn) && pwr_hov;
        let pr = scale_rect(layout.power_btn_rect, pwr_press);
        let pr_rr = D2D1_ROUNDED_RECT {
            rect: pr,
            radiusX: 14.0,
            radiusY: 14.0,
        };
        if let Ok(pb) = self.surface.get_or_create_brush(if pwr_press {
            pressed_c
        } else {
            lerp_c(
                circle_btn_fill,
                tile_hover_c,
                self.hover_fade.borrow().level(CcHitTarget::PowerBtn),
            )
        }) {
            ctx.FillRoundedRectangle(&pr_rr, &pb);
        }
        if let Ok(pbb) = self.surface.get_or_create_brush(circle_btn_border) {
            ctx.DrawRoundedRectangle(&pr_rr, &pbb, 0.85, None);
        }
        let _ = draw_vec_power(
            &self.surface,
            (pr.left + pr.right) * 0.5,
            (pr.top + pr.bottom) * 0.5,
            13.0,
            if pwr_hov { text_c } else { text_sec_c },
        );

        let set_hov = self.hovered_target == Some(CcHitTarget::SettingsGear);
        let set_press = self.pressed_target == Some(CcHitTarget::SettingsGear) && set_hov;
        let sr = scale_rect(layout.settings_btn_rect, set_press);
        let sr_rr = D2D1_ROUNDED_RECT {
            rect: sr,
            radiusX: 14.0,
            radiusY: 14.0,
        };
        if let Ok(sb) = self.surface.get_or_create_brush(if set_press {
            pressed_c
        } else {
            lerp_c(
                circle_btn_fill,
                tile_hover_c,
                self.hover_fade.borrow().level(CcHitTarget::SettingsGear),
            )
        }) {
            ctx.FillRoundedRectangle(&sr_rr, &sb);
        }
        if let Ok(sbb) = self.surface.get_or_create_brush(circle_btn_border) {
            ctx.DrawRoundedRectangle(&sr_rr, &sbb, 0.85, None);
        }
        let _ = draw_vec_gear(
            &self.surface,
            (sr.left + sr.right) * 0.5,
            (sr.top + sr.bottom) * 0.5,
            13.5,
            if set_hov { text_c } else { text_sec_c },
        );
    }
}
