//! Opened Island: header and the tab under it.

use super::*;

impl NotchIsland {
    /// # Safety
    /// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn render_expanded_view(
        &mut self,
        paint: &IslandPaint,
        content: D2D_RECT_F,
        bot_r: f32,
        pal: &NotchPalette,
        media_live: Option<&MediaTrackInfo>,
        timer: Option<&IslandTimerSnapshot>,
        tokens: &DesignTokens,
        clock_24h: bool,
        weather_summary: Option<&str>,
        battery: Option<(u8, bool)>,
    ) {
        let IslandPaint {
            glass_idle,
            glass_hover,
            accent: _,
            fg_secondary,
            fg_primary,
            tokens: glass_tokens,
            rtl,
            surface,
            lang,
            ..
        } = *paint;
        let (content, strip) = self.notice.split(content, false);
        self.with_tab_state(|island, state, hits| {
            island.notice.draw(paint, strip, &island.notes, state, hits)
        });
        if let Some(m) = media_live.filter(|_| self.lyrics_card()) {
            let card = D2D_RECT_F {
                top: content.top + 6.0,
                ..content
            };
            self.render_lyrics_card(paint, card, pal.seek_track, m);
            return;
        }
        let ctx = &paint.surface.d2d_ctx;
        let active_timer = if self.show_timers { timer } else { None };
        let mic_muted = cached_mic_muted().unwrap_or(false);
        let has_dev_dot = self.bt_devices.iter().any(|d| d.connected)
            || active_timer.is_some()
            || (self.show_transfers && self.transfer_snap.is_some());
        let hdr_r = D2D_RECT_F {
            left: content.left,
            top: content.top + 6.0,
            right: content.right,
            bottom: (content.top + 34.0).min(content.bottom),
        };
        let header = IslandHeader {
            active_tab: self.active_tab,
            indicator: self.tab_indicator_s.value,
            shelf_count: self.shelf_items.len(),
            devices_dot: has_dev_dot,
            unread: self
                .show_notifications
                .then(island_notifications::unread_count),
            focus: self.show_timers.then(glass_powertools::focus_timer_active),
            mic_muted,
        };
        self.with_tab_state(|_, state, hits| {
            draw_island_header(paint, hdr_r, &header, state, hits)
        });
        let _ = (weather_summary, clock_24h);

        let body_top = hdr_r.bottom + 12.0;
        let body_r = D2D_RECT_F {
            left: content.left,
            top: body_top,
            right: content.right,
            bottom: content.bottom.max(body_top + 10.0),
        };
        let fade = self.tab_fade_s.value.clamp(0.0, 1.0);
        let slide_x = (1.0 - fade) * 9.0 * self.tab_dir * if rtl { -1.0 } else { 1.0 };
        {
            let _tab_op = surface.push_opacity_layer(fade, body_r);
            let _tab_xf = if slide_x.abs() > 0.05 {
                ctx.SetTransform(&Matrix3x2::translation(slide_x, 0.0));
                Some(TransformGuard(ctx))
            } else {
                None
            };
            match self.active_tab {
                IslandTab::Home => {
                    self.render_home_tab(
                        paint,
                        body_r,
                        active_timer,
                        bot_r,
                        pal,
                        media_live,
                        tokens,
                    );
                }
                IslandTab::Shelf => {
                    self.render_shelf_tab(paint, body_r);
                }
                IslandTab::Notifications => {
                    let (fade, pressed, hovered) =
                        (&self.hover_fade, self.pressed_action, self.hover_action);
                    let light = |hit| {
                        let act = NotchHitAction::Inbox(hit);
                        ControlLight {
                            hover: fade.level(act),
                            pressed: pressed == Some(act) && hovered == Some(act),
                        }
                    };
                    let style = InboxStyle {
                        tokens: glass_tokens,
                        lang,
                        fg: fg_primary,
                        fg_secondary,
                        card: glass_idle,
                        card_hover: glass_hover,
                        light: &light,
                    };
                    for (r, hit) in self.inbox.draw(surface, body_r, &style) {
                        self.hit_rects.push((r, NotchHitAction::Inbox(hit)));
                    }
                }
                IslandTab::Mixer => {
                    let (fade, pressed, hovered) =
                        (&self.hover_fade, self.pressed_action, self.hover_action);
                    let light = |hit| {
                        let act = NotchHitAction::Mixer(hit);
                        ControlLight {
                            hover: fade.level(act),
                            pressed: pressed == Some(act) && hovered == Some(act),
                        }
                    };
                    let style = MixerStyle {
                        tokens: glass_tokens,
                        lang,
                        fg: fg_primary,
                        fg_secondary,
                        card: glass_idle,
                        card_hover: glass_hover,
                        light: &light,
                    };
                    for (r, hit) in self.mixer.draw(surface, body_r, &style) {
                        self.hit_rects.push((r, NotchHitAction::Mixer(hit)));
                    }
                }
                IslandTab::Devices => {
                    self.render_devices_tab(paint, body_r, active_timer, battery, mic_muted);
                }
            }
        }
    }
}
