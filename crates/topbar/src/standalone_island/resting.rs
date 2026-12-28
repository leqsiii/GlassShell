//! The resting capsule.

use super::*;

impl StandaloneState {
    /// # Safety
    /// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn render_resting_view(
        &mut self,
        paint: &IslandPaint,
        show_cam: bool,
        show_mic: bool,
        timer_live: &Option<IslandTimerSnapshot>,
        media_live: &Option<MediaTrackInfo>,
        time_str: &str,
        pill: D2D_RECT_F,
    ) {
        let IslandPaint {
            viz_start,
            viz_end,
            accent,
            fg_primary,
            ts,
            rtl,
            surface,
            tokens,
            ..
        } = *paint;
        let ctx = &paint.surface.d2d_ctx;
        let cy = (pill.top + pill.bottom) * 0.5;
        let pad_x = 11.0_f32;
        let mut x = pill.left + pad_x;
        let max_x = pill.right - pad_x;
        let layout_t = self.layout_pill_s.value.clamp(0.0, 1.0);
        let badge_w = if self.layout_flash.is_some() && layout_t > 0.04 {
            30.0 * layout_t
        } else {
            0.0
        };
        let badge_reserve = if badge_w > 0.5 { badge_w + 6.0 } else { 0.0 };
        let right_limit = (max_x - badge_reserve).max(x + 24.0);
        let show_tr = self.island_cfg.show_transfers && self.transfer_snap.is_some();

        // Card 6B compact pill variants:
        if let Some(ref m) = media_live {
            // Circular 24 DIP art + concise title + 5-bar micro-viz (dots when paused!)
            let art_r = D2D_RECT_F {
                left: x,
                top: cy - 12.0,
                right: x + 24.0,
                bottom: cy + 12.0,
            };
            draw_cover(
                surface,
                &self.swap,
                &self.art_bitmap,
                &mut self.cached_art_clip,
                art_r,
                12.0,
                viz_start,
            );
            x += 30.0;
            let viz_w = if self.config.media.visualizer_in_island {
                26.0
            } else {
                0.0
            };
            let tr_w = if show_tr { 32.0 } else { 0.0 };
            let title_r = (right_limit - viz_w - tr_w - 6.0).max(x + 24.0);
            self.swap.draw_lines(
                surface,
                rtl,
                &[(
                    (glass_core::T_SECONDARY * ts).min(13.8),
                    FontWeight::SemiBold,
                    D2D_RECT_F {
                        left: x,
                        top: pill.top,
                        right: title_r,
                        bottom: pill.bottom,
                    },
                    fg_primary,
                )],
            );
            let mut rx = title_r + 6.0;
            if show_tr && rx + 26.0 <= right_limit {
                if let Some(ref tr) = self.transfer_snap {
                    let frac = if tr.completed {
                        1.0
                    } else {
                        tr.percent
                            .unwrap_or(self.transfer_progress_s.value)
                            .clamp(0.0, 1.0)
                    };
                    let track_c = if tokens.dark {
                        D2D1_COLOR_F {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 0.14,
                        }
                    } else {
                        D2D1_COLOR_F {
                            r: 12.0 / 255.0,
                            g: 14.0 / 255.0,
                            b: 18.0 / 255.0,
                            a: 0.14,
                        }
                    };
                    let _ = draw_vec_progress_ring(
                        surface,
                        rx + 12.0,
                        cy,
                        10.0,
                        frac,
                        2.2,
                        track_c,
                        if tr.completed { tokens.success } else { accent },
                    );
                    surface.draw_tabular_line(
                        &format!("{}%", (frac * 100.0).round() as u32),
                        7.2,
                        FontWeight::SemiBold,
                        TextAlign::Center,
                        false,
                        D2D_RECT_F {
                            left: rx,
                            top: cy - 6.0,
                            right: rx + 24.0,
                            bottom: cy + 6.0,
                        },
                        fg_primary,
                    );
                    rx += 28.0;
                }
            }
            if self.config.media.visualizer_in_island && rx + 20.0 <= right_limit {
                let wave_r = D2D_RECT_F {
                    left: rx,
                    top: cy - 7.0,
                    right: (rx + 22.5).min(right_limit),
                    bottom: cy + 7.0,
                };
                draw_synchronized_soundwave(
                    surface,
                    wave_r,
                    &self.micro_bars,
                    1.0,
                    m.is_playing,
                    viz_start,
                    viz_end,
                    fg_primary,
                    1.0,
                );
            }
        } else if let Some(ref t) = timer_live {
            // Amber timer circle + tabular `04:12`
            let tint = if t.finished {
                color_with_alpha(tokens.danger, 0.25)
            } else {
                color_with_alpha(tokens.warning, 0.25)
            };
            let ic_c = if t.finished {
                tokens.danger
            } else {
                tokens.warning
            };
            if let Ok(tb) = surface.get_or_create_brush(tint) {
                ctx.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: x + 11.0, y: cy },
                        radiusX: 11.0,
                        radiusY: 11.0,
                    },
                    &tb,
                );
            }
            let _ = draw_vec_timer(surface, x + 11.0, cy, 12.0, ic_c);
            x += 28.0;
            surface.draw_tabular_line(
                &fmt_mmss(t.display_secs),
                (glass_core::T_SECONDARY * ts).min(13.8),
                FontWeight::SemiBold,
                TextAlign::Leading,
                false,
                D2D_RECT_F {
                    left: x,
                    top: pill.top,
                    right: right_limit,
                    bottom: pill.bottom,
                },
                fg_primary,
            );
        } else if let Some(tr) = self.transfer_snap.as_ref().filter(|_| show_tr) {
            let _ = draw_vec_transfer_arrow(surface, x + 8.0, cy, 12.0, accent);
            x += 20.0;
            let frac = if tr.completed {
                1.0
            } else {
                tr.percent
                    .unwrap_or(self.transfer_progress_s.value)
                    .clamp(0.0, 1.0)
            };
            draw_text_solid(
                surface,
                &tr.label,
                (glass_core::T_SECONDARY * ts).min(13.5),
                FontWeight::Medium,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F {
                    left: x,
                    top: pill.top,
                    right: (right_limit - 30.0).max(x + 20.0),
                    bottom: pill.bottom,
                },
                fg_primary,
            );
            let rcx = right_limit - 12.0;
            let track_c = if tokens.dark {
                D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 0.14,
                }
            } else {
                D2D1_COLOR_F {
                    r: 12.0 / 255.0,
                    g: 14.0 / 255.0,
                    b: 18.0 / 255.0,
                    a: 0.14,
                }
            };
            let _ = draw_vec_progress_ring(
                surface,
                rcx,
                cy,
                10.0,
                frac,
                2.2,
                track_c,
                if tr.completed { tokens.success } else { accent },
            );
            surface.draw_tabular_line(
                &format!("{}%", (frac * 100.0).round() as u32),
                7.2,
                FontWeight::SemiBold,
                TextAlign::Center,
                false,
                D2D_RECT_F {
                    left: rcx - 12.0,
                    top: cy - 6.0,
                    right: rcx + 12.0,
                    bottom: cy + 6.0,
                },
                fg_primary,
            );
        } else {
            if show_mic && x + 8.0 <= right_limit {
                if let Ok(b) = surface.get_or_create_brush(tokens.warning) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: x + 3.0, y: cy },
                            radiusX: 2.8,
                            radiusY: 2.8,
                        },
                        &b,
                    );
                }
                x += 10.0;
            }
            if show_cam && x + 8.0 <= right_limit {
                if let Ok(b) = surface.get_or_create_brush(tokens.success) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F { x: x + 3.0, y: cy },
                            radiusX: 2.8,
                            radiusY: 2.8,
                        },
                        &b,
                    );
                }
                x += 10.0;
            }
            let text_r = if rtl {
                max_x - if show_mic { 10.0 } else { 0.0 } - if show_cam { 10.0 } else { 0.0 }
            } else {
                right_limit
            };
            surface.draw_tabular_line(
                time_str,
                (glass_core::T_SECONDARY * ts).min(13.8),
                FontWeight::SemiBold,
                TextAlign::Center,
                rtl,
                D2D_RECT_F {
                    left: if rtl { x + badge_reserve } else { x },
                    top: pill.top,
                    right: if rtl { text_r } else { right_limit },
                    bottom: pill.bottom,
                },
                fg_primary,
            );
        }
        if let Some((ref code, _)) = self.layout_flash {
            if let Some(bw) = crate::notch_island::safe_layout_badge_width(
                1.0,
                layout_t,
                max_x - pill.left - pad_x,
            ) {
                let br = if rtl {
                    D2D_RECT_F {
                        left: pill.left + pad_x,
                        top: cy - 8.5,
                        right: pill.left + pad_x + bw,
                        bottom: cy + 8.5,
                    }
                } else {
                    D2D_RECT_F {
                        left: max_x - bw,
                        top: cy - 8.5,
                        right: max_x,
                        bottom: cy + 8.5,
                    }
                };
                draw_layout_inline_badge(surface, br, code, layout_t, accent, ts);
            }
        }
    }
}
