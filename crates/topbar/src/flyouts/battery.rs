//! Battery flyout: drawing and clicks.

use super::*;

impl FlyoutState {
    /// Draws the panel. `false` leaves the frame unpresented.
    pub(super) unsafe fn render_battery(&self, paint: &PanelPaint) -> bool {
        let FlyoutKind::Battery {
            details,
            plans,
            health_pct: _,
            energy_saver,
            awake,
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
            accent_c,
            danger_c,
            success_c,
            hairline_c,
            vec_white,
            vec_idle,
            text_b,
            sub_b,
            idle_b,
            well_b,
            hover_b,
            accent_b,
            font_hdr,
            font_reg,
            font_sm,
            font_ctr,
            font_ctr_bold,
            draw_text,
            draw_sep,
            draw_circle_btn,
            draw_header_gear,
            ..
        } = *paint;
        let bl = compute_battery_layout(details.present, plans.len());
        let gear_r = self.header_gear_rect();
        let health_r = self.bat_health_btn_rect();
        let right_cluster_l = if details.present {
            health_r.left - 56.0
        } else {
            gear_r.left - 12.0
        };
        // A desktop PC has no battery to report: the window is about power plans.
        let (title, title_top) = if details.present || *loading {
            (self.lang.t("mod.battery"), 8.0)
        } else {
            (self.lang.t("cc.power_plans"), 13.0)
        };
        draw_text(
            title,
            font_hdr,
            D2D_RECT_F {
                left: hdr_left,
                top: title_top,
                right: right_cluster_l,
                bottom: title_top + 22.0,
            },
            text_b,
        );
        let status_line = if *loading {
            self.lang.t("common.loading").to_string()
        } else if !details.present {
            String::new()
        } else if details.is_charging && details.percent >= 100 {
            self.lang.t("bat.fully_charged").to_string()
        } else if details.is_charging {
            if let Some(secs) = details.time_to_full_secs {
                let mins = (secs / 60).max(1);
                format!("{} · {}m", self.lang.t("bat.charging"), mins)
            } else {
                self.lang.t("bat.charging").to_string()
            }
        } else if let Some(secs) = details.remaining_secs {
            let mins = secs / 60;
            let h = mins / 60;
            let m = mins % 60;
            self.lang
                .t("bat.remaining_fmt")
                .replace("{h}", &h.to_string())
                .replace("{m}", &format!("{m:02}"))
        } else if *energy_saver || details.battery_saver {
            self.lang.t("bat.energy_saver").to_string()
        } else {
            self.lang.t("bat.discharging").to_string()
        };
        draw_text(
            &status_line,
            font_sm,
            D2D_RECT_F {
                left: hdr_left,
                top: 29.0,
                right: right_cluster_l,
                bottom: 47.0,
            },
            sub_b,
        );

        if details.present {
            let pct_lbl = if *loading {
                "—".to_string()
            } else {
                format!("{}%", details.percent)
            };
            let pct_color = if *loading {
                text_c
            } else if details.is_charging || *energy_saver {
                success_c
            } else if details.percent <= 20 {
                danger_c
            } else {
                text_c
            };
            if details.is_charging && !*loading {
                let _ = draw_vec_bolt(&self.surface, health_r.left - 50.0, 24.0, 12.0, success_c);
            }
            self.surface.draw_tabular_line(
                &pct_lbl,
                glass_core::T_BODY * ts,
                FontWeight::Bold,
                TextAlign::Trailing,
                rtl,
                D2D_RECT_F {
                    left: health_r.left - 44.0,
                    top: 12.0,
                    right: health_r.left - 8.0,
                    bottom: 36.0,
                },
                pct_color,
            );
            draw_circle_btn(health_r, self.hover_row == Some(996));
            let _ = draw_vec_pulse(
                &self.surface,
                (health_r.left + health_r.right) * 0.5,
                (health_r.top + health_r.bottom) * 0.5,
                13.0,
                if self.hover_row == Some(996) {
                    text_c
                } else {
                    sub_c
                },
            );
        }
        draw_header_gear(self.hover_row == Some(997));

        // Card 2C ultra-slim 3 DIP charging bar (hidden on battery-less Desktop PCs)
        if let Some(by) = bl.bar_y {
            let bar_r = D2D_RECT_F {
                left: 16.0,
                top: by + 2.0,
                right: self.width - 16.0,
                bottom: by + 5.0,
            };
            ctx.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: bar_r,
                    radiusX: 1.5,
                    radiusY: 1.5,
                },
                idle_b,
            );
            let frac = if *loading {
                0.5
            } else {
                (details.percent as f32 / 100.0).clamp(0.03, 1.0)
            };
            let fill_w = (bar_r.right - bar_r.left) * frac;
            let fill_col = if details.is_charging || *energy_saver {
                success_c
            } else if details.percent <= 15 {
                danger_c
            } else if details.percent <= 25 {
                color_with_alpha(tokens.warning, a)
            } else {
                success_c
            };
            if let Ok(fb) = self.surface.get_or_create_brush(fill_col) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            right: bar_r.left + fill_w,
                            ..bar_r
                        },
                        radiusX: 1.5,
                        radiusY: 1.5,
                    },
                    &fb,
                );
            }
        }

        draw_sep(bl.sep1_y);
        if details.present || *loading {
            draw_text(
                self.lang.t("cc.power_plans"),
                font_sm,
                D2D_RECT_F {
                    left: 16.0,
                    top: bl.plans_hdr_y,
                    right: self.width - 16.0,
                    bottom: bl.plans_hdr_y + 18.0,
                },
                sub_b,
            );
        }

        if bl.segmented_plans {
            let pill = battery_segmented_pill_rect(self.width, bl.plans_start_y);
            let track_rr = D2D1_ROUNDED_RECT {
                rect: pill,
                radiusX: 16.0,
                radiusY: 16.0,
            };
            let seg_bg = if dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.06 * a,
                }
            } else {
                D2D1_COLOR_F {
                    r: 0.05,
                    g: 0.05,
                    b: 0.08,
                    a: 0.055 * a,
                }
            };
            if let Ok(tb) = self.surface.get_or_create_brush(seg_bg) {
                ctx.FillRoundedRectangle(&track_rr, &tb);
            }
            if let Ok(rb) = self.surface.get_or_create_brush(hairline_c) {
                ctx.DrawRoundedRectangle(&track_rr, &rb, 1.0, None);
            }
            let labels: Vec<(String, bool)> = if !plans.is_empty() {
                plans
                    .iter()
                    .take(bl.visible_plans)
                    .map(|p| (p.name.clone(), p.is_active))
                    .collect()
            } else {
                vec![
                    (
                        self.lang.t("bat.power_saver").to_string(),
                        details.power_mode == PowerMode::PowerSaver,
                    ),
                    (
                        self.lang.t("perf.balanced").to_string(),
                        details.power_mode == PowerMode::Balanced,
                    ),
                    (
                        self.lang.t("bat.best_perf").to_string(),
                        details.power_mode == PowerMode::HighPerformance,
                    ),
                ]
            };
            let n = labels.len().max(1);
            let seg_w = (pill.right - pill.left) / n as f32;
            for (idx, (lbl, active)) in labels.iter().enumerate() {
                let sr = D2D_RECT_F {
                    left: pill.left + idx as f32 * seg_w + 3.0,
                    top: pill.top + 3.0,
                    right: pill.left + (idx + 1) as f32 * seg_w - 3.0,
                    bottom: pill.bottom - 3.0,
                };
                if *active {
                    let act_c = if dark {
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.17 * a,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.92 * a,
                        }
                    };
                    if let Ok(ab) = self.surface.get_or_create_brush(act_c) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: sr,
                                radiusX: 13.0,
                                radiusY: 13.0,
                            },
                            &ab,
                        );
                    }
                } else if let Some(_glow) = self.hover_glow(idx, hover_b) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: sr,
                            radiusX: 13.0,
                            radiusY: 13.0,
                        },
                        hover_b,
                    );
                }
                let short = lbl.split_whitespace().next().unwrap_or(lbl.as_str());
                draw_text(
                    short,
                    if *active { font_ctr_bold } else { font_ctr },
                    sr,
                    if *active { text_b } else { sub_b },
                );
            }
        } else {
            for (row_idx, plan) in plans.iter().take(bl.visible_plans).enumerate() {
                let ry = bl.plans_start_y + row_idx as f32 * bl.plan_row_h;
                let row_r = D2D_RECT_F {
                    left: 8.0,
                    top: ry,
                    right: self.width - 8.0,
                    bottom: ry + 32.0,
                };
                if let Some(_glow) = self.hover_glow(row_idx, hover_b) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: row_r,
                            radiusX: tokens.radius_row,
                            radiusY: tokens.radius_row,
                        },
                        hover_b,
                    );
                } else if plan.is_active {
                    if let Ok(tb) = self
                        .surface
                        .get_or_create_brush(color_with_alpha(tokens.accent, 0.22 * a))
                    {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: row_r,
                                radiusX: tokens.radius_row,
                                radiusY: tokens.radius_row,
                            },
                            &tb,
                        );
                    }
                }
                let cy = ry + 16.0;
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: 29.0, y: cy },
                        radiusX: 11.5,
                        radiusY: 11.5,
                    },
                    if plan.is_active { accent_b } else { well_b },
                );
                draw_frost_edge(
                    &self.surface,
                    D2D_RECT_F {
                        left: 29.0 - 11.5,
                        top: cy - 11.5,
                        right: 29.0 + 11.5,
                        bottom: cy + 11.5,
                    },
                    11.5,
                    tokens,
                    a,
                );
                let ic = if plan.is_active { vec_white } else { vec_idle };
                let nl = plan.name.to_ascii_lowercase();
                if nl.contains("saver") || nl.contains("эконом") || nl.contains("економ")
                {
                    let _ = draw_vec_leaf(&self.surface, 29.0, cy, 13.0, ic);
                } else if nl.contains("high")
                    || nl.contains("perf")
                    || nl.contains("высок")
                    || nl.contains("прод")
                {
                    let _ = draw_vec_bolt(&self.surface, 29.0, cy, 13.0, ic);
                } else {
                    let _ = draw_vec_balance(&self.surface, 29.0, cy, 13.0, ic);
                }
                draw_text(
                    &plan.name,
                    font_reg,
                    D2D_RECT_F {
                        left: 48.0,
                        top: ry + 1.0,
                        right: self.width - 36.0,
                        bottom: ry + 31.0,
                    },
                    text_b,
                );
                if plan.is_active {
                    let _ = draw_vec_check(&self.surface, self.width - 22.0, cy, 12.0, accent_c);
                }
            }
        }

        draw_sep(bl.sep2_y);

        let draw_bat_switch_row =
            |ry: f32, hov_id: usize, active: bool, is_leaf: bool, label: &str| {
                let row_r = D2D_RECT_F {
                    left: 8.0,
                    top: ry,
                    right: self.width - 8.0,
                    bottom: ry + 34.0,
                };
                if let Some(_glow) = self.hover_glow(hov_id, hover_b) {
                    ctx.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: row_r,
                            radiusX: tokens.radii.control,
                            radiusY: tokens.radii.control,
                        },
                        hover_b,
                    );
                }
                let cy = ry + 17.0;
                let ic = if active { accent_c } else { sub_c };
                if is_leaf {
                    let _ = draw_vec_leaf(&self.surface, 26.0, cy, 14.0, ic);
                } else {
                    let _ = draw_vec_coffee(&self.surface, 26.0, cy, 14.0, ic);
                }
                draw_text(
                    label,
                    font_reg,
                    D2D_RECT_F {
                        left: 44.0,
                        top: ry + 2.0,
                        right: self.width - 58.0,
                        bottom: ry + 32.0,
                    },
                    text_b,
                );
                let sw = D2D_RECT_F {
                    left: self.width - 50.0,
                    top: cy - 9.0,
                    right: self.width - 16.0,
                    bottom: cy + 9.0,
                };
                let progress = self.switch_anims.borrow_mut().value(
                    hov_id as u32,
                    if active { 1.0 } else { 0.0 },
                    tokens.motion.toggle_spring,
                );
                glass_gfx::draw_toggle(
                    &self.surface,
                    sw,
                    progress,
                    glass_gfx::ControlState::normal(),
                    tokens,
                    a,
                );
            };

        if let Some(sy) = bl.saver_y {
            draw_bat_switch_row(sy, 10, *energy_saver, true, self.lang.t("bat.energy_saver"));
        }
        draw_bat_switch_row(
            bl.awake_y,
            11,
            *awake,
            false,
            self.lang.t("bat.keep_awake_label"),
        );
        true
    }

    pub(super) fn click_battery(&mut self, x: f32, y: f32) {
        let gear_r = self.header_gear_rect();
        let health_r = self.bat_health_btn_rect();
        let FlyoutKind::Battery {
            details,
            plans,
            health_pct,
            energy_saver,
            awake,
            ..
        } = &mut self.kind
        else {
            return;
        };
        let bl = compute_battery_layout(details.present, plans.len());
        if rect_hit(gear_r, x, y) {
            self.outcome = FlyoutOutcome::OpenBatterySettings;
            self.closed = true;
        } else if details.present && rect_hit(health_r, x, y) {
            self.closed = true;
            std::thread::spawn(|| {
                if generate_and_open_battery_report().is_none() {
                    open_battery_settings();
                }
            });
        } else if y >= bl.plans_start_y && y < bl.plans_end_y {
            let row_idx_opt = if bl.segmented_plans {
                battery_segmented_plan_hit(self.width, bl.plans_start_y, bl.visible_plans, x, y)
            } else {
                Some(((y - bl.plans_start_y) / bl.plan_row_h) as usize)
            };
            let Some(row_idx) = row_idx_opt else {
                return;
            };
            if !plans.is_empty() {
                if let Some(guid) = plans.get(row_idx).map(|p| p.guid.clone()) {
                    for (i, p) in plans.iter_mut().enumerate() {
                        p.is_active = i == row_idx;
                    }
                    let cached_hp = *health_pct;
                    let hwnd_raw = self.hwnd.0 as isize;
                    self.render();
                    let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
                    submit_flyout_op(move || {
                        let _ = set_active_power_plan(&guid);
                        let fresh_details = get_battery_details();
                        let fresh_plans = list_power_plans();
                        let hp = cached_hp.or_else(get_battery_health_percent_blocking);
                        let es = fresh_details.battery_saver
                            || fresh_details.power_mode == PowerMode::PowerSaver
                            || is_energy_saver_effective();
                        if let Ok(mut g) = BATTERY_CACHED_SNAP.lock() {
                            *g = Some((fresh_details.clone(), fresh_plans.clone(), hp, es));
                        }
                        push_async_update_gen(
                            hwnd_raw,
                            session_gen,
                            FlyoutAsyncUpdate::Battery {
                                details: fresh_details,
                                plans: fresh_plans,
                                health_pct: hp,
                                energy_saver: es,
                            },
                        );
                    });
                }
            } else {
                let mode = match row_idx {
                    0 => Some(PowerMode::PowerSaver),
                    1 => Some(PowerMode::Balanced),
                    2 => Some(PowerMode::HighPerformance),
                    _ => None,
                };
                if let Some(m) = mode {
                    set_power_mode(m);
                    details.power_mode = m;
                    *energy_saver = m == PowerMode::PowerSaver || details.battery_saver;
                    self.render();
                }
            }
        } else if bl
            .saver_y
            .map(|sy| y >= sy && y < sy + 34.0)
            .unwrap_or(false)
        {
            let next_es = !*energy_saver;
            *energy_saver = next_es;
            details.battery_saver = next_es;
            let cached_hp = *health_pct;
            let hwnd_raw = self.hwnd.0 as isize;
            self.render();
            let session_gen = FLYOUT_SESSION_GEN.load(Ordering::Acquire);
            submit_flyout_op(move || {
                let outcome = toggle_energy_saver_detailed(next_es);
                if let Ok(mut g) = PENDING_BAT_ES_OUTCOME.lock() {
                    *g = Some(outcome);
                }
                let fresh_details = get_battery_details();
                let fresh_plans = list_power_plans();
                let hp = cached_hp.or_else(get_battery_health_percent_blocking);
                let es = match outcome {
                    EnergySaverToggleOutcome::Enabled => true,
                    EnergySaverToggleOutcome::Disabled => false,
                    _ => {
                        fresh_details.battery_saver
                            || fresh_details.power_mode == PowerMode::PowerSaver
                            || is_energy_saver_effective()
                    }
                };
                if let Ok(mut g) = BATTERY_CACHED_SNAP.lock() {
                    *g = Some((fresh_details.clone(), fresh_plans.clone(), hp, es));
                }
                push_async_update_gen(
                    hwnd_raw,
                    session_gen,
                    FlyoutAsyncUpdate::Battery {
                        details: fresh_details,
                        plans: fresh_plans,
                        health_pct: hp,
                        energy_saver: es,
                    },
                );
            });
        } else if y >= bl.awake_y && y < bl.awake_y + 34.0 {
            *awake = !*awake;
            set_awake_enabled(*awake);
            self.outcome = FlyoutOutcome::ToggleAwake;
            self.render();
        }
    }
}
