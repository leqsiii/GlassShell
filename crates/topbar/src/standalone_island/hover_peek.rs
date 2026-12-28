//! Peek under the cursor: track or timer.

use super::*;

impl StandaloneState {
    /// # Safety
    /// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn render_hover_peek_view(
        &mut self,
        paint: &IslandPaint,
        timer_live: &Option<IslandTimerSnapshot>,
        media_live: &Option<MediaTrackInfo>,
        pill: D2D_RECT_F,
        time_str: &str,
        date_str: &str,
    ) {
        let IslandPaint {
            glass_hover,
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
        let c = D2D_RECT_F {
            left: pill.left + 14.0,
            top: pill.top + 8.0,
            right: pill.right - 14.0,
            bottom: pill.bottom - 8.0,
        };
        if let Some(ref m) = media_live {
            let art_r = D2D_RECT_F {
                left: if rtl { c.right - 38.0 } else { c.left },
                top: c.top + (c.bottom - c.top - 38.0) * 0.5,
                right: if rtl { c.right } else { c.left + 38.0 },
                bottom: c.top + (c.bottom - c.top + 38.0) * 0.5,
            };
            draw_cover(
                surface,
                &self.swap,
                &self.art_bitmap,
                &mut self.cached_art_clip,
                art_r,
                8.0,
                accent,
            );
            self.hit_rects.push((art_r, NotchHitAction::FocusMediaApp));
            let (tl, tr, cx0) = if rtl {
                (c.left + 92.0, art_r.left - 10.0, c.left)
            } else {
                (art_r.right + 10.0, c.right - 92.0, c.right - 84.0)
            };
            self.swap.draw_lines(
                surface,
                rtl,
                &[
                    (
                        (glass_core::T_BODY * ts).min(14.5),
                        FontWeight::SemiBold,
                        D2D_RECT_F {
                            left: tl,
                            top: art_r.top + 2.0,
                            right: tr,
                            bottom: art_r.top + 20.0,
                        },
                        fg_primary,
                    ),
                    (
                        (glass_core::T_CAPTION * ts).min(13.0),
                        FontWeight::Regular,
                        D2D_RECT_F {
                            left: tl,
                            top: art_r.top + 20.0,
                            right: tr,
                            bottom: art_r.bottom,
                        },
                        fg_secondary,
                    ),
                ],
            );
            let mid_y = (art_r.top + art_r.bottom) * 0.5;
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
                cx0,
                mid_y,
                m.is_playing,
                fg_primary,
                glass_hover,
                tokens,
            );
        } else if let Some(ref t) = timer_live {
            let lbl = lang.t(t.label_key());
            draw_text_solid(
                surface,
                &format!("{lbl} · {}", fmt_mmss(t.display_secs)),
                (glass_core::T_BODY * ts).min(16.0),
                FontWeight::SemiBold,
                TextAlign::Center,
                rtl,
                c,
                if t.finished { tokens.danger } else { accent },
            );
        } else {
            draw_text_solid(
                surface,
                &format!("{time_str} · {date_str}"),
                (glass_core::T_BODY * ts).min(15.0),
                FontWeight::SemiBold,
                TextAlign::Center,
                rtl,
                c,
                fg_primary,
            );
        }
    }
}
