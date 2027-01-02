//! Calendar and notifications flyout: drawing and clicks.

use super::*;

impl FlyoutState {
    /// Draws the panel. `false` leaves the frame unpresented.
    pub(super) unsafe fn render_calendar(&self, paint: &PanelPaint) -> bool {
        let FlyoutKind::Calendar {
            today_year,
            today_month,
            today_day,
            today_weekday: _,
            view_year,
            view_month,
            selected_date,
            bridge_disabled,
            notifications,
            expanded_app,
            notif_scroll,
            now_unix_secs,
        } = &self.kind
        else {
            return true;
        };
        let PanelPaint {
            ctx,
            tokens,
            a,
            pill_idle_c,
            hover_c,
            text_b,
            sub_b,
            accent_b,
            white_b,
            font_hdr,
            font_reg,
            font_sm,
            font_ctr_bold,
            font_badge,
            draw_text,
            draw_sep,
            ..
        } = *paint;
        let rtl = self.lang.is_rtl();
        let header = format!(
            "{} {}",
            localized_month_name(*view_month as u16, self.lang),
            view_year
        );
        let hdr_rect = if rtl {
            D2D_RECT_F {
                left: 128.0,
                top: 14.0,
                right: self.width - 16.0,
                bottom: 40.0,
            }
        } else {
            D2D_RECT_F {
                left: 16.0,
                top: 14.0,
                right: self.width - 128.0,
                bottom: 40.0,
            }
        };
        draw_text(&header, font_hdr, hdr_rect, text_b);

        let (today_btn, prev_r, next_r) = if rtl {
            (
                D2D_RECT_F {
                    left: 72.0,
                    top: 15.0,
                    right: 124.0,
                    bottom: 37.0,
                },
                D2D_RECT_F {
                    left: 42.0,
                    top: 14.0,
                    right: 66.0,
                    bottom: 38.0,
                },
                D2D_RECT_F {
                    left: 14.0,
                    top: 14.0,
                    right: 38.0,
                    bottom: 38.0,
                },
            )
        } else {
            (
                D2D_RECT_F {
                    left: self.width - 124.0,
                    top: 15.0,
                    right: self.width - 72.0,
                    bottom: 37.0,
                },
                D2D_RECT_F {
                    left: self.width - 66.0,
                    top: 14.0,
                    right: self.width - 42.0,
                    bottom: 38.0,
                },
                D2D_RECT_F {
                    left: self.width - 38.0,
                    top: 14.0,
                    right: self.width - 14.0,
                    bottom: 38.0,
                },
            )
        };
        let pill_border = if tokens.dark {
            HAIRLINE_DARK
        } else {
            HAIRLINE_LIGHT
        };
        let pill_bd_b = self.surface.get_or_create_brush(pill_border).ok();
        let Ok(idle_b) = self
            .surface
            .get_or_create_brush(tokens.frosted(pill_idle_c, false, a))
        else {
            return false;
        };
        let Ok(hover_b) = self
            .surface
            .get_or_create_brush(tokens.frosted(hover_c, true, a))
        else {
            return false;
        };
        // Offered once another month is open; focus and hover still reveal it.
        let away = (*view_year, *view_month) != (*today_year, *today_month);
        if away || self.hover_row == Some(102) {
            let today_rr = D2D1_ROUNDED_RECT {
                rect: today_btn,
                radiusX: tokens.radius_pill,
                radiusY: tokens.radius_pill,
            };
            ctx.FillRoundedRectangle(
                &today_rr,
                if self.hover_row == Some(102) {
                    &hover_b
                } else {
                    &idle_b
                },
            );
            if let Some(ref bb) = pill_bd_b {
                ctx.DrawRoundedRectangle(&today_rr, bb, 0.9, None);
            }
            draw_text(self.lang.t("cal.today"), font_badge, today_btn, text_b);
        }

        for (r_btn, hid, points_left) in [(prev_r, 100usize, !rtl), (next_r, 101usize, rtl)] {
            let cx = (r_btn.left + r_btn.right) * 0.5;
            let cy = (r_btn.top + r_btn.bottom) * 0.5;
            let ell = D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: 12.0,
                radiusY: 12.0,
            };
            ctx.FillEllipse(
                &ell,
                if self.hover_row == Some(hid) {
                    &hover_b
                } else {
                    &idle_b
                },
            );
            if let Some(ref bb) = pill_bd_b {
                ctx.DrawEllipse(&ell, bb, 0.9, None);
            }
            let ink = brush_ink(text_b);
            let _ = if points_left {
                draw_vec_chevron_left(&self.surface, cx, cy, 12.0, ink)
            } else {
                draw_vec_chevron_right(&self.surface, cx, cy, 12.0, ink)
            };
        }

        // Weekday header (Windows first day of week) + full grid with prev/next month faded dates
        let mut cols = glass_win_shell::localized_short_weekdays(self.lang);
        cols.rotate_left(glass_win_shell::region_first_weekday() as usize);
        let cell_w = (self.width - 28.0) / 7.0;
        for (i, name) in cols.iter().enumerate() {
            let col_x = if rtl {
                14.0 + (6 - i) as f32 * cell_w
            } else {
                14.0 + i as f32 * cell_w
            };
            draw_text(
                name,
                font_badge,
                D2D_RECT_F {
                    left: col_x,
                    top: 46.0,
                    right: col_x + cell_w,
                    bottom: 68.0,
                },
                sub_b,
            );
        }

        let (first_col, days) = region_month_layout(*view_year, *view_month);
        let prev_days = cal_prev_month_days(*view_year, *view_month);
        let rows = cal_grid_rows(*view_year, *view_month);
        let total_cells = rows * 7;
        let faded_c = color_with_alpha(tokens.muted, 0.56 * a);
        let cur_c = color_with_alpha(tokens.text, 0.90 * a);
        let active_ink = color_with_alpha(tokens.accent_text, a);

        for idx in 0..total_cells {
            let col = idx % 7;
            let row = idx / 7;
            let lx = if rtl {
                14.0 + (6 - col) as f32 * cell_w
            } else {
                14.0 + col as f32 * cell_w
            };
            let ty = CAL_GRID_TOP_DIP + row as f32 * CAL_CELL_H_DIP;
            let cell_r = D2D_RECT_F {
                left: lx,
                top: ty,
                right: lx + cell_w,
                bottom: ty + CAL_CELL_H_DIP,
            };
            let (day_num, in_month) = if idx < first_col {
                (prev_days - (first_col - 1 - idx), false)
            } else if idx >= first_col + days {
                (idx - (first_col + days) + 1, false)
            } else {
                (idx - first_col + 1, true)
            };
            let is_today = in_month
                && *view_year == *today_year
                && *view_month == *today_month
                && day_num == *today_day;
            let is_selected =
                in_month && *selected_date == Some((*view_year, *view_month, day_num));

            if is_today {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: lx + cell_w * 0.5,
                            y: ty + CAL_CELL_H_DIP * 0.5,
                        },
                        radiusX: 13.0,
                        radiusY: 13.0,
                    },
                    accent_b,
                );
            } else if is_selected {
                let sel_c = color_with_alpha(tokens.accent, 0.22 * a);
                if let Ok(sb) = self.surface.get_or_create_brush(sel_c) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: lx + cell_w * 0.5,
                                y: ty + CAL_CELL_H_DIP * 0.5,
                            },
                            radiusX: 13.0,
                            radiusY: 13.0,
                        },
                        &sb,
                    );
                }
                ctx.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: lx + cell_w * 0.5,
                            y: ty + CAL_CELL_H_DIP * 0.5,
                        },
                        radiusX: 13.0,
                        radiusY: 13.0,
                    },
                    accent_b,
                    1.25,
                    None,
                );
            } else if in_month && self.hover_row == Some(day_num as usize) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F {
                            x: lx + cell_w * 0.5,
                            y: ty + CAL_CELL_H_DIP * 0.5,
                        },
                        radiusX: 13.0,
                        radiusY: 13.0,
                    },
                    &hover_b,
                );
            }
            let ds = day_num.to_string();
            self.surface.draw_tabular_line(
                &ds,
                tokens.typography.body - 0.5,
                if is_today || is_selected {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Regular
                },
                TextAlign::Center,
                false,
                cell_r,
                if is_today {
                    active_ink
                } else if in_month {
                    cur_c
                } else {
                    faded_c
                },
            );
        }

        // 1 DIP hairline separating Calendar from Notification Center
        let sep = cal_sep_y(*view_year, *view_month);
        draw_sep(sep);

        // Notification Center header row
        let hdr_top = sep + 10.0;
        let n_title_r = if rtl {
            D2D_RECT_F {
                left: 112.0,
                top: hdr_top,
                right: self.width - 16.0,
                bottom: hdr_top + 24.0,
            }
        } else {
            D2D_RECT_F {
                left: 16.0,
                top: hdr_top,
                right: self.width - 112.0,
                bottom: hdr_top + 24.0,
            }
        };
        draw_text(
            self.lang.t("cal.notifications_title"),
            font_hdr,
            n_title_r,
            text_b,
        );

        let has_notifs = !notifications.is_empty();
        let (dnd_r, clear_r) = if rtl {
            let cr = D2D_RECT_F {
                left: 14.0,
                top: hdr_top + 1.0,
                right: 106.0,
                bottom: hdr_top + 23.0,
            };
            let dr = D2D_RECT_F {
                left: 112.0,
                top: hdr_top,
                right: 136.0,
                bottom: hdr_top + 24.0,
            };
            (dr, cr)
        } else {
            let cr = D2D_RECT_F {
                left: self.width - 106.0,
                top: hdr_top + 1.0,
                right: self.width - 14.0,
                bottom: hdr_top + 23.0,
            };
            let dr = D2D_RECT_F {
                left: self.width - 136.0,
                top: hdr_top,
                right: self.width - 112.0,
                bottom: hdr_top + 24.0,
            };
            (dr, cr)
        };

        // Do not disturb: opens the Windows page that switches it.
        let dnd_cx = (dnd_r.left + dnd_r.right) * 0.5;
        let dnd_cy = (dnd_r.top + dnd_r.bottom) * 0.5;
        let dnd_ell = D2D1_ELLIPSE {
            point: D2D_POINT_2F {
                x: dnd_cx,
                y: dnd_cy,
            },
            radiusX: tokens.radii.card,
            radiusY: tokens.radii.card,
        };
        ctx.FillEllipse(
            &dnd_ell,
            if self.hover_row == Some(198) {
                &hover_b
            } else {
                &idle_b
            },
        );
        if let Some(ref bb) = pill_bd_b {
            ctx.DrawEllipse(&dnd_ell, bb, 0.9, None);
        }

        let _ = draw_vec_moon(
            &self.surface,
            dnd_cx,
            dnd_cy,
            12.0,
            color_with_alpha(tokens.text_secondary, a),
        );

        {
            let clear_rr = D2D1_ROUNDED_RECT {
                rect: clear_r,
                radiusX: tokens.radius_pill,
                radiusY: tokens.radius_pill,
            };
            ctx.FillRoundedRectangle(
                &clear_rr,
                if self.hover_row == Some(199) {
                    &hover_b
                } else {
                    &idle_b
                },
            );
            if let Some(ref bb) = pill_bd_b {
                ctx.DrawRoundedRectangle(&clear_rr, bb, 0.9, None);
            }
            draw_text(
                self.lang.t("widgets.clear_all"),
                font_badge,
                clear_r,
                text_b,
            );
        }

        if has_notifs {
            // Live grouped notifications from NotificationBridge
            let groups = group_notifications_by_app(notifications);
            let card_fill_c = if tokens.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.085 * a,
                }
            } else {
                D2D1_COLOR_F {
                    r: 12.0 / 255.0,
                    g: 14.0 / 255.0,
                    b: 18.0 / 255.0,
                    a: 0.05 * a,
                }
            };
            let peek_fill_c = if tokens.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.045 * a,
                }
            } else {
                D2D1_COLOR_F {
                    r: 12.0 / 255.0,
                    g: 14.0 / 255.0,
                    b: 18.0 / 255.0,
                    a: 0.03 * a,
                }
            };
            let card_fill_c = tokens.frosted(card_fill_c, false, a);
            let peek_fill_c = tokens.frosted(peek_fill_c, false, a * 0.5);
            let card_rad =
                glass_core::concentric_radius(self.shell_radius_dip(), CAL_NOTIF_SIDE_INSET_DIP);
            let mut y = sep + 42.0;
            for (drawn, (gi, g)) in groups.iter().enumerate().skip(*notif_scroll).enumerate() {
                if drawn >= CAL_MAX_VISIBLE_GROUPS {
                    break;
                }
                let is_exp = expanded_app
                    .as_deref()
                    .map(|n| n.eq_ignore_ascii_case(&g.app_name))
                    .unwrap_or(false);
                let card_count = if is_exp && g.items.len() > 1 {
                    g.items.len().min(3)
                } else {
                    1
                };
                for ci in 0..card_count {
                    let Some(item) = g.items.get(ci) else {
                        break;
                    };
                    let card_r = D2D_RECT_F {
                        left: CAL_NOTIF_SIDE_INSET_DIP,
                        top: y,
                        right: self.width - CAL_NOTIF_SIDE_INSET_DIP,
                        bottom: y + CAL_NOTIF_CARD_H_DIP,
                    };
                    let has_peek = !is_exp && ci == 0 && g.items.len() > 1;
                    if has_peek {
                        // Only the edge of the card behind shows: the front glass is translucent, so anything
                        // drawn under it would read through its text.
                        let peek_rr = D2D1_ROUNDED_RECT {
                            rect: calendar_notif_peek_rect(card_r, card_rad),
                            radiusX: card_rad,
                            radiusY: card_rad,
                        };
                        ctx.PushAxisAlignedClip(
                            &calendar_notif_peek_clip(card_r),
                            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        );
                        if let Ok(pb) = self.surface.get_or_create_brush(peek_fill_c) {
                            ctx.FillRoundedRectangle(&peek_rr, &pb);
                        }
                        if let Some(ref bb) = pill_bd_b {
                            ctx.DrawRoundedRectangle(&peek_rr, bb, 0.8, None);
                        }
                        ctx.PopAxisAlignedClip();
                    }

                    let hover_id = 300 + gi * 10 + ci;
                    let close_id = 600 + gi * 10 + ci;
                    let card_hov =
                        self.hover_row == Some(hover_id) || self.hover_row == Some(close_id);
                    let card_rr = D2D1_ROUNDED_RECT {
                        rect: card_r,
                        radiusX: card_rad,
                        radiusY: card_rad,
                    };
                    if let Ok(cb) = self.surface.get_or_create_brush(card_fill_c) {
                        ctx.FillRoundedRectangle(&card_rr, &cb);
                    }
                    if let Some(ref bb) = pill_bd_b {
                        ctx.DrawRoundedRectangle(&card_rr, bb, 0.9, None);
                    }

                    // Circular 32 DIP app icon badge
                    let bsz = 32.0;
                    let bx = if rtl {
                        card_r.right - 11.0 - bsz
                    } else {
                        card_r.left + 11.0
                    };
                    let bcy = (card_r.top + card_r.bottom) * 0.5;
                    let bcx = bx + bsz * 0.5;
                    if let Ok(ab) = self.surface.get_or_create_brush(color_with_alpha(
                        cal_notif_app_color(&item.app_name),
                        a,
                    )) {
                        ctx.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: D2D_POINT_2F { x: bcx, y: bcy },
                                radiusX: bsz * 0.5,
                                radiusY: bsz * 0.5,
                            },
                            &ab,
                        );
                    }
                    let initial: String = item
                        .app_name
                        .chars()
                        .next()
                        .map(|c| c.to_uppercase().to_string())
                        .unwrap_or_else(|| "N".to_string());
                    draw_text(
                        &initial,
                        font_ctr_bold,
                        D2D_RECT_F {
                            left: bx,
                            top: bcy - bsz * 0.5,
                            right: bx + bsz,
                            bottom: bcy + bsz * 0.5,
                        },
                        white_b,
                    );

                    // Strictly right-aligned timestamp (left-aligned in RTL) + optional +N stack pill
                    let age_s = format_relative_notif_age(
                        item.timestamp_unix_secs,
                        *now_unix_secs,
                        self.lang,
                    );
                    let close_pad = if card_hov { 24.0 } else { 0.0 };
                    let ts_w = 30.0;
                    let ts_rect = if rtl {
                        D2D_RECT_F {
                            left: card_r.left + 11.0 + close_pad,
                            top: card_r.top + 10.0,
                            right: card_r.left + 11.0 + close_pad + ts_w,
                            bottom: card_r.top + 26.0,
                        }
                    } else {
                        D2D_RECT_F {
                            left: card_r.right - 11.0 - close_pad - ts_w,
                            top: card_r.top + 10.0,
                            right: card_r.right - 11.0 - close_pad,
                            bottom: card_r.top + 26.0,
                        }
                    };
                    self.surface.draw_tabular_line(
                        &age_s,
                        tokens.typography.badge,
                        FontWeight::Regular,
                        if rtl {
                            TextAlign::Leading
                        } else {
                            TextAlign::Trailing
                        },
                        false,
                        ts_rect,
                        color_with_alpha(tokens.muted, a),
                    );

                    let mut title_margin_end = 11.0 + close_pad + ts_w + 6.0;
                    if has_peek {
                        let extra_lbl = format!("+{}", g.items.len() - 1);
                        let pr = if rtl {
                            D2D_RECT_F {
                                left: ts_rect.right + 4.0,
                                top: card_r.top + 10.5,
                                right: ts_rect.right + 28.0,
                                bottom: card_r.top + 25.5,
                            }
                        } else {
                            D2D_RECT_F {
                                left: ts_rect.left - 28.0,
                                top: card_r.top + 10.5,
                                right: ts_rect.left - 4.0,
                                bottom: card_r.top + 25.5,
                            }
                        };
                        let prr = D2D1_ROUNDED_RECT {
                            rect: pr,
                            radiusX: tokens.radius_pill,
                            radiusY: tokens.radius_pill,
                        };
                        ctx.FillRoundedRectangle(&prr, &idle_b);
                        self.surface.draw_tabular_line(
                            &extra_lbl,
                            tokens.typography.badge - 0.5,
                            FontWeight::SemiBold,
                            TextAlign::Center,
                            false,
                            pr,
                            color_with_alpha(tokens.text_secondary, a),
                        );
                        title_margin_end += 28.0;
                    }

                    let heading = if !item.title.is_empty() {
                        item.title.as_str()
                    } else {
                        item.app_name.as_str()
                    };
                    let t_rect = if rtl {
                        let l = card_r.left + title_margin_end;
                        D2D_RECT_F {
                            left: l,
                            top: card_r.top + 9.0,
                            right: (bx - 10.0).max(l + 14.0),
                            bottom: card_r.top + 27.0,
                        }
                    } else {
                        D2D_RECT_F {
                            left: bx + bsz + 10.0,
                            top: card_r.top + 9.0,
                            right: (card_r.right - title_margin_end).max(bx + bsz + 24.0),
                            bottom: card_r.top + 27.0,
                        }
                    };
                    draw_text(heading, font_reg, t_rect, text_b);

                    let body_line = if !item.body.is_empty() {
                        item.body.as_str()
                    } else {
                        item.app_name.as_str()
                    };
                    let b_rect = if rtl {
                        D2D_RECT_F {
                            left: card_r.left + 12.0,
                            top: card_r.top + 29.0,
                            right: bx - 10.0,
                            bottom: card_r.bottom - 8.0,
                        }
                    } else {
                        D2D_RECT_F {
                            left: bx + bsz + 10.0,
                            top: card_r.top + 29.0,
                            right: card_r.right - 12.0,
                            bottom: card_r.bottom - 8.0,
                        }
                    };
                    draw_text(body_line, font_sm, b_rect, sub_b);

                    // Circular hover × dismiss button
                    if card_hov {
                        let cx = if rtl {
                            card_r.left + 18.0
                        } else {
                            card_r.right - 18.0
                        };
                        let cy = card_r.top + 18.0;
                        let ell = D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: cx, y: cy },
                            radiusX: tokens.radii.control,
                            radiusY: tokens.radii.control,
                        };
                        ctx.FillEllipse(
                            &ell,
                            if self.hover_row == Some(close_id) {
                                &hover_b
                            } else {
                                &idle_b
                            },
                        );
                        if let Some(ref bb) = pill_bd_b {
                            ctx.DrawEllipse(&ell, bb, 0.85, None);
                        }
                        let _ = draw_vec_close_x(
                            &self.surface,
                            cx,
                            cy,
                            9.0,
                            color_with_alpha(tokens.text_secondary, a),
                        );
                    }
                    y += CAL_NOTIF_CARD_H_DIP + if is_exp { 6.0 } else { 0.0 };
                }
                if !is_exp {
                    y += if g.items.len() > 1 {
                        CAL_NOTIF_PEEK_DIP
                    } else {
                        0.0
                    } + CAL_NOTIF_GAP_DIP;
                } else {
                    y += 4.0;
                }
            }
        } else {
            // Honest empty state when no notifications or Bridge is disabled
            let _ = *bridge_disabled;
            let msg = self.lang.t("cal.notifications_win_managed");
            draw_text(
                msg,
                font_sm,
                D2D_RECT_F {
                    left: 16.0,
                    top: sep + 42.0,
                    right: self.width - 16.0,
                    bottom: sep + 68.0,
                },
                sub_b,
            );
            let cta_r = D2D_RECT_F {
                left: 14.0,
                top: self.height - 42.0,
                right: self.width - 14.0,
                bottom: self.height - 12.0,
            };
            let cta_rr = D2D1_ROUNDED_RECT {
                rect: cta_r,
                radiusX: tokens.radius_pill,
                radiusY: tokens.radius_pill,
            };
            ctx.FillRoundedRectangle(
                &cta_rr,
                if self.hover_row == Some(200) {
                    &hover_b
                } else {
                    &idle_b
                },
            );
            if let Some(ref bb) = pill_bd_b {
                ctx.DrawRoundedRectangle(&cta_rr, bb, 0.9, None);
            }
            let cta_lbl = if *bridge_disabled {
                self.lang.t("tab.notifications")
            } else {
                self.lang.t("cal.open_notifications")
            };
            draw_text(cta_lbl, font_badge, cta_r, accent_b);
        }
        true
    }

    pub(super) fn click_calendar(&mut self, x: f32, y: f32) {
        let FlyoutKind::Calendar {
            today_year,
            today_month,
            today_day,
            view_year,
            view_month,
            selected_date,
            bridge_disabled,
            notifications,
            expanded_app,
            notif_scroll,
            ..
        } = &mut self.kind
        else {
            return;
        };
        let rtl = self.lang.is_rtl();
        let sep = cal_sep_y(*view_year, *view_month);
        let hdr_top = sep + 10.0;
        let has_notifs = !notifications.is_empty();
        let mut resized_to: Option<f32> = None;

        let (dnd_r, clear_r) = if rtl {
            let cr = D2D_RECT_F {
                left: 14.0,
                top: hdr_top + 1.0,
                right: 106.0,
                bottom: hdr_top + 23.0,
            };
            let dr = D2D_RECT_F {
                left: 112.0,
                top: hdr_top,
                right: 136.0,
                bottom: hdr_top + 24.0,
            };
            (dr, cr)
        } else {
            let cr = D2D_RECT_F {
                left: self.width - 106.0,
                top: hdr_top + 1.0,
                right: self.width - 14.0,
                bottom: hdr_top + 23.0,
            };
            let dr = D2D_RECT_F {
                left: self.width - 136.0,
                top: hdr_top,
                right: self.width - 112.0,
                bottom: hdr_top + 24.0,
            };
            (dr, cr)
        };

        if rect_hit(dnd_r, x, y) {
            open_focus_assist();
            self.closed = true;
            return;
        }
        if rect_hit(clear_r, x, y) {
            request_clear_all_bridged_notifications();
            notifications.clear();
            *expanded_app = None;
            *notif_scroll = 0;
            resized_to = Some(cal_total_height(
                *view_year,
                *view_month,
                notifications,
                expanded_app.as_deref(),
                *notif_scroll,
            ));
        } else if !has_notifs && y >= self.height - 46.0 {
            if *bridge_disabled {
                self.outcome = FlyoutOutcome::OpenNotificationSettings;
                self.request_close();
            } else {
                open_windows_notification_center();
                self.closed = true;
            }
            return;
        } else if (8.0..=44.0).contains(&y) {
            let (today_btn, prev_r, next_r) = if rtl {
                (
                    D2D_RECT_F {
                        left: 72.0,
                        top: 12.0,
                        right: 124.0,
                        bottom: 40.0,
                    },
                    D2D_RECT_F {
                        left: 40.0,
                        top: 12.0,
                        right: 68.0,
                        bottom: 40.0,
                    },
                    D2D_RECT_F {
                        left: 12.0,
                        top: 12.0,
                        right: 38.0,
                        bottom: 40.0,
                    },
                )
            } else {
                (
                    D2D_RECT_F {
                        left: self.width - 124.0,
                        top: 12.0,
                        right: self.width - 70.0,
                        bottom: 40.0,
                    },
                    D2D_RECT_F {
                        left: self.width - 68.0,
                        top: 12.0,
                        right: self.width - 40.0,
                        bottom: 40.0,
                    },
                    D2D_RECT_F {
                        left: self.width - 38.0,
                        top: 12.0,
                        right: self.width - 12.0,
                        bottom: 40.0,
                    },
                )
            };
            if rect_hit(today_btn, x, y) {
                *view_year = *today_year;
                *view_month = *today_month;
                *selected_date = Some((*today_year, *today_month, *today_day));
            } else if rect_hit(prev_r, x, y) {
                if *view_month == 1 {
                    *view_month = 12;
                    *view_year -= 1;
                } else {
                    *view_month -= 1;
                }
            } else if rect_hit(next_r, x, y) {
                if *view_month == 12 {
                    *view_month = 1;
                    *view_year += 1;
                } else {
                    *view_month += 1;
                }
            }
            resized_to = Some(cal_total_height(
                *view_year,
                *view_month,
                notifications,
                expanded_app.as_deref(),
                *notif_scroll,
            ));
        } else if y >= CAL_GRID_TOP_DIP && y < sep && x >= 14.0 && x <= self.width - 14.0 {
            let cell_w = (self.width - 28.0) / 7.0;
            let raw_col = ((x - 14.0) / cell_w) as u32;
            let col = if rtl {
                6u32.saturating_sub(raw_col.min(6))
            } else {
                raw_col.min(6)
            };
            let row = ((y - CAL_GRID_TOP_DIP) / CAL_CELL_H_DIP) as u32;
            let (first_col, days) = region_month_layout(*view_year, *view_month);
            let idx = row * 7 + col;
            if idx >= first_col && idx < first_col + days {
                let d = idx - first_col + 1;
                *selected_date = Some((*view_year, *view_month, d));
                self.render();
            }
            return;
        } else if has_notifs && y >= sep + 42.0 {
            let groups = group_notifications_by_app(notifications);
            let mut gy = sep + 42.0;
            let mut dismiss_id: Option<u32> = None;
            let mut toggle_app: Option<String> = None;
            let mut open_app: Option<(String, String, String, String, Option<String>)> = None;
            for (drawn, g) in groups.iter().skip(*notif_scroll).enumerate() {
                if drawn >= CAL_MAX_VISIBLE_GROUPS {
                    break;
                }
                let is_exp = expanded_app
                    .as_deref()
                    .map(|n| n.eq_ignore_ascii_case(&g.app_name))
                    .unwrap_or(false);
                let card_count = if is_exp && g.items.len() > 1 {
                    g.items.len().min(3)
                } else {
                    1
                };
                for ci in 0..card_count {
                    let Some(item) = g.items.get(ci) else {
                        break;
                    };
                    let card_r = D2D_RECT_F {
                        left: 14.0,
                        top: gy,
                        right: self.width - 14.0,
                        bottom: gy + CAL_NOTIF_CARD_H_DIP,
                    };
                    if rect_hit(card_r, x, y) {
                        let cx = if rtl {
                            card_r.left + 18.0
                        } else {
                            card_r.right - 18.0
                        };
                        let cy = card_r.top + 18.0;
                        if (x - cx).powi(2) + (y - cy).powi(2) <= 13.0_f32.powi(2) {
                            dismiss_id = Some(item.id);
                        } else if g.items.len() > 1 && ci == 0 {
                            toggle_app = Some(g.app_name.clone());
                        } else {
                            open_app = Some((
                                item.app_name.clone(),
                                item.aumid.clone(),
                                item.title.clone(),
                                item.body.clone(),
                                item.launch_arg.clone(),
                            ));
                        }
                        break;
                    }
                    gy += CAL_NOTIF_CARD_H_DIP + if is_exp { 6.0 } else { 0.0 };
                }
                if dismiss_id.is_some() || toggle_app.is_some() || open_app.is_some() {
                    break;
                }
                if !is_exp {
                    gy += if g.items.len() > 1 {
                        CAL_NOTIF_PEEK_DIP
                    } else {
                        0.0
                    } + CAL_NOTIF_GAP_DIP;
                } else {
                    gy += 4.0;
                }
            }
            if let Some(id) = dismiss_id {
                request_dismiss_bridged_notification(id);
                notifications.retain(|n| n.id != id);
                let gcount = group_notifications_by_app(notifications).len();
                if *notif_scroll >= gcount && *notif_scroll > 0 {
                    *notif_scroll = gcount.saturating_sub(1);
                }
                resized_to = Some(cal_total_height(
                    *view_year,
                    *view_month,
                    notifications,
                    expanded_app.as_deref(),
                    *notif_scroll,
                ));
            } else if let Some(app) = toggle_app {
                if expanded_app
                    .as_deref()
                    .map(|a| a.eq_ignore_ascii_case(&app))
                    .unwrap_or(false)
                {
                    *expanded_app = None;
                } else {
                    *expanded_app = Some(app);
                }
                resized_to = Some(cal_total_height(
                    *view_year,
                    *view_month,
                    notifications,
                    expanded_app.as_deref(),
                    *notif_scroll,
                ));
            } else if let Some((app_name, aumid, title, body, launch_arg)) = open_app {
                let _ = open_notification_target(
                    &app_name,
                    &aumid,
                    &title,
                    &body,
                    launch_arg.as_deref(),
                    open_windows_notification_center,
                );
                self.closed = true;
                return;
            }
        }
        if let Some(next_h) = resized_to {
            if (next_h - self.height).abs() > 0.5 {
                self.resize_height_dip(next_h);
            }
        }
        self.render();
    }
}
