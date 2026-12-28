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
        battery_pct: Option<u8>,
    ) {
        let IslandPaint {
            glass_idle,
            glass_hover,
            accent: _,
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
        let active_timer = if self.show_timers { timer } else { None };
        let mic_muted = cached_mic_muted().unwrap_or(false);
        let has_dev_dot = self.bt_devices.iter().any(|d| d.connected)
            || active_timer.is_some()
            || (self.show_transfers && self.transfer_snap.is_some());
        let tab_light = [0, 1, 2].map(|i| self.hover_fade.level(NotchHitAction::SelectTab(i)));
        let mic_light = self.light(NotchHitAction::ToggleMicMute);
        let bell_light = self.light(NotchHitAction::SelectTab(IslandTab::Notifications.index()));

        // Sheet 06 Cards 6C–6E: Compact 3-tab segmented pill + circular Mic button right.
        let hdr_r = D2D_RECT_F {
            left: content.left,
            top: content.top + 6.0,
            right: content.right,
            bottom: (content.top + 34.0).min(content.bottom),
        };
        let mixer_tab = NotchHitAction::SelectTab(IslandTab::Mixer.index());
        let (tab_rects, mic_btn_r, mixer_r, focus_r, bell_r) = draw_island_compact_header(
            surface,
            hdr_r,
            self.active_tab,
            self.tab_indicator_s.value,
            tab_light,
            self.shelf_items.len(),
            has_dev_dot,
            mic_muted,
            mic_light,
            self.light(mixer_tab),
            self.show_timers.then(|| HeaderFocus {
                active: glass_powertools::focus_timer_active(),
                light: self.light(NotchHitAction::ToggleFocus),
            }),
            self.show_notifications.then(|| HeaderBell {
                unread: island_notifications::unread_count(),
                light: bell_light,
            }),
            lang,
            glass_tokens,
            fg_primary,
            fg_secondary,
            rtl,
            ts,
        );
        for (i, r) in tab_rects.into_iter().enumerate() {
            let act = NotchHitAction::SelectTab(i);
            self.light(act)
                .draw_glint(surface, r, 11.0, glass_tokens, 1.0);
            self.hit_rects.push((r, act));
        }
        self.hit_rects
            .push((mic_btn_r, NotchHitAction::ToggleMicMute));
        self.hit_rects.push((mixer_r, mixer_tab));
        if let Some(r) = focus_r {
            self.hit_rects.push((r, NotchHitAction::ToggleFocus));
        }
        if let Some(r) = bell_r {
            let bell = IslandTab::Notifications.index();
            self.hit_rects.push((r, NotchHitAction::SelectTab(bell)));
        }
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
                    self.render_devices_tab(paint, body_r, active_timer, battery_pct, mic_muted);
                }
            }
        }
    }
}
