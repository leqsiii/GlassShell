//! Display flyout: drawing and clicks.

use super::*;

impl FlyoutState {
    /// Draws the panel. `false` leaves the frame unpresented.
    pub(super) unsafe fn render_display(&self, paint: &PanelPaint) -> bool {
        let FlyoutKind::Display {
            brightness,
            ddc_available,
            ddc_loading,
            displays,
            link_all,
            night_light,
            night_light_strength,
            night_light_kelvin,
            last_nl_write: _,
            hdr_supported,
            hdr_enabled,
            mode_info,
            topology,
        } = &self.kind
        else {
            return true;
        };
        let PanelPaint {
            ctx,
            tokens,
            rtl,
            a,
            ts,
            hdr_left,
            text_c,
            sub_c,
            vec_white,
            vec_idle,
            text_b,
            sub_b,
            idle_b,
            well_b,
            hover_b,
            accent_b,
            white_b,
            font_hdr,
            font_reg,
            font_sm,
            font_badge,
            draw_text,
            draw_sep,
            draw_header_gear,
            ..
        } = *paint;
        let multi_disp = displays.len() >= 2;
        let dl = compute_display_layout_ex(*hdr_supported, displays.len(), warmth_slider_shown());
        let gear_r = self.header_gear_rect();
        draw_text(
            self.lang.t("cc.display"),
            font_hdr,
            D2D_RECT_F {
                left: hdr_left,
                top: 10.0,
                right: gear_r.left - 88.0,
                bottom: 36.0,
            },
            text_b,
        );
        if mode_info.width > 0 {
            let res_badge = format!("{} × {}", mode_info.width, mode_info.height);
            self.surface.draw_tabular_line(
                &res_badge,
                glass_core::T_CAPTION * ts,
                FontWeight::Regular,
                TextAlign::Trailing,
                rtl,
                D2D_RECT_F {
                    left: (gear_r.left - 118.0).max(hdr_left + 58.0),
                    top: 12.0,
                    right: gear_r.left - 8.0,
                    bottom: 34.0,
                },
                sub_c,
            );
        }
        draw_header_gear(self.hover_row == Some(997));
        if multi_disp {
            if let Some(ly) = dl.link_all_y {
                draw_text(
                    self.lang.t("cc.display"),
                    font_sm,
                    D2D_RECT_F {
                        left: 16.0,
                        top: ly + 1.0,
                        right: self.width - 100.0,
                        bottom: ly + 19.0,
                    },
                    sub_b,
                );
                let lr = display_link_all_rect(self.width, ly);
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: lr,
                        radiusX: tokens.radii.control,
                        radiusY: tokens.radii.control,
                    },
                    if *link_all {
                        accent_b
                    } else if self.hover_row == Some(30) {
                        hover_b
                    } else {
                        idle_b
                    },
                );
                draw_text(
                    self.lang.t("disp.link_all"),
                    font_badge,
                    lr,
                    if *link_all { white_b } else { text_b },
                );
            }
            for (di, dinfo) in displays.iter().take(4).enumerate() {
                let sy = dl.sliders_start_y + di as f32 * dl.slider_step_y;
                let lbl = if dinfo.friendly_name.is_empty() {
                    if dinfo.is_internal {
                        self.lang.t("disp.internal_display")
                    } else {
                        self.lang.t("cc.display")
                    }
                } else {
                    dinfo.friendly_name.as_str()
                };
                draw_text(
                    lbl,
                    font_sm,
                    D2D_RECT_F {
                        left: 16.0,
                        top: sy,
                        right: self.width - 56.0,
                        bottom: sy + 14.0,
                    },
                    sub_b,
                );
                let pct = format!("{}%", (dinfo.brightness * 100.0).round() as u32);
                self.surface.draw_tabular_line(
                    &pct,
                    glass_core::T_CAPTION * ts,
                    FontWeight::SemiBold,
                    TextAlign::Trailing,
                    rtl,
                    D2D_RECT_F {
                        left: self.width - 54.0,
                        top: sy,
                        right: self.width - 16.0,
                        bottom: sy + 14.0,
                    },
                    sub_c,
                );
                let srect = D2D_RECT_F {
                    left: 16.0,
                    top: sy + 15.0,
                    right: self.width - 16.0,
                    bottom: sy + 41.0,
                };
                draw_flyout_hero_slider(
                    &self.surface,
                    srect,
                    dinfo.brightness,
                    true,
                    tokens,
                    a,
                    HeroGlyph::Brightness,
                    false,
                );
            }
        } else {
            let ds_rect = self.slider_rect();
            if *ddc_available {
                draw_flyout_hero_slider(
                    &self.surface,
                    ds_rect,
                    *brightness,
                    true,
                    tokens,
                    a,
                    HeroGlyph::Brightness,
                    false,
                );
            } else {
                let unavail_rr = D2D1_ROUNDED_RECT {
                    rect: ds_rect,
                    radiusX: 18.0,
                    radiusY: 18.0,
                };
                ctx.FillRoundedRectangle(&unavail_rr, idle_b);
                let msg = if *ddc_loading {
                    self.lang.t("common.loading")
                } else {
                    self.lang.t("cc.brightness_unavailable")
                };
                if let Ok(sec_b) = self
                    .surface
                    .get_or_create_brush(color_with_alpha(tokens.text_secondary, a))
                {
                    draw_text(
                        msg,
                        font_sm,
                        D2D_RECT_F {
                            left: ds_rect.left + 14.0,
                            top: ds_rect.top + 8.0,
                            right: ds_rect.right - 14.0,
                            bottom: ds_rect.bottom - 8.0,
                        },
                        &sec_b,
                    );
                }
            }
        }
        draw_sep(dl.sep_after_sliders_y);

        // Toggle rows: Dark Mode, Night Light, and HDR (only when hdr_supported)
        let mut toggle_rows: Vec<(usize, f32, bool, u8, &str, &str)> = vec![
            (
                0,
                dl.rows_start_y,
                // The chosen theme: `tokens.dark` may follow the backdrop instead.
                self.theme.dark_mode,
                0,
                self.lang.t("cc.theme_dark"),
                "",
            ),
            (
                1,
                dl.rows_start_y + 34.0,
                *night_light,
                1,
                self.lang.t("cc.night_light"),
                "",
            ),
        ];
        if let Some(hy) = dl.hdr_y {
            let hdr_tag = if *hdr_enabled {
                self.lang.t("common.on")
            } else {
                self.lang.t("common.off")
            };
            toggle_rows.push((2, hy, *hdr_enabled, 2, self.lang.t("cc.hdr"), hdr_tag));
        }
        for (row_idx, ry, active, kind_tag, label, right_tag) in toggle_rows {
            if let Some(_glow) = self.hover_glow(row_idx, hover_b) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: 8.0,
                            top: ry - 1.0,
                            right: self.width - 8.0,
                            bottom: ry + 31.0,
                        },
                        radiusX: tokens.radius_pill,
                        radiusY: tokens.radius_pill,
                    },
                    hover_b,
                );
            }
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F {
                        x: 30.0,
                        y: ry + 15.0,
                    },
                    radiusX: tokens.radii.card,
                    radiusY: tokens.radii.card,
                },
                if active { accent_b } else { well_b },
            );
            draw_frost_edge(
                &self.surface,
                D2D_RECT_F {
                    left: 30.0 - 12.5,
                    top: ry + 15.0 - 12.5,
                    right: 30.0 + 12.5,
                    bottom: ry + 15.0 + 12.5,
                },
                12.5,
                tokens,
                a,
            );
            let icon_col = if active { vec_white } else { vec_idle };
            match kind_tag {
                0 => {
                    let _ = draw_vec_theme(&self.surface, 30.0, ry + 15.0, 14.0, icon_col);
                }
                1 => {
                    let _ = draw_vec_sun(&self.surface, 30.0, ry + 15.0, 14.0, icon_col);
                }
                _ => {
                    let _ = draw_vec_display(&self.surface, 30.0, ry + 15.0, 14.0, icon_col);
                }
            }
            draw_text(
                label,
                font_reg,
                D2D_RECT_F {
                    left: 52.0,
                    top: ry + 1.0,
                    right: self.width - 72.0,
                    bottom: ry + 29.0,
                },
                text_b,
            );
            if !right_tag.is_empty() {
                let tw = self.surface.measure_text_width(right_tag, font_sm);
                draw_text(
                    right_tag,
                    font_sm,
                    D2D_RECT_F {
                        left: (self.width - 16.0 - tw - 2.0).max(self.width - 72.0),
                        top: ry + 3.0,
                        right: self.width - 14.0,
                        bottom: ry + 27.0,
                    },
                    if active { text_b } else { sub_b },
                );
            }
        }

        if let Some(wy) = dl.warmth_y {
            draw_text(
                self.lang.t("disp.warmth"),
                font_sm,
                D2D_RECT_F {
                    left: 16.0,
                    top: wy + 5.0,
                    right: 68.0,
                    bottom: wy + 24.0,
                },
                sub_b,
            );
            let wr = display_warmth_slider_rect(self.width, wy);
            draw_compact_precision_slider(
                &self.surface,
                wr,
                *night_light_strength,
                !*night_light,
                tokens,
                a,
                false,
            );
            let k_lbl = format!("{night_light_kelvin} K");
            self.surface.draw_tabular_line(
                &k_lbl,
                glass_core::T_CAPTION * ts,
                FontWeight::SemiBold,
                TextAlign::Trailing,
                rtl,
                D2D_RECT_F {
                    left: self.width - 62.0,
                    top: wy + 5.0,
                    right: self.width - 14.0,
                    bottom: wy + 24.0,
                },
                if *night_light { text_c } else { sub_c },
            );
        }
        draw_sep(dl.sep_after_toggles_y);

        // Dedicated Scale row
        draw_text(
            self.lang.t("display.scale"),
            font_sm,
            D2D_RECT_F {
                left: 16.0,
                top: dl.scale_y + 2.0,
                right: self.width - 86.0,
                bottom: dl.scale_y + 22.0,
            },
            sub_b,
        );
        let scale_lbl = format!("{}%", mode_info.scale_pct);
        let sw = (self.surface.measure_text_width(&scale_lbl, font_badge) + 16.0).max(44.0);
        let scale_pill = D2D_RECT_F {
            left: self.width - 16.0 - sw,
            top: dl.scale_y + 1.0,
            right: self.width - 16.0,
            bottom: dl.scale_y + 23.0,
        };
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: scale_pill,
                radiusX: tokens.radius_pill,
                radiusY: tokens.radius_pill,
            },
            idle_b,
        );
        self.surface.draw_tabular_line(
            &scale_lbl,
            glass_core::T_CAPTION * ts,
            FontWeight::SemiBold,
            TextAlign::Center,
            rtl,
            scale_pill,
            text_c,
        );

        draw_sep(dl.sep_after_scale_y);

        // Screen Projection Mode pills (PC Only / Duplicate / Extend / Second Only)
        draw_text(
            self.lang.t("cc.projection"),
            font_sm,
            D2D_RECT_F {
                left: 16.0,
                top: dl.proj_y + 6.0,
                right: 110.0,
                bottom: dl.proj_y + 28.0,
            },
            sub_b,
        );
        let modes = [
            (0u8, DisplayTopology::Internal),
            (1u8, DisplayTopology::Clone),
            (2u8, DisplayTopology::Extend),
            (3u8, DisplayTopology::External),
        ];
        let btn_w = 34.0_f32;
        let btn_gap = 6.0_f32;
        let start_px = self.width - 16.0 - (4.0 * btn_w + 3.0 * btn_gap);
        for (idx, topo) in modes {
            let bl = start_px + idx as f32 * (btn_w + btn_gap);
            let br = D2D_RECT_F {
                left: bl,
                top: dl.proj_y + 2.0,
                right: bl + btn_w,
                bottom: dl.proj_y + 30.0,
            };
            let active = *topology == topo;
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: br,
                    radiusX: tokens.radius_pill,
                    radiusY: tokens.radius_pill,
                },
                if active {
                    accent_b
                } else if self.hover_row == Some(20 + idx as usize) {
                    hover_b
                } else {
                    idle_b
                },
            );
            let _ = draw_vec_projection_mode(
                &self.surface,
                bl + btn_w * 0.5,
                dl.proj_y + 16.0,
                15.0,
                if active { vec_white } else { vec_idle },
                idx,
            );
        }
        true
    }

    pub(super) fn click_display(&mut self, x: f32, y: f32) {
        let gear_r = self.header_gear_rect();
        let FlyoutKind::Display {
            displays,
            link_all,
            night_light,
            last_nl_write,
            hdr_supported,
            hdr_enabled,
            topology,
            ..
        } = &mut self.kind
        else {
            return;
        };
        let dl = compute_display_layout_ex(*hdr_supported, displays.len(), warmth_slider_shown());
        if rect_hit(gear_r, x, y) {
            WinXAction::DisplaySettings.execute();
            self.closed = true;
        } else if dl
            .link_all_y
            .map(|ly| rect_hit(display_link_all_rect(self.width, ly), x, y))
            .unwrap_or(false)
        {
            *link_all = !*link_all;
            self.render();
        } else if y >= dl.rows_start_y && y < dl.rows_start_y + 34.0 {
            self.toggle_theme_inline();
        } else if y >= dl.rows_start_y + 34.0 && y < dl.rows_start_y + 68.0 {
            let switched = if glass_win_shell::package::is_packaged() {
                None
            } else {
                toggle_night_light()
            };
            if let Some(next_nl) = switched {
                *night_light = next_nl;
                *last_nl_write = Instant::now();
                self.render();
            } else {
                open_night_light();
                self.closed = true;
            }
        } else if dl.hdr_y.map(|hy| y >= hy && y < hy + 34.0).unwrap_or(false) {
            if set_primary_hdr_enabled(!*hdr_enabled) {
                *hdr_enabled = !*hdr_enabled;
                self.render();
            } else {
                open_hdr_settings();
                self.closed = true;
            }
        } else if y >= dl.proj_y && y <= dl.proj_y + 34.0 {
            let modes = [
                DisplayTopology::Internal,
                DisplayTopology::Clone,
                DisplayTopology::Extend,
                DisplayTopology::External,
            ];
            let btn_w = 34.0_f32;
            let btn_gap = 6.0_f32;
            let start_px = self.width - 16.0 - (4.0 * btn_w + 3.0 * btn_gap);
            for (idx, topo) in modes.into_iter().enumerate() {
                let bl = start_px + idx as f32 * (btn_w + btn_gap);
                if x >= bl && x <= bl + btn_w && set_display_topology(topo) {
                    *topology = topo;
                    self.render();
                    break;
                }
            }
        }
    }
}
