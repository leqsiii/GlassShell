//! Home tab: player, timer and quick actions.

use super::*;
use crate::island_tabs::{draw_quick_actions, draw_transport_row};

impl NotchIsland {
    /// # Safety
    /// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn render_home_tab(
        &mut self,
        paint: &IslandPaint,
        body_r: D2D_RECT_F,
        active_timer: Option<&IslandTimerSnapshot>,
        bot_r: f32,
        pal: &NotchPalette,
        media_live: Option<&MediaTrackInfo>,
        tokens: &DesignTokens,
    ) {
        let IslandPaint {
            glass_idle,
            glass_hover,
            viz_start,
            viz_end,
            accent,
            fg_secondary,
            fg_primary,
            tokens: glass_tokens,
            ts,
            rtl,
            surface,
            lang,
            ..
        } = *paint;
        let ctx = &paint.surface.d2d_ctx;
        let mut y = body_r.top;
        if let Some(m) = media_live {
            // Card 6D: 56×56 DIP concentric 14 DIP art + Source ↗ + bold title + muted artist (NO timestamps beside artist!).
            let art_sz = 56.0;
            let pulse_grow = if m.is_playing {
                self.beat_pulse * 1.2
            } else {
                0.0
            };
            let art_base_l = if rtl {
                body_r.right - art_sz
            } else {
                body_r.left
            };
            let art_r = D2D_RECT_F {
                left: art_base_l - pulse_grow * 0.5,
                top: y - pulse_grow * 0.5,
                right: art_base_l + art_sz + pulse_grow * 0.5,
                bottom: y + art_sz + pulse_grow * 0.5,
            };
            self.draw_artwork(surface, art_r, 14.0, viz_start);
            self.hit_rects.push((art_r, NotchHitAction::FocusMediaApp));

            let (tx_l, tx_r) = if rtl {
                (body_r.left + 4.0, body_r.right - art_sz - 14.0)
            } else {
                (body_r.left + art_sz + 14.0, body_r.right - 4.0)
            };
            // The page dots take the far end of this row.
            let dots = self
                .lyrics
                .enabled
                .then(|| island_page_dots_rect(body_r, y, art_sz, rtl));
            let tx_l = if rtl && dots.is_some() {
                tx_l + 12.0
            } else {
                tx_l
            };
            let tx_r = if !rtl && dots.is_some() {
                tx_r - 12.0
            } else {
                tx_r
            };
            let badge = source_badge(surface, ts, m, tx_l, tx_r, y, rtl);
            self.light(NotchHitAction::CycleSource).draw_fill(
                surface,
                badge.rect,
                tokens.radii.control,
                glass_idle,
                glass_hover,
                tokens,
                1.0,
            );
            glass_gfx::draw_frost_edge(surface, badge.rect, 8.5, tokens, 1.0);
            draw_text_solid(
                surface,
                &badge.label,
                (glass_core::T_CAPTION * ts).min(12.5),
                FontWeight::Medium,
                TextAlign::Center,
                false,
                badge.rect,
                color_with_alpha(fg_primary, 0.85),
            );
            draw_text_solid(
                surface,
                &m.title,
                (glass_core::T_TITLE * ts).min(17.0),
                FontWeight::SemiBold,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F {
                    left: tx_l,
                    top: y + 20.0,
                    right: tx_r,
                    bottom: y + 39.0,
                },
                fg_primary,
            );
            draw_text_solid(
                surface,
                &media_artist_display(m),
                (glass_core::T_SECONDARY * ts).min(13.5),
                FontWeight::Regular,
                TextAlign::Leading,
                rtl,
                D2D_RECT_F {
                    left: tx_l,
                    top: y + 39.0,
                    right: tx_r,
                    bottom: y + 56.0,
                },
                fg_secondary,
            );
            self.hit_rects.push((
                D2D_RECT_F {
                    left: tx_l,
                    top: y,
                    right: tx_r,
                    bottom: y + art_sz,
                },
                NotchHitAction::FocusMediaApp,
            ));
            // Pushed last: it lies on top of the title area.
            if let Some(area) = badge.switch_area {
                self.hit_rects.push((area, NotchHitAction::CycleSource));
            }

            let page = self.lyrics_page();
            let lyrics = island_lyrics(page, m);
            let stage_h = if page { LYRICS_STAGE_H } else { WAVE_STAGE_H };
            let stage_r = D2D_RECT_F {
                left: body_r.left,
                top: y + art_sz + 4.0,
                right: body_r.right,
                bottom: y + art_sz + 4.0 + stage_h,
            };
            if let Some(r) = dots {
                glass_gfx::draw_page_dots(
                    surface,
                    (r.left + r.right) * 0.5,
                    (r.top + r.bottom) * 0.5,
                    usize::from(page),
                    2,
                    self.hover_action == Some(NotchHitAction::TurnPage),
                    tokens,
                    1.0,
                );
                self.hit_rects.push((r, NotchHitAction::TurnPage));
                self.pages_zone = D2D_RECT_F {
                    top: y,
                    bottom: stage_r.bottom,
                    ..body_r
                };
            }
            // The wave keeps its height, centred in a taller stage.
            let wave_top = stage_r.top + (stage_h - WAVE_STAGE_H) * 0.5;
            let wave_r = D2D_RECT_F {
                top: wave_top,
                bottom: wave_top + WAVE_STAGE_H,
                ..stage_r
            };
            let viz_off = if self.visualizer_enabled || page {
                // Lyrics of the track take the wave's place.
                if self.visualizer_enabled && lyrics.is_none() {
                    let grow = ((self.ext_h.value - 64.0) / 140.0).clamp(0.32, 1.0);
                    draw_synchronized_soundwave(
                        surface,
                        wave_r,
                        &self.expanded_bars,
                        grow,
                        m.is_playing,
                        viz_start,
                        viz_end,
                        fg_primary,
                        1.0,
                    );
                }
                stage_h + 4.0
            } else {
                0.0
            };

            // Full-width gradient seek bar flush edge-to-edge with 28-bar wave + tabular timestamps directly below!
            let bar_y = y + art_sz + 6.0 + viz_off;
            let track_r = D2D_RECT_F {
                left: body_r.left,
                top: bar_y - 2.0,
                right: body_r.right,
                bottom: bar_y + 2.0,
            };
            let track_sig = format!(
                "{}|{}|{:?}|{}|{}|{}",
                m.source_app,
                m.title,
                m.position_sample,
                m.duration_secs,
                m.is_live as u8,
                m.playback_rate_x100
            );
            if self.media_pos_track_sig != track_sig {
                self.media_pos_track_sig = track_sig;
                (self.media_pos_base_secs, self.media_pos_anchor) = media_position_anchor(m);
            }
            let is_live = m.is_live;
            let can_seek = !is_live && m.seek_enabled && m.duration_secs > 0;
            let disp_ms = if is_live {
                m.position_secs.saturating_mul(1000)
            } else {
                live_media_position_ms(
                    self.media_pos_base_secs,
                    self.media_pos_anchor.elapsed().as_secs_f64()
                        * (m.playback_rate_x100 as f64 / 100.0).clamp(0.25, 4.0),
                    m.duration_secs,
                    m.is_playing,
                )
            };
            let disp_pos = disp_ms / 1000;
            if let Some(key) = lyrics.as_ref().and_then(LyricsState::message_key) {
                self.lyric_wake = lyrics.as_ref().and_then(LyricsState::look_again_ms);
                draw_text_solid(
                    surface,
                    lang.t(key),
                    (glass_core::T_SECONDARY * ts).min(13.5),
                    FontWeight::Regular,
                    TextAlign::Center,
                    rtl,
                    stage_r,
                    fg_secondary,
                );
            }
            if let Some(LyricsState::Found(lines)) = &lyrics {
                let change_in = draw_lyrics(
                    surface,
                    stage_r,
                    lines,
                    disp_ms,
                    LyricsStyle {
                        current: fg_primary,
                        dim: fg_secondary,
                        text_scale: ts,
                        motion: tokens.motion.enabled,
                        prefs: self.lyrics,
                    },
                );
                if m.is_playing {
                    self.lyric_wake =
                        change_in.map(|ms| lyric_wake_ms(ms, m.playback_rate_x100, 10));
                }
            }
            let prog = if is_live {
                if m.is_playing {
                    1.0
                } else {
                    0.0
                }
            } else if m.duration_secs > 0 {
                (disp_pos as f32 / m.duration_secs as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            if let Ok(trb) = surface.get_or_create_brush(pal.seek_track) {
                ctx.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: track_r,
                        radiusX: 2.0,
                        radiusY: 2.0,
                    },
                    &trb,
                );
            }
            if is_live {
                if m.is_playing {
                    if let Ok(lb) =
                        surface.get_or_create_brush(color_with_alpha(glass_tokens.danger, 0.85))
                    {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: track_r,
                                radiusX: 2.0,
                                radiusY: 2.0,
                            },
                            &lb,
                        );
                    }
                }
                self.seek_bar_rect = None;
                let live_lbl = lang.t("media.live");
                let live_r = D2D_RECT_F {
                    left: body_r.left,
                    top: bar_y + 6.0,
                    right: body_r.right,
                    bottom: bar_y + 20.0,
                };
                let dot_x = if rtl {
                    live_r.right - 3.5
                } else {
                    live_r.left + 3.5
                };
                let dot_c = if m.is_playing {
                    glass_tokens.danger
                } else {
                    fg_secondary
                };
                if let Ok(db) = surface.get_or_create_brush(dot_c) {
                    ctx.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: D2D_POINT_2F {
                                x: dot_x,
                                y: (live_r.top + live_r.bottom) * 0.5,
                            },
                            radiusX: 3.0,
                            radiusY: 3.0,
                        },
                        &db,
                    );
                }
                draw_text_solid(
                    surface,
                    live_lbl,
                    (glass_core::T_CAPTION * ts).min(12.5),
                    FontWeight::SemiBold,
                    TextAlign::Leading,
                    rtl,
                    D2D_RECT_F {
                        left: if rtl { live_r.left } else { live_r.left + 10.0 },
                        right: if rtl {
                            live_r.right - 10.0
                        } else {
                            live_r.right
                        },
                        ..live_r
                    },
                    dot_c,
                );
            } else {
                if prog > 0.005 {
                    let fill_right = track_r.left + (track_r.right - track_r.left) * prog;
                    let fill_r = D2D_RECT_F {
                        right: fill_right.max(track_r.left + 4.0),
                        ..track_r
                    };
                    if let Ok(gb) = surface.get_or_create_horizontal_gradient(
                        viz_start,
                        viz_end,
                        track_r.left,
                        track_r.right.max(track_r.left + 1.0),
                    ) {
                        ctx.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: fill_r,
                                radiusX: 2.0,
                                radiusY: 2.0,
                            },
                            &gb,
                        );
                    }
                }
                self.seek_bar_rect = if can_seek {
                    Some((track_r, m.duration_secs))
                } else {
                    None
                };
                surface.draw_tabular_line(
                    &format_media_duration(disp_pos),
                    (glass_core::T_CAPTION * ts).min(12.5),
                    FontWeight::Medium,
                    TextAlign::Leading,
                    false,
                    D2D_RECT_F {
                        left: body_r.left,
                        top: bar_y + 6.0,
                        right: body_r.left + 64.0,
                        bottom: bar_y + 20.0,
                    },
                    fg_secondary,
                );
                if m.duration_secs > 0 {
                    surface.draw_tabular_line(
                        &format_media_duration(m.duration_secs),
                        (glass_core::T_CAPTION * ts).min(12.5),
                        FontWeight::Medium,
                        TextAlign::Trailing,
                        false,
                        D2D_RECT_F {
                            left: body_r.right - 64.0,
                            top: bar_y + 6.0,
                            right: body_r.right,
                            bottom: bar_y + 20.0,
                        },
                        fg_secondary,
                    );
                }
            }

            // 5-button transport row: Shuffle / ⏮ / ⏸ (36×36 frosted circle) / ⏭ / Repeat
            let btn_cy = bar_y + 42.0;
            self.with_tab_state(|_, state, hits| {
                draw_transport_row(paint, body_r, btn_cy, m, state, hits)
            });
            y = btn_cy + 28.0;
            // 1 DIP hairline divider separating transport from the quick actions.
            draw_inset_row_divider(surface, body_r.left, body_r.right, y, glass_tokens, 1.0);
            y += 10.0;
        } else {
            // No media: show active transfer / timer / BT status cleanly above quick actions.
            if self.show_transfers {
                if let Some(ref tr) = self.transfer_snap {
                    let tr_r = D2D_RECT_F {
                        left: body_r.left,
                        top: y,
                        right: body_r.right,
                        bottom: (y + 38.0).min(body_r.bottom),
                    };
                    draw_transfer_card(
                        surface,
                        tr_r,
                        concentric_radius(bot_r, 16.0),
                        tr,
                        self.transfer_progress_s.value,
                        lang,
                        glass_tokens,
                        fg_primary,
                        fg_secondary,
                        accent,
                        glass_idle,
                        rtl,
                        ts,
                    );
                    y = tr_r.bottom + 8.0;
                }
            }
            if let Some(t) = active_timer {
                let lbl = lang.t(t.label_key());
                let tr = D2D_RECT_F {
                    left: body_r.left,
                    top: y,
                    right: body_r.right,
                    bottom: (y + 22.0).min(body_r.bottom),
                };
                surface.draw_tabular_line(
                    &format!("{lbl} · {}", fmt_mmss(t.display_secs)),
                    (glass_core::T_BODY * ts).min(15.0),
                    FontWeight::SemiBold,
                    TextAlign::Center,
                    rtl,
                    tr,
                    if t.finished {
                        glass_tokens.danger
                    } else {
                        accent
                    },
                );
                y = tr.bottom + 6.0;
            } else if let Some(bt) = self.bt_devices.iter().find(|d| d.connected) {
                let bt_r = D2D_RECT_F {
                    left: body_r.left,
                    top: y,
                    right: body_r.right,
                    bottom: (y + 20.0).min(body_r.bottom),
                };
                let many = connected_chips(&self.bt_devices);
                if many.len() > 1 {
                    draw_device_chips(surface, bt_r, &many, tokens, fg_secondary, ts, rtl);
                } else {
                    let gx = if rtl {
                        bt_r.right - 10.0
                    } else {
                        bt_r.left + 10.0
                    };
                    let _ = draw_device_glyph(
                        surface,
                        gx,
                        (bt_r.top + bt_r.bottom) * 0.5,
                        13.0,
                        accent,
                        bt.glyph,
                    );
                    let summary = match bt.battery_pct {
                        Some(p) => format!("{} · {p}%", bt.name),
                        None => bt.name.clone(),
                    };
                    surface.draw_tabular_line(
                        &summary,
                        (glass_core::T_CAPTION * ts).min(12.5),
                        FontWeight::Medium,
                        TextAlign::Leading,
                        rtl,
                        D2D_RECT_F {
                            left: if rtl { bt_r.left } else { bt_r.left + 22.0 },
                            right: if rtl { bt_r.right - 22.0 } else { bt_r.right },
                            ..bt_r
                        },
                        fg_secondary,
                    );
                }
                y = bt_r.bottom + 6.0;
            }
        }

        // 4 quick actions (`Search`, `Controls`, `Widgets`, `Settings` — never "Widgets Button"!)
        self.with_tab_state(|_, state, hits| {
            draw_quick_actions(
                paint,
                body_r,
                y,
                concentric_radius(R_HERO, 16.0),
                state,
                hits,
            )
        });
    }
}
