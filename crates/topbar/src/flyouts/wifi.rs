//! Wi-Fi and Ethernet flyout: drawing and clicks.

use super::*;

impl FlyoutState {
    /// Draws the panel. `false` leaves the frame unpresented.
    pub(super) unsafe fn render_wifi(&self, paint: &PanelPaint) -> bool {
        let FlyoutKind::Wifi {
            status,
            net_scroll,
            status_note,
            scanning,
            loading,
            switch_anim,
            spin_angle,
            password_target,
            password_buf,
            password_masked,
            connecting_ssid,
            error_msg,
        } = &self.kind
        else {
            return true;
        };
        let PanelPaint {
            ctx,
            tokens,
            dark,
            a,
            hdr_left,
            text_c,
            sub_c,
            pill_idle_c,
            accent_c,
            vec_white,
            text_b,
            sub_b,
            idle_b,
            well_b,
            hover_b,
            accent_b,
            danger_b,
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
        let wl = compute_wifi_layout_ex(status, password_target.is_some(), error_msg.is_some());
        let title_lbl = if !status.has_wifi_adapter && status.ethernet_connected {
            self.lang.t("wifi.ethernet")
        } else {
            self.lang.t("mod.wifi")
        };
        let gear_r = self.header_gear_rect();
        draw_text(
            title_lbl,
            font_hdr,
            D2D_RECT_F {
                left: hdr_left,
                top: 10.0,
                right: gear_r.left - 58.0,
                bottom: 36.0,
            },
            text_b,
        );

        if status.has_wifi_adapter {
            let sw = D2D_RECT_F {
                left: gear_r.left - 50.0,
                top: 13.0,
                right: gear_r.left - 8.0,
                bottom: 35.0,
            };
            let anim_t = switch_anim.clamp(0.0, 1.0);
            let track_c = D2D1_COLOR_F {
                r: pill_idle_c.r + (accent_c.r - pill_idle_c.r) * anim_t,
                g: pill_idle_c.g + (accent_c.g - pill_idle_c.g) * anim_t,
                b: pill_idle_c.b + (accent_c.b - pill_idle_c.b) * anim_t,
                a: pill_idle_c.a + (accent_c.a - pill_idle_c.a) * anim_t,
            };
            if let Ok(sw_b) = self.surface.get_or_create_brush(track_c) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: sw,
                        radiusX: 11.0,
                        radiusY: 11.0,
                    },
                    &sw_b,
                );
            }
            let knob_x = (sw.left + 11.0) + ((sw.right - 11.0) - (sw.left + 11.0)) * anim_t;
            if let Ok(sh_b) = self.surface.get_or_create_brush(D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.24 * a,
            }) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: knob_x, y: 25.0 },
                        radiusX: tokens.radii.control,
                        radiusY: tokens.radii.control,
                    },
                    &sh_b,
                );
            }
            if let Ok(kb) = self
                .surface
                .get_or_create_brush(glass_gfx::toggle_knob_color(a))
            {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: knob_x, y: 24.0 },
                        radiusX: tokens.radii.control,
                        radiusY: tokens.radii.control,
                    },
                    &kb,
                );
            }
        }
        draw_header_gear(self.hover_row == Some(997));

        draw_sep(44.0);

        let draw_link_text = |name: &str, detail: &str, row_y: f32, right: f32| {
            let line = |top: f32, bottom: f32| D2D_RECT_F {
                left: 49.0,
                top: row_y + top,
                right: right.max(96.0),
                bottom: row_y + bottom,
            };
            draw_text(name, font_reg, line(4.0, 24.0), text_b);
            draw_text(detail, font_sm, line(22.0, 40.0), sub_b);
        };

        // 1. Dedicated Ethernet card (only when Ethernet is active, completely separate from Wi-Fi!)
        if let Some(ey) = wl.eth_y {
            let ecy = ey + WIFI_LINK_ROW_H * 0.5;
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: 29.0, y: ecy },
                    radiusX: 12.0,
                    radiusY: 12.0,
                },
                accent_b,
            );
            let _ = draw_vec_ethernet(&self.surface, 29.0, ecy, 13.0, vec_white);
            let speed = match status.ethernet_speed_mbps {
                0 => String::new(),
                m if m >= 1000 && m % 1000 == 0 => format!(" · {} Gbps", m / 1000),
                m if m >= 1000 => format!(" · {:.1} Gbps", m as f32 / 1000.0),
                m => format!(" · {m} Mbps"),
            };
            draw_link_text(
                if status.ethernet_name.is_empty() {
                    self.lang.t("wifi.ethernet")
                } else {
                    status.ethernet_name.as_str()
                },
                &format!("{}{speed}", self.lang.t("wifi.connected")),
                ey,
                self.width - 16.0,
            );
            if wl.show_other_section {
                draw_sep(ey + WIFI_LINK_ROW_H + 3.0);
            }
        }

        // 2. Active Wi-Fi connection card (only when actually connected to a Wi-Fi SSID)
        if let Some(wy) = wl.wifi_conn_y {
            let row_r = D2D_RECT_F {
                left: 8.0,
                top: wy,
                right: self.width - 8.0,
                bottom: wy + WIFI_LINK_ROW_H,
            };
            if matches!(self.hover_row, Some(901 | 904 | 905)) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: row_r,
                        radiusX: tokens.radius_row,
                        radiusY: tokens.radius_row,
                    },
                    hover_b,
                );
            }
            let cx = 29.0_f32;
            let cy = wy + WIFI_LINK_ROW_H * 0.5;
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: 12.0,
                    radiusY: 12.0,
                },
                accent_b,
            );
            let _ =
                draw_vec_wifi_strength(&self.surface, cx, cy, 13.0, vec_white, status.signal_pct);
            let disc_r = wifi_disconnect_pill_rect(self.width, wy);
            let forg_r = wifi_forget_pill_rect(self.width, wy);
            let row_hovered = matches!(self.hover_row, Some(901 | 904 | 905));
            let show_forget = row_hovered;
            let ip = if status.wifi_ipv4.is_empty() {
                status.ipv4.as_str()
            } else {
                status.wifi_ipv4.as_str()
            };
            // One quiet line: what is happening now, else the address while hovered.
            let detail = if let Some(ref c_ssid) = connecting_ssid {
                c_ssid.as_str()
            } else if !status_note.is_empty() {
                status_note.as_str()
            } else if row_hovered && !ip.is_empty() {
                ip
            } else {
                self.lang.t("wifi.connected")
            };
            draw_link_text(
                &status.ssid,
                detail,
                wy,
                if show_forget {
                    forg_r.left - 6.0
                } else {
                    disc_r.left - 6.0
                },
            );

            if show_forget {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: forg_r,
                        radiusX: (forg_r.bottom - forg_r.top) * 0.5,
                        radiusY: (forg_r.bottom - forg_r.top) * 0.5,
                    },
                    if self.hover_row == Some(904) {
                        hover_b
                    } else {
                        idle_b
                    },
                );
                draw_text(self.lang.t("wifi.forget"), font_badge, forg_r, text_b);
            }
            let disc_hovered = self.hover_row == Some(905);
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: disc_r,
                    radiusX: (disc_r.bottom - disc_r.top) * 0.5,
                    radiusY: (disc_r.bottom - disc_r.top) * 0.5,
                },
                if disc_hovered { hover_b } else { idle_b },
            );
            draw_specular_rim(
                &self.surface,
                disc_r,
                (disc_r.bottom - disc_r.top) * 0.5,
                tokens,
                0.55,
            );
            draw_text(self.lang.t("wifi.disconnect"), font_badge, disc_r, text_b);

            draw_sep(wy + wl.wifi_conn_h - 5.0);
        }

        if let (Some(ey), Some(ref err)) = (wl.err_y, error_msg) {
            let er = D2D_RECT_F {
                left: 12.0,
                top: ey,
                right: self.width - 12.0,
                bottom: ey + 24.0,
            };
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: er,
                    radiusX: tokens.radius_button,
                    radiusY: tokens.radius_button,
                },
                danger_b,
            );
            draw_text(err, font_badge, er, white_b);
        }

        if let (Some(py), Some((ref t_ssid, _))) = (wl.pwd_box_y, password_target) {
            let card = D2D_RECT_F {
                left: 10.0,
                top: py,
                right: self.width - 10.0,
                bottom: py + 90.0,
            };
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: card,
                    radiusX: tokens.radius_card,
                    radiusY: tokens.radius_card,
                },
                hover_b,
            );
            draw_text(
                t_ssid,
                font_reg,
                D2D_RECT_F {
                    left: 16.0,
                    top: py + 4.0,
                    right: self.width - 16.0,
                    bottom: py + 22.0,
                },
                text_b,
            );

            let [inp, eye_r, conn_r, canc_r] = wifi_password_rects(self.width, py);
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: inp,
                    radiusX: tokens.radius_button,
                    radiusY: tokens.radius_button,
                },
                idle_b,
            );
            let disp: String = if password_buf.is_empty() {
                self.lang.t("wifi.password_prompt").to_string()
            } else if *password_masked {
                "•".repeat(password_buf.chars().count())
            } else {
                password_buf.clone()
            };
            draw_text(
                &disp,
                font_reg,
                D2D_RECT_F {
                    left: inp.left + 8.0,
                    top: inp.top,
                    right: inp.right - 8.0,
                    bottom: inp.bottom,
                },
                if password_buf.is_empty() {
                    sub_b
                } else {
                    text_b
                },
            );

            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: eye_r,
                    radiusX: tokens.radius_button,
                    radiusY: tokens.radius_button,
                },
                idle_b,
            );
            draw_text(
                if *password_masked {
                    self.lang.t("wifi.show_password")
                } else {
                    self.lang.t("wifi.hide_password")
                },
                font_badge,
                eye_r,
                text_b,
            );

            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: conn_r,
                    radiusX: tokens.radius_button,
                    radiusY: tokens.radius_button,
                },
                accent_b,
            );
            draw_text(
                if connecting_ssid.is_some() {
                    self.lang.t("wifi.connecting")
                } else {
                    self.lang.t("wifi.connect")
                },
                font_badge,
                conn_r,
                white_b,
            );
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: canc_r,
                    radiusX: tokens.radius_button,
                    radiusY: tokens.radius_button,
                },
                idle_b,
            );
            draw_text(self.lang.t("wifi.cancel"), font_badge, canc_r, text_b);
        }

        if !wl.show_other_section {
            let no_wifi_lbl = if *loading {
                self.lang.t("common.loading")
            } else {
                self.lang.t("wifi.no_adapter")
            };
            draw_text(
                no_wifi_lbl,
                font_sm,
                D2D_RECT_F {
                    left: 16.0,
                    top: wl.other_hdr_y + 2.0,
                    right: self.width - 16.0,
                    bottom: wl.other_hdr_y + 26.0,
                },
                sub_b,
            );
        } else {
            draw_text(
                self.lang.t("wifi.other_networks"),
                font_sm,
                D2D_RECT_F {
                    left: 16.0,
                    top: wl.other_hdr_y,
                    right: self.width - 50.0,
                    bottom: wl.other_hdr_y + 20.0,
                },
                sub_b,
            );
            if status.radio_on && !status.location_restricted {
                let ref_r = D2D_RECT_F {
                    left: self.width - 38.0,
                    top: wl.other_hdr_y - 2.0,
                    right: self.width - 12.0,
                    bottom: wl.other_hdr_y + 22.0,
                };
                if let Some(_glow) = self.hover_glow(902, hover_b) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: ref_r,
                            radiusX: tokens.radii.sm,
                            radiusY: tokens.radii.sm,
                        },
                        hover_b,
                    );
                }
                let rcx = (ref_r.left + ref_r.right) * 0.5;
                let rcy = (ref_r.top + ref_r.bottom) * 0.5;
                if *scanning {
                    let _ =
                        draw_vec_spinner_ring(&self.surface, rcx, rcy, 16.0, text_c, *spin_angle);
                } else {
                    let _ = draw_vec_refresh(&self.surface, rcx, rcy, 13.5, sub_c, 0.0);
                }
            }

            let other_nets = wifi_other_networks(status);
            let mut y = wl.other_list_y;
            if !status.radio_on {
                draw_text(
                    self.lang.t("wifi.off"),
                    font_sm,
                    D2D_RECT_F {
                        left: 16.0,
                        top: y + 2.0,
                        right: self.width - 16.0,
                        bottom: y + 26.0,
                    },
                    sub_b,
                );
            } else if other_nets.is_empty() && !status.location_restricted {
                if !*scanning && !*loading {
                    let loc_r = D2D_RECT_F {
                        left: 8.0,
                        top: y,
                        right: self.width - 8.0,
                        bottom: y + 32.0,
                    };
                    if let Some(_glow) = self.hover_glow(903, hover_b) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: loc_r,
                                radiusX: tokens.radius_row,
                                radiusY: tokens.radius_row,
                            },
                            hover_b,
                        );
                    }
                    draw_text(
                        self.lang.t("wifi.browse_windows"),
                        font_sm,
                        D2D_RECT_F {
                            left: 16.0,
                            top: y + 2.0,
                            right: self.width - 16.0,
                            bottom: y + 30.0,
                        },
                        accent_b,
                    );
                } else {
                    draw_text(
                        self.lang.t("wifi.scanning"),
                        font_sm,
                        D2D_RECT_F {
                            left: 16.0,
                            top: y + 2.0,
                            right: self.width - 16.0,
                            bottom: y + 26.0,
                        },
                        sub_b,
                    );
                }
            } else {
                let max_vis = wl.visible_other;
                let start = (*net_scroll).min(other_nets.len().saturating_sub(1));
                let end = (start + max_vis).min(other_nets.len());
                for (slot, net) in other_nets[start..end].iter().enumerate() {
                    let row_y = y;
                    if let Some(_glow) = self.hover_glow(slot, hover_b) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: 8.0,
                                    top: row_y,
                                    right: self.width - 8.0,
                                    bottom: row_y + 32.0,
                                },
                                radiusX: tokens.radius_row,
                                radiusY: tokens.radius_row,
                            },
                            hover_b,
                        );
                    }
                    let cx = 29.0_f32;
                    let cy = row_y + 16.0_f32;
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: 12.0,
                            radiusY: 12.0,
                        },
                        well_b,
                    );
                    draw_frost_edge(
                        &self.surface,
                        D2D_RECT_F {
                            left: cx - 12.0,
                            top: cy - 12.0,
                            right: cx + 12.0,
                            bottom: cy + 12.0,
                        },
                        12.0,
                        tokens,
                        a,
                    );
                    let sig_col = if dark { vec_white } else { text_c };
                    let _ = draw_vec_wifi_strength(
                        &self.surface,
                        cx,
                        cy,
                        13.0,
                        sig_col,
                        net.signal_pct,
                    );
                    draw_text(
                        &net.ssid,
                        font_reg,
                        D2D_RECT_F {
                            left: 49.0,
                            top: row_y + 2.0,
                            right: self.width - 38.0,
                            bottom: row_y + 30.0,
                        },
                        text_b,
                    );
                    let is_conn_this = connecting_ssid.as_deref().is_some_and(|c| c == net.ssid);
                    if is_conn_this {
                        let _ = draw_vec_spinner_ring(
                            &self.surface,
                            self.width - 28.0,
                            cy,
                            12.0,
                            color_with_alpha(tokens.accent, a),
                            *spin_angle,
                        );
                    } else if net.secured {
                        let _ = draw_vec_lock(&self.surface, self.width - 22.0, cy, 11.5, sub_c);
                    }
                    y += 34.0;
                }
            }
            if status.radio_on && status.location_restricted {
                let row = wifi_location_cta_rect(self.width, wl.location_y);
                if let Some(_glow) = self.hover_glow(906, hover_b) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: row,
                            radiusX: tokens.radius_row,
                            radiusY: tokens.radius_row,
                        },
                        hover_b,
                    );
                }
                draw_text(
                    self.lang.t("wifi.location_hint"),
                    font_sm,
                    D2D_RECT_F {
                        left: 16.0,
                        top: row.top,
                        right: row.right - 24.0,
                        bottom: row.bottom,
                    },
                    text_b,
                );
                let _ = glass_gfx::draw_vec_chevron_right(
                    &self.surface,
                    row.right - 14.0,
                    (row.top + row.bottom) * 0.5,
                    10.0,
                    sub_c,
                );
            }
        }
        true
    }

    pub(super) fn click_wifi(&mut self, x: f32, y: f32) {
        let gear_r = self.header_gear_rect();
        let FlyoutKind::Wifi {
            status,
            net_scroll,
            status_note,
            scanning,
            loading: _,
            switch_anim: _,
            spin_angle,
            password_target,
            password_buf,
            password_masked,
            connecting_ssid,
            error_msg,
        } = &mut self.kind
        else {
            return;
        };
        let wl = compute_wifi_layout_ex(status, password_target.is_some(), error_msg.is_some());
        if rect_hit(gear_r, x, y) {
            WinXAction::WifiSettings.execute();
            self.closed = true;
            return;
        }
        if status.has_wifi_adapter
            && (10.0..=38.0).contains(&y)
            && x >= gear_r.left - 52.0
            && x < gear_r.left - 4.0
        {
            let next_on = !status.radio_on;
            status.radio_on = next_on;
            if !next_on {
                self.scan_cancel.store(true, Ordering::Release);
                status.connected = false;
                status.ssid.clear();
                status.bssid.clear();
                status.wifi_ipv4.clear();
                status.networks.clear();
                *scanning = false;
                *password_target = None;
                zeroize_string(password_buf);
                *connecting_ssid = None;
                *error_msg = None;
            } else {
                self.scan_cancel.store(false, Ordering::Release);
                *scanning = !status.location_restricted;
                *spin_angle = 0.0;
            }
            self.animating = true;
            *net_scroll = 0;
            status_note.clear();
            let next_wl =
                compute_wifi_layout_ex(status, password_target.is_some(), error_msg.is_some());
            self.resize_height_dip(next_wl.total_h);
            self.render();
            let hwnd_raw = self.hwnd.0 as isize;
            let gen = self.session_gen;
            let cancel = self.scan_cancel.clone();
            std::thread::spawn(move || {
                let ok = set_wifi_radio_enabled(next_on);
                let fresh = if ok && next_on {
                    let (st, outcome) = scan_wifi_on_demand(3200, &cancel);
                    let mut st = st;
                    if outcome == WifiScanOutcome::AccessDenied {
                        st.location_restricted = true;
                    }
                    st
                } else {
                    get_wifi_status()
                };
                if ok {
                    if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
                        *g = Some(fresh.clone());
                    }
                }
                push_async_update_gen(
                    hwnd_raw,
                    gen,
                    FlyoutAsyncUpdate::Wifi {
                        open_settings: !ok,
                        status: fresh,
                    },
                );
            });
            return;
        }
        if let Some(wy) = wl.wifi_conn_y {
            if status.connected
                && y >= wy + 22.0
                && y <= wy + WIFI_LINK_ROW_H
                && x >= 48.0
                && x < wifi_forget_pill_rect(self.width, wy).left
            {
                let ip = if !status.wifi_ipv4.is_empty() {
                    status.wifi_ipv4.as_str()
                } else {
                    status.ipv4.as_str()
                };
                if !ip.is_empty() && copy_text_to_clipboard(ip) {
                    *status_note = self.lang.t("about.copied").to_string();
                    self.render();
                }
                return;
            }
            if status.connected && !status.ssid.is_empty() {
                let disc_r = wifi_disconnect_pill_rect(self.width, wy);
                let forg_r = wifi_forget_pill_rect(self.width, wy);
                let is_forget = rect_hit(forg_r, x, y);
                let is_disc = rect_hit(disc_r, x, y);
                if is_forget || is_disc {
                    let cur_ssid = status.ssid.clone();
                    *scanning = true;
                    *spin_angle = 0.0;
                    self.animating = true;
                    status_note.clear();
                    *error_msg = None;
                    self.render();
                    let hwnd_raw = self.hwnd.0 as isize;
                    let gen = self.session_gen;
                    std::thread::spawn(move || {
                        if is_forget {
                            let _ = forget_wifi_network(&cur_ssid);
                        } else {
                            let _ = disconnect_wifi_network();
                        }
                        let fresh = get_wifi_status();
                        if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
                            *g = Some(fresh.clone());
                        }
                        push_async_update_gen(
                            hwnd_raw,
                            gen,
                            FlyoutAsyncUpdate::Wifi {
                                open_settings: false,
                                status: fresh,
                            },
                        );
                    });
                    return;
                }
            }
        }
        if let Some(py) = wl.pwd_box_y {
            if y >= py && y <= py + 90.0 {
                let [_, eye, connect, cancel] = wifi_password_rects(self.width, py);
                if rect_hit(eye, x, y) {
                    *password_masked = !*password_masked;
                    self.render();
                    return;
                }
                let do_connect = rect_hit(connect, x, y);
                if do_connect || rect_hit(cancel, x, y) {
                    if do_connect {
                        if let Some((target_ssid, target_sec)) = password_target.clone() {
                            if !password_buf.is_empty() && connecting_ssid.is_none() {
                                let mut pass = std::mem::take(password_buf);
                                *connecting_ssid = Some(self.lang.t("wifi.connecting").to_string());
                                *error_msg = None;
                                *scanning = true;
                                *spin_angle = 0.0;
                                self.animating = true;
                                self.render();
                                let hwnd_raw = self.hwnd.0 as isize;
                                let gen = self.session_gen;
                                std::thread::spawn(move || {
                                    let res = connect_wifi_with_password(
                                        &target_ssid,
                                        &mut pass,
                                        &target_sec,
                                    );
                                    zeroize_string(&mut pass);
                                    let fresh = get_wifi_status();
                                    if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
                                        *g = Some(fresh.clone());
                                    }
                                    push_async_update_gen(
                                        hwnd_raw,
                                        gen,
                                        FlyoutAsyncUpdate::WifiConnectResult {
                                            err: res.err(),
                                            status: fresh,
                                        },
                                    );
                                });
                            }
                        }
                    } else {
                        *password_target = None;
                        zeroize_string(password_buf);
                        *error_msg = None;
                        let next_wl = compute_wifi_layout_ex(status, false, false);
                        self.resize_height_dip(next_wl.total_h);
                        self.render();
                    }
                }
                return;
            }
        }
        if wl.show_other_section
            && status.radio_on
            && !status.location_restricted
            && x >= self.width - 42.0
            && y >= wl.other_hdr_y - 4.0
            && y <= wl.other_hdr_y + 24.0
        {
            if !*scanning {
                self.scan_cancel.store(false, Ordering::Release);
                *scanning = true;
                *spin_angle = 0.0;
                self.animating = true;
                spawn_wifi_refresh(self.hwnd, self.session_gen, self.scan_cancel.clone());
                self.render();
            }
            return;
        }
        if wl.show_other_section && status.radio_on && status.location_restricted {
            let cta_r = wifi_location_cta_rect(self.width, wl.location_y);
            if rect_hit(cta_r, x, y) {
                open_location_privacy_settings();
                self.closed = true;
                return;
            }
        }
        let other_nets: Vec<WifiNetwork> =
            wifi_other_networks(status).into_iter().cloned().collect();
        if wl.show_other_section
            && status.radio_on
            && !status.location_restricted
            && other_nets.is_empty()
            && y >= wl.other_list_y
            && y <= wl.other_list_y + 34.0
        {
            glass_win_shell::launch_app("ms-availablenetworks:", "");
            self.closed = true;
            return;
        }
        if wl.show_other_section
            && status.radio_on
            && y >= wl.other_list_y
            && y < self.height - 4.0
            && !other_nets.is_empty()
        {
            let slot = ((y - wl.other_list_y) / 34.0) as usize;
            let idx = *net_scroll + slot;
            if slot < wl.visible_other && idx < other_nets.len() {
                let net = other_nets[idx].clone();
                let ssid = net.ssid.clone();
                let saved = net.saved;
                if saved || !net.secured {
                    *password_target = None;
                    zeroize_string(password_buf);
                    *error_msg = None;
                    *status_note = format!("{} {}…", self.lang.t("wifi.connecting_to"), net.ssid);
                    *scanning = true;
                    *spin_angle = 0.0;
                    self.animating = true;
                    let next_wl = compute_wifi_layout_ex(status, false, false);
                    self.resize_height_dip(next_wl.total_h);
                    self.render();
                    let hwnd_raw = self.hwnd.0 as isize;
                    let gen = self.session_gen;
                    std::thread::spawn(move || {
                        let res = if saved {
                            if connect_wifi_network(&ssid, true) {
                                std::thread::sleep(std::time::Duration::from_millis(400));
                                Ok(())
                            } else {
                                Err(WifiConnectError::Failed(1))
                            }
                        } else {
                            let mut empty = String::new();
                            connect_wifi_with_password(&ssid, &mut empty, "Open")
                        };
                        let fresh = get_wifi_status();
                        if let Ok(mut g) = WIFI_CACHED_SNAP.lock() {
                            *g = Some(fresh.clone());
                        }
                        push_async_update_gen(
                            hwnd_raw,
                            gen,
                            FlyoutAsyncUpdate::WifiConnectResult {
                                err: res.err(),
                                status: fresh,
                            },
                        );
                    });
                } else {
                    *password_target = Some((net.ssid.clone(), net.security_type.clone()));
                    zeroize_string(password_buf);
                    *password_masked = true;
                    *error_msg = None;
                    glass_gfx::request_text_focus(self.hwnd);
                    let next_wl = compute_wifi_layout_ex(status, true, false);
                    self.resize_height_dip(next_wl.total_h);
                    self.render();
                }
            }
        }
    }
}
