//! Bluetooth flyout: drawing and clicks.

use super::*;

impl FlyoutState {
    /// Draws the panel. `false` leaves the frame unpresented.
    pub(super) unsafe fn render_bluetooth(&self, paint: &PanelPaint) -> bool {
        let FlyoutKind::Bluetooth {
            available,
            radio_on,
            toggling,
            loading,
            scanning,
            switch_anim,
            spin_angle,
            dev_scroll,
            devices,
            busy_addr,
            status_note,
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
            vec_white,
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
        let gear_r = self.header_gear_rect();
        draw_text(
            self.lang.t("mod.bluetooth"),
            font_hdr,
            D2D_RECT_F {
                left: hdr_left,
                top: 10.0,
                right: gear_r.left - 86.0,
                bottom: 36.0,
            },
            text_b,
        );
        if *available && *radio_on {
            let ref_r = D2D_RECT_F {
                left: gear_r.left - 83.0,
                top: 11.0,
                right: gear_r.left - 55.0,
                bottom: 37.0,
            };
            if self.hover_row == Some(995) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: (ref_r.left + ref_r.right) * 0.5,
                            y: 24.0,
                        },
                        radiusX: 13.0,
                        radiusY: 13.0,
                    },
                    hover_b,
                );
            }
            let _ = draw_vec_refresh(
                &self.surface,
                (ref_r.left + ref_r.right) * 0.5,
                24.0,
                14.0,
                if *scanning || *loading {
                    tokens.accent
                } else {
                    sub_c
                },
                if *toggling || *loading || *scanning {
                    *spin_angle
                } else {
                    0.0
                },
            );
        }
        let sw = D2D_RECT_F {
            left: gear_r.left - 50.0,
            top: 13.0,
            right: gear_r.left - 8.0,
            bottom: 35.0,
        };
        let sw_t = switch_anim.clamp(0.0, 1.0);
        ctx.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: sw,
                radiusX: 11.0,
                radiusY: 11.0,
            },
            if sw_t > 0.5 { accent_b } else { idle_b },
        );
        let knob_x = sw.left + 11.0 + (sw.right - sw.left - 22.0) * sw_t;
        ctx.FillEllipse(
            &D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: knob_x, y: 24.0 },
                radiusX: tokens.radii.control,
                radiusY: tokens.radii.control,
            },
            white_b,
        );
        draw_header_gear(self.hover_row == Some(997));
        draw_sep(46.0);

        if !*available || !*radio_on || (*loading && devices.is_empty()) {
            if let Some(_glow) = self.hover_glow(0, hover_b) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: 8.0,
                            top: 54.0,
                            right: self.width - 8.0,
                            bottom: 98.0,
                        },
                        radiusX: tokens.radius_row,
                        radiusY: tokens.radius_row,
                    },
                    hover_b,
                );
            }
            ctx.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: 32.0, y: 76.0 },
                    radiusX: 14.0,
                    radiusY: 14.0,
                },
                if *radio_on { accent_b } else { well_b },
            );
            draw_frost_edge(
                &self.surface,
                D2D_RECT_F {
                    left: 32.0 - 14.0,
                    top: 76.0 - 14.0,
                    right: 32.0 + 14.0,
                    bottom: 76.0 + 14.0,
                },
                14.0,
                tokens,
                a,
            );
            let bt_ic = if *radio_on || dark { vec_white } else { text_c };
            let _ = draw_vec_bluetooth_ex(&self.surface, 32.0, 76.0, 15.0, bt_ic, *radio_on);
            let status_lbl = if *loading {
                self.lang.t("common.loading")
            } else if *toggling {
                self.lang.t("bt.switching")
            } else if !*available {
                self.lang.t("bt.unavailable")
            } else {
                self.lang.t("bt.off")
            };
            draw_text(
                status_lbl,
                font_reg,
                D2D_RECT_F {
                    left: 54.0,
                    top: 62.0,
                    right: self.width - 16.0,
                    bottom: 90.0,
                },
                text_b,
            );
        } else {
            draw_text(
                self.lang.t("bt.paired_devices"),
                font_sm,
                D2D_RECT_F {
                    left: 16.0,
                    top: 54.0,
                    right: self.width - 120.0,
                    bottom: 72.0,
                },
                sub_b,
            );
            let right_hdr = if *scanning {
                self.lang.t("bt.scanning")
            } else {
                status_note.as_str()
            };
            if !right_hdr.is_empty() {
                draw_text(
                    right_hdr,
                    font_badge,
                    D2D_RECT_F {
                        left: self.width - 150.0,
                        top: 54.0,
                        right: self.width - 16.0,
                        bottom: 72.0,
                    },
                    sub_b,
                );
            }
            if devices.is_empty() {
                draw_text(
                    if *scanning {
                        self.lang.t("bt.scanning")
                    } else {
                        self.lang.t("bt.no_devices")
                    },
                    font_sm,
                    D2D_RECT_F {
                        left: 16.0,
                        top: 78.0,
                        right: self.width - 16.0,
                        bottom: 108.0,
                    },
                    sub_b,
                );
            } else {
                let start = (*dev_scroll).min(devices.len().saturating_sub(1));
                let mut ry = 76.0_f32;
                let mut shown_nearby_hdr = false;
                let mut prev_was_paired = true;
                let end = (start + 6).min(devices.len());
                for (slot, dev) in devices[start..end].iter().enumerate() {
                    if !dev.paired && prev_was_paired && !shown_nearby_hdr {
                        shown_nearby_hdr = true;
                        draw_text(
                            self.lang.t("bt.nearby_devices"),
                            font_sm,
                            D2D_RECT_F {
                                left: 16.0,
                                top: ry + 2.0,
                                right: self.width - 16.0,
                                bottom: ry + 20.0,
                            },
                            sub_b,
                        );
                        ry += 24.0;
                    }
                    prev_was_paired = dev.paired;
                    let row_y = ry;
                    let r = D2D_RECT_F {
                        left: 8.0,
                        top: row_y,
                        right: self.width - 8.0,
                        bottom: row_y + 36.0,
                    };
                    if let Some(_glow) = self.hover_glow(slot, hover_b) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: r,
                                radiusX: tokens.radius_row,
                                radiusY: tokens.radius_row,
                            },
                            hover_b,
                        );
                    }
                    let is_conn = dev.state == BtConnectionState::Connected;
                    // Positions are given left to right and mirrored for RTL.
                    let width = self.width;
                    let mirror = |r: D2D_RECT_F| {
                        if rtl {
                            D2D_RECT_F {
                                left: width - r.right,
                                right: width - r.left,
                                ..r
                            }
                        } else {
                            r
                        }
                    };
                    let icon_x = if rtl { width - 28.0 } else { 28.0 };
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: icon_x,
                                y: row_y + 18.0,
                            },
                            radiusX: 12.0,
                            radiusY: 12.0,
                        },
                        if is_conn { accent_b } else { well_b },
                    );
                    draw_frost_edge(
                        &self.surface,
                        D2D_RECT_F {
                            left: icon_x - 12.0,
                            top: row_y + 18.0 - 12.0,
                            right: icon_x + 12.0,
                            bottom: row_y + 18.0 + 12.0,
                        },
                        12.0,
                        tokens,
                        a,
                    );
                    let icon_c = if is_conn {
                        vec_white
                    } else {
                        color_with_alpha(text_c, 0.90)
                    };
                    let _ = draw_device_glyph(
                        &self.surface,
                        icon_x,
                        row_y + 18.0,
                        14.5,
                        icon_c,
                        dev.glyph(),
                    );
                    let renaming = self
                        .bt_rename
                        .as_ref()
                        .filter(|(address, _)| *address == dev.address);
                    let shown = renaming
                        .map_or_else(|| dev.display_name(), |(_, typed)| format!("{typed}|"));
                    if renaming.is_some() {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: mirror(D2D_RECT_F {
                                    left: 44.0,
                                    top: row_y + 1.0,
                                    right: width - 14.0,
                                    bottom: row_y + 20.0,
                                }),
                                radiusX: tokens.radius_button,
                                radiusY: tokens.radius_button,
                            },
                            idle_b,
                        );
                    }
                    let text_right = if renaming.is_some() {
                        width - 16.0
                    } else {
                        width - 102.0
                    };
                    draw_text(
                        &shown,
                        font_reg,
                        mirror(D2D_RECT_F {
                            left: 48.0,
                            top: row_y + 2.0,
                            right: text_right,
                            bottom: row_y + if dev.paired { 20.0 } else { 34.0 },
                        }),
                        text_b,
                    );
                    let pods_txt = dev.pods.map(|p| p.summary(self.lang.t("bt.case")));
                    // An estimate says more than "Connected": the accent icon does that.
                    let time_left = (dev.state == BtConnectionState::Connected)
                        .then(|| battery_time_left(&bt_battery_key(dev.address)))
                        .flatten();
                    let time_left = format_remaining_duration(time_left, self.lang);
                    let time_left = format!("≈ {time_left}");
                    let state_txt = if renaming.is_some() {
                        self.lang.t("bt.rename_hint")
                    } else if let Some(txt) = pods_txt.as_deref() {
                        txt
                    } else if time_left.len() > "≈ ".len() {
                        time_left.as_str()
                    } else if !dev.paired {
                        ""
                    } else {
                        match dev.state {
                            BtConnectionState::Connected => self.lang.t("bt.connected"),
                            BtConnectionState::Paired => self.lang.t("bt.paired"),
                            BtConnectionState::Disconnected => self.lang.t("bt.disconnected"),
                        }
                    };
                    draw_text(
                        state_txt,
                        font_sm,
                        mirror(D2D_RECT_F {
                            left: 48.0,
                            top: row_y + 19.0,
                            right: if renaming.is_none()
                                && dev.battery_pct.is_some()
                                && pods_txt.is_none()
                            {
                                width - 144.0
                            } else {
                                text_right
                            },
                            bottom: row_y + 34.0,
                        }),
                        sub_b,
                    );
                    if let Some(bp) = dev
                        .battery_pct
                        .filter(|_| pods_txt.is_none() && renaming.is_none())
                    {
                        let bp_txt = format!("{bp}%");
                        self.surface.draw_tabular_line(
                            &bp_txt,
                            glass_core::T_CAPTION * ts,
                            FontWeight::Medium,
                            TextAlign::Trailing,
                            rtl,
                            mirror(D2D_RECT_F {
                                left: width - 144.0,
                                top: row_y + 19.0,
                                right: width - 102.0,
                                bottom: row_y + 34.0,
                            }),
                            sub_c,
                        );
                    }
                    if renaming.is_some() {
                        ry += 40.0;
                        continue;
                    }
                    let btn = mirror(D2D_RECT_F {
                        left: width - 96.0,
                        top: row_y + 7.0,
                        right: width - 14.0,
                        bottom: row_y + 29.0,
                    });
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: btn,
                            radiusX: (btn.bottom - btn.top) * 0.5,
                            radiusY: (btn.bottom - btn.top) * 0.5,
                        },
                        idle_b,
                    );
                    if *busy_addr == Some(dev.address) {
                        let _ = draw_vec_spinner_ring(
                            &self.surface,
                            (btn.left + btn.right) * 0.5,
                            (btn.top + btn.bottom) * 0.5,
                            12.0,
                            text_c,
                            *spin_angle,
                        );
                    } else {
                        let act_lbl = if is_conn {
                            self.lang.t("bt.disconnect")
                        } else {
                            self.lang.t("bt.connect")
                        };
                        draw_text(act_lbl, font_badge, btn, text_b);
                    }
                    ry += 40.0;
                }
            }
        }
        true
    }

    pub(super) fn click_bluetooth(&mut self, x: f32, y: f32) {
        let gear_r = self.header_gear_rect();
        let FlyoutKind::Bluetooth {
            available,
            radio_on,
            toggling,
            loading,
            scanning,
            switch_anim: _,
            spin_angle,
            dev_scroll,
            devices,
            busy_addr,
            status_note,
        } = &mut self.kind
        else {
            return;
        };
        if rect_hit(gear_r, x, y) {
            WinXAction::BluetoothSettings.execute();
            self.closed = true;
        } else if *available
            && *radio_on
            && (11.0..=37.0).contains(&y)
            && x >= gear_r.left - 83.0
            && x < gear_r.left - 55.0
        {
            if !*scanning && !*loading && !*toggling {
                self.scan_cancel.store(false, Ordering::Release);
                *scanning = true;
                *spin_angle = 0.0;
                status_note.clear();
                self.animating = true;
                spawn_bt_refresh(self.hwnd, self.session_gen, self.scan_cancel.clone(), true);
                self.render();
            }
        } else if (10.0..=38.0).contains(&y) && x >= gear_r.left - 52.0 && x < gear_r.left - 4.0 {
            if *available && !*toggling {
                let next_on = !*radio_on;
                *radio_on = next_on;
                *toggling = true;
                *spin_angle = 0.0;
                *dev_scroll = 0;
                if !next_on {
                    self.scan_cancel.store(true, Ordering::Release);
                    *scanning = false;
                    devices.clear();
                } else {
                    self.scan_cancel.store(false, Ordering::Release);
                    *scanning = true;
                }
                status_note.clear();
                let next_h = compute_bt_height_sections(*available, *radio_on, *loading, devices);
                self.resize_height_dip(next_h);
                self.animating = true;
                spawn_bt_toggle(
                    self.hwnd,
                    self.session_gen,
                    self.scan_cancel.clone(),
                    next_on,
                );
                self.render();
            } else if !*available && !*loading {
                WinXAction::BluetoothSettings.execute();
                self.closed = true;
            }
        } else if *available && *radio_on && !devices.is_empty() {
            let hit_idx = bt_visible_device_row_rects(self.width, devices, *dev_scroll)
                .into_iter()
                .find(|(_, r)| rect_hit(*r, x, y))
                .map(|(idx, _)| idx);
            if let Some(idx) = hit_idx {
                if let Some(dev) = devices.get(idx).cloned() {
                    if !dev.paired {
                        WinXAction::BluetoothSettings.execute();
                        self.closed = true;
                    } else if busy_addr.is_none() {
                        let connect_target = dev.state != BtConnectionState::Connected;
                        *busy_addr = Some(dev.address);
                        *spin_angle = 0.0;
                        status_note.clear();
                        self.animating = true;
                        self.render();
                        let hwnd_raw = self.hwnd.0 as isize;
                        let gen = self.session_gen;
                        let cancel = self.scan_cancel.clone();
                        let addr = dev.address;
                        std::thread::spawn(move || {
                            let ok = request_bluetooth_device_connect(addr, connect_target);
                            let fresh = list_bluetooth_devices_cancelable(false, &cancel);
                            push_async_update_gen(
                                hwnd_raw,
                                gen,
                                FlyoutAsyncUpdate::BtConnectResult { ok, devices: fresh },
                            );
                        });
                    }
                }
            }
        } else if !*available && y >= 52.0 && y < self.height - 6.0 {
            WinXAction::BluetoothSettings.execute();
            self.closed = true;
        }
    }
}
