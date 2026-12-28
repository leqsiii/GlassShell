//! Peek under the cursor: track or timer.

use super::*;

impl NotchIsland {
    /// # Safety
    /// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn render_hover_peek_view(
        &mut self,
        paint: &IslandPaint,
        content: D2D_RECT_F,
        media_live: Option<&MediaTrackInfo>,
        timer: Option<&IslandTimerSnapshot>,
        tokens: &DesignTokens,
        clock_24h: bool,
    ) {
        let IslandPaint {
            glass_hover,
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
        if let Some(m) = media_live {
            let art_sz = 36.0;
            let art_top = content.top + (content.bottom - content.top - art_sz) * 0.5;
            let art_r = if rtl {
                D2D_RECT_F {
                    left: content.right - art_sz,
                    top: art_top,
                    right: content.right,
                    bottom: art_top + art_sz,
                }
            } else {
                D2D_RECT_F {
                    left: content.left,
                    top: art_top,
                    right: content.left + art_sz,
                    bottom: art_top + art_sz,
                }
            };
            self.draw_artwork(surface, art_r, tokens.radii.sm.clamp(4.0, 10.0), accent);
            self.hit_rects.push((art_r, NotchHitAction::FocusMediaApp));
            let (tx_l, tx_r, ctrl_start_x) = if rtl {
                (content.left + 94.0, art_r.left - 10.0, content.left)
            } else {
                (
                    art_r.right + 10.0,
                    content.right - 94.0,
                    content.right - 84.0,
                )
            };
            self.swap.draw_lines(
                surface,
                rtl,
                &[
                    (
                        (glass_core::T_BODY * ts).min(14.5),
                        FontWeight::SemiBold,
                        D2D_RECT_F {
                            left: tx_l,
                            top: art_r.top + 1.0,
                            right: tx_r,
                            bottom: art_r.top + 19.0,
                        },
                        fg_primary,
                    ),
                    (
                        (glass_core::T_CAPTION * ts).min(13.0),
                        FontWeight::Regular,
                        D2D_RECT_F {
                            left: tx_l,
                            top: art_r.top + 19.0,
                            right: tx_r,
                            bottom: art_r.bottom,
                        },
                        fg_secondary,
                    ),
                ],
            );
            let cy = (art_r.top + art_r.bottom) * 0.5;
            let buttons = [
                (NotchHitAction::Prev, m.prev_enabled),
                (NotchHitAction::PlayPause, m.play_pause_enabled),
                (NotchHitAction::Next, m.next_enabled),
            ]
            .map(|(act, enabled)| (act, self.light(act), enabled));
            draw_compact_transport(
                surface,
                &mut self.hit_rects,
                buttons,
                ctrl_start_x,
                cy,
                m.is_playing,
                fg_primary,
                glass_hover,
                glass_tokens,
            );
        } else if let Some(t) = if self.show_timers { timer } else { None } {
            let lbl = lang.t(t.label_key());
            let txt = format!("{lbl} · {}", fmt_mmss(t.display_secs));
            draw_text_solid(
                surface,
                &txt,
                (glass_core::T_BODY * ts).min(16.0),
                FontWeight::SemiBold,
                TextAlign::Center,
                rtl,
                content,
                if t.finished {
                    glass_tokens.danger
                } else {
                    accent
                },
            );
        } else {
            let now = LocalDateTime::now();
            let time_str = format_clock_hm(&now, clock_24h);
            let date_str = format_localized_date(&now, lang);
            let summary = format!("{time_str} · {date_str}");
            draw_text_solid(
                surface,
                &summary,
                (glass_core::T_BODY * ts).min(15.0),
                FontWeight::SemiBold,
                TextAlign::Center,
                rtl,
                content,
                fg_primary,
            );
        }
    }
}
