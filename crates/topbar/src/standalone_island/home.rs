//! Home tab: player, timer and quick actions.

use super::*;
use crate::island_tabs::{
    draw_quick_actions, draw_seek_row, draw_transfer_row, draw_transport_row,
};
use crate::lyrics_card::{
    art_rect, draw_lyrics_button, draw_lyrics_card, draw_source_button, media_clock_ms, LyricsCard,
    LYRICS_BUTTON,
};

impl StandaloneState {
    /// # Safety
    /// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn render_home_tab(
        &mut self,
        paint: &IslandPaint,
        body_r: D2D_RECT_F,
        timer_live: &Option<IslandTimerSnapshot>,
        media_live: &Option<MediaTrackInfo>,
        seek_track: D2D1_COLOR_F,
    ) {
        let IslandPaint {
            viz_start,
            viz_end,
            accent,
            fg_secondary,
            fg_primary,
            ts,
            rtl,
            lang,
            surface,
            tokens,
            ..
        } = *paint;
        let mut y = body_r.top;
        if let Some(ref m) = media_live {
            // Card 6D: 56×56 concentric 14 DIP art + bold title + muted artist
            let art_sz = 56.0;
            let pulse_grow = if m.is_playing {
                self.beat_pulse * 1.2
            } else {
                0.0
            };
            let art_l = if rtl {
                body_r.right - art_sz
            } else {
                body_r.left
            };
            let art_r = D2D_RECT_F {
                left: art_l - pulse_grow * 0.5,
                top: y - pulse_grow * 0.5,
                right: art_l + art_sz + pulse_grow * 0.5,
                bottom: y + art_sz + pulse_grow * 0.5,
            };
            draw_cover(
                surface,
                &self.swap,
                &self.art_bitmap,
                &mut self.cached_art_clip,
                art_r,
                14.0,
                viz_start,
            );
            self.hit_rects.push((art_r, NotchHitAction::FocusMediaApp));
            let (tl, tr) = if rtl {
                (body_r.left + 4.0, body_r.right - art_sz - 14.0)
            } else {
                (body_r.left + art_sz + 14.0, body_r.right - 4.0)
            };
            // The lyrics button takes the far end of this row, the switch of the player stands by it.
            let lyrics_on = self.config.media.lyrics_enabled;
            let several = glass_win_shell::media_source_count() > 1;
            let button_w =
                (LYRICS_BUTTON + 4.0) * (usize::from(lyrics_on) + usize::from(several)) as f32;
            let (tl, tr) = if rtl {
                (tl + button_w, tr)
            } else {
                (tl, tr - button_w)
            };
            // Title and artist, together in the middle of the cover, as in the player window.
            let title_r = D2D_RECT_F {
                left: tl,
                top: y + 9.0,
                right: tr,
                bottom: y + 29.0,
            };
            let artist_r = D2D_RECT_F {
                top: y + 29.0,
                bottom: y + 47.0,
                ..title_r
            };
            self.swap.draw_lines(
                surface,
                rtl,
                &[
                    (
                        (glass_core::T_TITLE * ts).min(17.0),
                        FontWeight::SemiBold,
                        title_r,
                        fg_primary,
                    ),
                    (
                        (glass_core::T_SECONDARY * ts).min(13.5),
                        FontWeight::Regular,
                        artist_r,
                        fg_secondary,
                    ),
                ],
            );
            self.hit_rects.push((
                D2D_RECT_F {
                    left: tl,
                    top: y,
                    right: tr,
                    bottom: y + art_sz,
                },
                NotchHitAction::FocusMediaApp,
            ));
            let mut row = D2D_RECT_F {
                top: y,
                bottom: y + art_sz,
                ..body_r
            };
            self.with_tab_state(|_, state, hits| {
                if lyrics_on {
                    draw_lyrics_button(paint, row, false, state, hits);
                    if rtl {
                        row.left += LYRICS_BUTTON + 4.0;
                    } else {
                        row.right -= LYRICS_BUTTON + 4.0;
                    }
                }
                if several {
                    draw_source_button(paint, row, state, hits);
                }
            });
            let wave_r = D2D_RECT_F {
                left: body_r.left,
                top: y + art_sz + 4.0,
                right: body_r.right,
                bottom: y + art_sz + 4.0 + WAVE_STAGE_H,
            };
            let viz_off = if self.config.media.visualizer_in_island {
                draw_synchronized_soundwave(
                    surface,
                    wave_r,
                    &self.expanded_bars,
                    1.0,
                    m.is_playing,
                    viz_start,
                    viz_end,
                    fg_primary,
                    1.0,
                );
                WAVE_STAGE_H + 4.0
            } else {
                0.0
            };
            let bar_y = y + art_sz + 12.0 + viz_off;
            let position_ms = media_clock_ms(
                &mut self.media_pos_track_sig,
                &mut self.media_pos_base_secs,
                &mut self.media_pos_anchor,
                m,
            );
            self.seek_bar_rect =
                draw_seek_row(paint, body_r, bar_y, m, seek_track, position_ms / 1000);
            let btn_cy = bar_y + 33.0;
            self.with_tab_state(|_, state, hits| {
                draw_transport_row(paint, body_r, btn_cy, m, true, state, hits)
            });
            y = btn_cy + 26.0;
            draw_inset_row_divider(surface, body_r.left, body_r.right, y, tokens, 1.0);
            y += 10.0;
        } else {
            if self.island_cfg.show_transfers && self.transfer_snap.is_some() {
                let tr_r = D2D_RECT_F {
                    left: body_r.left,
                    top: y,
                    right: body_r.right,
                    bottom: (y + 38.0).min(body_r.bottom),
                };
                self.with_tab_state(|_, state, hits| {
                    draw_transfer_row(paint, tr_r, state, hits);
                });
                y = tr_r.bottom + 8.0;
            }
            if let Some(ref t) = timer_live {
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
                    if t.finished { tokens.danger } else { accent },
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

        self.with_tab_state(|_, state, hits| {
            draw_quick_actions(paint, body_r, y, 14.0, state, hits)
        });
    }

    /// The lyrics view in place of the header and the tab.
    ///
    /// # Safety
    /// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
    pub(super) unsafe fn render_lyrics_card(
        &mut self,
        paint: &IslandPaint,
        content: D2D_RECT_F,
        seek_track: D2D1_COLOR_F,
        m: &MediaTrackInfo,
    ) {
        let lyrics = island_lyrics(m);
        let _fade = paint
            .surface
            .push_opacity_layer(self.tab_fade_s.value.clamp(0.0, 1.0), content);
        let art = art_rect(content, paint.rtl);
        draw_cover(
            paint.surface,
            &self.swap,
            &self.art_bitmap,
            &mut self.cached_art_clip,
            art,
            11.0,
            paint.viz_start,
        );
        let at_ms = media_clock_ms(
            &mut self.media_pos_track_sig,
            &mut self.media_pos_base_secs,
            &mut self.media_pos_anchor,
            m,
        );
        let mut browse = std::mem::take(&mut self.browse);
        let mut drawn = None;
        self.with_tab_state(|island, state, hits| {
            let card = LyricsCard {
                content,
                m,
                lyrics: &lyrics,
                at_ms,
                prefs: island.config.media.lyrics(),
                wave: island
                    .config
                    .media
                    .visualizer_in_island
                    .then_some(&island.micro_bars[..]),
                seek_track,
            };
            // SAFETY: the caller is between `BeginDraw` and `EndDraw`.
            drawn = Some(unsafe { draw_lyrics_card(paint, &card, &mut browse, state, hits) });
        });
        self.browse = browse;
        if let Some(drawn) = drawn {
            self.lyric_wake = drawn.wake;
            self.seek_bar_rect = drawn.seek_bar;
        }
    }
}
