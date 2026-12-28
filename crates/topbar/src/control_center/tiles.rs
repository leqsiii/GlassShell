//! Tile grid of the main page.

use super::*;

impl ControlCenterState {
    pub(super) unsafe fn render_tiles(
        &self,
        layout: &CcLayout,
        paint: &CcPaint,
        main_alpha: f32,
        page_t: f32,
        hw: CcHardwareFlags,
        clip: &D2D_RECT_F,
    ) {
        let CcPaint {
            shell_rad,
            ctx,
            t,
            a,
            text_c,
            accent_c,
            on_accent_c,
            text_sec_c,
            inactive_tile_fill,
            inactive_tile_border,
            split_div_inactive,
            font_label,
            lerp_c,
            scale_rect,
            ..
        } = *paint;
        if main_alpha > 0.01 && self.view == CcView::Main {
            let p_count = page_count_for_hw(&self.cc_cfg, hw);
            let gy = layout.panel_top + GRID_PAD_TOP;
            let page_span = self.width;
            let tile_rad = concentric_radius(shell_rad, 12.0); // 16 DIP at R_HERO=28
            let accent_top_c = D2D1_COLOR_F {
                r: (accent_c.r + (1.0 - accent_c.r) * 0.14).min(1.0),
                g: (accent_c.g + (1.0 - accent_c.g) * 0.14).min(1.0),
                b: (accent_c.b + (1.0 - accent_c.b) * 0.14).min(1.0),
                a: accent_c.a,
            };
            let blur = self
                .surface
                .push_motion_blur(-self.page_spring.velocity * self.width, 0.0);
            ctx.PushAxisAlignedClip(clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            for p_idx in 0..p_count {
                let dx = (p_idx as f32 - page_t) * page_span;
                if dx.abs() >= page_span * 1.05 {
                    continue;
                }
                let page_fade =
                    (1.0 - (p_idx as f32 - page_t).abs() * 0.65).clamp(0.0, 1.0) * main_alpha;
                ctx.SetTransform(&Matrix3x2::translation(dx, 0.0));
                let (_, page_tiles) = build_tiles_for_page(self.width, gy, &self.cc_cfg, hw, p_idx);
                for (primary, secondary, raw_btn_r, lbl_r) in page_tiles {
                    let hov_left = self.hovered_target == Some(primary);
                    let hov_right = secondary
                        .map(|s| self.hovered_target == Some(s))
                        .unwrap_or(false);
                    let is_hovered = hov_left || hov_right;
                    let pressed_this = is_hovered
                        && (self.pressed_target == Some(primary)
                            || secondary
                                .map(|s| self.pressed_target == Some(s))
                                .unwrap_or(false));
                    let btn_r = scale_rect(raw_btn_r, pressed_this);
                    let anim_f = Self::tile_anim_index(primary)
                        .map(|idx| self.tile_active_anim[idx].clamp(0.0, 1.0))
                        .unwrap_or(0.0);
                    let tile_rr = D2D1_ROUNDED_RECT {
                        rect: btn_r,
                        radiusX: tile_rad,
                        radiusY: tile_rad,
                    };

                    let top_fill = lerp_c(inactive_tile_fill, accent_top_c, anim_f);
                    let bot_fill = lerp_c(inactive_tile_fill, accent_c, anim_f);
                    let draw_top = D2D1_COLOR_F {
                        a: top_fill.a * page_fade,
                        ..top_fill
                    };
                    let draw_bot = D2D1_COLOR_F {
                        a: bot_fill.a * page_fade,
                        ..bot_fill
                    };
                    if let Ok(gb) = self.surface.get_or_create_vertical_gradient(
                        draw_top,
                        draw_bot,
                        btn_r.top,
                        btn_r.bottom,
                    ) {
                        ctx.FillRoundedRectangle(&tile_rr, &gb);
                    } else if let Ok(fb) = self.surface.get_or_create_brush(draw_bot) {
                        ctx.FillRoundedRectangle(&tile_rr, &fb);
                    }

                    let glow_left = self.hover_fade.borrow().level(primary);
                    let glow_right = secondary.map_or(0.0, |s| self.hover_fade.borrow().level(s));
                    for (left_half, glow) in [(true, glow_left), (false, glow_right)] {
                        let pressed_here = pressed_this && hov_left == left_half;
                        if glow <= 0.0 && !pressed_here {
                            continue;
                        }
                        let hi_c = if pressed_here {
                            t.press_shade(a * page_fade)
                        } else {
                            D2D1_COLOR_F {
                                r: 1.0,
                                g: 1.0,
                                b: 1.0,
                                a: (if anim_f > 0.5 {
                                    0.14
                                } else if t.dark {
                                    0.09
                                } else {
                                    0.22
                                }) * a
                                    * page_fade,
                            }
                        };
                        if let Ok(hi_b) = self.surface.get_or_create_brush(hi_c) {
                            let _glow = GfxSurface::with_brush_opacity(
                                &hi_b,
                                if pressed_here { 1.0 } else { glow },
                            );
                            if secondary.is_some() {
                                let mid = btn_r.left + (btn_r.right - btn_r.left) * 0.62;
                                let sub_r = if left_half {
                                    D2D_RECT_F {
                                        right: mid,
                                        ..btn_r
                                    }
                                } else {
                                    D2D_RECT_F { left: mid, ..btn_r }
                                };
                                if let Ok(clip_geom) =
                                    self.surface.get_or_create_rounded_rect_geometry(tile_rr)
                                {
                                    let mut lp = D2D1_LAYER_PARAMETERS1 {
                                        contentBounds: btn_r,
                                        geometricMask: std::mem::ManuallyDrop::new(Some(
                                            clip_geom.into(),
                                        )),
                                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                        maskTransform: Matrix3x2::identity(),
                                        opacity: 1.0,
                                        opacityBrush: std::mem::ManuallyDrop::new(None),
                                        layerOptions: D2D1_LAYER_OPTIONS1_NONE,
                                    };
                                    ctx.PushLayer(&lp, None);
                                    ctx.FillRectangle(&sub_r, &hi_b);
                                    ctx.PopLayer();
                                    std::mem::ManuallyDrop::drop(&mut lp.geometricMask);
                                }
                            } else {
                                ctx.FillRoundedRectangle(&tile_rr, &hi_b);
                            }
                        }
                    }

                    // Inactive subtle border vs active catchlight, plus cursor-tracked prism rim on hover!
                    if is_hovered && !pressed_this {
                        glass_gfx::draw_hover_glint_at(
                            &self.surface,
                            btn_r,
                            tile_rad,
                            D2D_POINT_2F {
                                x: self.cursor_dip.0 - dx,
                                y: self.cursor_dip.1,
                            },
                            t,
                            a * page_fade,
                        );
                    } else if anim_f < 0.95 {
                        if let Ok(bb) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                            a: inactive_tile_border.a * (1.0 - anim_f) * page_fade,
                            ..inactive_tile_border
                        }) {
                            ctx.DrawRoundedRectangle(&tile_rr, &bb, 0.9, None);
                        }
                    }

                    let fg_c = lerp_c(
                        D2D1_COLOR_F {
                            a: text_c.a * page_fade,
                            ..text_c
                        },
                        D2D1_COLOR_F {
                            a: on_accent_c.a * page_fade,
                            ..on_accent_c
                        },
                        anim_f,
                    );
                    let has_split = secondary.is_some();
                    let icon_cx = if has_split {
                        btn_r.left + (btn_r.right - btn_r.left) * 0.31
                    } else {
                        (btn_r.left + btn_r.right) * 0.5
                    };
                    let icon_cy = (btn_r.top + btn_r.bottom) * 0.5;

                    // Whisper-thin 1 DIP vertical split divider inside ALL inactive AND active split tiles!
                    if has_split {
                        let div_x = (btn_r.left + (btn_r.right - btn_r.left) * 0.62).round() + 0.5;
                        let div_c = lerp_c(
                            D2D1_COLOR_F {
                                a: split_div_inactive.a * page_fade,
                                ..split_div_inactive
                            },
                            D2D1_COLOR_F {
                                r: on_accent_c.r,
                                g: on_accent_c.g,
                                b: on_accent_c.b,
                                a: 0.25 * a * page_fade,
                            },
                            anim_f,
                        );
                        if let Ok(db) = self.surface.get_or_create_brush(div_c) {
                            ctx.DrawLine(
                                D2D_POINT_2F {
                                    x: div_x,
                                    y: icon_cy - 12.0,
                                },
                                D2D_POINT_2F {
                                    x: div_x,
                                    y: icon_cy + 12.0,
                                },
                                &db,
                                1.0,
                                None,
                            );
                        }
                        let chev_cx = btn_r.left + (btn_r.right - btn_r.left) * 0.81;
                        let _ = draw_vec_chevron_right(
                            &self.surface,
                            chev_cx,
                            icon_cy,
                            10.5,
                            D2D1_COLOR_F {
                                a: fg_c.a * 0.82,
                                ..fg_c
                            },
                        );
                    } else if matches!(
                        primary,
                        CcHitTarget::StudioEffects | CcHitTarget::Accessibility
                    ) {
                        let chev_cx = btn_r.right - 13.0;
                        let _ = draw_vec_chevron_right(
                            &self.surface,
                            chev_cx,
                            icon_cy,
                            9.5,
                            D2D1_COLOR_F {
                                a: fg_c.a * 0.72,
                                ..fg_c
                            },
                        );
                    }

                    match primary {
                        CcHitTarget::WifiToggle => {
                            if !self.snap.wifi_has_adapter {
                                let _ =
                                    draw_vec_ethernet(&self.surface, icon_cx, icon_cy, 15.5, fg_c);
                            } else {
                                let _ = draw_vec_wifi(&self.surface, icon_cx, icon_cy, 15.5, fg_c);
                            }
                        }
                        CcHitTarget::BtToggle => {
                            let _ = draw_vec_bluetooth(&self.surface, icon_cx, icon_cy, 15.0, fg_c);
                        }
                        CcHitTarget::StudioEffects => {
                            let _ = draw_vec_camera_sparkles(
                                &self.surface,
                                icon_cx - 6.0,
                                icon_cy,
                                15.0,
                                fg_c,
                            );
                        }
                        CcHitTarget::Airplane => {
                            let _ = draw_vec_airplane(&self.surface, icon_cx, icon_cy, 15.5, fg_c);
                        }
                        CcHitTarget::Accessibility => {
                            let _ = draw_vec_accessibility(
                                &self.surface,
                                icon_cx - 6.0,
                                icon_cy,
                                15.5,
                                fg_c,
                            );
                        }
                        CcHitTarget::EnergySaver => {
                            let _ = draw_vec_leaf(&self.surface, icon_cx, icon_cy, 15.0, fg_c);
                        }
                        CcHitTarget::NightLight => {
                            let _ = draw_vec_sun(&self.surface, icon_cx, icon_cy, 15.0, fg_c);
                        }
                        CcHitTarget::FocusDnd => {
                            let _ = draw_vec_moon(&self.surface, icon_cx, icon_cy, 14.5, fg_c);
                        }
                        CcHitTarget::Hotspot => {
                            let _ = draw_vec_hotspot(&self.surface, icon_cx, icon_cy, 15.0, fg_c);
                        }
                        CcHitTarget::Projection => {
                            let _ = draw_vec_projection_mode(
                                &self.surface,
                                icon_cx,
                                icon_cy,
                                15.0,
                                fg_c,
                                1,
                            );
                        }
                        CcHitTarget::ThemeToggle => {
                            let spin = self.theme_icon_spin.clamp(0.0, 1.0);
                            if spin > 0.001 {
                                let ease = 1.0 - (1.0 - spin).powi(2);
                                let angle_deg = (1.0 - ease) * 180.0;
                                let pulse = 1.0 + (spin * std::f32::consts::PI).sin() * 0.16;
                                let mut cur_xf = Matrix3x2::identity();
                                ctx.GetTransform(&mut cur_xf);
                                let scale_xf = Matrix3x2 {
                                    M11: pulse,
                                    M12: 0.0,
                                    M21: 0.0,
                                    M22: pulse,
                                    M31: 0.0,
                                    M32: 0.0,
                                };
                                let local = Matrix3x2::translation(-icon_cx, -icon_cy)
                                    * scale_xf
                                    * Matrix3x2::rotation(angle_deg, 0.0, 0.0)
                                    * Matrix3x2::translation(icon_cx, icon_cy);
                                ctx.SetTransform(&(local * cur_xf));
                                let _ = draw_vec_theme(&self.surface, icon_cx, icon_cy, 15.0, fg_c);
                                ctx.SetTransform(&cur_xf);
                            } else {
                                let _ = draw_vec_theme(&self.surface, icon_cx, icon_cy, 15.0, fg_c);
                            }
                        }
                        CcHitTarget::Awake => {
                            let _ = draw_vec_coffee(&self.surface, icon_cx, icon_cy, 15.5, fg_c);
                        }
                        _ => {}
                    }

                    // Centered caption below tile (100% i18n, zero hardcoded English strings!)
                    let caption: String = match primary {
                        CcHitTarget::WifiToggle => {
                            if !self.snap.wifi_has_adapter {
                                if self.snap.ethernet_connected {
                                    self.lang.t("wifi.ethernet").into()
                                } else {
                                    self.lang.t("cc.network").into()
                                }
                            } else if !self.snap.wifi_on {
                                self.lang.t("cc.wifi_off").into()
                            } else if !self.snap.wifi_ssid.is_empty() {
                                self.snap.wifi_ssid.clone()
                            } else {
                                self.lang.t("mod.wifi").into()
                            }
                        }
                        CcHitTarget::BtToggle => {
                            if !self.snap.bt_available {
                                self.lang.t("cc.no_bt").into()
                            } else if !self.snap.bt_on {
                                self.lang.t("cc.bt_off").into()
                            } else if let Some(ref dev) = self.snap.bt_connected_name {
                                dev.clone()
                            } else {
                                self.lang.t("mod.bluetooth").into()
                            }
                        }
                        CcHitTarget::StudioEffects => self.lang.t("cc.studio_effects").into(),
                        CcHitTarget::Airplane => self.lang.t("cc.airplane_mode").into(),
                        CcHitTarget::Accessibility => self.lang.t("cc.accessibility").into(),
                        CcHitTarget::EnergySaver => self.lang.t("cc.energy_saver").into(),
                        CcHitTarget::NightLight => self.lang.t("cc.night_light").into(),
                        CcHitTarget::FocusDnd => self.lang.t("cc.focus_dnd").into(),
                        CcHitTarget::Hotspot => self.lang.t("cc.hotspot").into(),
                        CcHitTarget::Projection => self.lang.t("cc.project").into(),
                        CcHitTarget::ThemeToggle => {
                            if t.dark {
                                self.lang.t("cc.theme_dark").into()
                            } else {
                                self.lang.t("cc.theme_light").into()
                            }
                        }
                        CcHitTarget::Awake => self.lang.t("cc.keep_awake").into(),
                        _ => String::new(),
                    };
                    let cw: Vec<u16> = caption.encode_utf16().collect();
                    let cap_hi = (anim_f.max(if is_hovered { 0.85 } else { 0.0 })).clamp(0.0, 1.0);
                    let base_cap = lerp_c(text_sec_c, text_c, cap_hi);
                    let cap_c = D2D1_COLOR_F {
                        a: base_cap.a * page_fade,
                        ..base_cap
                    };
                    if let Ok(cb) = self.surface.get_or_create_brush(cap_c) {
                        ctx.DrawText(
                            &cw,
                            font_label,
                            &lbl_r,
                            &cb,
                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                            DWRITE_MEASURING_MODE_NATURAL,
                        );
                    }
                }
            }
            ctx.SetTransform(&Matrix3x2::identity());
            ctx.PopAxisAlignedClip();
            drop(blur);

            // Page dots under the tiles: they stand still, so they stay out of the blur.
            ctx.PushAxisAlignedClip(clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            for &(p_idx, dr) in &layout.pager_dots {
                let mark = glass_gfx::StateMark::page(
                    (1.0 - (p_idx as f32 - page_t).abs()).max(0.0),
                    self.hovered_target == Some(CcHitTarget::PageDot(p_idx)),
                );
                let (x, y) = ((dr.left + dr.right) * 0.5, (dr.top + dr.bottom) * 0.5);
                if let Err(e) =
                    glass_gfx::draw_state_mark(&self.surface, x, y, mark, t, a * main_alpha)
                {
                    glass_core::logging::log_msg(
                        glass_core::LogLevel::Warn,
                        "control_center",
                        &format!("Cannot draw page dot: {e}"),
                    );
                }
            }
            ctx.PopAxisAlignedClip();
        }
    }
}
