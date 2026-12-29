//! Keyboard layout flyout: drawing and clicks.

use super::*;

impl FlyoutState {
    /// Draws the panel. `false` leaves the frame unpresented.
    pub(super) unsafe fn render_keyboard(&self, paint: &PanelPaint) -> bool {
        let FlyoutKind::KeyboardLayout { layouts, .. } = &self.kind else {
            return true;
        };
        let PanelPaint {
            ctx,
            tokens,
            a,
            text_b,
            hover_b,
            accent_b,
            font_reg,
            font_badge,
            draw_text,
            draw_sep,
            ..
        } = *paint;
        let mut y = 12.0_f32;
        for (idx, entry) in layouts.iter().take(6).enumerate() {
            if let Some(_glow) = self.hover_glow(idx, hover_b) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: 8.0,
                            top: y - 1.0,
                            right: self.width - 8.0,
                            bottom: y + 29.0,
                        },
                        radiusX: tokens.radius_row,
                        radiusY: tokens.radius_row,
                    },
                    hover_b,
                );
            }
            if entry.is_active {
                let _ = draw_vec_check(&self.surface, 18.0, y + 14.0, 12.0, brush_ink(accent_b));
            }
            let badge = D2D_RECT_F {
                left: 29.0,
                top: y + 5.0,
                right: 55.0,
                bottom: y + 23.0,
            };
            let badge_rr = D2D1_ROUNDED_RECT {
                rect: badge,
                radiusX: 4.5,
                radiusY: 4.5,
            };
            let kbd_fill_c = if entry.is_active {
                color_with_alpha(tokens.accent_soft, a)
            } else {
                color_with_alpha(tokens.pill_glass_bg, a)
            };
            let kbd_rim_c = if entry.is_active {
                color_with_alpha(tokens.accent, 0.55 * a)
            } else {
                color_with_alpha(tokens.pill_glass_border, a)
            };
            if let Ok(kb_fb) = self.surface.get_or_create_brush(kbd_fill_c) {
                ctx.FillRoundedRectangle(&badge_rr, &kb_fb);
            }
            if let Ok(kb_rb) = self.surface.get_or_create_brush(kbd_rim_c) {
                ctx.DrawRoundedRectangle(&badge_rr, &kb_rb, 0.85, None);
            }
            draw_text(&entry.code, font_badge, badge, text_b);
            draw_text(
                &entry.name,
                font_reg,
                D2D_RECT_F {
                    left: 64.0,
                    top: y,
                    right: self.width - 14.0,
                    bottom: y + 28.0,
                },
                text_b,
            );
            y += 32.0;
        }
        draw_sep(y + 4.0);
        y += 12.0;
        if let Some(_glow) = self.hover_glow(100, hover_b) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 8.0,
                        top: y - 1.0,
                        right: self.width - 8.0,
                        bottom: y + 28.0,
                    },
                    radiusX: tokens.radius_row,
                    radiusY: tokens.radius_row,
                },
                hover_b,
            );
        }
        draw_text(
            self.lang.t("kb.emoji"),
            font_reg,
            D2D_RECT_F {
                left: 18.0,
                top: y,
                right: self.width - 14.0,
                bottom: y + 28.0,
            },
            text_b,
        );
        y += 30.0;
        if let Some(_glow) = self.hover_glow(101, hover_b) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 8.0,
                        top: y - 1.0,
                        right: self.width - 8.0,
                        bottom: y + 28.0,
                    },
                    radiusX: tokens.radius_row,
                    radiusY: tokens.radius_row,
                },
                hover_b,
            );
        }
        draw_text(
            self.lang.t("kb.osk"),
            font_reg,
            D2D_RECT_F {
                left: 18.0,
                top: y,
                right: self.width - 14.0,
                bottom: y + 28.0,
            },
            text_b,
        );
        y += 34.0;
        draw_sep(y);
        if let Some(_glow) = self.hover_glow(102, hover_b) {
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: 8.0,
                        top: y + 4.0,
                        right: self.width - 8.0,
                        bottom: self.height - 7.0,
                    },
                    radiusX: tokens.radius_row,
                    radiusY: tokens.radius_row,
                },
                hover_b,
            );
        }
        draw_text(
            self.lang.t("kb.settings"),
            font_reg,
            D2D_RECT_F {
                left: 18.0,
                top: y + 6.0,
                right: self.width - 14.0,
                bottom: y + 34.0,
            },
            text_b,
        );
        true
    }

    pub(super) fn click_keyboard(&mut self, _x: f32, y: f32) {
        let FlyoutKind::KeyboardLayout { fg_hwnd, layouts } = &mut self.kind else {
            return;
        };
        let count = layouts.len().min(6);
        let list_end = 12.0 + count as f32 * 32.0;
        if y >= 12.0 && y < list_end {
            let idx = ((y - 12.0) / 32.0) as usize;
            if let Some(entry) = layouts.get(idx) {
                activate_keyboard_layout(*fg_hwnd, entry.hkl);
            }
            self.closed = true;
            return;
        }
        let act_start = list_end + 12.0;
        if y >= act_start && y < act_start + 30.0 {
            self.closed = true;
            open_emoji_picker();
        } else if y >= act_start + 30.0 && y < act_start + 64.0 {
            self.closed = true;
            open_osk();
        } else if y >= act_start + 64.0 {
            self.closed = true;
            open_keyboard_settings();
        }
    }
}
