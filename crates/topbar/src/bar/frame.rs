//! One animation frame of the Top Bar: slide, notch, equaliser.

use super::*;

impl TopBarState {
    pub(super) fn mark_animating(&mut self) {
        if !self.animating {
            self.last_frame = Instant::now();
        }
        self.animating = true;
        self.redraw_requested = true;
    }

    /// Nothing to animate while the audio is quiet. The open notch player keeps ticking so its
    /// playback position still advances.
    pub(super) fn eq_parked(&self) -> bool {
        audio_viz_is_quiet() && !(self.notch_mode_active() && self.notch.is_open_or_pending())
    }

    pub(super) fn notch_closed(&self) -> bool {
        !(self.notch_mode_active() && self.notch.is_open_or_pending())
    }

    pub(super) fn draw_eq_slots(&self, vf: &AudioVizFrame) {
        if self.notch_mode_active() {
            self.notch.draw_trigger_wave(&self.surface);
        }
        for slot in &self.eq_slots {
            draw_topbar_eq_bars(
                &self.surface,
                slot.cx,
                slot.cy,
                slot.max_h,
                slot.scale,
                vf.mini_bars,
                vf.real_capture,
                slot.playing,
                vf.phase,
                slot.color,
            );
        }
    }

    /// Repaints only the equalizer over a snapshot of the rest of the bar.
    pub(super) fn render_eq_only(&mut self) {
        let Some(base) = self
            .eq_base
            .take()
            .filter(|b| self.surface.snapshot_is_current(b))
        else {
            // The first such frame after a change paints everything and keeps a snapshot.
            self.render_full(true);
            return;
        };
        let vf = audio_viz_frame();
        self.painted_eq = self.current_eq_paint(&vf);
        let frame = self.surface.begin_frame_guard();
        self.surface.draw_snapshot(&base);
        self.draw_eq_slots(&vf);
        self.eq_base = Some(base);
        self.present(frame);
    }

    pub(super) fn present(&mut self, frame: glass_gfx::FrameGuard) -> bool {
        let result = if self.notch_mode_active() && self.notch.current_ext_h_dip() > 0.5 {
            frame.finish_always_shown(&self.surface)
        } else {
            frame.finish_immediate(&self.surface)
        };
        if let Err(e) = result {
            glass_core::logging::log_once(
                glass_core::LogLevel::Warn,
                "topbar",
                &format!("Present failed: {e}"),
            );
            if let Some(nb) = self.notch_blur.as_mut() {
                nb.set_visible(false);
            }
            self.eq_base = None;
            if self
                .surface
                .recover_after_error(self.bar_hwnd, e.code().0)
                .unwrap_or(false)
            {
                self.tray_icon_cache.clear();
                self.cached_fonts = None;
                self.notch.clear_gpu_caches();
            }
            return false;
        }
        true
    }

    pub(super) fn current_eq_paint(&self, vf: &AudioVizFrame) -> EqPaint {
        let playing = self
            .telemetry
            .media
            .as_ref()
            .map(|m| m.is_playing && m.has_track())
            .unwrap_or(false);
        let progress_second = if playing && self.notch_mode_active() {
            self.notch.visible_progress_second()
        } else {
            0
        };
        EqPaint::capture(vf, playing, progress_second)
    }

    pub(super) fn sync_window_slide_pos(&mut self) {
        if !self.config.topbar.enabled {
            return;
        }
        let y_px = dip_to_px(self.slide_y.value, self.dpi);
        if y_px == self.last_slide_px && !self.bar_window_hidden {
            return;
        }
        self.last_slide_px = y_px;
        let screen_w = self.screen_w_px.max(320);
        let height_px = dip_to_px(self.height_dip, self.dpi).max(20);
        let bar_win_h_px = dip_to_px(self.effective_bar_window_height_dip(), self.dpi).max(20);
        let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOREDRAW;
        if self.backdrop_visible {
            unsafe {
                defer_window_pos_pair(
                    (
                        self.bar_hwnd,
                        HWND_TOPMOST,
                        self.bar_left_px(),
                        self.monitor_rect.top + y_px,
                        screen_w,
                        bar_win_h_px,
                        flags,
                    ),
                    (
                        self.backdrop_hwnd,
                        self.bar_hwnd,
                        self.bar_left_px(),
                        self.monitor_rect.top + y_px,
                        screen_w,
                        height_px,
                        flags,
                    ),
                );
            }
        } else {
            unsafe {
                let _ = SetWindowPos(
                    self.bar_hwnd,
                    HWND_TOPMOST,
                    self.bar_left_px(),
                    self.monitor_rect.top + y_px,
                    screen_w,
                    bar_win_h_px,
                    flags,
                );
            }
        }
    }

    pub(super) fn sync_audio_viz(&mut self) {
        let bar_viz = self.config.media.visualizer_in_topbar;
        let island_viz = self.config.media.visualizer_in_island;
        self.notch.beat_border_enabled = self.config.media.beat_border_in_island;
        self.notch.beat_rim_intensity = self.config.media.beat_rim_intensity.multiplier();
        self.notch.visualizer_palette = self.config.media.visualizer_palette;
        self.notch.visualizer_duo = self.config.media.visualizer_duo;
        let lyrics = self.config.media.lyrics();
        let lyrics_moved = self.notch.lyrics.enabled != lyrics.enabled;
        self.notch.lyrics = lyrics;
        if self.notch.visualizer_enabled != island_viz || lyrics_moved {
            self.notch.visualizer_enabled = island_viz;
            if self.notch.is_open_or_pending() {
                self.notch.retarget();
                self.mark_animating();
            }
        }
        set_media_banner_visualizer_enabled(self.config.media.visualizer_in_banner);

        let playing = self
            .telemetry
            .media
            .as_ref()
            .map(|m| m.is_playing && m.has_track())
            .unwrap_or(false);
        let media_shown = self
            .modules_cfg
            .is_visible(TopBarModuleId::MediaPlayer, playing);
        let eq_shown = self
            .modules_cfg
            .is_visible(TopBarModuleId::AudioEqualizer, playing);
        // The Island's rim pulses with the beat on its own switch, so it needs the sound as well.
        let island_needs_sound = island_viz || self.config.media.beat_border_in_island;
        let player_viz_needed =
            (bar_viz && media_shown) || (island_needs_sound && self.notch_mode_active());
        let any_viz_configured = bar_viz
            || island_needs_sound
            || self.modules_cfg.mode_of(TopBarModuleId::AudioEqualizer) != ModuleVisibility::Hidden;
        let want = (player_viz_needed || eq_shown)
            && self.config.topbar.enabled
            && !self.edit_mode
            && !self.bar_window_hidden
            && !self.is_fullscreen_hidden
            && !self.suspended
            && !glass_gfx::global_motion().reduced_motion
            && playing;
        if want != self.last_audio_viz_on {
            self.last_audio_viz_on = want;
            // Other bars may still need the capture this one is done with.
            audio_viz_set_active(want || any_bar(|bar| bar.last_audio_viz_on));
            // EQ and beat pulse are stepped at native VSync inside `step_animation_frame()`.
            if want {
                self.mark_animating();
            } else {
                self.painted_eq = EqPaint::default();
                self.eq_base = None;
                if !self.bar_window_hidden && !self.animating {
                    self.render();
                }
            }
        }
        if !any_viz_configured && !want {
            audio_viz_hibernate_if_unused();
        }
    }

    pub(super) fn sync_notch_geometry(&mut self) {
        let bar_h_px = dip_to_px(self.height_dip, self.dpi).max(20);
        let enabled = self.notch_mode_active();
        self.sync_notch_outside_hook();
        if !enabled {
            if self.notch.current_ext_h_dip() > 0.0 || self.notch.last_applied_rgn.is_some() {
                self.notch.snap_collapsed();
                if let Some(ref mut nb) = self.notch_blur {
                    nb.set_visible(false);
                }
                self.notch.sync_window_rgn(
                    self.bar_hwnd,
                    self.screen_w_px,
                    bar_h_px,
                    self.dpi,
                    false,
                );
            }
            if !self.edit_mode
                && self.last_notch_win_h_px != 0
                && self.last_notch_win_h_px != bar_h_px
            {
                self.last_notch_win_h_px = bar_h_px;
                let _ =
                    self.surface
                        .resize(self.screen_w_px.max(1) as u32, bar_h_px as u32, self.dpi);
                unsafe {
                    let _ = SetWindowPos(
                        self.bar_hwnd,
                        HWND_TOPMOST,
                        self.bar_left_px(),
                        self.monitor_rect.top + self.last_slide_px,
                        self.screen_w_px,
                        bar_h_px,
                        SWP_NOACTIVATE | SWP_NOREDRAW,
                    );
                }
            }
            return;
        }
        let expanded = self.notch.is_open_or_pending();
        let want_win_h_px = if expanded {
            dip_to_px(self.height_dip + NOTCH_MAX_EXT_DIP + 10.0, self.dpi).max(bar_h_px)
        } else {
            bar_h_px
        };
        if want_win_h_px != self.last_notch_win_h_px {
            self.last_notch_win_h_px = want_win_h_px;
            let _ = self.surface.resize(
                self.screen_w_px.max(1) as u32,
                want_win_h_px as u32,
                self.dpi,
            );
            unsafe {
                let _ = SetWindowPos(
                    self.bar_hwnd,
                    HWND_TOPMOST,
                    self.bar_left_px(),
                    self.monitor_rect.top + self.last_slide_px,
                    self.screen_w_px,
                    want_win_h_px,
                    SWP_NOACTIVATE | SWP_NOREDRAW,
                );
            }
            // Immediately apply Frame-0 bar-only HRGN when growing window so apps below never
            // see a full-width invisible click shield.
            self.notch.sync_window_rgn(
                self.bar_hwnd,
                self.screen_w_px,
                bar_h_px,
                self.dpi,
                expanded,
            );
        }
    }

    pub(super) fn trigger_notch_artwork_fetch(&self) {
        if !self.notch_mode_active() {
            return;
        }
        let Some(ref m) = self.telemetry.media else {
            return;
        };
        if !m.has_track() {
            return;
        }
        let key = m.cover_key();
        if !self.notch.can_fetch_artwork(&key) {
            return;
        }
        let track = m.clone();
        let hwnd_raw = self.bar_hwnd.0 as isize;
        NOTCH_COVER.start(key, move |key, item| {
            // Another track by now: its own report is on the way.
            let Some(item) = item.filter(|item| item.info.is_same_track(&track)) else {
                return;
            };
            if let Ok(mut slot) = PENDING_NOTCH_ART.lock() {
                *slot = Some((key, item.thumbnail));
            }
            // SAFETY: posting to a window that is already gone only returns an error.
            let posted = unsafe {
                PostMessageW(
                    HWND(hwnd_raw as *mut _),
                    glass_powertools::WM_APP_ISLAND_EVENT,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
            if let Err(e) = posted {
                glass_core::logging::log_msg(
                    glass_core::LogLevel::Debug,
                    "topbar",
                    &format!("Cover not delivered: {e}"),
                );
            }
        });
    }

    /// Hands the track of the player pill to its swap; one that was not on screen just appears.
    pub(super) fn follow_media_pill(&mut self) {
        let next = self
            .telemetry
            .media
            .as_ref()
            .filter(|m| {
                m.has_track()
                    && self
                        .modules_cfg
                        .is_visible(TopBarModuleId::MediaPlayer, true)
            })
            .map(|m| (m.title.clone(), m.full_line()));
        if self.media_swap.follow_lines(next) {
            self.media_text_from = self.media_text_w;
            self.mark_animating();
        }
    }

    pub(super) fn step_animation_frame(&mut self) {
        if !self.config.topbar.enabled {
            self.animating = false;
            return;
        }
        let now = Instant::now();
        let dt = glass_gfx::FrameClock::clamp_dt((now - self.last_frame).as_secs_f32());
        self.last_frame = now;

        let motion = glass_gfx::global_motion();
        let mut still = false;
        let fade_ms = motion.fast_ms;
        let mut fading = false;
        for i in 0..4 {
            let (next, moved) = motion.crossfade(self.cur_bg[i], self.target_bg[i], dt, fade_ms);
            fading |= next != self.cur_bg[i];
            still |= moved;
            self.cur_bg[i] = next;
        }
        let (light, moved) =
            motion.crossfade(self.cur_light_blend, self.target_light_blend, dt, fade_ms);
        fading |= light != self.cur_light_blend;
        still |= moved;
        self.cur_light_blend = light;
        if fading {
            // Secondary bars mirror the primary color: they fade with it.
            // The blur behind the bar goes away once a solid color is opaque, and returns at once.
            self.sync_backdrop_visibility();
        }

        self.hover_left.config = motion.paced(SpringConfig::MACOS_MAGNIFY);
        self.hover_right.config = self.hover_left.config;
        self.hover_alpha.config = motion.paced(SpringConfig::MACOS_FADE);
        self.cursor_light.config = self.hover_alpha.config;
        if motion.step_spring(&mut self.hover_left, dt) {
            still = true;
        }
        if motion.step_spring(&mut self.hover_right, dt) {
            still = true;
        }
        if motion.step_spring(&mut self.hover_alpha, dt) {
            still = true;
        }
        if motion.step_spring(&mut self.cursor_light_x, dt) {
            still = true;
        }
        if motion.step_spring(&mut self.cursor_light, dt) {
            still = true;
        }
        if step_tray_expand_spring(
            &mut self.tray_expand_spring,
            self.tray_expanded,
            dt,
            &motion,
        ) {
            still = true;
        }
        if self.edit_mode {
            if motion.step_spring(&mut self.edit_reveal, dt) {
                still = true;
            }
            for sp in self.edit_capsule_shifts.values_mut() {
                sp.config = motion.paced(EDIT_SHIFT_SPRING_CFG);
                if motion.step_spring(sp, dt) {
                    still = true;
                }
            }
        }
        still |= self.media_swap.step(dt);
        let prev_slide = self.slide_y.value;
        // The bar comes and goes together with the Dock.
        self.slide_y.config = SpringConfig {
            epsilon: 0.02,
            ..motion.dock_hide_preset(self.slide_y.target >= 0.0, 1.0)
        };
        if motion.step_spring(&mut self.slide_y, dt) {
            still = true;
        }
        if (self.slide_y.value - prev_slide).abs() > 0.01 {
            self.sync_window_slide_pos();
        }
        self.sync_audio_viz();
        let eq_vsync_active = self.last_audio_viz_on
            && !self.eq_parked()
            && !self.edit_mode
            && !self.is_fullscreen_hidden
            && !self.bar_window_hidden
            && !self.suspended;
        // `still` tracks real motion only; the equalizer keeps the loop awake separately so that
        // unchanged frames are not repainted.
        let mut eq_frame = None;
        let mut notch_deadline_fired = false;
        if eq_vsync_active {
            eq_frame = Some(audio_viz_frame());
            if self.notch_mode_active() {
                let _ = self.notch.step_eq(dt, motion.reduced_motion, true);
            }
        }
        if self.notch_mode_active()
            && !self.edit_mode
            && !self.is_fullscreen_hidden
            && !self.bar_window_hidden
        {
            let media_playing = self
                .telemetry
                .media
                .as_ref()
                .map(|m| m.is_playing && m.has_track())
                .unwrap_or(false);
            notch_deadline_fired = self.notch.check_deadlines();
            // Read once per opening, below the bar, before the card has grown over it.
            if let Some((width, height)) = self.notch.wants_backdrop() {
                let s = self.dpi / 96.0;
                let w_px = (width * s).round() as i32;
                let screen_w = self.monitor_rect.right - self.monitor_rect.left;
                self.notch
                    .set_backdrop(glass_gfx::backdrop_luma::sample_screen(
                        self.monitor_rect.left + (screen_w - w_px) / 2,
                        self.monitor_rect.top + (self.height_dip * s).round() as i32,
                        w_px,
                        (height * s).round() as i32,
                    ));
            }
            if self.notch.step(dt, motion.reduced_motion, media_playing) {
                still = true;
            }
            self.sync_notch_deadline_timer();
        }

        // Complete fullscreen slide-out hide cleanly once off-screen
        if self.is_fullscreen_hidden && !still && self.slide_y.value <= -self.height_dip + 1.0 {
            self.bar_window_hidden = true;
            self.backdrop_visible = false;
            unsafe {
                let _ = ShowWindow(self.bar_hwnd, SW_HIDE);
                let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
            }
            self.animating = false;
            return;
        }

        if !self.bar_window_hidden {
            let damage = FrameDamage {
                eq_driven: eq_vsync_active,
                motion: still,
                motion_ended: self.springs_moved_last_frame,
                requested: self.redraw_requested || notch_deadline_fired,
                eq_changed: eq_frame
                    .map(|vf| {
                        let next = self.current_eq_paint(&vf);
                        if self.notch_closed() {
                            (!self.eq_slots.is_empty() || self.notch.has_trigger_wave())
                                && next.compact_differs_from(&self.painted_eq)
                        } else {
                            next.differs_from(&self.painted_eq)
                        }
                    })
                    .unwrap_or(false),
            };
            if damage.only_eq() && self.notch_closed() {
                self.render_eq_only();
            } else if damage.needs_render() {
                self.render();
            }
        }
        self.springs_moved_last_frame = still;
        // A new track may have begun its swap while this frame was painted.
        self.animating = still || eq_vsync_active || self.media_swap.is_moving();
    }

    pub(super) fn compute_backdrop_rect_px(&self) -> (i32, i32, i32, i32) {
        compute_topbar_backdrop_rect_px(
            self.bar_left_px(),
            self.monitor_rect.top,
            self.screen_w_px,
            self.height_dip,
            self.slide_y.value,
            self.dpi,
        )
    }

    pub(super) fn resync_backdrop_rect(&self) {
        let (bx, by, bw, bh) = self.compute_backdrop_rect_px();
        unsafe {
            let _ = SetWindowPos(
                self.backdrop_hwnd,
                self.bar_hwnd,
                bx,
                by,
                bw,
                bh,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    pub(super) fn sync_backdrop_visibility(&mut self) {
        let solid_adapted = self.config.topbar.adaptive_color
            && self.config.topbar.adaptive_disable_glass
            && self.telemetry.adaptive_rgb.is_some()
            && self.cur_bg[3] >= 0.985;
        let should_show = self.config.topbar.enabled
            && !self.bar_window_hidden
            && !solid_adapted
            && self.effective_blur_enabled();
        if solid_adapted {
            if let Some(ref mut nb) = self.notch_blur {
                if self.notch.current_ext_h_dip() <= 0.5 {
                    nb.set_opacity(0.0);
                    nb.set_visible(false);
                }
            }
        }
        if should_show != self.backdrop_visible {
            self.backdrop_visible = should_show;
            unsafe {
                if should_show {
                    let (bx, by, bw, bh) = self.compute_backdrop_rect_px();
                    let _ = SetWindowPos(
                        self.backdrop_hwnd,
                        self.bar_hwnd,
                        bx,
                        by,
                        bw,
                        bh,
                        SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    );
                } else {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
        }
    }
}
