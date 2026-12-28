//! Pages inside the panel: Night Light, accessibility, camera and edit mode.

use super::*;

impl ControlCenterState {
    pub(super) unsafe fn render_subview(
        &self,
        layout: &CcLayout,
        paint: &CcPaint,
        sub_alpha: f32,
        hw: CcHardwareFlags,
        view_t: f32,
    ) {
        let CcPaint {
            ctx,
            t,
            a,
            rtl,
            txt_scale,
            tile_hover_c,
            text_c,
            muted_c,
            accent_c,
            inactive_tile_fill,
            circle_btn_fill,
            circle_btn_border,
            font_title,
            font_sub,
            font_label,
            font_badge,
            draw_pill_switch,
            ..
        } = *paint;
        let active_subview = if self.view != CcView::Main {
            self.view
        } else {
            self.last_subview
        };
        if sub_alpha > 0.01
            && matches!(
                active_subview,
                CcView::Accessibility
                    | CcView::StudioEffects
                    | CcView::NightLight
                    | CcView::Customize
            )
        {
            let sub_slide_x = (1.0 - view_t) * (self.width * SUBPAGE_SLIDE_SHARE);
            ctx.SetTransform(&Matrix3x2::translation(sub_slide_x, 0.0));
            let sub_text_c = D2D1_COLOR_F {
                a: text_c.a * sub_alpha,
                ..text_c
            };
            let sub_muted_c = D2D1_COLOR_F {
                a: muted_c.a * sub_alpha,
                ..muted_c
            };

            if active_subview == CcView::Customize {
                let (back_r, reset_r, hdr_bot, c_rows, total_items, vis_items, _) =
                    customize_subview_layout(
                        self.width,
                        layout.panel_top,
                        &self.cc_cfg,
                        hw,
                        self.lang,
                        self.customize_scroll,
                    );
                // Circular 28x28 Back button (`‹`)
                let back_hov = self.hovered_target == Some(CcHitTarget::CustomizeBack);
                let back_col = if back_hov {
                    D2D1_COLOR_F {
                        a: tile_hover_c.a * sub_alpha,
                        ..tile_hover_c
                    }
                } else {
                    D2D1_COLOR_F {
                        a: circle_btn_fill.a * sub_alpha,
                        ..circle_btn_fill
                    }
                };
                if let Ok(bb) = self.surface.get_or_create_brush(back_col) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: (back_r.left + back_r.right) * 0.5,
                                y: (back_r.top + back_r.bottom) * 0.5,
                            },
                            radiusX: 14.0,
                            radiusY: 14.0,
                        },
                        &bb,
                    );
                }
                if let Ok(brb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                    a: circle_btn_border.a * sub_alpha,
                    ..circle_btn_border
                }) {
                    ctx.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: (back_r.left + back_r.right) * 0.5,
                                y: (back_r.top + back_r.bottom) * 0.5,
                            },
                            radiusX: 13.5,
                            radiusY: 13.5,
                        },
                        &brb,
                        0.85,
                        None,
                    );
                }
                let _ = draw_vec_chevron_left(
                    &self.surface,
                    (back_r.left + back_r.right) * 0.5,
                    (back_r.top + back_r.bottom) * 0.5,
                    12.0,
                    sub_text_c,
                );
                let hdr_txt = self.lang.t("cc.edit_controls");
                let hw_u: Vec<u16> = hdr_txt.encode_utf16().collect();
                if let Ok(tb) = self.surface.get_or_create_brush(sub_text_c) {
                    ctx.DrawText(
                        &hw_u,
                        font_title,
                        &D2D_RECT_F {
                            left: back_r.right + 10.0,
                            top: back_r.top,
                            right: reset_r.left - 8.0,
                            bottom: back_r.bottom,
                        },
                        &tb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                // Header secondary Reset pill
                let rst_hov = self.hovered_target == Some(CcHitTarget::CustomizeReset);
                let rst_col = if rst_hov {
                    D2D1_COLOR_F {
                        a: tile_hover_c.a * sub_alpha,
                        ..tile_hover_c
                    }
                } else {
                    D2D1_COLOR_F {
                        a: circle_btn_fill.a * sub_alpha,
                        ..circle_btn_fill
                    }
                };
                let rst_rr = D2D1_ROUNDED_RECT {
                    rect: reset_r,
                    radiusX: (reset_r.bottom - reset_r.top) * 0.5,
                    radiusY: (reset_r.bottom - reset_r.top) * 0.5,
                };
                if let Ok(rb) = self.surface.get_or_create_brush(rst_col) {
                    ctx.FillRoundedRectangle(&rst_rr, &rb);
                }
                if let Ok(rbb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                    a: circle_btn_border.a * sub_alpha,
                    ..circle_btn_border
                }) {
                    ctx.DrawRoundedRectangle(&rst_rr, &rbb, 0.85, None);
                }
                let rst_w: Vec<u16> = self.lang.t("common.reset").encode_utf16().collect();
                if let Ok(tb) = self.surface.get_or_create_brush(sub_text_c) {
                    ctx.DrawText(
                        &rst_w,
                        font_badge,
                        &reset_r,
                        &tb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                draw_hairline_h(&self.surface, 0.0, self.width, hdr_bot, t, a * sub_alpha);

                for (row_i, row) in c_rows.iter().enumerate() {
                    let rr = row.row_rect;
                    if row_i > 0 {
                        draw_hairline_h(
                            &self.surface,
                            OUTER_PAD,
                            self.width - OUTER_PAD,
                            rr.top,
                            t,
                            a * sub_alpha,
                        );
                    }
                    let is_add = matches!(row.kind, CcCustomizeRowKind::AddApp);
                    let dragging_this = match (row.kind, self.drag_target) {
                        (CcCustomizeRowKind::Tile { idx, .. }, CcDragTarget::CustomizeTile(di)) => {
                            idx == di
                        }
                        _ => false,
                    };
                    let row_hov = match row.kind {
                        CcCustomizeRowKind::Tile { idx, .. } => {
                            self.hovered_target == Some(CcHitTarget::CustomizeToggleTile(idx))
                                || self.hovered_target == Some(CcHitTarget::CustomizeGrip(idx))
                        }
                        CcCustomizeRowKind::AddApp => {
                            self.hovered_target == Some(CcHitTarget::AddCustomApp)
                        }
                        CcCustomizeRowKind::CustomApp { app_idx, .. } => {
                            self.hovered_target == Some(CcHitTarget::CustomizeRemoveApp(app_idx))
                        }
                    };
                    if dragging_this || row_hov || is_add {
                        let bg_col = if is_add {
                            D2D1_COLOR_F {
                                a: (if row_hov { 0.28 } else { 0.16 }) * a * sub_alpha,
                                ..accent_c
                            }
                        } else if dragging_this {
                            D2D1_COLOR_F {
                                a: 0.22 * a * sub_alpha,
                                ..accent_c
                            }
                        } else {
                            D2D1_COLOR_F {
                                a: tile_hover_c.a * 0.55 * sub_alpha,
                                ..tile_hover_c
                            }
                        };
                        if let Ok(rb) = self.surface.get_or_create_brush(bg_col) {
                            ctx.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: D2D_RECT_F {
                                        left: rr.left - 4.0,
                                        top: rr.top + 2.0,
                                        right: rr.right + 4.0,
                                        bottom: rr.bottom - 2.0,
                                    },
                                    radiusX: t.radii.control,
                                    radiusY: t.radii.control,
                                },
                                &rb,
                            );
                        }
                    }
                    match row.kind {
                        CcCustomizeRowKind::Tile {
                            idx: _,
                            visible,
                            grip_rect,
                            toggle_rect,
                        } => {
                            let grip_c = if dragging_this { accent_c } else { sub_muted_c };
                            let _ = draw_vec_drag_grip(
                                &self.surface,
                                (grip_rect.left + grip_rect.right) * 0.5 - 2.0,
                                (rr.top + rr.bottom) * 0.5,
                                14.0,
                                grip_c,
                            );
                            let lw: Vec<u16> = row.label.encode_utf16().collect();
                            if let Ok(tb) = self.surface.get_or_create_brush(if visible {
                                sub_text_c
                            } else {
                                sub_muted_c
                            }) {
                                ctx.DrawText(
                                    &lw,
                                    font_sub,
                                    &D2D_RECT_F {
                                        left: grip_rect.right,
                                        top: rr.top,
                                        right: toggle_rect.left - 6.0,
                                        bottom: rr.bottom,
                                    },
                                    &tb,
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                    DWRITE_MEASURING_MODE_NATURAL,
                                );
                            }
                            draw_pill_switch(
                                &row.label,
                                D2D_RECT_F {
                                    left: toggle_rect.left,
                                    top: rr.top,
                                    right: rr.right + 26.0,
                                    bottom: rr.bottom,
                                },
                                visible,
                                a * sub_alpha,
                            );
                        }
                        CcCustomizeRowKind::AddApp => {
                            let txt = format!("+ {}", row.label);
                            draw_symbol_text(
                                &self.surface,
                                &txt,
                                font_label,
                                rr,
                                13.0,
                                sub_text_c,
                                true,
                                self.lang.is_rtl(),
                            );
                        }
                        CcCustomizeRowKind::CustomApp {
                            app_idx,
                            remove_rect,
                        } => {
                            let mut text_left = rr.left + 6.0;
                            if let Some(Some(bmp)) = self.custom_app_icons.get(app_idx) {
                                let ir = D2D_RECT_F {
                                    left: rr.left + 4.0,
                                    top: (rr.top + rr.bottom) * 0.5 - 9.0,
                                    right: rr.left + 22.0,
                                    bottom: (rr.top + rr.bottom) * 0.5 + 9.0,
                                };
                                ctx.DrawBitmap(
                                    &bmp.bitmap,
                                    Some(&ir),
                                    a * sub_alpha,
                                    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                    None,
                                    None,
                                );
                                text_left = ir.right + 8.0;
                            }
                            let lw: Vec<u16> = row.label.encode_utf16().collect();
                            if let Ok(tb) = self.surface.get_or_create_brush(sub_text_c) {
                                ctx.DrawText(
                                    &lw,
                                    font_sub,
                                    &D2D_RECT_F {
                                        left: text_left,
                                        top: rr.top,
                                        right: remove_rect.left - 4.0,
                                        bottom: rr.bottom,
                                    },
                                    &tb,
                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                    DWRITE_MEASURING_MODE_NATURAL,
                                );
                            }
                            let rcx = (remove_rect.left + remove_rect.right) * 0.5;
                            let rcy = (remove_rect.top + remove_rect.bottom) * 0.5;
                            let rm_col = if row_hov {
                                color_with_alpha(t.danger, a * sub_alpha)
                            } else {
                                sub_muted_c
                            };
                            if let Ok(xb) = self.surface.get_or_create_brush(rm_col) {
                                ctx.DrawLine(
                                    D2D_POINT_2F {
                                        x: rcx - 3.5,
                                        y: rcy - 3.5,
                                    },
                                    D2D_POINT_2F {
                                        x: rcx + 3.5,
                                        y: rcy + 3.5,
                                    },
                                    &xb,
                                    1.4,
                                    None,
                                );
                                ctx.DrawLine(
                                    D2D_POINT_2F {
                                        x: rcx + 3.5,
                                        y: rcy - 3.5,
                                    },
                                    D2D_POINT_2F {
                                        x: rcx - 3.5,
                                        y: rcy + 3.5,
                                    },
                                    &xb,
                                    1.4,
                                    None,
                                );
                            }
                        }
                    }
                }

                // Thin subtle scroll bar only when custom apps push past 12 rows
                if total_items > vis_items && vis_items > 0 {
                    let track_top = hdr_bot + 8.0;
                    let track_bot = layout.footer_divider_y - 8.0;
                    let track_h = (track_bot - track_top).max(20.0);
                    let frac = vis_items as f32 / total_items as f32;
                    let thumb_h = (track_h * frac).max(20.0);
                    let max_scroll = total_items.saturating_sub(vis_items).max(1) as f32;
                    let prog = (self.customize_scroll as f32 / max_scroll).clamp(0.0, 1.0);
                    let ty = track_top + (track_h - thumb_h) * prog;
                    if let Ok(sb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                        a: muted_c.a * 0.50 * sub_alpha,
                        ..muted_c
                    }) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: self.width - 6.0,
                                    top: ty,
                                    right: self.width - 3.0,
                                    bottom: ty + thumb_h,
                                },
                                radiusX: 1.5,
                                radiusY: 1.5,
                            },
                            &sb,
                        );
                    }
                }
                ctx.SetTransform(&Matrix3x2::identity());
            } else {
                let (back_r, gear_opt, hdr_bot, rows, _) =
                    subview_rows_for(self.width, layout.panel_top, active_subview);

                let back_ht = match active_subview {
                    CcView::Accessibility => CcHitTarget::A11yBack,
                    CcView::StudioEffects => CcHitTarget::StudioBack,
                    _ => CcHitTarget::NlBack,
                };
                let back_hov = self.hovered_target == Some(back_ht);
                let back_col = if back_hov {
                    D2D1_COLOR_F {
                        a: tile_hover_c.a * sub_alpha,
                        ..tile_hover_c
                    }
                } else {
                    D2D1_COLOR_F {
                        a: circle_btn_fill.a * sub_alpha,
                        ..circle_btn_fill
                    }
                };
                if let Ok(bb) = self.surface.get_or_create_brush(back_col) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: (back_r.left + back_r.right) * 0.5,
                                y: (back_r.top + back_r.bottom) * 0.5,
                            },
                            radiusX: 14.0,
                            radiusY: 14.0,
                        },
                        &bb,
                    );
                }
                if let Ok(brb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                    a: circle_btn_border.a * sub_alpha,
                    ..circle_btn_border
                }) {
                    ctx.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: (back_r.left + back_r.right) * 0.5,
                                y: (back_r.top + back_r.bottom) * 0.5,
                            },
                            radiusX: 13.5,
                            radiusY: 13.5,
                        },
                        &brb,
                        0.85,
                        None,
                    );
                }
                let _ = draw_vec_chevron_left(
                    &self.surface,
                    (back_r.left + back_r.right) * 0.5,
                    (back_r.top + back_r.bottom) * 0.5,
                    12.0,
                    sub_text_c,
                );
                let header_title = match active_subview {
                    CcView::Accessibility => self.lang.t("cc.a11y_title"),
                    CcView::StudioEffects => self.lang.t("cc.studio_title"),
                    _ => self.lang.t("cc.night_light"),
                };
                let title_w: Vec<u16> = header_title.encode_utf16().collect();
                let title_right = if active_subview == CcView::NightLight {
                    self.width - OUTER_PAD - 84.0
                } else {
                    self.width - OUTER_PAD - 36.0
                };
                if let Ok(tb) = self.surface.get_or_create_brush(sub_text_c) {
                    ctx.DrawText(
                        &title_w,
                        font_title,
                        &D2D_RECT_F {
                            left: back_r.right + 10.0,
                            top: back_r.top,
                            right: title_right,
                            bottom: back_r.bottom,
                        },
                        &tb,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }

                // Header hollow Settings gear (`⚙`) moving legacy bottom links into unified chrome!
                if let Some((gear_ht, gr)) = gear_opt {
                    let g_hov = self.hovered_target == Some(gear_ht);
                    let g_col = if g_hov {
                        D2D1_COLOR_F {
                            a: tile_hover_c.a * sub_alpha,
                            ..tile_hover_c
                        }
                    } else {
                        D2D1_COLOR_F {
                            a: circle_btn_fill.a * sub_alpha,
                            ..circle_btn_fill
                        }
                    };
                    if let Ok(gb) = self.surface.get_or_create_brush(g_col) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: (gr.left + gr.right) * 0.5,
                                    y: (gr.top + gr.bottom) * 0.5,
                                },
                                radiusX: 14.0,
                                radiusY: 14.0,
                            },
                            &gb,
                        );
                    }
                    if let Ok(grb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                        a: circle_btn_border.a * sub_alpha,
                        ..circle_btn_border
                    }) {
                        ctx.DrawEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: (gr.left + gr.right) * 0.5,
                                    y: (gr.top + gr.bottom) * 0.5,
                                },
                                radiusX: 13.5,
                                radiusY: 13.5,
                            },
                            &grb,
                            0.85,
                            None,
                        );
                    }
                    let _ = draw_vec_gear(
                        &self.surface,
                        (gr.left + gr.right) * 0.5,
                        (gr.top + gr.bottom) * 0.5,
                        13.5,
                        if g_hov { sub_text_c } else { sub_muted_c },
                    );
                }
                draw_hairline_h(&self.surface, 0.0, self.width, hdr_bot, t, a * sub_alpha);

                if active_subview == CcView::NightLight {
                    for &(ht, rr) in &rows {
                        let hov = self.hovered_target == Some(ht);
                        match ht {
                            CcHitTarget::NlToggle => {
                                draw_pill_switch(
                                    "night_light",
                                    D2D_RECT_F {
                                        left: rr.left,
                                        top: rr.top,
                                        right: rr.right + 26.0,
                                        bottom: rr.bottom,
                                    },
                                    self.snap.night_light_enabled,
                                    a * sub_alpha,
                                );
                            }
                            CcHitTarget::NlStrengthSlider => {
                                let pct = (self.nl_strength_disp * 100.0).round() as u32;
                                let kelvin = self.snap.night_light_kelvin;
                                let cap_left = self.lang.t("cc.nl_warmth");
                                let cap_right = if self.snap.night_light_enabled {
                                    format!("{pct}% · {kelvin}K")
                                } else {
                                    self.lang.t("common.off").to_string()
                                };
                                let clw: Vec<u16> = cap_left.encode_utf16().collect();
                                if let Ok(mb) = self.surface.get_or_create_brush(sub_muted_c) {
                                    ctx.DrawText(
                                        &clw,
                                        font_sub,
                                        &D2D_RECT_F {
                                            left: rr.left + 2.0,
                                            top: rr.top - 22.0,
                                            right: rr.left + 150.0,
                                            bottom: rr.top - 4.0,
                                        },
                                        &mb,
                                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                        DWRITE_MEASURING_MODE_NATURAL,
                                    );
                                }
                                let val_col = if self.snap.night_light_enabled {
                                    sub_text_c
                                } else {
                                    sub_muted_c
                                };
                                self.surface.draw_tabular_line(
                                    &cap_right,
                                    glass_core::T_CAPTION * txt_scale,
                                    FontWeight::Medium,
                                    TextAlign::Trailing,
                                    rtl,
                                    D2D_RECT_F {
                                        left: rr.left + 140.0,
                                        top: rr.top - 22.0,
                                        right: rr.right - 2.0,
                                        bottom: rr.top - 4.0,
                                    },
                                    val_col,
                                );
                                draw_glass_warmth_slider(
                                    &self.surface,
                                    rr,
                                    self.nl_strength_disp,
                                    self.snap.night_light_enabled,
                                    t,
                                    a * sub_alpha,
                                );
                            }
                            CcHitTarget::NlPresetSubtle
                            | CcHitTarget::NlPresetBalanced
                            | CcHitTarget::NlPresetWarm => {
                                let (preset_val, lbl) = match ht {
                                    CcHitTarget::NlPresetSubtle => {
                                        (0.30_f32, self.lang.t("cc.nl_soft"))
                                    }
                                    CcHitTarget::NlPresetBalanced => {
                                        (0.55_f32, self.lang.t("cc.nl_balanced"))
                                    }
                                    _ => (0.85_f32, self.lang.t("cc.nl_warm")),
                                };
                                let selected = self.snap.night_light_enabled
                                    && (self.snap.night_light_strength - preset_val).abs() < 0.08;
                                let pill_col = if selected {
                                    D2D1_COLOR_F {
                                        a: 0.22 * a * sub_alpha,
                                        ..accent_c
                                    }
                                } else if hov {
                                    D2D1_COLOR_F {
                                        a: tile_hover_c.a * sub_alpha,
                                        ..tile_hover_c
                                    }
                                } else {
                                    D2D1_COLOR_F {
                                        a: inactive_tile_fill.a * sub_alpha,
                                        ..inactive_tile_fill
                                    }
                                };
                                let pill_rr = D2D1_ROUNDED_RECT {
                                    rect: rr,
                                    radiusX: 16.0,
                                    radiusY: 16.0,
                                };
                                if let Ok(pb) = self.surface.get_or_create_brush(pill_col) {
                                    ctx.FillRoundedRectangle(&pill_rr, &pb);
                                }
                                if selected {
                                    if let Ok(rb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                                        a: 0.50 * a * sub_alpha,
                                        ..accent_c
                                    }) {
                                        ctx.DrawRoundedRectangle(&pill_rr, &rb, 1.2, None);
                                    }
                                }
                                let lw: Vec<u16> = lbl.encode_utf16().collect();
                                if let Ok(tb) = self.surface.get_or_create_brush(sub_text_c) {
                                    ctx.DrawText(
                                        &lw,
                                        font_label,
                                        &rr,
                                        &tb,
                                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                        DWRITE_MEASURING_MODE_NATURAL,
                                    );
                                }
                            }
                            _ => {}
                        }
                    }
                } else {
                    for (row_i, &(ht, rr)) in rows.iter().enumerate() {
                        if row_i > 0 {
                            draw_hairline_h(
                                &self.surface,
                                OUTER_PAD,
                                self.width - OUTER_PAD,
                                rr.top,
                                t,
                                a * sub_alpha,
                            );
                        }
                        let hov = self.hovered_target == Some(ht);
                        if hov {
                            if let Ok(rb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                                a: tile_hover_c.a * 0.65 * sub_alpha,
                                ..tile_hover_c
                            }) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: D2D_RECT_F {
                                            left: rr.left - 4.0,
                                            top: rr.top + 2.0,
                                            right: rr.right + 4.0,
                                            bottom: rr.bottom - 2.0,
                                        },
                                        radiusX: t.radii.control,
                                        radiusY: t.radii.control,
                                    },
                                    &rb,
                                );
                            }
                        }
                        let label = match ht {
                            CcHitTarget::A11yMagnifier => self.lang.t("cc.a11y_magnifier"),
                            CcHitTarget::A11yColorFilters => self.lang.t("cc.a11y_color_filters"),
                            CcHitTarget::A11yCaptions => self.lang.t("cc.a11y_captions"),
                            CcHitTarget::A11yHighContrast => self.lang.t("cc.a11y_high_contrast"),
                            CcHitTarget::A11yNarrator => self.lang.t("cc.a11y_narrator"),
                            CcHitTarget::A11yOsk => self.lang.t("cc.a11y_osk"),
                            CcHitTarget::StudioMicMute => self.lang.t("cc.studio_mic_active"),
                            _ => self.lang.t("cc.studio_open_camera"),
                        };
                        let toggle_state = match ht {
                            CcHitTarget::A11yMagnifier => Some(self.snap.a11y_magnifier),
                            CcHitTarget::A11yColorFilters => Some(self.snap.color_filters_enabled),
                            CcHitTarget::A11yCaptions => Some(self.snap.a11y_captions),
                            CcHitTarget::A11yHighContrast => Some(self.snap.a11y_high_contrast),
                            CcHitTarget::A11yNarrator => Some(self.snap.a11y_narrator),
                            CcHitTarget::A11yOsk => Some(self.snap.a11y_osk),
                            CcHitTarget::StudioMicMute => Some(!self.snap.mic_muted),
                            _ => None,
                        };
                        let lw: Vec<u16> = label.encode_utf16().collect();
                        if let Ok(tb) = self.surface.get_or_create_brush(sub_text_c) {
                            ctx.DrawText(
                                &lw,
                                font_sub,
                                &D2D_RECT_F {
                                    left: rr.left + 4.0,
                                    top: rr.top,
                                    right: rr.right
                                        - if toggle_state.is_some() { 54.0 } else { 22.0 },
                                    bottom: rr.bottom,
                                },
                                &tb,
                                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                DWRITE_MEASURING_MODE_NATURAL,
                            );
                        }
                        if let Some(on) = toggle_state {
                            draw_pill_switch(
                                label,
                                D2D_RECT_F {
                                    left: rr.left,
                                    top: rr.top,
                                    right: rr.right + 26.0,
                                    bottom: rr.bottom,
                                },
                                on,
                                a * sub_alpha,
                            );
                        } else {
                            let _ = draw_vec_chevron_right(
                                &self.surface,
                                rr.right - 8.0,
                                (rr.top + rr.bottom) * 0.5,
                                9.5,
                                sub_muted_c,
                            );
                        }
                    }
                }
                ctx.SetTransform(&Matrix3x2::identity());
            }
        }
    }
}
