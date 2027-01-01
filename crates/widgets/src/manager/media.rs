//! Player widgets: track, lyrics, equaliser.

use super::*;

impl WidgetsHost {
    pub(super) fn has_media_widget(&self) -> bool {
        self.config.widgets.items.iter().any(|w| {
            w.kind == WidgetKind::Media
                || (w.kind == WidgetKind::Stack && w.stack_items.contains(&WidgetKind::Media))
        })
    }

    pub(super) fn wants_media_viz(&self) -> bool {
        self.config.widgets.enabled
            && !self.shell_suspended
            && (self.config.media.visualizer_in_widget || self.config.media.beat_border_in_widget)
            && !self.power_paused
            && !glass_gfx::global_motion().reduced_motion
            && self
                .cached_media
                .as_ref()
                .is_some_and(|m| m.has_track() && m.is_playing)
            && self.live.values().any(|lw| {
                self.widget_instance(lw.id)
                    .is_some_and(|inst| inst.active_stack_kind() == WidgetKind::Media)
                    && self.is_widget_visible_on(lw.hmonitor, &lw.monitor_device, lw.topmost)
            })
    }

    pub(super) fn drop_media_layers(&mut self) {
        for lw in self.live.values_mut() {
            lw.media_layers = None;
        }
    }

    /// Seconds into the track now, or where the drag `seek` points.
    pub(super) fn media_position(&self, seek: Option<f32>) -> f32 {
        let Some(m) = self.cached_media.as_ref() else {
            return 0.0;
        };
        let duration = m.duration_secs as f32;
        if let Some(frac) = seek {
            return frac * duration;
        }
        (m.position_ms_now() as f32 / 1000.0).min(duration)
    }

    /// With lyrics off no card stays on a page that is gone.
    pub(super) fn leave_lyrics_pages(&mut self) {
        if !self.config.media.lyrics_enabled {
            for item in &mut self.config.widgets.items {
                item.media_lyrics = false;
            }
        }
    }

    pub(super) fn shows_lyrics(&self, inst: &WidgetInstance) -> bool {
        self.config.media.lyrics_enabled && inst.media_lyrics && inst.has_lyrics_view()
    }

    /// The Music cards on the screen, or only those that show the words (`true`) or the cover with
    /// the progress bar (`false`).
    pub(super) fn visible_media_cards(&self, lyrics: Option<bool>) -> Vec<isize> {
        self.live
            .iter()
            .filter(|(_, lw)| {
                self.widget_instance(lw.id).is_some_and(|inst| {
                    inst.active_stack_kind() == WidgetKind::Media
                        && lyrics.is_none_or(|page| page == self.shows_lyrics(inst))
                }) && self.is_widget_visible_on(lw.hmonitor, &lw.monitor_device, lw.topmost)
            })
            .map(|(&raw, _)| raw)
            .collect()
    }

    /// The words or the time have moved: only the cards that show them are painted anew.
    pub(super) fn refresh_media_cards(&mut self, lyrics: bool) {
        for raw in self.visible_media_cards(Some(lyrics)) {
            if let Some(lw) = self.live.get_mut(&raw) {
                lw.media_layers = None;
            }
            self.render_widget(raw, true);
        }
    }

    pub(super) fn stop_lyric_timer(&mut self) {
        if std::mem::take(&mut self.lyric_timer_on) {
            // SAFETY: the coordinator window belongs to this thread.
            if let Err(e) = unsafe { KillTimer(self.coord_hwnd, TIMER_MEDIA_LYRIC_ID) } {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "widgets",
                    &format!("Lyrics timer did not stop: {e}"),
                );
            }
        }
    }

    /// Wakes the cards with words at their next change. Nothing is armed while the music stands or
    /// no card shows the words. After a seek or a new setting call [`Self::stop_lyric_timer`] first.
    pub(super) fn arm_lyric_timer(&mut self) {
        // Visualizer frames come faster than lines do: arming again would push the wake away.
        if self.lyric_timer_on
            || self.power_paused
            || self.shell_suspended
            || !self.is_visible()
            || self.visible_media_cards(Some(true)).is_empty()
        {
            return;
        }
        let Some(m) = self.cached_media.as_ref() else {
            return;
        };
        let wait = match lyrics_for(&m.source_app, &m.artist, &m.title, m.duration_secs) {
            LyricsState::Found(lines) if m.is_playing => glass_gfx::lyrics_frame_at(
                &lines,
                (self.media_position(None).max(0.0) * 1000.0) as u32,
                self.tokens.motion.enabled,
                self.config.media.lyrics(),
            )
            .next_change_ms
            // Desktop cards redraw whole, so words fill at 30 frames a second at most.
            .map(|ms| glass_gfx::lyric_wake_ms(ms, m.playback_rate_x100, 33)),
            state => state.look_again_ms(),
        };
        let Some(wait) = wait else {
            return;
        };
        // SAFETY: the coordinator window belongs to this thread.
        unsafe {
            if SetTimer(self.coord_hwnd, TIMER_MEDIA_LYRIC_ID, wait, None) == 0 {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "widgets",
                    "Lyrics timer did not start",
                );
                return;
            }
        }
        self.lyric_timer_on = true;
    }

    /// The one-second timer of the progress bar runs only while a visible card shows the bar of a
    /// playing track. The page with the words has no bar and its own timer.
    pub(super) fn sync_media_tick(&mut self) {
        let want = self.config.widgets.enabled
            && !self.power_paused
            && !self.shell_suspended
            && self
                .cached_media
                .as_ref()
                .is_some_and(|m| m.is_playing && m.duration_secs > 0 && !m.is_live)
            && !self.visible_media_cards(Some(false)).is_empty();
        if want == self.media_tick_on {
            return;
        }
        // SAFETY: the coordinator window belongs to this thread.
        unsafe {
            if want {
                if SetTimer(self.coord_hwnd, TIMER_MEDIA_TICK_ID, 1000, None) == 0 {
                    glass_core::logging::log_msg(
                        glass_core::LogLevel::Warn,
                        "widgets",
                        "Media progress timer did not start",
                    );
                    return;
                }
            } else if let Err(e) = KillTimer(self.coord_hwnd, TIMER_MEDIA_TICK_ID) {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Warn,
                    "widgets",
                    &format!("Media progress timer did not stop: {e}"),
                );
            }
        }
        self.media_tick_on = want;
    }

    pub(super) fn commit_seek(&mut self, frac: f32) {
        let Some(m) = self.cached_media.as_mut() else {
            return;
        };
        let secs = (frac.clamp(0.0, 1.0) * m.duration_secs as f32).round() as u32;
        seek_media_session(&m.source_app, secs);
        // Show the new place at once; the session report follows.
        m.position_secs = secs;
        m.position_sample = Some((secs.saturating_mul(1000), Instant::now()));
        self.stop_lyric_timer();
        self.drop_media_layers();
        self.repaint_visible_active_media_widgets();
        self.schedule_media_refresh();
    }

    pub(super) fn sync_media_viz(&mut self) {
        if self.shell_suspended {
            self.stop_shell_timers();
            return;
        }
        self.sync_media_tick();
        let want = self.wants_media_viz();
        if want {
            if !self.media_viz_client_on {
                audio_viz_set_client(VIZ_CLIENT_WIDGET, true);
                self.media_viz_client_on = true;
            }
            // Media widgets animate smoothly at native 60–360 Hz VSync via
            // `is_widgets_animating_global()` / `step_widgets_frame_global()`.
            if self.media_viz_timer_on {
                unsafe {
                    let _ = KillTimer(self.coord_hwnd, TIMER_MEDIA_VIZ_ID);
                }
                self.media_viz_timer_on = false;
            }
        } else {
            if self.media_viz_client_on {
                audio_viz_set_client(VIZ_CLIENT_WIDGET, false);
                self.media_viz_client_on = false;
            }
            if self.media_viz_timer_on {
                unsafe {
                    let _ = KillTimer(self.coord_hwnd, TIMER_MEDIA_VIZ_ID);
                }
                self.media_viz_timer_on = false;
            }
            let was_moving = self
                .media_viz_bars
                .iter()
                .any(|&v| (v - MEDIA_VIZ_REST_BAR).abs() > 0.01)
                || self.media_viz_pulse > 0.01;
            self.media_viz_bars = [MEDIA_VIZ_REST_BAR; 24];
            self.media_viz_pulse = 0.0;
            self.drop_media_layers();
            if !self.config.media.visualizer_in_widget {
                audio_viz_hibernate_if_unused();
            }
            if was_moving && !self.power_paused && self.is_visible() {
                self.repaint_visible_active_media_widgets();
            }
        }
    }

    pub(super) fn sync_media_art_bitmaps(&mut self) {
        let art_ref = self.cached_media_art_bgra.as_ref();
        let wanted: Vec<(isize, bool)> = self
            .live
            .iter()
            .map(|(&raw, lw)| {
                let needs = self
                    .config
                    .widgets
                    .items
                    .iter()
                    .find(|w| w.id == lw.id)
                    .map(|w| {
                        w.kind == WidgetKind::Media
                            || (w.kind == WidgetKind::Stack
                                && w.stack_items.contains(&WidgetKind::Media))
                    })
                    .unwrap_or(false);
                (raw, needs)
            })
            .collect();
        for (raw, needs) in wanted {
            if let Some(lw) = self.live.get_mut(&raw) {
                if !needs {
                    lw.media_art_bitmap = None;
                } else if let Some((aw, ah, ref bytes)) = art_ref {
                    lw.media_art_bitmap = lw.surface.create_icon_bitmap(*aw, *ah, bytes).ok();
                } else {
                    lw.media_art_bitmap = None;
                }
            }
        }
    }

    pub(super) fn repaint_visible_active_media_widgets(&mut self) {
        for raw in self.visible_media_cards(None) {
            self.render_widget(raw, true);
        }
    }

    pub(super) fn repaint_media_consumers(&mut self) {
        let targets: Vec<isize> = self
            .live
            .iter()
            .filter(|(_, lw)| {
                self.widget_instance(lw.id).is_some_and(|w| {
                    let eff = w.active_stack_kind();
                    eff == WidgetKind::Media
                        || (eff == WidgetKind::Notifications && w.notif_show_media)
                }) && self.is_widget_visible_on(lw.hmonitor, &lw.monitor_device, lw.topmost)
            })
            .map(|(&raw, _)| raw)
            .collect();
        for raw in targets {
            self.render_widget_by_hwnd(raw);
        }
    }

    pub(super) fn apply_media_update(
        &mut self,
        track: Option<MediaTrackInfo>,
        thumbnail: Option<(u32, u32, Vec<u8>)>,
        from_art_fetch: bool,
    ) {
        let prev_track = self.cached_media.clone();
        let next_key = track.as_ref().map(media_art_key).unwrap_or_default();
        let key_changed = next_key != self.cached_media_art_key;
        let track_changed = prev_track != track;
        let mut art_changed = false;

        self.cached_media = track;
        self.stop_lyric_timer();
        if from_art_fetch {
            if key_changed
                || self.media_art_pending
                || thumbnail.is_some() != self.cached_media_art_bgra.is_some()
            {
                self.media_art_pending = false;
                self.cached_media_art_key = next_key.clone();
                if let Some((tw, th, bytes)) = thumbnail {
                    let accent = if self.tokens.effects.high_contrast {
                        None
                    } else {
                        extract_media_accent(tw, th, &bytes)
                    };
                    self.cached_media_art_bgra = Some((tw, th, bytes));
                    self.cached_media_accent = accent;
                } else {
                    self.cached_media_art_bgra = None;
                    self.cached_media_accent = None;
                }
                self.sync_media_art_bitmaps();
                art_changed = true;
            }
        } else if key_changed {
            self.cached_media_art_key = next_key.clone();
            self.media_art_pending = true;
            // Only another picture of the same track: the old one stays until it is read.
            let same_track = prev_track
                .as_ref()
                .zip(self.cached_media.as_ref())
                .is_some_and(|(before, now)| before.is_same_track(now));
            if !same_track {
                self.cached_media_art_bgra = None;
                self.cached_media_accent = None;
                self.sync_media_art_bitmaps();
                art_changed = true;
            }
            if !next_key.is_empty() && self.has_media_widget() {
                self.trigger_media_fetch();
            }
        }

        let prev_playing = prev_track.as_ref().map(|t| t.is_playing).unwrap_or(false);
        let next_playing = self
            .cached_media
            .as_ref()
            .map(|t| t.is_playing)
            .unwrap_or(false);
        if !prev_playing && next_playing {
            // Smart Stack auto-rotation: surface Now Playing when playback starts!
            for inst in &mut self.config.widgets.items {
                if inst.kind == WidgetKind::Stack && inst.stack_smart_rotate {
                    if let Some(pos) = inst
                        .stack_items
                        .iter()
                        .position(|&k| k == WidgetKind::Media)
                    {
                        inst.stack_index = pos;
                    }
                }
            }
        }
        if track_changed || art_changed {
            self.drop_media_layers();
        }
        if self.shell_suspended {
            self.stop_lyric_timer();
            return;
        }
        self.sync_media_viz();
        if (track_changed || art_changed) && !self.power_paused && self.is_visible() {
            self.repaint_media_consumers();
        }
        self.arm_lyric_timer();
    }

    pub(super) fn refresh_media_viz_tick(&mut self) {
        if !self.wants_media_viz() {
            self.sync_media_viz();
            return;
        }
        self.media_viz_last_tick = Instant::now();
        let vf = audio_viz_frame();
        self.media_viz_phase = vf.phase;
        let targets = sample_viz_bars::<24>(&vf);
        let mut max_delta = 0.0_f32;
        for (i, &tgt) in targets.iter().enumerate() {
            max_delta = max_delta.max((tgt - self.media_viz_bars[i]).abs());
            self.media_viz_bars[i] = tgt;
        }
        max_delta = max_delta.max((vf.beat_pulse - self.media_viz_pulse).abs());
        self.media_viz_pulse = vf.beat_pulse;

        if max_delta >= 0.012 {
            self.repaint_visible_active_media_widgets();
        }
    }

    pub(super) fn schedule_media_refresh(&self) {
        if self.shell_suspended {
            return;
        }
        if self.has_media_widget() {
            unsafe {
                let _ = SetTimer(self.coord_hwnd, TIMER_MEDIA_REFRESH_ID, 220, None);
            }
        }
    }

    pub(super) fn trigger_media_fetch(&self) {
        if self.shell_suspended {
            return;
        }
        let needs_media = self.config.widgets.items.iter().any(|w| {
            w.kind == WidgetKind::Media
                || (w.kind == WidgetKind::Notifications && w.notif_show_media)
                || (w.kind == WidgetKind::Stack && w.stack_items.contains(&WidgetKind::Media))
        });
        if !needs_media {
            return;
        }
        let key = self.cached_media_art_key.clone();
        let hwnd_raw = self.coord_hwnd.0 as isize;
        WIDGET_COVER.start(key, move |_, item| {
            if WIDGETS_ALIVE.load(Ordering::Acquire) {
                if let Ok(mut g) = PENDING_WIDGET_MEDIA.lock() {
                    *g = Some(item);
                }
                unsafe {
                    let h = HWND(hwnd_raw as *mut _);
                    if IsWindow(h).as_bool() {
                        let _ = PostMessageW(h, WM_APP_WIDGETS_MEDIA, WPARAM(0), LPARAM(0));
                    }
                }
            }
        });
    }
}
