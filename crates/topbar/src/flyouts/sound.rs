//! Sound flyout: drawing and clicks.

use super::*;

impl FlyoutState {
    /// Draws the panel. `false` leaves the frame unpresented.
    pub(super) unsafe fn render_sound(&self, paint: &PanelPaint) -> bool {
        let FlyoutKind::Sound {
            volume,
            muted,
            devices,
            input_devices,
            spatial_options,
            app_sessions,
            app_scroll,
            routing_supported,
            loading,
        } = &self.kind
        else {
            return true;
        };
        let PanelPaint {
            ctx,
            tokens,
            dark,
            rtl,
            a,
            ts,
            hdr_left,
            text_c,
            sub_c,
            danger_c,
            vec_white,
            vec_idle,
            text_b,
            sub_b,
            idle_b,
            well_b,
            hover_b,
            accent_b,
            danger_b,
            success_b,
            font_hdr,
            font_reg,
            font_sm,
            font_badge,
            draw_text,
            draw_sep,
            draw_circle_btn,
            draw_header_gear,
            ..
        } = *paint;
        let apps_collapsed = SOUND_APPS_COLLAPSED.load(Ordering::Relaxed);
        let spatial_collapsed = SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed);
        let has_sys_first = app_sessions
            .first()
            .map(|s| s.is_system_sounds)
            .unwrap_or(false);
        let sl = compute_sound_layout_ex(
            self.width,
            app_sessions.len(),
            has_sys_first,
            spatial_options.len(),
            devices.len(),
            input_devices.len(),
            apps_collapsed,
            spatial_collapsed,
        );
        draw_text(
            self.lang.t("sound.title"),
            font_hdr,
            D2D_RECT_F {
                left: hdr_left,
                top: 10.0,
                right: sl.mute_btn.left - 54.0,
                bottom: 36.0,
            },
            text_b,
        );
        let master_pct = if *muted {
            self.lang.t("sound.muted").to_string()
        } else {
            format!("{}%", (*volume * 100.0).round() as i32)
        };
        // The buttons stay on the right in RTL too, so the value stays next to them.
        self.surface.draw_tabular_line(
            &master_pct,
            glass_core::T_SECONDARY * ts,
            FontWeight::Medium,
            TextAlign::Trailing,
            false,
            D2D_RECT_F {
                left: (sl.mute_btn.left - 60.0).max(hdr_left + 64.0),
                top: 12.0,
                right: sl.mute_btn.left - 8.0,
                bottom: 34.0,
            },
            if *muted { danger_c } else { sub_c },
        );
        // Master mute toggle button left of header gear
        draw_circle_btn(sl.mute_btn, false);
        let mcx = (sl.mute_btn.left + sl.mute_btn.right) * 0.5;
        let mcy = (sl.mute_btn.top + sl.mute_btn.bottom) * 0.5;
        if *muted {
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: mcx, y: mcy },
                    radiusX: tokens.radii.card,
                    radiusY: tokens.radii.card,
                },
                danger_b,
            );
        }
        let mute_col = if *muted { vec_white } else { sub_c };
        let _ = draw_vec_speaker(&self.surface, mcx, mcy, 13.0, mute_col, *muted);
        draw_header_gear(self.hover_row == Some(997));

        draw_flyout_hero_slider(
            &self.surface,
            sl.master_slider,
            *volume,
            true,
            tokens,
            a,
            HeroGlyph::Speaker,
            *muted,
        );

        // --- System Sounds & Per-App WASAPI Mixer ---
        if has_sys_first {
            let sys_sess = &app_sessions[0];
            let sys_cx = 28.0_f32;
            let sys_cy = sl.apps_header_y + 11.0;
            let _ = draw_vec_display(
                &self.surface,
                sys_cx,
                sys_cy,
                18.0,
                if sys_sess.muted { sub_c } else { text_c },
            );
            if sys_sess.muted {
                ctx.DrawLine(
                    D2D_POINT_2F {
                        x: sys_cx - 8.0,
                        y: sys_cy + 8.0,
                    },
                    D2D_POINT_2F {
                        x: sys_cx + 8.0,
                        y: sys_cy - 8.0,
                    },
                    danger_b,
                    1.8,
                    None,
                );
            }
            let sys_lbl = self.lang.t("sound.system_sounds");
            draw_text(
                sys_lbl,
                font_reg,
                D2D_RECT_F {
                    left: 46.0,
                    top: sl.apps_header_y - 1.0,
                    right: self.width - 90.0,
                    bottom: sl.apps_header_y + 22.0,
                },
                if sys_sess.muted { sub_b } else { text_b },
            );
            let sys_pct = if sys_sess.muted {
                self.lang.t("sound.muted").to_string()
            } else {
                format!("{}%", (sys_sess.volume * 100.0).round() as i32)
            };
            let sys_pct_w = self.surface.measure_text_width(&sys_pct, font_sm);
            draw_text(
                &sys_pct,
                font_sm,
                D2D_RECT_F {
                    left: (sl.apps_chevron.left - sys_pct_w - 8.0).max(120.0),
                    top: sl.apps_header_y + 2.0,
                    right: sl.apps_chevron.left - 4.0,
                    bottom: sl.apps_header_y + 20.0,
                },
                if sys_sess.muted { danger_b } else { sub_b },
            );
        } else {
            draw_text(
                self.lang.t("sound.app_mixer"),
                font_sm,
                D2D_RECT_F {
                    left: 16.0,
                    top: sl.apps_header_y + 2.0,
                    right: self.width - 44.0,
                    bottom: sl.apps_header_y + 20.0,
                },
                sub_b,
            );
        }
        let _ = draw_vec_chevron_vertical(
            &self.surface,
            (sl.apps_chevron.left + sl.apps_chevron.right) * 0.5,
            (sl.apps_chevron.top + sl.apps_chevron.bottom) * 0.5,
            14.0,
            brush_ink(sub_b),
            !apps_collapsed,
        );

        if !apps_collapsed {
            if app_sessions.is_empty() {
                draw_text(
                    if *loading {
                        self.lang.t("common.loading")
                    } else {
                        self.lang.t("sound.no_active_apps")
                    },
                    font_sm,
                    D2D_RECT_F {
                        left: 16.0,
                        top: sl.apps_start_y,
                        right: self.width - 16.0,
                        bottom: sl.apps_start_y + 22.0,
                    },
                    sub_b,
                );
            } else {
                let end = (*app_scroll + sl.visible_apps).min(app_sessions.len());
                for (slot, sess) in app_sessions[*app_scroll..end].iter().enumerate() {
                    let (icon_r, slider_r) = self.app_row_rects(&sl, slot);
                    if has_sys_first && slot == 0 && *app_scroll == 0 {
                        let sys_vis_r = D2D_RECT_F {
                            left: slider_r.left,
                            top: slider_r.top + 4.0,
                            right: slider_r.right,
                            bottom: slider_r.bottom - 4.0,
                        };
                        draw_compact_precision_slider(
                            &self.surface,
                            sys_vis_r,
                            sess.volume,
                            sess.muted,
                            tokens,
                            a,
                            false,
                        );
                        continue;
                    }
                    let ry = slider_r.top - 23.0;
                    let cached_icon = self.app_icons.try_borrow_mut().ok().and_then(|mut c| {
                        c.get(&sess.exe_path).and_then(|opt| {
                            opt.as_ref().map(|b| (b.bitmap.clone(), b.width, b.height))
                        })
                    });
                    if let Some((bmp_ref, bmp_w, bmp_h)) = cached_icon {
                        let src = D2D_RECT_F {
                            left: 0.0,
                            top: 0.0,
                            right: bmp_w as f32,
                            bottom: bmp_h as f32,
                        };
                        ctx.DrawBitmap(
                            &bmp_ref,
                            Some(&icon_r),
                            if sess.muted { 0.42 * a } else { a },
                            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                            Some(&src),
                            None,
                        );
                    } else {
                        let icx = (icon_r.left + icon_r.right) * 0.5;
                        let icy = (icon_r.top + icon_r.bottom) * 0.5;
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: icx, y: icy },
                                radiusX: 12.0,
                                radiusY: 12.0,
                            },
                            if sess.muted { idle_b } else { accent_b },
                        );
                        let ic_col = if !sess.muted || dark {
                            vec_white
                        } else {
                            text_c
                        };
                        if sess.is_system_sounds {
                            let _ =
                                draw_vec_speaker(&self.surface, icx, icy, 12.5, ic_col, sess.muted);
                        } else {
                            let _ = draw_vec_music_note(&self.surface, icx, icy, 12.5, ic_col);
                        }
                    }
                    if sess.muted {
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: icon_r.left + 3.0,
                                y: icon_r.bottom - 3.0,
                            },
                            D2D_POINT_2F {
                                x: icon_r.right - 3.0,
                                y: icon_r.top + 3.0,
                            },
                            danger_b,
                            2.0,
                            None,
                        );
                    }
                    let show_route_pill =
                        should_show_app_route_pill(sess, devices.len(), *routing_supported);
                    let app_label = if sess.is_system_sounds {
                        self.lang.t("sound.system_sounds").to_string()
                    } else {
                        sess.name.clone()
                    };
                    if show_route_pill {
                        let pill_r = app_route_pill_rect(self.width, &sl, slot, rtl);
                        let is_custom_route = sess
                            .routed_device_id
                            .as_deref()
                            .map(|id| !id.is_empty())
                            .unwrap_or(false);
                        let is_hovered = self.hover_route_slot == Some(slot);
                        let is_pressed = self.pressed_route_slot == Some(slot);
                        let inset = if is_pressed { 0.8 } else { 0.0 };
                        let draw_pr = D2D_RECT_F {
                            left: pill_r.left + inset,
                            top: pill_r.top + inset * 0.5,
                            right: pill_r.right - inset,
                            bottom: pill_r.bottom - inset * 0.5,
                        };
                        let pill_rad = ((draw_pr.bottom - draw_pr.top) * 0.5).max(4.0);
                        let pill_rr = D2D1_ROUNDED_RECT {
                            rect: draw_pr,
                            radiusX: pill_rad,
                            radiusY: pill_rad,
                        };
                        let pill_fill = if is_pressed {
                            tokens.control_pressed
                        } else if is_hovered {
                            tokens.surface_hover
                        } else if is_custom_route {
                            tokens.accent_soft
                        } else {
                            tokens.pill_glass_bg
                        };
                        if let Ok(pf_b) = self.surface.get_or_create_brush(pill_fill) {
                            ctx.FillRoundedRectangle(&pill_rr, &pf_b);
                        }
                        let pill_border = if is_custom_route {
                            color_with_alpha(tokens.accent, 0.75)
                        } else {
                            tokens.pill_glass_border
                        };
                        if let Ok(pb_b) = self.surface.get_or_create_brush(pill_border) {
                            ctx.DrawRoundedRectangle(&pill_rr, &pb_b, 0.9, None);
                        }
                        let route_raw = sess
                            .routed_device_id
                            .as_deref()
                            .and_then(|id| {
                                if id.is_empty() {
                                    None
                                } else {
                                    devices
                                        .iter()
                                        .find(|d| d.id.eq_ignore_ascii_case(id))
                                        .map(|d| d.name.as_str())
                                }
                            })
                            .unwrap_or_else(|| self.lang.t("sound.default_short"));
                        let pill_inner_w = (draw_pr.right - draw_pr.left) - 18.0;
                        let pill_lbl =
                            truncate_pill_label(&self.surface, route_raw, font_badge, pill_inner_w);
                        let chev_cx = if rtl {
                            draw_pr.left + 7.5
                        } else {
                            draw_pr.right - 7.5
                        };
                        let chev_cy = (draw_pr.top + draw_pr.bottom) * 0.5;
                        let text_r = if rtl {
                            D2D_RECT_F {
                                left: draw_pr.left + 12.0,
                                top: draw_pr.top,
                                right: draw_pr.right - 4.0,
                                bottom: draw_pr.bottom,
                            }
                        } else {
                            D2D_RECT_F {
                                left: draw_pr.left + 4.0,
                                top: draw_pr.top,
                                right: draw_pr.right - 12.0,
                                bottom: draw_pr.bottom,
                            }
                        };
                        let route_brush = if is_custom_route { accent_b } else { sub_b };
                        draw_text(&pill_lbl, font_badge, text_r, route_brush);
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: chev_cx - 2.6,
                                y: chev_cy - 1.2,
                            },
                            D2D_POINT_2F {
                                x: chev_cx,
                                y: chev_cy + 1.5,
                            },
                            route_brush,
                            1.15,
                            None,
                        );
                        ctx.DrawLine(
                            D2D_POINT_2F {
                                x: chev_cx,
                                y: chev_cy + 1.5,
                            },
                            D2D_POINT_2F {
                                x: chev_cx + 2.6,
                                y: chev_cy - 1.2,
                            },
                            route_brush,
                            1.15,
                            None,
                        );
                        if rtl {
                            let mut name_right = self.width - 56.0;
                            if sess.is_active && !sess.muted {
                                ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F {
                                            x: self.width - 58.0,
                                            y: ry + 11.0,
                                        },
                                        radiusX: 3.0,
                                        radiusY: 3.0,
                                    },
                                    success_b,
                                );
                                name_right = self.width - 66.0;
                            }
                            if name_right > pill_r.right + 12.0 {
                                draw_text(
                                    &app_label,
                                    font_sm,
                                    D2D_RECT_F {
                                        left: pill_r.right + 6.0,
                                        top: ry + 2.0,
                                        right: name_right,
                                        bottom: ry + 20.0,
                                    },
                                    if sess.muted { sub_b } else { text_b },
                                );
                            }
                        } else {
                            let mut name_left = 52.0_f32;
                            if sess.is_active && !sess.muted {
                                ctx.FillEllipse(
                                    &D2D1_ELLIPSE {
                                        point: D2D_POINT_2F {
                                            x: 56.0,
                                            y: ry + 11.0,
                                        },
                                        radiusX: 3.0,
                                        radiusY: 3.0,
                                    },
                                    success_b,
                                );
                                name_left = 64.0;
                            }
                            draw_text(
                                &app_label,
                                font_sm,
                                D2D_RECT_F {
                                    left: name_left,
                                    top: ry + 2.0,
                                    right: (pill_r.left - 4.0).max(name_left + 12.0),
                                    bottom: ry + 20.0,
                                },
                                if sess.muted { sub_b } else { text_b },
                            );
                        }
                    } else {
                        let mut name_left = 52.0_f32;
                        if sess.is_active && !sess.muted {
                            ctx.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: D2D_POINT_2F {
                                        x: 56.0,
                                        y: ry + 11.0,
                                    },
                                    radiusX: 3.0,
                                    radiusY: 3.0,
                                },
                                success_b,
                            );
                            name_left = 64.0;
                        }
                        draw_text(
                            &app_label,
                            font_sm,
                            D2D_RECT_F {
                                left: name_left,
                                top: ry + 2.0,
                                right: self.width - 56.0,
                                bottom: ry + 20.0,
                            },
                            if sess.muted { sub_b } else { text_b },
                        );
                    }
                    let pct_str = if sess.muted {
                        self.lang.t("sound.muted").to_string()
                    } else {
                        format!("{}%", (sess.volume * 100.0).round() as i32)
                    };
                    self.surface.draw_tabular_line(
                        &pct_str,
                        glass_core::T_SECONDARY * ts,
                        FontWeight::Regular,
                        TextAlign::Trailing,
                        rtl,
                        D2D_RECT_F {
                            left: self.width - 54.0,
                            top: ry + 2.0,
                            right: self.width - 14.0,
                            bottom: ry + 20.0,
                        },
                        if sess.muted { danger_c } else { sub_c },
                    );
                    draw_compact_precision_slider(
                        &self.surface,
                        slider_r,
                        sess.volume,
                        sess.muted,
                        tokens,
                        a,
                        false,
                    );
                }
            }
        }

        draw_sep(sl.apps_end_y + 7.0);

        // --- Audio Output Devices ---
        draw_text(
            self.lang.t("sound.output"),
            font_sm,
            D2D_RECT_F {
                left: 16.0,
                top: sl.devices_header_y,
                right: self.width - 16.0,
                bottom: sl.devices_header_y + 18.0,
            },
            sub_b,
        );

        let mut y = sl.devices_start_y;
        if devices.is_empty() {
            draw_text(
                if *loading {
                    self.lang.t("common.loading")
                } else {
                    self.lang.t("sound.default_output")
                },
                font_reg,
                D2D_RECT_F {
                    left: 16.0,
                    top: y,
                    right: self.width - 14.0,
                    bottom: y + 28.0,
                },
                sub_b,
            );
        }
        for (dev_i, dev) in devices.iter().take(4).enumerate() {
            if let Some(_glow) = self.hover_glow(100 + dev_i, hover_b) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: 8.0,
                            top: y - 1.0,
                            right: self.width - 8.0,
                            bottom: y + 29.0,
                        },
                        radiusX: tokens.radius_pill,
                        radiusY: tokens.radius_pill,
                    },
                    hover_b,
                );
            }
            let cx = 29.0;
            let cy = y + 14.0;
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: 11.5,
                    radiusY: 11.5,
                },
                if dev.is_default { accent_b } else { well_b },
            );
            draw_frost_edge(
                &self.surface,
                D2D_RECT_F {
                    left: cx - 11.5,
                    top: cy - 11.5,
                    right: cx + 11.5,
                    bottom: cy + 11.5,
                },
                11.5,
                tokens,
                a,
            );
            let ic_col = if dev.is_default { vec_white } else { vec_idle };
            let _ = draw_vec_output_device(&self.surface, cx, cy, 13.0, ic_col);
            draw_text(
                &dev.name,
                font_reg,
                D2D_RECT_F {
                    left: 48.0,
                    top: y,
                    right: self.width - 14.0,
                    bottom: y + 28.0,
                },
                text_b,
            );
            y += 32.0;
        }

        draw_sep(sl.devices_end_y + 6.0);

        // --- Audio Input Devices ---
        draw_text(
            self.lang.t("sound.input"),
            font_sm,
            D2D_RECT_F {
                left: 16.0,
                top: sl.input_header_y,
                right: self.width - 16.0,
                bottom: sl.input_header_y + 18.0,
            },
            sub_b,
        );

        let mut iy = sl.input_start_y;
        if input_devices.is_empty() {
            draw_text(
                if *loading {
                    self.lang.t("common.loading")
                } else {
                    self.lang.t("sound.default_input")
                },
                font_reg,
                D2D_RECT_F {
                    left: 16.0,
                    top: iy,
                    right: self.width - 14.0,
                    bottom: iy + 28.0,
                },
                sub_b,
            );
        }
        for (dev_i, dev) in input_devices.iter().take(4).enumerate() {
            if let Some(_glow) = self.hover_glow(200 + dev_i, hover_b) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: 8.0,
                            top: iy - 1.0,
                            right: self.width - 8.0,
                            bottom: iy + 29.0,
                        },
                        radiusX: tokens.radius_pill,
                        radiusY: tokens.radius_pill,
                    },
                    hover_b,
                );
            }
            let cx = 29.0;
            let cy = iy + 14.0;
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: 11.5,
                    radiusY: 11.5,
                },
                if dev.is_default { accent_b } else { well_b },
            );
            draw_frost_edge(
                &self.surface,
                D2D_RECT_F {
                    left: cx - 11.5,
                    top: cy - 11.5,
                    right: cx + 11.5,
                    bottom: cy + 11.5,
                },
                11.5,
                tokens,
                a,
            );
            let ic_col = if dev.is_default { vec_white } else { vec_idle };
            let _ = draw_vec_mic(&self.surface, cx, cy, 13.0, ic_col, false);
            draw_text(
                &dev.name,
                font_reg,
                D2D_RECT_F {
                    left: 48.0,
                    top: iy,
                    right: self.width - 14.0,
                    bottom: iy + 28.0,
                },
                text_b,
            );
            iy += 32.0;
        }

        // --- Spatial Audio Section (collapsed by default, hidden if empty) ---
        if sl.has_spatial {
            draw_sep(sl.input_end_y + 6.0);
            draw_text(
                self.lang.t("sound.spatial_audio"),
                font_reg,
                D2D_RECT_F {
                    left: 16.0,
                    top: sl.spatial_header_y - 1.0,
                    right: self.width - 44.0,
                    bottom: sl.spatial_header_y + 21.0,
                },
                sub_b,
            );
            let _ = draw_vec_chevron_vertical(
                &self.surface,
                (sl.spatial_chevron.left + sl.spatial_chevron.right) * 0.5,
                (sl.spatial_chevron.top + sl.spatial_chevron.bottom) * 0.5,
                14.0,
                brush_ink(sub_b),
                !spatial_collapsed,
            );

            if !spatial_collapsed {
                for (idx, opt) in spatial_options.iter().take(sl.visible_spatial).enumerate() {
                    let ry = sl.spatial_start_y + idx as f32 * 30.0;
                    if let Some(_glow) = self.hover_glow(idx, hover_b) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: 8.0,
                                    top: ry - 1.0,
                                    right: self.width - 8.0,
                                    bottom: ry + 29.0,
                                },
                                radiusX: tokens.radius_pill,
                                radiusY: tokens.radius_pill,
                            },
                            hover_b,
                        );
                    }
                    let cx = 29.0;
                    let cy = ry + 14.0;
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: 11.5,
                            radiusY: 11.5,
                        },
                        if opt.is_active { accent_b } else { well_b },
                    );
                    draw_frost_edge(
                        &self.surface,
                        D2D_RECT_F {
                            left: cx - 11.5,
                            top: cy - 11.5,
                            right: cx + 11.5,
                            bottom: cy + 11.5,
                        },
                        11.5,
                        tokens,
                        a,
                    );
                    let ic_col = if opt.is_active { vec_white } else { vec_idle };
                    let _ = draw_vec_speaker(&self.surface, cx, cy, 13.0, ic_col, false);
                    draw_text(
                        &opt.name,
                        font_reg,
                        D2D_RECT_F {
                            left: 48.0,
                            top: ry,
                            right: self.width - 14.0,
                            bottom: ry + 28.0,
                        },
                        text_b,
                    );
                }
            }
        }
        true
    }

    pub(super) fn click_sound(&mut self, x: f32, y: f32) {
        let gear_r = self.header_gear_rect();
        let sl_opt = self.sound_layout();
        let flyout_width = self.width;
        let rtl = self.lang.is_rtl();
        let sys_default_lbl = self.lang.t("sound.system_default").to_string();
        let theme_clone = self.theme.clone();
        let dpi = self.dpi;
        let win_x_px = self.win_x_px;
        let win_y_px = self.win_y_px;
        let mut pending_route: Option<AppRoutePopoverRequest> = None;
        let FlyoutKind::Sound {
            volume,
            muted,
            devices,
            input_devices,
            spatial_options,
            app_sessions,
            app_scroll,
            routing_supported,
            ..
        } = &mut self.kind
        else {
            return;
        };
        let Some(sl) = sl_opt else {
            return;
        };
        // 0. Header Settings gear button
        if rect_hit(gear_r, x, y) {
            WinXAction::SoundSettings.execute();
            self.closed = true;
            return;
        }
        // 1. Master Mute toggle button
        if rect_hit(sl.mute_btn, x, y) {
            toggle_master_mute();
            let (v, m) = get_master_volume().unwrap_or((*volume, !*muted));
            *volume = v;
            *muted = m;
            self.render();
            return;
        }
        // 2.5 Collapsible System Sounds / App Volume header toggle
        if rect_hit(sl.apps_chevron, x, y)
            || (y >= sl.apps_header_y - 4.0 && y <= sl.apps_header_y + 22.0 && x >= 44.0)
        {
            let next_collapsed = !SOUND_APPS_COLLAPSED.load(Ordering::Relaxed);
            SOUND_APPS_COLLAPSED.store(next_collapsed, Ordering::Relaxed);
            let next_layout = compute_sound_layout_ex(
                self.width,
                app_sessions.len(),
                sl.has_sys_first,
                spatial_options.len(),
                devices.len(),
                input_devices.len(),
                next_collapsed,
                SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed),
            );
            self.resize_height_dip(next_layout.total_h);
            self.render();
            return;
        }
        // 2.6 System Sounds icon click when sorted first -> mute/unmute System Sounds
        if sl.has_sys_first
            && !app_sessions.is_empty()
            && y >= sl.apps_header_y - 4.0
            && y <= sl.apps_header_y + 22.0
            && x <= 44.0
        {
            let next_mute = !app_sessions[0].muted;
            app_sessions[0].muted = next_mute;
            set_app_audio_mute(&app_sessions[0].key, next_mute);
            self.render();
            return;
        }
        // 3. Per-app icon click (mute toggle) or per-app output route selector pill
        if !SOUND_APPS_COLLAPSED.load(Ordering::Relaxed)
            && !app_sessions.is_empty()
            && y >= sl.apps_start_y
            && y < sl.apps_end_y
        {
            for slot in 0..sl.visible_apps {
                let idx = *app_scroll + slot;
                if idx >= app_sessions.len() {
                    break;
                }
                if sl.has_sys_first && slot == 0 && *app_scroll == 0 {
                    continue;
                }
                if should_show_app_route_pill(&app_sessions[idx], devices.len(), *routing_supported)
                {
                    let pr = app_route_pill_rect(flyout_width, &sl, slot, rtl);
                    if rect_hit(pr, x, y) {
                        let cur = app_sessions[idx]
                            .routed_device_id
                            .as_deref()
                            .filter(|id| !id.is_empty());
                        let mut entries = Vec::with_capacity(devices.len() + 2);
                        let mut entry_device_ids = Vec::with_capacity(devices.len() + 2);
                        entries.push(PopoverEntry::action(
                            0,
                            sys_default_lbl.to_string(),
                            None,
                            cur.is_none(),
                            false,
                        ));
                        entry_device_ids.push(String::new());
                        entries.push(PopoverEntry::Separator);
                        entry_device_ids.push(String::new());
                        for dev in devices.iter() {
                            let is_cur = cur
                                .map(|id| id.eq_ignore_ascii_case(&dev.id))
                                .unwrap_or(false);
                            let entry_id = entry_device_ids.len();
                            entries.push(PopoverEntry::action(
                                entry_id,
                                dev.name.as_str(),
                                None,
                                is_cur,
                                false,
                            ));
                            entry_device_ids.push(dev.id.clone());
                        }
                        let scale = dpi / 96.0;
                        pending_route = Some(AppRoutePopoverRequest {
                            session_idx: idx,
                            app_key: app_sessions[idx].key.clone(),
                            anchor_x_px: win_x_px
                                + (((pr.left + pr.right) * 0.5) * scale).round() as i32,
                            anchor_y_px: win_y_px + (pr.bottom * scale).round() as i32,
                            theme: theme_clone,
                            rtl,
                            entries,
                            entry_device_ids,
                        });
                        break;
                    }
                }
                let (icon_r, _) = Self::app_row_rects_for_width(flyout_width, &sl, slot);
                if y >= icon_r.top - 6.0 && y <= icon_r.bottom + 8.0 && x <= 48.0 {
                    let next_mute = !app_sessions[idx].muted;
                    app_sessions[idx].muted = next_mute;
                    set_app_audio_mute(&app_sessions[idx].key, next_mute);
                    self.render();
                    return;
                }
            }
            if let Some(req) = pending_route {
                self.pending_route_popover = Some(req);
                return;
            }
        }
        // 4. Output device click -> switch active playback device asynchronously
        if y >= sl.devices_start_y && y < sl.devices_end_y {
            let idx = ((y - sl.devices_start_y) / 32.0) as usize;
            if let Some(dev) = devices.get(idx) {
                let dev_id = dev.id.clone();
                for (i, d) in devices.iter_mut().enumerate() {
                    d.is_default = i == idx;
                }
                let off_lbl = self.lang.t("sound.spatial_off").to_string();
                let hwnd_raw = self.hwnd.0 as isize;
                let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
                submit_flyout_op(move || {
                    let _com = ComApartmentGuard::init_mta();
                    if set_default_audio_output_device(&dev_id) {
                        let snap = load_sound_snapshot(&off_lbl);
                        if let Ok(mut g) = SOUND_CACHED_SNAP.lock() {
                            *g = Some(snap.clone());
                        }
                        push_async_update_gen(
                            hwnd_raw,
                            session_gen,
                            FlyoutAsyncUpdate::Sound {
                                open_settings: false,
                                snap: Some(snap),
                            },
                        );
                    } else {
                        push_async_update_gen(
                            hwnd_raw,
                            session_gen,
                            FlyoutAsyncUpdate::Sound {
                                open_settings: true,
                                snap: None,
                            },
                        );
                    }
                });
                self.render();
            }
            return;
        }
        // 5. Input device click -> switch active capture device asynchronously
        if y >= sl.input_start_y && y < sl.input_end_y {
            let idx = ((y - sl.input_start_y) / 32.0) as usize;
            if let Some(dev) = input_devices.get(idx) {
                let dev_id = dev.id.clone();
                for (i, d) in input_devices.iter_mut().enumerate() {
                    d.is_default = i == idx;
                }
                let off_lbl = self.lang.t("sound.spatial_off").to_string();
                let hwnd_raw = self.hwnd.0 as isize;
                let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
                submit_flyout_op(move || {
                    let _com = ComApartmentGuard::init_mta();
                    if set_default_audio_input_device(&dev_id) {
                        let snap = load_sound_snapshot(&off_lbl);
                        if let Ok(mut g) = SOUND_CACHED_SNAP.lock() {
                            *g = Some(snap.clone());
                        }
                        push_async_update_gen(
                            hwnd_raw,
                            session_gen,
                            FlyoutAsyncUpdate::Sound {
                                open_settings: false,
                                snap: Some(snap),
                            },
                        );
                    } else {
                        push_async_update_gen(
                            hwnd_raw,
                            session_gen,
                            FlyoutAsyncUpdate::Sound {
                                open_settings: true,
                                snap: None,
                            },
                        );
                    }
                });
                self.render();
            }
            return;
        }
        // 6. Spatial Audio collapse toggle & item selection
        if sl.has_spatial {
            if rect_hit(sl.spatial_chevron, x, y)
                || (y >= sl.spatial_header_y - 4.0 && y <= sl.spatial_header_y + 22.0)
            {
                let next_spatial_collapsed = !SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed);
                SOUND_SPATIAL_COLLAPSED.store(next_spatial_collapsed, Ordering::Relaxed);
                let next_layout = compute_sound_layout_ex(
                    self.width,
                    app_sessions.len(),
                    sl.has_sys_first,
                    spatial_options.len(),
                    devices.len(),
                    input_devices.len(),
                    SOUND_APPS_COLLAPSED.load(Ordering::Relaxed),
                    next_spatial_collapsed,
                );
                self.resize_height_dip(next_layout.total_h);
                self.render();
                return;
            }
            if !SOUND_SPATIAL_COLLAPSED.load(Ordering::Relaxed)
                && y >= sl.spatial_start_y
                && y < sl.spatial_end_y
            {
                let idx = ((y - sl.spatial_start_y) / 30.0) as usize;
                if let Some(opt) = spatial_options.get(idx) {
                    let target_id = opt.id.clone();
                    for (i, o) in spatial_options.iter_mut().enumerate() {
                        o.is_active = i == idx;
                    }
                    let off_lbl = self.lang.t("sound.spatial_off").to_string();
                    let hwnd_raw = self.hwnd.0 as isize;
                    let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
                    submit_flyout_op(move || {
                        let _com = ComApartmentGuard::init_mta();
                        if set_spatial_audio_format(&target_id) {
                            let snap = load_sound_snapshot(&off_lbl);
                            if let Ok(mut g) = SOUND_CACHED_SNAP.lock() {
                                *g = Some(snap.clone());
                            }
                            push_async_update_gen(
                                hwnd_raw,
                                session_gen,
                                FlyoutAsyncUpdate::Sound {
                                    open_settings: false,
                                    snap: Some(snap),
                                },
                            );
                        } else {
                            push_async_update_gen(
                                hwnd_raw,
                                session_gen,
                                FlyoutAsyncUpdate::Sound {
                                    open_settings: true,
                                    snap: None,
                                },
                            );
                        }
                    });
                    self.render();
                }
            }
        }
    }
}
