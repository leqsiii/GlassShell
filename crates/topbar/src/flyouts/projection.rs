//! Projection flyout: drawing and clicks.

use super::*;

impl FlyoutState {
    /// Draws the panel. `false` leaves the frame unpresented.
    pub(super) unsafe fn render_projection(&self, paint: &PanelPaint) -> bool {
        let FlyoutKind::Projection { current } = &self.kind else {
            return true;
        };
        let PanelPaint {
            ctx,
            tokens,
            a,
            hdr_left,
            accent_c,
            vec_white,
            vec_idle,
            text_b,
            well_b,
            hover_b,
            accent_b,
            font_hdr,
            font_reg,
            draw_text,
            draw_sep,
            draw_header_gear,
            ..
        } = *paint;
        let gear_r = self.header_gear_rect();
        draw_text(
            self.lang.t("cc.projection"),
            font_hdr,
            D2D_RECT_F {
                left: hdr_left,
                top: 10.0,
                right: gear_r.left - 8.0,
                bottom: 36.0,
            },
            text_b,
        );
        draw_header_gear(self.hover_row == Some(997));
        draw_sep(44.0);
        let opts = [
            (
                0usize,
                DisplayTopology::Internal,
                self.lang.t("display.proj_pc_only"),
            ),
            (
                1usize,
                DisplayTopology::Clone,
                self.lang.t("display.proj_duplicate"),
            ),
            (
                2usize,
                DisplayTopology::Extend,
                self.lang.t("display.proj_extend"),
            ),
            (
                3usize,
                DisplayTopology::External,
                self.lang.t("display.proj_second_only"),
            ),
        ];
        for (idx, topo, label) in opts {
            let ry = 50.0 + idx as f32 * 38.0;
            let active = *current == topo;
            let row_r = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: 8.0,
                    top: ry - 1.0,
                    right: self.width - 8.0,
                    bottom: ry + 33.0,
                },
                radiusX: 11.0,
                radiusY: 11.0,
            };
            if active {
                let tint = color_with_alpha(tokens.accent, 0.22 * a);
                if let Ok(tb) = self.surface.get_or_create_brush(tint) {
                    ctx.FillRoundedRectangle(&row_r, &tb);
                }
            } else if let Some(_glow) = self.hover_glow(idx, hover_b) {
                ctx.FillRoundedRectangle(&row_r, hover_b);
            }
            let cy = ry + 16.0;
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: 30.0, y: cy },
                    radiusX: 13.0,
                    radiusY: 13.0,
                },
                if active { accent_b } else { well_b },
            );
            draw_frost_edge(
                &self.surface,
                D2D_RECT_F {
                    left: 30.0 - 13.0,
                    top: cy - 13.0,
                    right: 30.0 + 13.0,
                    bottom: cy + 13.0,
                },
                13.0,
                tokens,
                a,
            );
            let _ = draw_vec_projection_mode(
                &self.surface,
                30.0,
                cy,
                15.5,
                if active { vec_white } else { vec_idle },
                idx as u8,
            );
            draw_text(
                label,
                font_reg,
                D2D_RECT_F {
                    left: 52.0,
                    top: ry + 2.0,
                    right: self.width - 36.0,
                    bottom: ry + 30.0,
                },
                text_b,
            );
            if active {
                let _ = draw_vec_check(&self.surface, self.width - 22.0, cy, 12.0, accent_c);
            }
        }
        true
    }

    pub(super) fn click_projection(&mut self, x: f32, y: f32) {
        let gear_r = self.header_gear_rect();
        let FlyoutKind::Projection { current } = &mut self.kind else {
            return;
        };
        if rect_hit(gear_r, x, y) {
            WinXAction::DisplaySettings.execute();
            self.closed = true;
        } else if (48.0..=204.0).contains(&y) {
            let idx = ((y - 48.0) / 38.0) as usize;
            let target = match idx {
                0 => Some(DisplayTopology::Internal),
                1 => Some(DisplayTopology::Clone),
                2 => Some(DisplayTopology::Extend),
                3 => Some(DisplayTopology::External),
                _ => None,
            };
            if let Some(topo) = target {
                if set_display_topology(topo) {
                    *current = topo;
                    self.render();
                } else {
                    WinXAction::DisplaySettings.execute();
                    self.closed = true;
                }
            }
        }
    }
}
