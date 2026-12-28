//! Opened Island: header and the tab under it.

use super::*;

impl StandaloneState {
    /// # Safety
    /// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn render_expanded_view(
        &mut self,
        paint: &IslandPaint,
        timer_live: &Option<IslandTimerSnapshot>,
        media_live: &Option<MediaTrackInfo>,
        seek_track: D2D1_COLOR_F,
        pill: D2D_RECT_F,
    ) {
        let IslandPaint {
            glass_hover,
            glass_idle,
            fg_secondary,
            fg_primary,
            ts,
            rtl,
            lang,
            surface,
            tokens,
            ..
        } = *paint;
        let ctx = &paint.surface.d2d_ctx;
        let ca = self.content_alpha.value.clamp(0.0, 1.0);
        let _op_layer = surface.push_opacity_layer(ca, pill);
        let c = D2D_RECT_F {
            left: pill.left + 16.0,
            top: pill.top + 12.0,
            right: pill.right - 16.0,
            bottom: pill.bottom - 12.0,
        };
        let mic_muted = cached_mic_muted().unwrap_or(false);
        let has_dev_dot = self.bt_devices.iter().any(|d| d.connected)
            || timer_live.is_some()
            || (self.island_cfg.show_transfers && self.transfer_snap.is_some());
        let tab_light = [0, 1, 2].map(|i| self.hover_fade.level(NotchHitAction::SelectTab(i)));
        let bell_light = self.light(NotchHitAction::SelectTab(IslandTab::Notifications.index()));
        let hdr_r = D2D_RECT_F {
            bottom: (c.top + 28.0).min(c.bottom),
            ..c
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
            self.light(NotchHitAction::ToggleMicMute),
            self.light(mixer_tab),
            self.island_cfg.show_timers.then(|| HeaderFocus {
                active: glass_powertools::focus_timer_active(),
                light: self.light(NotchHitAction::ToggleFocus),
            }),
            self.island_cfg.show_notifications.then(|| HeaderBell {
                unread: island_notifications::unread_count(),
                light: bell_light,
            }),
            lang,
            tokens,
            fg_primary,
            fg_secondary,
            rtl,
            ts,
        );
        for (i, r) in tab_rects.into_iter().enumerate() {
            let act = NotchHitAction::SelectTab(i);
            self.light(act).draw_glint(surface, r, 11.0, tokens, 1.0);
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

        let body_top = hdr_r.bottom + 12.0;
        let body_r = D2D_RECT_F {
            left: c.left,
            top: body_top,
            right: c.right,
            bottom: c.bottom.max(body_top + 10.0),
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
                    self.render_home_tab(paint, body_r, timer_live, media_live, seek_track);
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
                        tokens,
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
                        tokens,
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
                    self.render_devices_tab(
                        paint,
                        body_r,
                        timer_live.as_ref(),
                        self.battery_pct,
                        mic_muted,
                    );
                }
            }
        }
    }
}
