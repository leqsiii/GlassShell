//! Draws the Top Bar.

use super::*;

impl TopBarState {
    pub(super) fn render(&mut self) {
        self.render_full(false);
    }

    /// Paints the whole bar. `keep_base` also keeps a snapshot for [`Self::render_eq_only`].
    pub(super) fn render_full(&mut self, keep_base: bool) {
        self.eq_base = None;
        if self.shell_suspended {
            return;
        }
        if self.edit_mode {
            self.render_edit_mode();
            return;
        }
        if self.bar_window_hidden || !self.config.topbar.enabled {
            return;
        }
        self.follow_media_pill();
        self.redraw_requested = false;
        if self.last_audio_viz_on {
            self.painted_eq = self.current_eq_paint(&audio_viz_frame());
        }
        let light_surface_now = self.cur_light_blend > 0.5;
        self.ensure_tray_icons_loaded(light_surface_now);
        self.sync_backdrop_visibility();
        self.sync_notch_geometry();
        if self.config.topbar.glass_island_enabled {
            self.notch.refresh_camera_async_if_stale();
        }

        self.zones.clear();
        self.eq_slots.clear();
        let (dark_tok, light_tok, tokens) = self.cached_dark_light_tokens();
        let ctx = &self.surface.d2d_ctx;
        let h = self.height_dip;
        let w = self.width_dip;
        // Proportional scale factor: changing TopBar height smoothly scales all typography,
        // icons, clock, badges, and paddings harmoniously in macOS style.
        let s = (h / 28.0).clamp(0.84, 1.75);

        let surface_style = self.compute_surface_style();
        let solid_adapted = !surface_style.draw_glass_sheen;
        let bg_c = D2D1_COLOR_F {
            r: self.cur_bg[0],
            g: self.cur_bg[1],
            b: self.cur_bg[2],
            a: self.cur_bg[3],
        };
        let lb = self.cur_light_blend;
        let light_surface = lb > 0.5;
        let status_tok = if light_surface { light_tok } else { dark_tok };

        let frame = self.surface.begin_frame_guard();

        unsafe {
            let light_ink = [
                LIGHT_INK_RGB[0] as f32 / 255.0,
                LIGHT_INK_RGB[1] as f32 / 255.0,
                LIGHT_INK_RGB[2] as f32 / 255.0,
                0.96,
            ];
            let text_c = blend_rgba([0.98, 0.99, 1.0, 0.94], light_ink, lb);
            let muted_c = blend_rgba([0.94, 0.95, 0.98, 0.68], [0.047, 0.055, 0.071, 0.64], lb);
            let tok_rgba = |c: D2D1_COLOR_F| [c.r, c.g, c.b, c.a];
            let pill_c = blend_rgba(
                tok_rgba(dark_tok.pill_glass_bg),
                tok_rgba(light_tok.pill_glass_bg),
                lb,
            );
            let accent_c = color_with_alpha(tokens.accent, 0.96);
            let white_c = D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.98,
            };
            let rtl = self.lang.is_rtl();
            let ts = tokens.text_scale.clamp(0.88, 1.25);

            let Ok(bg_b) = self.surface.get_or_create_brush(bg_c) else {
                return;
            };
            let Ok(text_b) = self.surface.get_or_create_brush(text_c) else {
                return;
            };
            let Ok(muted_b) = self.surface.get_or_create_brush(muted_c) else {
                return;
            };
            let Ok(pill_b) = self.surface.get_or_create_brush(pill_c) else {
                return;
            };
            let Ok(accent_b) = self.surface.get_or_create_brush(accent_c) else {
                return;
            };
            let Ok(white_b) = self.surface.get_or_create_brush(white_c) else {
                return;
            };

            let scale_q = (s * 100.0).round() as u16;
            let ts_q = (ts * 100.0).round() as u16;
            let gfx_gen = self.surface.generation();
            let need_fonts = self
                .cached_fonts
                .as_ref()
                .map(|f| {
                    f.gfx_gen != gfx_gen || f.scale_q != scale_q || f.ts_q != ts_q || f.rtl != rtl
                })
                .unwrap_or(true);
            if need_fonts {
                let (Ok(bold), Ok(reg), Ok(menu_center), Ok(clock_center), Ok(badge), Ok(media)) = (
                    self.surface.create_font_ex(
                        glass_core::T_BODY * s * ts,
                        FontWeight::SemiBold,
                        TextAlign::Leading,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        glass_core::T_BODY * s * ts,
                        FontWeight::Medium,
                        TextAlign::Leading,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        glass_core::T_BODY * s * ts,
                        FontWeight::Medium,
                        TextAlign::Center,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        glass_core::T_BODY * s * ts,
                        FontWeight::Medium,
                        TextAlign::Center,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        glass_core::T_CAPTION * s * ts,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        rtl,
                    ),
                    self.surface.create_font_ex(
                        glass_core::T_SECONDARY * s * ts,
                        FontWeight::Medium,
                        TextAlign::Leading,
                        rtl,
                    ),
                ) else {
                    return;
                };
                self.cached_fonts = Some(CachedBarFonts {
                    gfx_gen,
                    scale_q,
                    ts_q,
                    rtl,
                    bold,
                    reg,
                    menu_center,
                    clock_center,
                    badge,
                    media,
                });
            }
            let Some(ref cf) = self.cached_fonts else {
                return;
            };
            let font_bold = cf.bold.clone();
            let font_reg = cf.reg.clone();
            let font_menu_center = cf.menu_center.clone();
            let font_clock_center = cf.clock_center.clone();
            let font_badge = cf.badge.clone();
            let font_media = cf.media.clone();

            let bar_rect = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: w,
                bottom: h,
            };
            let mut drew_glass_grad = false;
            if surface_style.draw_glass_sheen {
                let top_bg = D2D1_COLOR_F {
                    r: (bg_c.r + (1.0 - bg_c.r) * 0.04).min(1.0),
                    g: (bg_c.g + (1.0 - bg_c.g) * 0.04).min(1.0),
                    b: (bg_c.b + (1.0 - bg_c.b) * 0.04).min(1.0),
                    a: (bg_c.a * 1.05).min(0.95),
                };
                if let Ok(gb) = self
                    .surface
                    .get_or_create_vertical_gradient(top_bg, bg_c, 0.0, h)
                {
                    ctx.FillRectangle(&bar_rect, &gb);
                    drew_glass_grad = true;
                }
            }
            if !drew_glass_grad {
                if solid_adapted && bg_c.a >= 0.999 {
                    ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
                    ctx.FillRectangle(&bar_rect, &bg_b);
                    ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
                } else {
                    ctx.FillRectangle(&bar_rect, &bg_b);
                }
            }
            let light = self.cursor_light.value.clamp(0.0, 1.0);
            if light > 0.004 && surface_style.draw_glass_sheen {
                glass_gfx::draw_cursor_light(
                    &self.surface,
                    bar_rect,
                    D2D_POINT_2F {
                        x: self.cursor_light_x.value,
                        y: h * 0.35,
                    },
                    &tokens,
                    light,
                );
            }

            // Active pressed pill behind currently open non-capsule popover or flyout
            let bar_inset_y = (3.5 * s).clamp(2.4, 6.0);
            let bar_pill_h = (h - bar_inset_y * 2.0).max(8.0);
            let bar_r_pill = (bar_pill_h * 0.5).max(4.0);
            let active_inline = self
                .active_zone_kind
                .as_ref()
                .map(|k| k.uses_inline_capsule_state())
                .unwrap_or(false);
            if !active_inline {
                if let Some((al, ar)) = self.active_zone_rect {
                    let active_c = color_with_alpha(tokens.accent_soft, 0.76);
                    if let Ok(active_b) = self.surface.get_or_create_brush(active_c) {
                        let (nl, nr) = normalize_bar_pill_span(al, ar, w, bar_pill_h);
                        let pill_rect = D2D_RECT_F {
                            left: nl,
                            top: bar_inset_y,
                            right: nr,
                            bottom: h - bar_inset_y,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: pill_rect,
                                radiusX: bar_r_pill,
                                radiusY: bar_r_pill,
                            },
                            &active_b,
                        );
                    }
                }
            }

            // Tactile pointer-down press feedback on standard TopBar items (capsule modules render inline)
            let pressed_inline = self
                .pressed_zone_kind
                .as_ref()
                .map(|k| k.uses_inline_capsule_state())
                .unwrap_or(false);
            if !pressed_inline {
                if let Some((pl, pr)) = self.pressed_zone_bounds {
                    let pressed_c = blend_rgba([1.0, 1.0, 1.0, 0.22], [0.0, 0.0, 0.0, 0.13], lb);
                    if let Ok(pressed_b) = self.surface.get_or_create_brush(pressed_c) {
                        let inset_x = 0.6 * s;
                        let (nl, nr) =
                            normalize_bar_pill_span(pl + inset_x, pr - inset_x, w, bar_pill_h);
                        let pill_rect = D2D_RECT_F {
                            left: nl,
                            top: bar_inset_y,
                            right: nr,
                            bottom: h - bar_inset_y,
                        };
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: pill_rect,
                                radiusX: bar_r_pill,
                                radiusY: bar_r_pill,
                            },
                            &pressed_b,
                        );
                    }
                }
            }

            // Smooth spring-gliding Liquid Glass hover capsule behind hovered menu or status item.
            // Suppressed whenever a menu/flyout is open or when hovering a self-contained capsule module.
            let hovered_inline = self
                .hovered_zone_kind
                .as_ref()
                .map(|k| k.uses_inline_capsule_state())
                .unwrap_or(false);
            let ha = self.hover_alpha.value.clamp(0.0, 1.0);
            if self.active_zone_rect.is_none()
                && !self.popover_mgr.is_open()
                && self.pressed_zone_bounds.is_none()
                && !hovered_inline
                && ha > 0.01
                && self.hover_right.value > self.hover_left.value + 2.0
            {
                let mut hover_c = blend_rgba([1.0, 1.0, 1.0, 0.14], [0.0, 0.0, 0.0, 0.085], lb);
                hover_c.a *= ha;
                if let Ok(hover_b) = self.surface.get_or_create_brush(hover_c) {
                    let (nl, nr) = normalize_bar_pill_span(
                        self.hover_left.value,
                        self.hover_right.value,
                        w,
                        bar_pill_h,
                    );
                    let pill_rect = D2D_RECT_F {
                        left: nl,
                        top: bar_inset_y,
                        right: nr,
                        bottom: h - bar_inset_y,
                    };
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: pill_rect,
                            radiusX: bar_r_pill,
                            radiusY: bar_r_pill,
                        },
                        &hover_b,
                    );
                }
            }

            let media_flyout_open = self.popover_mgr.active() == Some(PopoverId::Media)
                || matches!(self.active_zone_kind, Some(HitZoneKind::MediaPopup));
            let kb_flyout_open = self.popover_mgr.active() == Some(PopoverId::KeyboardLayout)
                || matches!(self.active_zone_kind, Some(HitZoneKind::KeyboardLayout));

            // --- LEFT ZONE: ordered modules in TopBarZone::Left + Adaptive/Global Menu ---
            let mut left_x = 14.0 * s;
            let mask = self.zone_mask;
            let zone = |shown: bool, zone: TopBarZone| {
                if shown {
                    self.modules_cfg.zone_ordered(zone)
                } else {
                    Vec::new()
                }
            };
            let left_zone_mods = zone(mask.left, TopBarZone::Left);
            let center_zone_mods = zone(mask.center, TopBarZone::Center);
            let right_zone_mods = zone(mask.right, TopBarZone::Right);

            let clock_measured = self
                .surface
                .measure_text_width(&self.telemetry.clock_str, &font_clock_center);
            let clock_w = (clock_measured + 14.0 * s).clamp(88.0 * s, 240.0 * s);
            let show_clock = self.modules_cfg.is_visible(TopBarModuleId::Clock, true);
            let clock_zone = self.modules_cfg.zone_of(TopBarModuleId::Clock);
            let center_clock = mask.center && show_clock && clock_zone == TopBarZone::Center;

            // Render any modules assigned to Left zone (Logo, ActiveApp, or user-dragged modules)
            for mod_id in &left_zone_mods {
                match *mod_id {
                    TopBarModuleId::Logo => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Logo, true) {
                            let is_first_left = self.zones.is_empty();
                            let logo_cx = left_x + 7.0 * s;
                            let logo_cy = h * 0.5;
                            let _ = draw_vec_glass_emblem(
                                &self.surface,
                                logo_cx,
                                logo_cy,
                                15.0 * s,
                                text_c,
                            );
                            // Fitts's Law: when the Start / GlassShell button is the leftmost
                            // TopBar item, extend its hit-zone flush to x = 0.0 so throwing the
                            // cursor into the top-left screen corner always activates it.
                            self.zones.push(HitZone {
                                left: if is_first_left {
                                    0.0
                                } else {
                                    (left_x - 7.0 * s).max(2.0)
                                },
                                right: left_x + 21.0 * s,
                                kind: HitZoneKind::SystemLogo,
                            });
                            left_x += 30.0 * s;
                        }
                    }
                    TopBarModuleId::ActiveApp => {
                        if self.modules_cfg.is_visible(TopBarModuleId::ActiveApp, true) {
                            let app_measured = self
                                .surface
                                .measure_text_width(&self.telemetry.app_name, &font_bold)
                                .clamp(34.0 * s, 210.0 * s);
                            let app_w: Vec<u16> = self.telemetry.app_name.encode_utf16().collect();
                            ctx.DrawText(
                                &app_w,
                                &font_bold,
                                &D2D_RECT_F {
                                    left: left_x,
                                    top: 0.0,
                                    right: left_x + app_measured + 4.0 * s,
                                    bottom: h,
                                },
                                &text_b,
                                D2D1_DRAW_TEXT_OPTIONS_NONE,
                                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                            );
                            self.zones.push(HitZone {
                                left: (left_x - 6.0 * s).max(4.0 * s),
                                right: left_x + app_measured + 6.0 * s,
                                kind: HitZoneKind::ActiveApp,
                            });
                            left_x += app_measured + 13.0 * s;
                        }
                    }
                    TopBarModuleId::Clock => {
                        if show_clock && !center_clock {
                            self.surface.draw_tabular_line(
                                &self.telemetry.clock_str,
                                glass_core::T_BODY * s * ts,
                                FontWeight::Medium,
                                TextAlign::Center,
                                rtl,
                                D2D_RECT_F {
                                    left: left_x,
                                    top: 0.0,
                                    right: left_x + clock_w,
                                    bottom: h,
                                },
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 3.0 * s,
                                right: left_x + clock_w + 3.0 * s,
                                kind: HitZoneKind::Clock,
                            });
                            left_x += clock_w + 10.0 * s;
                        }
                    }
                    TopBarModuleId::Search => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Search, true) {
                            let iw = 16.0 * s;
                            let _ = draw_vec_search(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                14.5 * s,
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::Search,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::ControlCenter => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::ControlCenter, true)
                        {
                            let iw = 18.0 * s;
                            let _ = draw_vec_control_center(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                16.0 * s,
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::ControlCenter,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::Volume => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Volume, true) {
                            let iw = 18.0 * s;
                            let _ = draw_vec_speaker(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                15.5 * s,
                                text_c,
                                self.telemetry.muted,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::Volume,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::Wifi => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Wifi, true) {
                            let iw = 16.0 * s;
                            let wc = if self.telemetry.wifi_on {
                                text_c
                            } else {
                                muted_c
                            };
                            let _ = draw_vec_wifi(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                15.5 * s,
                                wc,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::Wifi,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::Bluetooth => {
                        if self.modules_cfg.is_visible(
                            TopBarModuleId::Bluetooth,
                            self.telemetry.bt_on || self.telemetry.bt_has_connected,
                        ) {
                            let iw = 15.0 * s;
                            let bc = if self.telemetry.bt_on {
                                text_c
                            } else {
                                muted_c
                            };
                            let _ = draw_vec_bluetooth_ex(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                14.5 * s,
                                bc,
                                self.telemetry.bt_on,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::Bluetooth,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::Display => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Display, true) {
                            let iw = 16.0 * s;
                            let _ = draw_vec_display(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                15.5 * s,
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::Display,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::KeepAwake => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::KeepAwake, self.telemetry.keep_awake)
                        {
                            let iw = 15.0 * s;
                            let kc = if self.telemetry.keep_awake {
                                accent_c
                            } else {
                                muted_c
                            };
                            let _ = draw_vec_coffee(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                14.0 * s,
                                kc,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::KeepAwake,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::Microphone => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::Microphone, self.telemetry.mic_usage.active)
                        {
                            let iw = 15.0 * s;
                            let mc = if self.telemetry.mic_muted {
                                muted_c
                            } else {
                                text_c
                            };
                            let _ = draw_vec_mic(
                                &self.surface,
                                left_x + iw * 0.5,
                                h * 0.5,
                                14.5 * s,
                                mc,
                                self.telemetry.mic_muted,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + iw + 4.0 * s,
                                kind: HitZoneKind::Microphone,
                            });
                            left_x += iw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::KeyboardLayout => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::KeyboardLayout, true)
                        {
                            let bw = 27.0 * s;
                            let bh = h - 7.0 * s;
                            let top = (h - bh) * 0.5;
                            let br = D2D_RECT_F {
                                left: left_x,
                                top,
                                right: left_x + bw,
                                bottom: top + bh,
                            };
                            let kb_fill = if kb_flyout_open {
                                color_with_alpha(tokens.accent_soft, 0.78)
                            } else if matches!(
                                self.pressed_zone_kind,
                                Some(HitZoneKind::KeyboardLayout)
                            ) {
                                blend_rgba([1.0, 1.0, 1.0, 0.22], [0.0, 0.0, 0.0, 0.14], lb)
                            } else if !self.popover_mgr.is_open()
                                && matches!(
                                    self.hovered_zone_kind,
                                    Some(HitZoneKind::KeyboardLayout)
                                )
                            {
                                blend_rgba([1.0, 1.0, 1.0, 0.16], [0.0, 0.0, 0.0, 0.10], lb)
                            } else {
                                color_with_alpha(pill_c, 0.65)
                            };
                            if let Ok(kb_b) = self.surface.get_or_create_brush(kb_fill) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: br,
                                        radiusX: bh * 0.5,
                                        radiusY: bh * 0.5,
                                    },
                                    &kb_b,
                                );
                            }
                            let lw: Vec<u16> = self.telemetry.layout_code.encode_utf16().collect();
                            ctx.DrawText(&lw, &font_badge, &br, &text_b, D2D1_DRAW_TEXT_OPTIONS_NONE, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);
                            self.zones.push(HitZone {
                                left: left_x - 4.0 * s,
                                right: left_x + bw + 4.0 * s,
                                kind: HitZoneKind::KeyboardLayout,
                            });
                            left_x += bw + 10.5 * s;
                        }
                    }
                    TopBarModuleId::Battery => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::Battery, self.telemetry.battery.is_some())
                        {
                            if let Some((pct, charging, saver)) = self.telemetry.battery {
                                let mode = self.config.battery.effective_display_mode();
                                let show_icon = mode != BatteryDisplayMode::PercentOnly;
                                let show_pct = mode != BatteryDisplayMode::IconOnly;
                                let start_x = left_x;
                                let bat_col = if self.config.battery.colorize_icon {
                                    battery_status_color(&status_tok, pct, charging, saver)
                                } else {
                                    None
                                };
                                if show_pct {
                                    let lbl = format!("{pct}%");
                                    let pw =
                                        self.surface.measure_text_width(&lbl, &font_reg) + 3.0 * s;
                                    let lw: Vec<u16> = lbl.encode_utf16().collect();
                                    let pct_br = if !show_icon {
                                        bat_col
                                            .and_then(|c| self.surface.get_or_create_brush(c).ok())
                                    } else {
                                        None
                                    };
                                    ctx.DrawText(
                                        &lw,
                                        &font_reg,
                                        &D2D_RECT_F { left: left_x, top: 0.0, right: left_x + pw, bottom: h },
                                        pct_br.as_ref().unwrap_or(&text_b),
                                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                    );
                                    left_x += pw + if show_icon { 3.0 * s } else { 0.0 };
                                }
                                if show_icon {
                                    let bat_w = 24.0 * s;
                                    let bat_h = 11.0 * s;
                                    let bat_top = (h - bat_h) * 0.5;
                                    ctx.DrawRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: left_x,
                                                top: bat_top,
                                                right: left_x + bat_w - 3.0 * s,
                                                bottom: bat_top + bat_h,
                                            },
                                            radiusX: 2.5 * s,
                                            radiusY: 2.5 * s,
                                        },
                                        &text_b,
                                        (1.1 * s).clamp(1.0, 2.0),
                                        None,
                                    );
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: left_x + bat_w - 2.0 * s,
                                                top: bat_top + 3.0 * s,
                                                right: left_x + bat_w,
                                                bottom: bat_top + bat_h - 3.0 * s,
                                            },
                                            radiusX: 0.8 * s,
                                            radiusY: 0.8 * s,
                                        },
                                        &text_b,
                                    );
                                    let fill_brush_opt = bat_col
                                        .and_then(|c| self.surface.get_or_create_brush(c).ok());
                                    let fill_w =
                                        ((bat_w - 7.0 * s) * (pct as f32 / 100.0)).max(2.0 * s);
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: left_x + 2.0 * s,
                                                top: bat_top + 2.0 * s,
                                                right: left_x + 2.0 * s + fill_w,
                                                bottom: bat_top + bat_h - 2.0 * s,
                                            },
                                            radiusX: 1.0 * s,
                                            radiusY: 1.0 * s,
                                        },
                                        fill_brush_opt.as_ref().unwrap_or(&text_b),
                                    );
                                    left_x += bat_w;
                                }
                                self.zones.push(HitZone {
                                    left: start_x - 4.0 * s,
                                    right: left_x + 4.0 * s,
                                    kind: HitZoneKind::Battery,
                                });
                                left_x += 10.0 * s;
                            }
                        }
                    }
                    TopBarModuleId::Weather => {
                        if self.weather_module_visible() {
                            let (w_icon, w_txt) = self.resolve_weather_pill_display();
                            let txt_w = self.surface.measure_text_width(&w_txt, &font_reg);
                            let icon_sp = 16.0 * s;
                            let pill_w = (icon_sp + txt_w + 10.0 * s).clamp(38.0 * s, 96.0 * s);
                            draw_weather_icon(
                                &self.surface,
                                w_icon,
                                left_x + 9.0 * s,
                                h * 0.5,
                                13.5 * s,
                                text_c,
                            );
                            self.surface.draw_tabular_line(
                                &w_txt,
                                glass_core::T_BODY * s * ts,
                                FontWeight::Medium,
                                TextAlign::Leading,
                                rtl,
                                D2D_RECT_F {
                                    left: left_x + icon_sp + 2.0 * s,
                                    top: 0.0,
                                    right: left_x + pill_w,
                                    bottom: h,
                                },
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: left_x - 3.5 * s,
                                right: left_x + pill_w + 3.5 * s,
                                kind: HitZoneKind::Weather,
                            });
                            left_x += pill_w + 10.5 * s;
                        }
                    }
                    TopBarModuleId::AudioEqualizer => {
                        let media_playing = self
                            .telemetry
                            .media
                            .as_ref()
                            .map(|m| m.is_playing && m.has_track())
                            .unwrap_or(false);
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::AudioEqualizer, media_playing)
                        {
                            let pill_w = 26.0 * s;
                            let pill_r = D2D_RECT_F {
                                left: left_x,
                                top: 3.5 * s,
                                right: left_x + pill_w,
                                bottom: h - 3.5 * s,
                            };
                            let pill_rr = D2D1_ROUNDED_RECT {
                                rect: pill_r,
                                radiusX: (h - 7.0 * s) * 0.5,
                                radiusY: (h - 7.0 * s) * 0.5,
                            };
                            ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                            let eq_col = if media_playing {
                                color_with_alpha(tokens.accent, 0.95)
                            } else {
                                muted_c
                            };
                            self.eq_slots.push(EqSlot {
                                cx: left_x + pill_w * 0.5,
                                cy: h * 0.5,
                                max_h: (h - 11.0 * s).max(8.0 * s),
                                scale: s,
                                playing: media_playing,
                                color: eq_col,
                            });
                            self.zones.push(HitZone {
                                left: left_x - 2.5 * s,
                                right: left_x + pill_w + 2.5 * s,
                                kind: HitZoneKind::MediaPopup,
                            });
                            left_x += pill_w + 10.5 * s;
                        }
                    }
                    TopBarModuleId::MediaPlayer | TopBarModuleId::SystemTray => {}
                }
            }

            // Compute Center zone items (any module placed in Center + centered clock)
            let mut center_items: Vec<(TopBarModuleId, f32)> = Vec::new();
            for mod_id in &center_zone_mods {
                let mw = match *mod_id {
                    TopBarModuleId::Clock if show_clock => Some(clock_w),
                    TopBarModuleId::Logo
                        if self.modules_cfg.is_visible(TopBarModuleId::Logo, true) =>
                    {
                        Some(20.0 * s)
                    }
                    TopBarModuleId::ActiveApp
                        if self.modules_cfg.is_visible(TopBarModuleId::ActiveApp, true) =>
                    {
                        Some(
                            self.surface
                                .measure_text_width(&self.telemetry.app_name, &font_bold)
                                .clamp(34.0 * s, 180.0 * s),
                        )
                    }
                    TopBarModuleId::Search
                        if self.modules_cfg.is_visible(TopBarModuleId::Search, true) =>
                    {
                        Some(18.0 * s)
                    }
                    TopBarModuleId::ControlCenter
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::ControlCenter, true) =>
                    {
                        Some(20.0 * s)
                    }
                    TopBarModuleId::Volume
                        if self.modules_cfg.is_visible(TopBarModuleId::Volume, true) =>
                    {
                        Some(18.0 * s)
                    }
                    TopBarModuleId::Wifi
                        if self.modules_cfg.is_visible(TopBarModuleId::Wifi, true) =>
                    {
                        Some(18.0 * s)
                    }
                    TopBarModuleId::Bluetooth
                        if self.modules_cfg.is_visible(
                            TopBarModuleId::Bluetooth,
                            self.telemetry.bt_on || self.telemetry.bt_has_connected,
                        ) =>
                    {
                        Some(16.0 * s)
                    }
                    TopBarModuleId::Display
                        if self.modules_cfg.is_visible(TopBarModuleId::Display, true) =>
                    {
                        Some(18.0 * s)
                    }
                    TopBarModuleId::KeepAwake
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::KeepAwake, self.telemetry.keep_awake) =>
                    {
                        Some(16.0 * s)
                    }
                    TopBarModuleId::Microphone
                        if self.modules_cfg.is_visible(
                            TopBarModuleId::Microphone,
                            self.telemetry.mic_usage.active,
                        ) =>
                    {
                        Some(16.0 * s)
                    }
                    TopBarModuleId::KeyboardLayout
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::KeyboardLayout, true) =>
                    {
                        Some(27.0 * s)
                    }
                    TopBarModuleId::Battery
                        if self.modules_cfg.is_visible(
                            TopBarModuleId::Battery,
                            self.telemetry.battery.is_some(),
                        ) && self.telemetry.battery.is_some() =>
                    {
                        let pct = self.telemetry.battery.map(|b| b.0).unwrap_or(100);
                        let lbl = format!("{pct}%");
                        let pw = self.surface.measure_text_width(&lbl, &font_reg) + 3.0 * s;
                        let w = match self.config.battery.effective_display_mode() {
                            BatteryDisplayMode::IconAndPercent => pw + 3.0 * s + 24.0 * s,
                            BatteryDisplayMode::IconOnly => 24.0 * s,
                            BatteryDisplayMode::PercentOnly => pw,
                        };
                        Some(w)
                    }
                    TopBarModuleId::Weather if self.weather_module_visible() => {
                        let (_, w_txt) = self.resolve_weather_pill_display();
                        let txt_w = self.surface.measure_text_width(&w_txt, &font_reg);
                        Some((16.0 * s + txt_w + 10.0 * s).clamp(38.0 * s, 96.0 * s))
                    }
                    TopBarModuleId::AudioEqualizer => {
                        let media_playing = self
                            .telemetry
                            .media
                            .as_ref()
                            .map(|m| m.is_playing && m.has_track())
                            .unwrap_or(false);
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::AudioEqualizer, media_playing)
                        {
                            Some(26.0 * s)
                        } else {
                            None
                        }
                    }
                    TopBarModuleId::MediaPlayer => {
                        let media_active = self
                            .telemetry
                            .media
                            .as_ref()
                            .map(|m| m.has_track())
                            .unwrap_or(false);
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::MediaPlayer, media_active)
                            && media_active
                        {
                            Some(if self.config.media.visualizer_in_topbar {
                                170.0 * s
                            } else {
                                152.0 * s
                            })
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                if let Some(item_w) = mw {
                    center_items.push((*mod_id, item_w));
                }
            }
            if center_clock
                && !center_items
                    .iter()
                    .any(|(id, _)| *id == TopBarModuleId::Clock)
            {
                center_items.push((TopBarModuleId::Clock, clock_w));
            }
            let center_gap = 10.0 * s;
            let total_center_w: f32 = center_items.iter().map(|(_, cw)| *cw).sum::<f32>()
                + center_gap * center_items.len().saturating_sub(1) as f32;
            let has_center = !center_items.is_empty();
            let center_group_left = (w - total_center_w) * 0.5;
            let center_group_right = center_group_left + total_center_w;

            if self.config.topbar.show_global_menu && mask.left {
                let max_left_x = if has_center {
                    center_group_left - 14.0 * s
                } else {
                    w * 0.54
                };
                let item_pad = 10.0 * s;
                let item_gap = 3.0 * s;

                let use_uia_global = !has_curated_preset_menus(&self.telemetry.exe_stem)
                    && self.telemetry.menu_hwnd != 0
                    && (self.last_fg_hwnd == 0 || self.telemetry.menu_hwnd == self.last_fg_hwnd)
                    && !self.telemetry.menu_items.is_empty();

                if use_uia_global {
                    for item in &self.telemetry.menu_items {
                        let tw = self
                            .surface
                            .measure_text_width(&item.title, &font_menu_center);
                        let iw = (tw + item_pad * 2.0).clamp(28.0 * s, 140.0 * s);
                        if left_x + iw > max_left_x {
                            break;
                        }
                        let mw: Vec<u16> = item.title.encode_utf16().collect();
                        ctx.DrawText(
                            &mw,
                            &font_menu_center,
                            &D2D_RECT_F {
                                left: left_x,
                                top: 0.0,
                                right: left_x + iw,
                                bottom: h,
                            },
                            &muted_b,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                        self.zones.push(HitZone {
                            left: left_x,
                            right: left_x + iw,
                            kind: HitZoneKind::GlobalMenu {
                                hwnd: self.telemetry.menu_hwnd,
                                index: item.index,
                            },
                        });
                        left_x += iw + item_gap;
                    }
                } else {
                    // Authentic macOS-style app menus with pixel-exact symmetric hover pills
                    let presets = app_preset_menus(&self.telemetry.exe_stem, self.lang);
                    for (label, cmd) in presets {
                        let tw = self.surface.measure_text_width(label, &font_menu_center);
                        let iw = (tw + item_pad * 2.0).clamp(30.0 * s, 140.0 * s);
                        if left_x + iw > max_left_x {
                            break;
                        }
                        let mw: Vec<u16> = label.encode_utf16().collect();
                        ctx.DrawText(
                            &mw,
                            &font_menu_center,
                            &D2D_RECT_F {
                                left: left_x,
                                top: 0.0,
                                right: left_x + iw,
                                bottom: h,
                            },
                            &muted_b,
                            D2D1_DRAW_TEXT_OPTIONS_NONE,
                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                        );
                        self.zones.push(HitZone {
                            left: left_x,
                            right: left_x + iw,
                            kind: HitZoneKind::PresetMenu(cmd),
                        });
                        left_x += iw + item_gap;
                    }
                }
            }

            // --- CENTER ZONE ---
            let notch_trigger_resv = if self.notch_mode_active() {
                let timer_snap = glass_powertools::get_glass_island_timer_snapshot();
                self.notch.estimated_trigger_width(
                    h,
                    self.telemetry.media.as_ref(),
                    &self.telemetry.mic_usage,
                    timer_snap.as_ref(),
                ) + 8.0 * s
            } else {
                0.0
            };
            self.notch_center_left_dip = w * 0.5 - 64.0 * s;
            self.notch_center_right_dip = w * 0.5 + 64.0 * s;
            self.notch_inline_anchor_x_dip = if rtl {
                w * 0.5 + (notch_trigger_resv - 8.0 * s) * 0.5
            } else {
                w * 0.5 - (notch_trigger_resv - 8.0 * s) * 0.5
            };
            if has_center {
                let mut cx = center_group_left;
                let mut group_end = center_group_left;
                for (mod_id, item_w) in &center_items {
                    match *mod_id {
                        TopBarModuleId::Clock => {
                            self.surface.draw_tabular_line(
                                &self.telemetry.clock_str,
                                glass_core::T_BODY * s * ts,
                                FontWeight::Medium,
                                TextAlign::Center,
                                rtl,
                                D2D_RECT_F {
                                    left: cx,
                                    top: 0.0,
                                    right: cx + *item_w,
                                    bottom: h,
                                },
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: cx - 2.0 * s,
                                right: cx + *item_w + 2.0 * s,
                                kind: HitZoneKind::Clock,
                            });
                        }
                        TopBarModuleId::Logo => {
                            let _ = draw_vec_glass_emblem(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                15.0 * s,
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::SystemLogo,
                            });
                        }
                        TopBarModuleId::ActiveApp => {
                            let app_w: Vec<u16> = self.telemetry.app_name.encode_utf16().collect();
                            ctx.DrawText(&app_w, &font_bold, &D2D_RECT_F { left: cx, top: 0.0, right: cx + *item_w, bottom: h }, &text_b, D2D1_DRAW_TEXT_OPTIONS_CLIP, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::ActiveApp,
                            });
                        }
                        TopBarModuleId::Search => {
                            let _ = draw_vec_search(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                14.5 * s,
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::Search,
                            });
                        }
                        TopBarModuleId::ControlCenter => {
                            let _ = draw_vec_control_center(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                16.0 * s,
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::ControlCenter,
                            });
                        }
                        TopBarModuleId::Volume => {
                            let _ = draw_vec_speaker(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                15.5 * s,
                                text_c,
                                self.telemetry.muted,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::Volume,
                            });
                        }
                        TopBarModuleId::Wifi => {
                            let wc = if self.telemetry.wifi_on {
                                text_c
                            } else {
                                muted_c
                            };
                            let _ = draw_vec_wifi(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                15.5 * s,
                                wc,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::Wifi,
                            });
                        }
                        TopBarModuleId::Bluetooth => {
                            let bc = if self.telemetry.bt_on {
                                text_c
                            } else {
                                muted_c
                            };
                            let _ = draw_vec_bluetooth_ex(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                14.5 * s,
                                bc,
                                self.telemetry.bt_on,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::Bluetooth,
                            });
                        }
                        TopBarModuleId::Display => {
                            let _ = draw_vec_display(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                15.5 * s,
                                text_c,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::Display,
                            });
                        }
                        TopBarModuleId::KeepAwake => {
                            let kc = if self.telemetry.keep_awake {
                                accent_c
                            } else {
                                muted_c
                            };
                            let _ = draw_vec_coffee(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                14.0 * s,
                                kc,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::KeepAwake,
                            });
                        }
                        TopBarModuleId::Microphone => {
                            let mc = if self.telemetry.mic_muted {
                                muted_c
                            } else {
                                text_c
                            };
                            let _ = draw_vec_mic(
                                &self.surface,
                                cx + *item_w * 0.5,
                                h * 0.5,
                                14.5 * s,
                                mc,
                                self.telemetry.mic_muted,
                            );
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::Microphone,
                            });
                        }
                        TopBarModuleId::KeyboardLayout => {
                            let bh = h - 7.0 * s;
                            let top = (h - bh) * 0.5;
                            let br = D2D_RECT_F {
                                left: cx,
                                top,
                                right: cx + *item_w,
                                bottom: top + bh,
                            };
                            let kb_fill = if kb_flyout_open {
                                color_with_alpha(tokens.accent_soft, 0.78)
                            } else if matches!(
                                self.pressed_zone_kind,
                                Some(HitZoneKind::KeyboardLayout)
                            ) {
                                blend_rgba([1.0, 1.0, 1.0, 0.22], [0.0, 0.0, 0.0, 0.14], lb)
                            } else if !self.popover_mgr.is_open()
                                && matches!(
                                    self.hovered_zone_kind,
                                    Some(HitZoneKind::KeyboardLayout)
                                )
                            {
                                blend_rgba([1.0, 1.0, 1.0, 0.16], [0.0, 0.0, 0.0, 0.10], lb)
                            } else {
                                color_with_alpha(pill_c, 0.65)
                            };
                            if let Ok(kb_b) = self.surface.get_or_create_brush(kb_fill) {
                                ctx.FillRoundedRectangle(
                                    &D2D1_ROUNDED_RECT {
                                        rect: br,
                                        radiusX: bh * 0.5,
                                        radiusY: bh * 0.5,
                                    },
                                    &kb_b,
                                );
                            }
                            let lw: Vec<u16> = self.telemetry.layout_code.encode_utf16().collect();
                            ctx.DrawText(&lw, &font_badge, &br, &text_b, D2D1_DRAW_TEXT_OPTIONS_NONE, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);
                            self.zones.push(HitZone {
                                left: cx - 4.0 * s,
                                right: cx + *item_w + 4.0 * s,
                                kind: HitZoneKind::KeyboardLayout,
                            });
                        }
                        TopBarModuleId::Battery => {
                            if let Some((pct, charging, saver)) = self.telemetry.battery {
                                let mode = self.config.battery.effective_display_mode();
                                let show_icon = mode != BatteryDisplayMode::PercentOnly;
                                let show_pct = mode != BatteryDisplayMode::IconOnly;
                                let bat_col = if self.config.battery.colorize_icon {
                                    battery_status_color(&status_tok, pct, charging, saver)
                                } else {
                                    None
                                };
                                let mut draw_x = cx;
                                if show_pct {
                                    let lbl = format!("{pct}%");
                                    let pw =
                                        self.surface.measure_text_width(&lbl, &font_reg) + 3.0 * s;
                                    let lw: Vec<u16> = lbl.encode_utf16().collect();
                                    let pct_br = if !show_icon {
                                        bat_col
                                            .and_then(|c| self.surface.get_or_create_brush(c).ok())
                                    } else {
                                        None
                                    };
                                    ctx.DrawText(
                                        &lw,
                                        &font_reg,
                                        &D2D_RECT_F { left: draw_x, top: 0.0, right: draw_x + pw, bottom: h },
                                        pct_br.as_ref().unwrap_or(&text_b),
                                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                    );
                                    draw_x += pw + 3.0 * s;
                                }
                                if show_icon {
                                    let bat_w = 24.0 * s;
                                    let bat_h = 11.0 * s;
                                    let bat_top = (h - bat_h) * 0.5;
                                    ctx.DrawRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: draw_x,
                                                top: bat_top,
                                                right: draw_x + bat_w - 3.0 * s,
                                                bottom: bat_top + bat_h,
                                            },
                                            radiusX: 2.5 * s,
                                            radiusY: 2.5 * s,
                                        },
                                        &text_b,
                                        (1.1 * s).clamp(1.0, 2.0),
                                        None,
                                    );
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: draw_x + bat_w - 2.0 * s,
                                                top: bat_top + 3.0 * s,
                                                right: draw_x + bat_w,
                                                bottom: bat_top + bat_h - 3.0 * s,
                                            },
                                            radiusX: 0.8 * s,
                                            radiusY: 0.8 * s,
                                        },
                                        &text_b,
                                    );
                                    let fill_brush_opt = bat_col
                                        .and_then(|c| self.surface.get_or_create_brush(c).ok());
                                    let fill_w =
                                        ((bat_w - 7.0 * s) * (pct as f32 / 100.0)).max(2.0 * s);
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: D2D_RECT_F {
                                                left: draw_x + 2.0 * s,
                                                top: bat_top + 2.0 * s,
                                                right: draw_x + 2.0 * s + fill_w,
                                                bottom: bat_top + bat_h - 2.0 * s,
                                            },
                                            radiusX: 1.0 * s,
                                            radiusY: 1.0 * s,
                                        },
                                        fill_brush_opt.as_ref().unwrap_or(&text_b),
                                    );
                                }
                                self.zones.push(HitZone {
                                    left: cx - 4.0 * s,
                                    right: cx + *item_w + 4.0 * s,
                                    kind: HitZoneKind::Battery,
                                });
                            }
                        }
                        TopBarModuleId::AudioEqualizer => {
                            let media_playing = self
                                .telemetry
                                .media
                                .as_ref()
                                .map(|m| m.is_playing && m.has_track())
                                .unwrap_or(false);
                            if self
                                .modules_cfg
                                .is_visible(TopBarModuleId::AudioEqualizer, media_playing)
                            {
                                let pill_r = D2D_RECT_F {
                                    left: cx,
                                    top: 3.5 * s,
                                    right: cx + *item_w,
                                    bottom: h - 3.5 * s,
                                };
                                let pill_rr = D2D1_ROUNDED_RECT {
                                    rect: pill_r,
                                    radiusX: (h - 7.0 * s) * 0.5,
                                    radiusY: (h - 7.0 * s) * 0.5,
                                };
                                if media_flyout_open {
                                    if let Ok(ab) = self.surface.get_or_create_brush(
                                        color_with_alpha(tokens.accent_soft, 0.74),
                                    ) {
                                        ctx.FillRoundedRectangle(&pill_rr, &ab);
                                    } else {
                                        ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                    }
                                } else {
                                    ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                }
                                let eq_col = if media_playing {
                                    color_with_alpha(tokens.accent, 0.95)
                                } else {
                                    muted_c
                                };
                                self.eq_slots.push(EqSlot {
                                    cx: cx + *item_w * 0.5,
                                    cy: h * 0.5,
                                    max_h: (h - 11.0 * s).max(8.0 * s),
                                    scale: s,
                                    playing: media_playing,
                                    color: eq_col,
                                });
                                self.zones.push(HitZone {
                                    left: cx,
                                    right: cx + *item_w,
                                    kind: HitZoneKind::MediaPopup,
                                });
                            }
                        }
                        TopBarModuleId::MediaPlayer => {
                            if let Some(ref track) = self.telemetry.media {
                                if track.has_track() {
                                    let pill_r = D2D_RECT_F {
                                        left: cx,
                                        top: 3.5 * s,
                                        right: cx + *item_w,
                                        bottom: h - 3.5 * s,
                                    };
                                    let pill_rad = (pill_r.bottom - pill_r.top) * 0.5;
                                    let pill_rr = D2D1_ROUNDED_RECT {
                                        rect: pill_r,
                                        radiusX: pill_rad,
                                        radiusY: pill_rad,
                                    };
                                    // ONE continuous neutral glass capsule with live full-capsule active/hover state.
                                    let cap_pressed = matches!(
                                        self.pressed_zone_kind,
                                        Some(HitZoneKind::MediaPopup)
                                    );
                                    let cap_hovered = !media_flyout_open
                                        && !self.popover_mgr.is_open()
                                        && matches!(
                                            self.hovered_zone_kind,
                                            Some(HitZoneKind::MediaPopup)
                                        );
                                    if media_flyout_open {
                                        if let Ok(ab) = self.surface.get_or_create_brush(
                                            color_with_alpha(tokens.accent_soft, 0.74),
                                        ) {
                                            ctx.FillRoundedRectangle(&pill_rr, &ab);
                                        } else {
                                            ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                        }
                                    } else if cap_pressed {
                                        let pc = blend_rgba(
                                            [1.0, 1.0, 1.0, 0.22],
                                            [0.0, 0.0, 0.0, 0.14],
                                            lb,
                                        );
                                        if let Ok(pb) = self.surface.get_or_create_brush(pc) {
                                            ctx.FillRoundedRectangle(&pill_rr, &pb);
                                        } else {
                                            ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                        }
                                    } else if cap_hovered {
                                        let hc = blend_rgba(
                                            [1.0, 1.0, 1.0, 0.16],
                                            [0.0, 0.0, 0.0, 0.10],
                                            lb,
                                        );
                                        if let Ok(hb) = self.surface.get_or_create_brush(hc) {
                                            ctx.FillRoundedRectangle(&pill_rr, &hb);
                                        } else {
                                            ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                        }
                                    } else {
                                        ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                    }
                                    let show_inline_viz = self.config.media.visualizer_in_topbar;
                                    let eq_reserve = if show_inline_viz { 26.0 * s } else { 0.0 };
                                    let text_r = D2D_RECT_F {
                                        left: cx + 11.0 * s,
                                        top: 0.0,
                                        right: cx + *item_w - 8.0 * s - eq_reserve,
                                        bottom: h,
                                    };
                                    self.media_swap.draw_with(&self.surface, text_r, s, |_, line, dx| {
                                        let line = shorten_line(line, 22);
                                        let lw: Vec<u16> = line.encode_utf16().collect();
                                        ctx.DrawText(
                                            &lw,
                                            &font_media,
                                            &D2D_RECT_F {
                                                left: text_r.left + dx,
                                                right: text_r.right + dx,
                                                ..text_r
                                            },
                                            &text_b,
                                            D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                        );
                                    });
                                    if show_inline_viz {
                                        self.eq_slots.push(EqSlot {
                                            cx: cx + *item_w - 17.0 * s,
                                            cy: h * 0.5,
                                            max_h: (h - 12.0 * s).max(10.0 * s),
                                            scale: s,
                                            playing: track.is_playing,
                                            color: text_c,
                                        });
                                    }
                                    self.zones.push(HitZone {
                                        left: cx,
                                        right: cx + *item_w,
                                        kind: HitZoneKind::MediaPopup,
                                    });
                                }
                            }
                        }
                        TopBarModuleId::Weather => {
                            if self.weather_module_visible() {
                                let (w_icon, w_txt) = self.resolve_weather_pill_display();
                                let icon_sp = 16.0 * s;
                                draw_weather_icon(
                                    &self.surface,
                                    w_icon,
                                    cx + 9.0 * s,
                                    h * 0.5,
                                    13.5 * s,
                                    text_c,
                                );
                                self.surface.draw_tabular_line(
                                    &w_txt,
                                    glass_core::T_BODY * s * ts,
                                    FontWeight::Medium,
                                    TextAlign::Leading,
                                    rtl,
                                    D2D_RECT_F {
                                        left: cx + icon_sp + 2.0 * s,
                                        top: 0.0,
                                        right: cx + *item_w,
                                        bottom: h,
                                    },
                                    text_c,
                                );
                                self.zones.push(HitZone {
                                    left: cx - 3.5 * s,
                                    right: cx + *item_w + 3.5 * s,
                                    kind: HitZoneKind::Weather,
                                });
                            }
                        }
                        TopBarModuleId::SystemTray => {}
                    }
                    group_end = cx + *item_w;
                    cx += *item_w + center_gap;
                }
                self.notch_center_left_dip = center_group_left - 4.0 * s;
                self.notch_center_right_dip = group_end + 4.0 * s;
                self.notch_inline_anchor_x_dip = if rtl {
                    center_group_left - 8.0 * s
                } else {
                    group_end + 8.0 * s
                };
            }

            // --- RIGHT SIDE (right-to-left, airy macOS 27 optical spacing scaled by `s`) ---
            let mut cursor_x = w - 14.0 * s;

            // 0. Corner "Show Desktop" hot-sliver: invisible at rest (zero right-edge artifact line),
            // revealing a subtle frosted glass capsule only while hovered.
            if self.config.topbar.show_desktop_strip {
                let strip_w = (7.0 * s).clamp(6.0, 11.0);
                let strip_left = w - strip_w;
                if self.hover_desktop_corner {
                    let hi_c = blend_rgba([1.0, 1.0, 1.0, 0.18], [0.0, 0.0, 0.0, 0.11], lb);
                    let sliver_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: strip_left + 1.0,
                            top: 3.5 * s,
                            right: w - 1.5,
                            bottom: h - 3.5 * s,
                        },
                        radiusX: 2.5 * s,
                        radiusY: 2.5 * s,
                    };
                    if let Ok(hi_b) = self.surface.get_or_create_brush(hi_c) {
                        ctx.FillRoundedRectangle(&sliver_rr, &hi_b);
                    }
                }
                self.zones.push(HitZone {
                    left: strip_left,
                    right: w,
                    kind: HitZoneKind::ShowDesktopCorner,
                });
                cursor_x = strip_left - 8.0 * s;
            }

            let min_right_x = if has_center {
                center_group_right + 16.0 * s + if rtl { 0.0 } else { notch_trigger_resv }
            } else if notch_trigger_resv > 0.0 {
                (w * 0.5 + notch_trigger_resv * 0.5 + 12.0 * s).max(left_x + 18.0 * s)
            } else {
                left_x + 18.0 * s
            };
            let mod_gap = 14.0 * s;
            let pill_gap = 15.5 * s;
            let hit_pad = 5.5 * s;
            let mut drew_tray_this_frame = false;

            for module_id in right_zone_mods.into_iter().rev() {
                if cursor_x <= min_right_x + 12.0 * s {
                    break;
                }
                match module_id {
                    TopBarModuleId::Clock => {
                        if show_clock && !center_clock {
                            let left = cursor_x - clock_w;
                            if left >= min_right_x {
                                self.surface.draw_tabular_line(
                                    &self.telemetry.clock_str,
                                    glass_core::T_BODY * s * ts,
                                    FontWeight::Medium,
                                    TextAlign::Center,
                                    rtl,
                                    D2D_RECT_F {
                                        left,
                                        top: 0.0,
                                        right: cursor_x,
                                        bottom: h,
                                    },
                                    text_c,
                                );
                                self.zones.push(HitZone {
                                    left: left - 3.5 * s,
                                    right: cursor_x + 3.5 * s,
                                    kind: HitZoneKind::Clock,
                                });
                                cursor_x = left - pill_gap;
                            }
                        }
                    }
                    TopBarModuleId::Weather => {
                        if self.weather_module_visible() {
                            let (w_icon, w_txt) = self.resolve_weather_pill_display();
                            let txt_w = self.surface.measure_text_width(&w_txt, &font_reg);
                            let icon_sp = 16.0 * s;
                            let pill_w = (icon_sp + txt_w + 10.0 * s).clamp(38.0 * s, 96.0 * s);
                            let left = cursor_x - pill_w;
                            if left >= min_right_x {
                                draw_weather_icon(
                                    &self.surface,
                                    w_icon,
                                    left + 9.0 * s,
                                    h * 0.5,
                                    13.5 * s,
                                    text_c,
                                );
                                self.surface.draw_tabular_line(
                                    &w_txt,
                                    glass_core::T_BODY * s * ts,
                                    FontWeight::Medium,
                                    TextAlign::Leading,
                                    rtl,
                                    D2D_RECT_F {
                                        left: left + icon_sp + 2.0 * s,
                                        top: 0.0,
                                        right: cursor_x,
                                        bottom: h,
                                    },
                                    text_c,
                                );
                                self.zones.push(HitZone {
                                    left: left - 3.5 * s,
                                    right: cursor_x + 3.5 * s,
                                    kind: HitZoneKind::Weather,
                                });
                                cursor_x = left - pill_gap;
                            }
                        }
                    }
                    TopBarModuleId::ControlCenter => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::ControlCenter, true)
                        {
                            let icon_w = 18.0 * s;
                            let left = cursor_x - icon_w;
                            if left >= min_right_x {
                                let _ = draw_vec_control_center(
                                    &self.surface,
                                    left + icon_w * 0.5,
                                    h * 0.5,
                                    16.0 * s,
                                    text_c,
                                );
                                self.zones.push(HitZone {
                                    left: left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::ControlCenter,
                                });
                                cursor_x = left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::Search => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Search, true) {
                            let icon_w = 16.0 * s;
                            let left = cursor_x - icon_w;
                            if left >= min_right_x {
                                let _ = draw_vec_search(
                                    &self.surface,
                                    left + icon_w * 0.5,
                                    h * 0.5,
                                    14.5 * s,
                                    text_c,
                                );
                                self.zones.push(HitZone {
                                    left: left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::Search,
                                });
                                cursor_x = left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::KeyboardLayout => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::KeyboardLayout, true)
                        {
                            let badge_w = 27.0 * s;
                            let badge_h = h - 7.0 * s;
                            let left = cursor_x - badge_w;
                            if left >= min_right_x {
                                let top = (h - badge_h) * 0.5;
                                let badge_rect = D2D_RECT_F {
                                    left,
                                    top,
                                    right: left + badge_w,
                                    bottom: top + badge_h,
                                };
                                let badge_r = badge_h * 0.5;
                                // Soften the layout pill slightly so it blends smoothly with Liquid Glass,
                                // while rendering open/hover/press states directly on the badge itself.
                                let soft_fill = if kb_flyout_open {
                                    color_with_alpha(tokens.accent_soft, 0.78)
                                } else if matches!(
                                    self.pressed_zone_kind,
                                    Some(HitZoneKind::KeyboardLayout)
                                ) {
                                    blend_rgba([1.0, 1.0, 1.0, 0.22], [0.0, 0.0, 0.0, 0.14], lb)
                                } else if !self.popover_mgr.is_open()
                                    && matches!(
                                        self.hovered_zone_kind,
                                        Some(HitZoneKind::KeyboardLayout)
                                    )
                                {
                                    blend_rgba([1.0, 1.0, 1.0, 0.16], [0.0, 0.0, 0.0, 0.10], lb)
                                } else {
                                    color_with_alpha(pill_c, 0.62)
                                };
                                if let Ok(lp_b) = self.surface.get_or_create_brush(soft_fill) {
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: badge_rect,
                                            radiusX: badge_r,
                                            radiusY: badge_r,
                                        },
                                        &lp_b,
                                    );
                                }
                                let lw: Vec<u16> =
                                    self.telemetry.layout_code.encode_utf16().collect();
                                ctx.DrawText(
                                    &lw,
                                    &font_badge,
                                    &badge_rect,
                                    &text_b,
                                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                );
                                self.zones.push(HitZone {
                                    left: left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::KeyboardLayout,
                                });
                                cursor_x = left - pill_gap;
                            }
                        }
                    }
                    TopBarModuleId::Volume => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Volume, true) {
                            let icon_w = 18.0 * s;
                            let left = cursor_x - icon_w;
                            if left >= min_right_x {
                                let _ = draw_vec_speaker(
                                    &self.surface,
                                    left + icon_w * 0.5,
                                    h * 0.5,
                                    15.5 * s,
                                    text_c,
                                    self.telemetry.muted,
                                );
                                self.zones.push(HitZone {
                                    left: left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::Volume,
                                });
                                cursor_x = left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::Battery => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::Battery, self.telemetry.battery.is_some())
                        {
                            if let Some((pct, charging, saver)) = self.telemetry.battery {
                                let mode = self.config.battery.effective_display_mode();
                                let show_icon = mode != BatteryDisplayMode::PercentOnly;
                                let show_pct = mode != BatteryDisplayMode::IconOnly;
                                let fill_color = if self.config.battery.colorize_icon {
                                    battery_status_color(&status_tok, pct, charging, saver)
                                } else {
                                    None
                                };
                                let pct_str = format!("{pct}%");
                                let pct_w = if show_pct {
                                    self.surface.measure_text_width(&pct_str, &font_reg) + 3.0 * s
                                } else {
                                    0.0
                                };
                                let bat_w = if show_icon { 24.0 * s } else { 0.0 };
                                let gap_w = if show_icon && show_pct { 3.0 * s } else { 0.0 };
                                let total_w = pct_w + gap_w + bat_w;
                                let left_edge = cursor_x - total_w;
                                if left_edge >= min_right_x {
                                    if show_icon {
                                        let bat_h = 11.0 * s;
                                        let bat_left = cursor_x - bat_w;
                                        let bat_top = (h - bat_h) * 0.5;
                                        ctx.DrawRoundedRectangle(
                                            &D2D1_ROUNDED_RECT {
                                                rect: D2D_RECT_F {
                                                    left: bat_left,
                                                    top: bat_top,
                                                    right: bat_left + bat_w - 3.0 * s,
                                                    bottom: bat_top + bat_h,
                                                },
                                                radiusX: 2.5 * s,
                                                radiusY: 2.5 * s,
                                            },
                                            &text_b,
                                            (1.1 * s).clamp(1.0, 2.0),
                                            None,
                                        );
                                        ctx.FillRoundedRectangle(
                                            &D2D1_ROUNDED_RECT {
                                                rect: D2D_RECT_F {
                                                    left: bat_left + bat_w - 2.0 * s,
                                                    top: bat_top + 3.0 * s,
                                                    right: bat_left + bat_w,
                                                    bottom: bat_top + bat_h - 3.0 * s,
                                                },
                                                radiusX: 0.8 * s,
                                                radiusY: 0.8 * s,
                                            },
                                            &text_b,
                                        );
                                        let fill_brush_opt = fill_color
                                            .and_then(|c| self.surface.get_or_create_brush(c).ok());
                                        let fill_w =
                                            ((bat_w - 7.0 * s) * (pct as f32 / 100.0)).max(2.0 * s);
                                        ctx.FillRoundedRectangle(
                                            &D2D1_ROUNDED_RECT {
                                                rect: D2D_RECT_F {
                                                    left: bat_left + 2.0 * s,
                                                    top: bat_top + 2.0 * s,
                                                    right: bat_left + 2.0 * s + fill_w,
                                                    bottom: bat_top + bat_h - 2.0 * s,
                                                },
                                                radiusX: 1.0 * s,
                                                radiusY: 1.0 * s,
                                            },
                                            fill_brush_opt.as_ref().unwrap_or(&text_b),
                                        );
                                        if charging {
                                            let sym_c = if self.config.battery.colorize_icon
                                                || light_surface
                                            {
                                                white_c
                                            } else {
                                                D2D1_COLOR_F {
                                                    r: 0.08,
                                                    g: 0.10,
                                                    b: 0.14,
                                                    a: 0.96,
                                                }
                                            };
                                            let bcx = bat_left + (bat_w - 3.0 * s) * 0.5;
                                            let bcy = bat_top + bat_h * 0.5;
                                            if pct >= 80 {
                                                let _ = draw_vec_plug(
                                                    &self.surface,
                                                    bcx,
                                                    bcy,
                                                    bat_h * 0.92,
                                                    sym_c,
                                                );
                                            } else {
                                                let _ = draw_vec_bolt(
                                                    &self.surface,
                                                    bcx,
                                                    bcy,
                                                    bat_h * 0.92,
                                                    sym_c,
                                                );
                                            }
                                        }
                                    }
                                    if show_pct {
                                        let pct_right = if show_icon {
                                            cursor_x - bat_w - 2.0 * s
                                        } else {
                                            cursor_x
                                        };
                                        let pct_c = if !show_icon {
                                            fill_color.unwrap_or(text_c)
                                        } else {
                                            text_c
                                        };
                                        self.surface.draw_tabular_line(
                                            &pct_str,
                                            glass_core::T_BODY * s * ts,
                                            FontWeight::Medium,
                                            TextAlign::Leading,
                                            rtl,
                                            D2D_RECT_F {
                                                left: left_edge,
                                                top: 0.0,
                                                right: pct_right,
                                                bottom: h,
                                            },
                                            pct_c,
                                        );
                                    }
                                    self.zones.push(HitZone {
                                        left: left_edge - hit_pad,
                                        right: cursor_x + hit_pad,
                                        kind: HitZoneKind::Battery,
                                    });
                                    cursor_x = left_edge - pill_gap;
                                }
                            }
                        }
                    }
                    TopBarModuleId::Display => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Display, true) {
                            let d_w = 16.0 * s;
                            let d_left = cursor_x - d_w;
                            if d_left >= min_right_x {
                                let _ = draw_vec_display(
                                    &self.surface,
                                    d_left + d_w * 0.5,
                                    h * 0.5,
                                    15.5 * s,
                                    text_c,
                                );
                                self.zones.push(HitZone {
                                    left: d_left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::Display,
                                });
                                cursor_x = d_left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::Wifi => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Wifi, true) {
                            let wifi_w = 16.0 * s;
                            let wifi_left = cursor_x - wifi_w;
                            if wifi_left >= min_right_x {
                                if !self.telemetry.has_wifi_adapter
                                    && self.telemetry.ethernet_connected
                                {
                                    let _ = draw_vec_ethernet(
                                        &self.surface,
                                        wifi_left + wifi_w * 0.5,
                                        h * 0.5,
                                        15.0 * s,
                                        text_c,
                                    );
                                } else {
                                    let wifi_c = if self.telemetry.wifi_on {
                                        text_c
                                    } else {
                                        muted_c
                                    };
                                    let _ = draw_vec_wifi(
                                        &self.surface,
                                        wifi_left + wifi_w * 0.5,
                                        h * 0.5,
                                        15.5 * s,
                                        wifi_c,
                                    );
                                }
                                self.zones.push(HitZone {
                                    left: wifi_left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::Wifi,
                                });
                                cursor_x = wifi_left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::Bluetooth => {
                        if self.modules_cfg.is_visible(
                            TopBarModuleId::Bluetooth,
                            self.telemetry.bt_on || self.telemetry.bt_has_connected,
                        ) {
                            let bt_w = 15.0 * s;
                            let bt_left = cursor_x - bt_w;
                            if bt_left >= min_right_x {
                                let bt_c = if self.telemetry.bt_on {
                                    text_c
                                } else {
                                    muted_c
                                };
                                let _ = draw_vec_bluetooth_ex(
                                    &self.surface,
                                    bt_left + bt_w * 0.5,
                                    h * 0.5,
                                    14.5 * s,
                                    bt_c,
                                    self.telemetry.bt_on,
                                );
                                self.zones.push(HitZone {
                                    left: bt_left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::Bluetooth,
                                });
                                cursor_x = bt_left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::KeepAwake => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::KeepAwake, self.telemetry.keep_awake)
                        {
                            let ka_w = 15.0 * s;
                            let ka_left = cursor_x - ka_w;
                            if ka_left >= min_right_x {
                                let ka_c = if self.telemetry.keep_awake {
                                    accent_c
                                } else {
                                    muted_c
                                };
                                let _ = draw_vec_coffee(
                                    &self.surface,
                                    ka_left + ka_w * 0.5,
                                    h * 0.5,
                                    14.0 * s,
                                    ka_c,
                                );
                                self.zones.push(HitZone {
                                    left: ka_left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::KeepAwake,
                                });
                                cursor_x = ka_left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::Microphone => {
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::Microphone, self.telemetry.mic_usage.active)
                        {
                            let mic_w = 15.0 * s;
                            let mic_left = cursor_x - mic_w;
                            if mic_left >= min_right_x {
                                let mic_c = if self.telemetry.mic_muted {
                                    muted_c
                                } else {
                                    text_c
                                };
                                let _ = draw_vec_mic(
                                    &self.surface,
                                    mic_left + mic_w * 0.5,
                                    h * 0.5,
                                    14.5 * s,
                                    mic_c,
                                    self.telemetry.mic_muted,
                                );
                                if self.telemetry.mic_usage.active {
                                    let dot_c = color_with_alpha(tokens.warning, 0.98);
                                    if let Ok(dot_b) = self.surface.get_or_create_brush(dot_c) {
                                        ctx.FillEllipse(
                                            &D2D1_ELLIPSE {
                                                point: D2D_POINT_2F {
                                                    x: mic_left + mic_w - 1.5 * s,
                                                    y: h * 0.5 - 5.0 * s,
                                                },
                                                radiusX: 2.4 * s,
                                                radiusY: 2.4 * s,
                                            },
                                            &dot_b,
                                        );
                                    }
                                }
                                self.zones.push(HitZone {
                                    left: mic_left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::Microphone,
                                });
                                cursor_x = mic_left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::SystemTray => {
                        let tray_ctx_active = !self.telemetry.tray_icons.is_empty()
                            || self.telemetry.hidden_tray_count > 0;
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::SystemTray, tray_ctx_active)
                        {
                            drew_tray_this_frame = true;
                            let icon_sz = 16.0 * s;
                            let top_y = (h - icon_sz) * 0.5;
                            let hidden_n = self.telemetry.hidden_tray_count;
                            let drag_active =
                                self.tray_drag.as_ref().map(|d| d.active).unwrap_or(false);
                            let eff_chev_w = if hidden_n > 0 { 32.0 * s } else { 18.0 * s };
                            let icon_gap = 10.5 * s;
                            let pinned: Vec<TrayIconKey> = self
                                .telemetry
                                .tray_icons
                                .iter()
                                .filter(|it| it.is_promoted && !it.is_hidden)
                                .map(|it| it.key)
                                .collect();
                            let has_arrow = hidden_n > 0
                                || drag_active
                                || self
                                    .telemetry
                                    .tray_icons
                                    .iter()
                                    .any(|it| !it.is_promoted && !it.is_hidden);
                            let fit = tray_icons_that_fit(
                                pinned.len(),
                                cursor_x - min_right_x - 1.0,
                                icon_sz + icon_gap,
                                eff_chev_w,
                                has_arrow,
                            );
                            // The icons are laid out from the right, so the first ones give way.
                            self.tray_squeezed = pinned[..pinned.len() - fit].to_vec();
                            let overflow_items: Vec<&TrayAppIcon> = self
                                .telemetry
                                .tray_icons
                                .iter()
                                .filter(|it| self.is_under_tray_arrow(it))
                                .collect();
                            let chev_needed =
                                !overflow_items.is_empty() || hidden_n > 0 || drag_active;
                            let bar_y_px = self.last_slide_px;
                            let mut drawn_rects: Vec<(TrayIconKey, [i32; 4])> = Vec::new();
                            let mut chevron_rect = [0i32; 4];

                            for item in self
                                .telemetry
                                .tray_icons
                                .iter()
                                .filter(|it| it.is_promoted && !it.is_hidden)
                                .rev()
                                .take(fit)
                            {
                                let left = cursor_x - icon_sz;
                                let is_dragged_item = self
                                    .tray_drag
                                    .as_ref()
                                    .map(|d| d.active && d.key == item.key)
                                    .unwrap_or(false);
                                let dest = D2D_RECT_F {
                                    left,
                                    top: top_y,
                                    right: left + icon_sz,
                                    bottom: top_y + icon_sz,
                                };
                                let draw_opacity = if is_dragged_item { 0.32 } else { 1.0 };
                                if let Some(Some(bmp)) = self.tray_icon_cache.get(&(
                                    item.key,
                                    item.icon_revision,
                                    light_surface,
                                )) {
                                    let src = D2D_RECT_F {
                                        left: 0.0,
                                        top: 0.0,
                                        right: bmp.width as f32,
                                        bottom: bmp.height as f32,
                                    };
                                    ctx.DrawBitmap(
                                        &bmp.bitmap,
                                        Some(&dest),
                                        draw_opacity,
                                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                        Some(&src),
                                        None,
                                    );
                                } else {
                                    ctx.FillEllipse(
                                        &D2D1_ELLIPSE {
                                            point: D2D_POINT_2F {
                                                x: left + icon_sz * 0.5,
                                                y: top_y + icon_sz * 0.5,
                                            },
                                            radiusX: 5.5 * s,
                                            radiusY: 5.5 * s,
                                        },
                                        &accent_b,
                                    );
                                }
                                let tip = if item.draws_own_tip() {
                                    String::new()
                                } else if !item.tooltip.trim().is_empty() {
                                    item.tooltip.clone()
                                } else {
                                    item.name.clone()
                                };
                                let hit_l = left - 4.4 * s;
                                let hit_r = cursor_x + 4.4 * s;
                                drawn_rects.push((
                                    item.key,
                                    [
                                        dip_to_px(hit_l, self.dpi),
                                        bar_y_px,
                                        dip_to_px(hit_r, self.dpi),
                                        bar_y_px + dip_to_px(h, self.dpi),
                                    ],
                                ));
                                self.zones.push(HitZone {
                                    left: hit_l,
                                    right: hit_r,
                                    kind: HitZoneKind::TrayIcon {
                                        key: item.key,
                                        tooltip: tip,
                                    },
                                });
                                cursor_x = left - icon_gap;
                            }

                            let chev_left = cursor_x - eff_chev_w;
                            if chev_needed && chev_left > min_right_x {
                                let cy = h * 0.5;
                                let cx = chev_left + 9.0 * s;
                                self.tray_arrow_center_x_dip = cx;

                                let ov_gap = 8.5 * s;
                                let ov_pad = 7.0 * s;
                                let overflow_full_w = compute_tray_overflow_width_dip(
                                    overflow_items.len(),
                                    icon_sz,
                                    ov_gap,
                                    ov_pad,
                                );
                                self.tray_fits_inline =
                                    overflow_full_w <= chev_left - 9.0 * s - min_right_x - 6.0 * s;
                                let expand = compute_tray_expand_layout(
                                    overflow_full_w,
                                    self.tray_expand_spring.value,
                                );

                                // Highlight divider pill while dragging a tray icon across the arrow
                                if drag_active {
                                    let div_r = D2D_RECT_F {
                                        left: chev_left - 2.0 * s,
                                        top: 3.0 * s,
                                        right: cursor_x + 2.0 * s,
                                        bottom: h - 3.0 * s,
                                    };
                                    if let Ok(div_bg) = self
                                        .surface
                                        .get_or_create_brush(color_with_alpha(tokens.accent, 0.22))
                                    {
                                        ctx.FillRoundedRectangle(
                                            &D2D1_ROUNDED_RECT {
                                                rect: div_r,
                                                radiusX: 5.5 * s,
                                                radiusY: 5.5 * s,
                                            },
                                            &div_bg,
                                        );
                                    }
                                    ctx.DrawLine(
                                        D2D_POINT_2F { x: cx, y: 3.5 * s },
                                        D2D_POINT_2F {
                                            x: cx,
                                            y: h - 3.5 * s,
                                        },
                                        &accent_b,
                                        1.5,
                                        None,
                                    );
                                }

                                // Smooth 180°-rotating chevron (`<` collapsed -> `>` expanded)
                                let p_top = rotate_point_deg(
                                    cx + 2.0 * s,
                                    cy - 3.6 * s,
                                    cx,
                                    cy,
                                    expand.arrow_rotation_deg,
                                );
                                let p_tip = rotate_point_deg(
                                    cx - 2.2 * s,
                                    cy,
                                    cx,
                                    cy,
                                    expand.arrow_rotation_deg,
                                );
                                let p_bot = rotate_point_deg(
                                    cx + 2.0 * s,
                                    cy + 3.6 * s,
                                    cx,
                                    cy,
                                    expand.arrow_rotation_deg,
                                );
                                let chev_brush = if self.tray_expanded || drag_active {
                                    &text_b
                                } else {
                                    &muted_b
                                };
                                let stroke_w = (1.5 * s).clamp(1.2, 2.3);
                                ctx.DrawLine(
                                    D2D_POINT_2F {
                                        x: p_top.0,
                                        y: p_top.1,
                                    },
                                    D2D_POINT_2F {
                                        x: p_tip.0,
                                        y: p_tip.1,
                                    },
                                    chev_brush,
                                    stroke_w,
                                    None,
                                );
                                ctx.DrawLine(
                                    D2D_POINT_2F {
                                        x: p_tip.0,
                                        y: p_tip.1,
                                    },
                                    D2D_POINT_2F {
                                        x: p_bot.0,
                                        y: p_bot.1,
                                    },
                                    chev_brush,
                                    stroke_w,
                                    None,
                                );

                                if hidden_n > 0 {
                                    let b_sz = 14.5 * s;
                                    let bx = cx + 6.5 * s;
                                    let by = (h - b_sz) * 0.5;
                                    let br = D2D_RECT_F {
                                        left: bx,
                                        top: by,
                                        right: bx + b_sz,
                                        bottom: by + b_sz,
                                    };
                                    ctx.FillRoundedRectangle(
                                        &D2D1_ROUNDED_RECT {
                                            rect: br,
                                            radiusX: b_sz * 0.5,
                                            radiusY: b_sz * 0.5,
                                        },
                                        &accent_b,
                                    );
                                    let lbl = if hidden_n > 9 {
                                        "9+".to_string()
                                    } else {
                                        hidden_n.to_string()
                                    };
                                    let lw: Vec<u16> = lbl.encode_utf16().collect();
                                    ctx.DrawText(
                                        &lw,
                                        &font_badge,
                                        &br,
                                        &white_b,
                                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                    );
                                }
                                let hit_l = chev_left - 3.2 * s;
                                let hit_r = cursor_x + 3.2 * s;
                                chevron_rect = [
                                    dip_to_px(hit_l, self.dpi),
                                    bar_y_px,
                                    dip_to_px(hit_r, self.dpi),
                                    bar_y_px + dip_to_px(h, self.dpi),
                                ];
                                self.zones.push(HitZone {
                                    left: hit_l,
                                    right: hit_r,
                                    kind: HitZoneKind::TrayOverflow,
                                });
                                cursor_x = chev_left - 9.0 * s;

                                // Smooth expandable inline hidden tray container
                                // using RAII ClipRectGuard + OpacityLayerGuard (zero brush-cache churn)
                                if expand.visible_width_dip > 1.5 && !overflow_items.is_empty() {
                                    let container_right = cursor_x;
                                    let max_avail =
                                        (container_right - min_right_x - 6.0 * s).max(0.0);
                                    let draw_w = expand.visible_width_dip.min(max_avail);
                                    if draw_w > 2.0 {
                                        let container_left = container_right - draw_w;
                                        let container_rect = D2D_RECT_F {
                                            left: container_left,
                                            top: 2.8 * s,
                                            right: container_right,
                                            bottom: h - 2.8 * s,
                                        };
                                        {
                                            let _clip = ClipRectGuard::push(ctx, container_rect);
                                            let _layer = self
                                                .surface
                                                .push_opacity_layer(expand.opacity, container_rect);
                                            let rr = D2D1_ROUNDED_RECT {
                                                rect: container_rect,
                                                radiusX: 7.0 * s,
                                                radiusY: 7.0 * s,
                                            };
                                            ctx.FillRoundedRectangle(&rr, &pill_b);

                                            let mut ov_cursor =
                                                container_right - ov_pad + expand.slide_offset_dip;
                                            for item in overflow_items.iter().rev() {
                                                let left = ov_cursor - icon_sz;
                                                if left + icon_sz < container_left {
                                                    break;
                                                }
                                                let is_dragged_ov = self
                                                    .tray_drag
                                                    .as_ref()
                                                    .map(|d| d.active && d.key == item.key)
                                                    .unwrap_or(false);
                                                let dest = D2D_RECT_F {
                                                    left,
                                                    top: top_y,
                                                    right: left + icon_sz,
                                                    bottom: top_y + icon_sz,
                                                };
                                                let op = if is_dragged_ov { 0.32 } else { 1.0 };
                                                if let Some(Some(bmp)) = self.tray_icon_cache.get(
                                                    &(item.key, item.icon_revision, light_surface),
                                                ) {
                                                    let src = D2D_RECT_F {
                                                        left: 0.0,
                                                        top: 0.0,
                                                        right: bmp.width as f32,
                                                        bottom: bmp.height as f32,
                                                    };
                                                    ctx.DrawBitmap(
                                                        &bmp.bitmap,
                                                        Some(&dest),
                                                        op,
                                                        D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                                                        Some(&src),
                                                        None,
                                                    );
                                                } else {
                                                    ctx.FillEllipse(
                                                        &D2D1_ELLIPSE {
                                                            point: D2D_POINT_2F {
                                                                x: left + icon_sz * 0.5,
                                                                y: top_y + icon_sz * 0.5,
                                                            },
                                                            radiusX: 5.0 * s,
                                                            radiusY: 5.0 * s,
                                                        },
                                                        &accent_b,
                                                    );
                                                }
                                                if expand.progress > 0.35
                                                    && left >= container_left - 2.0
                                                {
                                                    let tip = if item.draws_own_tip() {
                                                        String::new()
                                                    } else if !item.tooltip.trim().is_empty() {
                                                        item.tooltip.clone()
                                                    } else {
                                                        item.name.clone()
                                                    };
                                                    let hl = (left - 3.2 * s).max(container_left);
                                                    let hr = (left + icon_sz + 3.2 * s)
                                                        .min(container_right);
                                                    drawn_rects.push((
                                                        item.key,
                                                        [
                                                            dip_to_px(hl, self.dpi),
                                                            bar_y_px,
                                                            dip_to_px(hr, self.dpi),
                                                            bar_y_px + dip_to_px(h, self.dpi),
                                                        ],
                                                    ));
                                                    self.zones.push(HitZone {
                                                        left: hl,
                                                        right: hr,
                                                        kind: HitZoneKind::TrayIcon {
                                                            key: item.key,
                                                            tooltip: tip,
                                                        },
                                                    });
                                                }
                                                ov_cursor = left - ov_gap;
                                            }
                                        }
                                        cursor_x = container_left - 8.5 * s;
                                    }
                                } else {
                                    cursor_x = chev_left - 9.5 * s;
                                }
                            }

                            // Popups of tray apps anchor to the main bar.
                            if self.extra.is_none() {
                                self.tray_mirror
                                    .update_icon_rects(&drawn_rects, chevron_rect);
                            }
                        }
                    }
                    TopBarModuleId::AudioEqualizer => {
                        let media_playing = self
                            .telemetry
                            .media
                            .as_ref()
                            .map(|m| m.is_playing && m.has_track())
                            .unwrap_or(false);
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::AudioEqualizer, media_playing)
                        {
                            let pill_w = 26.0 * s;
                            let pill_left = cursor_x - pill_w;
                            if pill_left > min_right_x + 6.0 * s {
                                let pill_r = D2D_RECT_F {
                                    left: pill_left,
                                    top: 3.5 * s,
                                    right: cursor_x,
                                    bottom: h - 3.5 * s,
                                };
                                let pill_rr = D2D1_ROUNDED_RECT {
                                    rect: pill_r,
                                    radiusX: (h - 7.0 * s) * 0.5,
                                    radiusY: (h - 7.0 * s) * 0.5,
                                };
                                if media_flyout_open {
                                    if let Ok(ab) = self.surface.get_or_create_brush(
                                        color_with_alpha(tokens.accent_soft, 0.74),
                                    ) {
                                        ctx.FillRoundedRectangle(&pill_rr, &ab);
                                    } else {
                                        ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                    }
                                } else {
                                    ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                }
                                let eq_col = if media_playing {
                                    color_with_alpha(tokens.accent, 0.95)
                                } else {
                                    muted_c
                                };
                                self.eq_slots.push(EqSlot {
                                    cx: pill_left + pill_w * 0.5,
                                    cy: h * 0.5,
                                    max_h: (h - 11.0 * s).max(8.0 * s),
                                    scale: s,
                                    playing: media_playing,
                                    color: eq_col,
                                });
                                self.zones.push(HitZone {
                                    left: pill_left - 2.5 * s,
                                    right: cursor_x + 2.5 * s,
                                    kind: HitZoneKind::MediaPopup,
                                });
                                cursor_x = pill_left - pill_gap;
                            }
                        }
                    }
                    TopBarModuleId::MediaPlayer => {
                        let media_active = self
                            .telemetry
                            .media
                            .as_ref()
                            .map(|m| m.has_track())
                            .unwrap_or(false);
                        if self
                            .modules_cfg
                            .is_visible(TopBarModuleId::MediaPlayer, media_active)
                        {
                            if let Some(ref track) = self.telemetry.media {
                                if track.has_track() {
                                    let line = track.display_line(28);
                                    let measured =
                                        self.surface.measure_text_width(&line, &font_media);
                                    let avail_for_media =
                                        (cursor_x - min_right_x - 8.0 * s).max(0.0);
                                    let bw = 19.0 * s;
                                    let pw_btn = 20.5 * s;
                                    let show_inline_viz = self.config.media.visualizer_in_topbar;
                                    let eq_slot_w = if show_inline_viz { 26.0 * s } else { 0.0 };
                                    let btn_pad_r = 7.5 * s;
                                    let full_controls_w = 1.0 * s
                                        + 4.5 * s
                                        + bw * 2.0
                                        + pw_btn
                                        + eq_slot_w
                                        + btn_pad_r;
                                    let tray_n = self
                                        .telemetry
                                        .tray_icons
                                        .iter()
                                        .filter(|it| it.is_promoted && !it.is_hidden)
                                        .count();
                                    let budget = compute_topbar_width_budget(
                                        w,
                                        left_x,
                                        if has_center { total_center_w } else { 0.0 },
                                        (w - cursor_x).max(0.0),
                                        &[],
                                        Some(measured + 20.0 * s),
                                        full_controls_w,
                                        tray_n,
                                        26.5 * s,
                                        26.0 * s,
                                    );
                                    if let Some(cap_dip) = budget.media_title_cap_dip {
                                        let show_controls = budget.media_show_controls;
                                        let controls_w =
                                            if show_controls { full_controls_w } else { 0.0 };
                                        let max_text_w = (avail_for_media - controls_w).max(0.0);
                                        let text_w =
                                            (measured + 20.0 * s).min(cap_dip * s).min(max_text_w);
                                        if text_w >= 64.0 * s {
                                            // The pill grows or shrinks while the texts change.
                                            let from = self.media_text_from.min(max_text_w);
                                            // Laid out at the wider end: a width that moves would trim the text anew each frame.
                                            let layout_w = text_w.max(from) - 18.0 * s;
                                            let text_w = from
                                                + (text_w - from) * self.media_swap.text_travel();
                                            self.media_text_w = text_w;
                                            let pill_w = text_w + controls_w;
                                            let pill_left = cursor_x - pill_w;
                                            let pill_r = D2D_RECT_F {
                                                left: pill_left,
                                                top: 3.5 * s,
                                                right: cursor_x,
                                                bottom: h - 3.5 * s,
                                            };
                                            let pill_rad = (pill_r.bottom - pill_r.top) * 0.5;
                                            let pill_rr = D2D1_ROUNDED_RECT {
                                                rect: pill_r,
                                                radiusX: pill_rad,
                                                radiusY: pill_rad,
                                            };
                                            // ONE continuous capsule: active Media Flyout tints the entire live capsule
                                            // so track skips resize smoothly with zero stale/severed sub-rectangles.
                                            let cap_pressed = matches!(
                                                self.pressed_zone_kind,
                                                Some(HitZoneKind::MediaPopup)
                                            );
                                            let cap_hovered = !media_flyout_open
                                                && !self.popover_mgr.is_open()
                                                && matches!(
                                                    self.hovered_zone_kind,
                                                    Some(HitZoneKind::MediaPopup)
                                                );
                                            if media_flyout_open {
                                                if let Ok(ab) = self.surface.get_or_create_brush(
                                                    color_with_alpha(tokens.accent_soft, 0.74),
                                                ) {
                                                    ctx.FillRoundedRectangle(&pill_rr, &ab);
                                                } else {
                                                    ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                                }
                                            } else if cap_pressed {
                                                let pc = blend_rgba(
                                                    [1.0, 1.0, 1.0, 0.22],
                                                    [0.0, 0.0, 0.0, 0.14],
                                                    lb,
                                                );
                                                if let Ok(pb) = self.surface.get_or_create_brush(pc)
                                                {
                                                    ctx.FillRoundedRectangle(&pill_rr, &pb);
                                                } else {
                                                    ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                                }
                                            } else if cap_hovered {
                                                let hc = blend_rgba(
                                                    [1.0, 1.0, 1.0, 0.15],
                                                    [0.0, 0.0, 0.0, 0.09],
                                                    lb,
                                                );
                                                if let Ok(hb) = self.surface.get_or_create_brush(hc)
                                                {
                                                    ctx.FillRoundedRectangle(&pill_rr, &hb);
                                                } else {
                                                    ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                                }
                                            } else {
                                                ctx.FillRoundedRectangle(&pill_rr, &pill_b);
                                            }
                                            let text_left = pill_left + 12.0 * s;
                                            // Up to the edges of the pill, so the slide does not cut the letters.
                                            let block = D2D_RECT_F {
                                                left: pill_left,
                                                top: 0.0,
                                                right: pill_left + text_w,
                                                bottom: h,
                                            };
                                            self.media_swap.draw_with(&self.surface, block, s, |_, line, dx| {
                                                let line = shorten_line(line, 28);
                                                let lw: Vec<u16> = line.encode_utf16().collect();
                                                ctx.DrawText(
                                                    &lw,
                                                    &font_media,
                                                    &D2D_RECT_F {
                                                        left: text_left + dx,
                                                        right: text_left + layout_w + dx,
                                                        ..block
                                                    },
                                                    &text_b,
                                                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                                );
                                            });

                                            if show_controls {
                                                let bx = pill_left + text_w + 4.5 * s;
                                                let skip_sz = 10.2 * s;
                                                let play_sz = 11.2 * s;
                                                let prev_cx = bx + bw * 0.5;
                                                let play_cx = bx + bw + pw_btn * 0.5;
                                                let next_cx = bx + bw + pw_btn + bw * 0.5;

                                                let prev_pressed = track.prev_enabled
                                                    && matches!(
                                                        self.pressed_zone_kind,
                                                        Some(HitZoneKind::MediaPrev)
                                                    );
                                                let prev_hovered = track.prev_enabled
                                                    && !self.popover_mgr.is_open()
                                                    && matches!(
                                                        self.hovered_zone_kind,
                                                        Some(HitZoneKind::MediaPrev)
                                                    );
                                                let play_pressed = track.play_pause_enabled
                                                    && matches!(
                                                        self.pressed_zone_kind,
                                                        Some(HitZoneKind::MediaPlayPause)
                                                    );
                                                let play_hovered = track.play_pause_enabled
                                                    && !self.popover_mgr.is_open()
                                                    && matches!(
                                                        self.hovered_zone_kind,
                                                        Some(HitZoneKind::MediaPlayPause)
                                                    );
                                                let next_pressed = track.next_enabled
                                                    && matches!(
                                                        self.pressed_zone_kind,
                                                        Some(HitZoneKind::MediaNext)
                                                    );
                                                let next_hovered = track.next_enabled
                                                    && !self.popover_mgr.is_open()
                                                    && matches!(
                                                        self.hovered_zone_kind,
                                                        Some(HitZoneKind::MediaNext)
                                                    );

                                                let btn_hover_c = blend_rgba(
                                                    [1.0, 1.0, 1.0, 0.14],
                                                    [0.0, 0.0, 0.0, 0.09],
                                                    lb,
                                                );
                                                let btn_press_c = blend_rgba(
                                                    [1.0, 1.0, 1.0, 0.23],
                                                    [0.0, 0.0, 0.0, 0.15],
                                                    lb,
                                                );
                                                for (btn_cx, is_play, is_hov, is_prs) in [
                                                    (prev_cx, false, prev_hovered, prev_pressed),
                                                    (play_cx, true, play_hovered, play_pressed),
                                                    (next_cx, false, next_hovered, next_pressed),
                                                ] {
                                                    if is_prs || is_hov {
                                                        let c = if is_prs {
                                                            btn_press_c
                                                        } else {
                                                            btn_hover_c
                                                        };
                                                        if let Ok(bb) =
                                                            self.surface.get_or_create_brush(c)
                                                        {
                                                            let cr =
                                                                compute_inline_media_btn_circle_radius(
                                                                    pill_r.top,
                                                                    pill_r.bottom,
                                                                    s,
                                                                    is_play,
                                                                    is_prs,
                                                                );
                                                            ctx.FillEllipse(
                                                                &D2D1_ELLIPSE {
                                                                    point: D2D_POINT_2F {
                                                                        x: btn_cx,
                                                                        y: h * 0.5,
                                                                    },
                                                                    radiusX: cr,
                                                                    radiusY: cr,
                                                                },
                                                                &bb,
                                                            );
                                                        }
                                                    }
                                                }

                                                let prev_c = if !track.prev_enabled {
                                                    color_with_alpha(muted_c, 0.34)
                                                } else if prev_hovered || prev_pressed {
                                                    text_c
                                                } else {
                                                    muted_c
                                                };
                                                let play_c = if track.play_pause_enabled {
                                                    text_c
                                                } else {
                                                    color_with_alpha(text_c, 0.34)
                                                };
                                                let next_c = if !track.next_enabled {
                                                    color_with_alpha(muted_c, 0.34)
                                                } else if next_hovered || next_pressed {
                                                    text_c
                                                } else {
                                                    muted_c
                                                };
                                                let _ = draw_vec_media_prev(
                                                    &self.surface,
                                                    prev_cx,
                                                    h * 0.5,
                                                    skip_sz,
                                                    prev_c,
                                                );
                                                if track.is_playing {
                                                    let _ = draw_vec_media_pause(
                                                        &self.surface,
                                                        play_cx,
                                                        h * 0.5,
                                                        play_sz,
                                                        play_c,
                                                    );
                                                } else {
                                                    let _ = draw_vec_media_play(
                                                        &self.surface,
                                                        play_cx + 0.4 * s,
                                                        h * 0.5,
                                                        play_sz,
                                                        play_c,
                                                    );
                                                }
                                                let _ = draw_vec_media_next(
                                                    &self.surface,
                                                    next_cx,
                                                    h * 0.5,
                                                    skip_sz,
                                                    next_c,
                                                );
                                                if show_inline_viz {
                                                    self.eq_slots.push(EqSlot {
                                                        cx: bx + bw + pw_btn + bw + 14.0 * s,
                                                        cy: h * 0.5,
                                                        max_h: (h - 12.0 * s).max(10.0 * s),
                                                        scale: s,
                                                        playing: track.is_playing,
                                                        color: text_c,
                                                    });
                                                }

                                                self.zones.push(HitZone {
                                                    left: pill_left,
                                                    right: bx - 1.0,
                                                    kind: HitZoneKind::MediaPopup,
                                                });
                                                if track.prev_enabled {
                                                    self.zones.push(HitZone {
                                                        left: bx,
                                                        right: bx + bw,
                                                        kind: HitZoneKind::MediaPrev,
                                                    });
                                                }
                                                if track.play_pause_enabled {
                                                    self.zones.push(HitZone {
                                                        left: bx + bw,
                                                        right: bx + bw + pw_btn,
                                                        kind: HitZoneKind::MediaPlayPause,
                                                    });
                                                }
                                                if track.next_enabled {
                                                    self.zones.push(HitZone {
                                                        left: bx + bw + pw_btn,
                                                        right: bx + bw + pw_btn + bw,
                                                        kind: HitZoneKind::MediaNext,
                                                    });
                                                }
                                                if show_inline_viz {
                                                    self.zones.push(HitZone {
                                                        left: bx + bw + pw_btn + bw,
                                                        right: cursor_x,
                                                        kind: HitZoneKind::MediaPopup,
                                                    });
                                                }
                                            } else {
                                                self.zones.push(HitZone {
                                                    left: pill_left,
                                                    right: cursor_x,
                                                    kind: HitZoneKind::MediaPopup,
                                                });
                                            }
                                            cursor_x = pill_left - pill_gap;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    TopBarModuleId::Logo => {
                        if self.modules_cfg.is_visible(TopBarModuleId::Logo, true) {
                            let lw = 18.0 * s;
                            let left = cursor_x - lw;
                            if left >= min_right_x {
                                let _ = draw_vec_glass_emblem(
                                    &self.surface,
                                    left + lw * 0.5,
                                    h * 0.5,
                                    15.0 * s,
                                    text_c,
                                );
                                self.zones.push(HitZone {
                                    left: left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::SystemLogo,
                                });
                                cursor_x = left - mod_gap;
                            }
                        }
                    }
                    TopBarModuleId::ActiveApp => {
                        if self.modules_cfg.is_visible(TopBarModuleId::ActiveApp, true) {
                            let app_m = self
                                .surface
                                .measure_text_width(&self.telemetry.app_name, &font_bold)
                                .clamp(34.0 * s, 160.0 * s);
                            let left = cursor_x - app_m;
                            if left >= min_right_x {
                                let app_w: Vec<u16> =
                                    self.telemetry.app_name.encode_utf16().collect();
                                ctx.DrawText(&app_w, &font_bold, &D2D_RECT_F { left, top: 0.0, right: cursor_x, bottom: h }, &text_b, D2D1_DRAW_TEXT_OPTIONS_CLIP, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);
                                self.zones.push(HitZone {
                                    left: left - hit_pad,
                                    right: cursor_x + hit_pad,
                                    kind: HitZoneKind::ActiveApp,
                                });
                                cursor_x = left - pill_gap;
                            }
                        }
                    }
                }
            }
            if !drew_tray_this_frame {
                // Popups of tray apps anchor to the main bar.
                if self.extra.is_none() {
                    self.tray_mirror.update_icon_rects(&[], [0; 4]);
                }
            }

            // Floating ghost capsule while dragging a tray icon across the arrow divider
            if let Some(ref drag) = self.tray_drag {
                if drag.active {
                    let g_sz = 20.0 * s;
                    let gx = (drag.cur_x_dip - g_sz * 0.5).clamp(4.0, w - g_sz - 4.0);
                    let gy = (h - g_sz) * 0.5;
                    let gr = D2D_RECT_F {
                        left: gx,
                        top: gy,
                        right: gx + g_sz,
                        bottom: gy + g_sz,
                    };
                    let target_promoted = classify_tray_drop_promoted(
                        drag.cur_x_dip,
                        drag.cur_y_dip,
                        h,
                        self.tray_arrow_center_x_dip,
                        rtl,
                    );
                    let ring_c = if target_promoted {
                        accent_c
                    } else {
                        blend_rgba([0.78, 0.82, 0.92, 0.90], [0.28, 0.32, 0.44, 0.90], lb)
                    };
                    let ghost_fill =
                        blend_rgba([0.14, 0.17, 0.24, 0.92], [0.98, 0.99, 1.0, 0.94], lb);
                    if let (Ok(gf), Ok(rb)) = (
                        self.surface.get_or_create_brush(ghost_fill),
                        self.surface.get_or_create_brush(ring_c),
                    ) {
                        let grr = D2D1_ROUNDED_RECT {
                            rect: gr,
                            radiusX: 6.0 * s,
                            radiusY: 6.0 * s,
                        };
                        ctx.FillRoundedRectangle(&grr, &gf);
                        ctx.DrawRoundedRectangle(&grr, &rb, 1.35, None);
                    }
                    if let Some(Some(bmp)) =
                        self.tray_icon_cache
                            .get(&(drag.key, drag.icon_revision, light_surface))
                    {
                        let ic_pad = 2.0 * s;
                        let dest = D2D_RECT_F {
                            left: gx + ic_pad,
                            top: gy + ic_pad,
                            right: gx + g_sz - ic_pad,
                            bottom: gy + g_sz - ic_pad,
                        };
                        let src = D2D_RECT_F {
                            left: 0.0,
                            top: 0.0,
                            right: bmp.width as f32,
                            bottom: bmp.height as f32,
                        };
                        ctx.DrawBitmap(
                            &bmp.bitmap,
                            Some(&dest),
                            1.0,
                            D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
                            Some(&src),
                            None,
                        );
                    }
                }
            }
        }

        // Integrated seamless Glass Island (concave Notch attached directly below TopBar)
        if self.notch_mode_active() {
            let timer_snap = glass_powertools::get_glass_island_timer_snapshot();
            let media_ref = self.telemetry.media.as_ref();
            let mut ind_tok = if light_surface { light_tok } else { dark_tok };
            ind_tok.dark = !light_surface;
            ind_tok.effects.blur_enabled = self.effective_blur_enabled();
            let eq_bar_accent = {
                let dr = (self.cur_bg[0] - ind_tok.accent.r).abs();
                let dg = (self.cur_bg[1] - ind_tok.accent.g).abs();
                let db = (self.cur_bg[2] - ind_tok.accent.b).abs();
                if self.cur_bg[3] > 0.45 && (dr + dg + db) < 0.70 {
                    let lum = wcag_relative_luminance(self.cur_bg);
                    if lum > 0.189 {
                        D2D1_COLOR_F {
                            r: LIGHT_INK_RGB[0] as f32 / 255.0,
                            g: LIGHT_INK_RGB[1] as f32 / 255.0,
                            b: LIGHT_INK_RGB[2] as f32 / 255.0,
                            a: 0.96,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: 0.98,
                            g: 0.99,
                            b: 1.0,
                            a: 0.96,
                        }
                    }
                } else {
                    color_with_alpha(ind_tok.accent, 0.96)
                }
            };
            let avail_w = if self.lang.is_rtl() {
                let left_bound = self
                    .zones
                    .iter()
                    .filter(|z| z.right < self.notch_inline_anchor_x_dip - 2.0)
                    .map(|z| z.right)
                    .fold(16.0 * s, f32::max)
                    + 6.0 * s;
                (self.notch_inline_anchor_x_dip - left_bound).max(0.0)
            } else {
                let right_bound = self
                    .zones
                    .iter()
                    .filter(|z| z.left > self.notch_inline_anchor_x_dip + 2.0)
                    .map(|z| z.left)
                    .fold(w - 16.0 * s, f32::min)
                    - 6.0 * s;
                (right_bound - self.notch_inline_anchor_x_dip).max(0.0)
            };
            self.notch.draw_island_trigger(
                &self.surface,
                self.notch_inline_anchor_x_dip,
                avail_w,
                h,
                self.lang.is_rtl(),
                media_ref,
                &self.telemetry.mic_usage,
                timer_snap.as_ref(),
                &ind_tok,
                eq_bar_accent,
            );
            let weather_summary =
                if self.config.topbar.weather.enabled && self.config.topbar.weather.has_coords {
                    let wcfg = &self.config.topbar.weather;
                    glass_win_shell::get_cached_weather(
                        wcfg.latitude,
                        wcfg.longitude,
                        wcfg.use_fahrenheit,
                    )
                    .map(|snap| glass_core::format_temperature(snap.temp))
                } else {
                    None
                };
            self.notch.render_notch_dropdown(
                &self.surface,
                w,
                h,
                self.cur_bg,
                media_ref,
                &self.telemetry.mic_usage,
                timer_snap.as_ref(),
                &ind_tok,
                self.lang,
                self.config.topbar.clock_24h,
                weather_summary.as_deref(),
                self.telemetry
                    .battery
                    .map(|(pct, plugged_in, _)| (pct, plugged_in)),
            );
            if self.notch.lyrics_returning() {
                self.mark_animating();
            }
            if let Some(ms) = self.notch.lyric_wake.take() {
                unsafe {
                    // Without the timer the line waits for the next repaint of the bar.
                    if SetTimer(self.bar_hwnd, TIMER_NOTCH_LYRIC_ID, ms, None) == 0 {
                        glass_core::logging::log_msg(
                            glass_core::LogLevel::Warn,
                            "island",
                            "lyrics timer was not armed",
                        );
                    }
                }
            }
            let bar_h_px = dip_to_px(h, self.dpi).max(20);
            let eff_blur = self.effective_blur_enabled();
            let notch_collapsing = !eff_blur || self.notch.current_ext_h_dip() <= 0.5;
            if notch_collapsing {
                let dark = self.effective_dark();
                if let Some(ref mut nb) = self.notch_blur {
                    self.notch
                        .sync_notch_backdrop(nb, self.screen_w_px, self.dpi, false, dark);
                }
            }
            self.notch.sync_window_rgn(
                self.bar_hwnd,
                self.screen_w_px,
                bar_h_px,
                self.dpi,
                self.last_notch_win_h_px > bar_h_px,
            );
        }

        if let Some(ref ak) = self.active_zone_kind {
            if !ak.uses_inline_capsule_state() {
                if let Some((nl, nr)) = resolve_active_zone_bounds_for_zones(Some(ak), &self.zones)
                {
                    let changed = self
                        .active_zone_rect
                        .map(|(ol, or)| (ol - nl).abs() > 0.5 || (or - nr).abs() > 0.5)
                        .unwrap_or(true);
                    if changed {
                        self.active_zone_rect = Some((nl, nr));
                        unsafe {
                            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(
                                self.bar_hwnd,
                                None,
                                false,
                            );
                        }
                    }
                }
            }
        }

        if keep_base && (!self.eq_slots.is_empty() || self.notch.has_trigger_wave()) {
            let bar_h_px = dip_to_px(h, self.dpi).max(1) as u32;
            match self.surface.capture_frame(bar_h_px) {
                Ok(base) => self.eq_base = Some(base),
                Err(e) => {
                    glass_core::logging::log_once(
                        glass_core::LogLevel::Warn,
                        "topbar",
                        &format!("No snapshot of the bar, every equalizer frame repaints it: {e}"),
                    );
                }
            }
        }
        self.draw_eq_slots(&audio_viz_frame());
        self.present(frame);
        // Sync expanded notch backdrop strictly AFTER D2D Present() so blur never precedes text.
        if self.notch_mode_active()
            && self.effective_blur_enabled()
            && self.notch.current_ext_h_dip() > 0.5
        {
            let dark = self.effective_dark();
            if let Some(ref mut nb) = self.notch_blur {
                self.notch
                    .sync_notch_backdrop(nb, self.screen_w_px, self.dpi, true, dark);
            }
        }
    }
}
