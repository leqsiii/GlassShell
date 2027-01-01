//! Size, region, visibility and timers of the Island window.

use super::*;

/// Whether the Standalone Island may be on screen.
pub(super) fn standalone_shell_visible(
    mode_active: bool,
    suspended: bool,
    fullscreen_hidden: bool,
    shell_suspended: bool,
) -> bool {
    mode_active && !suspended && !fullscreen_hidden && !shell_suspended
}

impl StandaloneState {
    pub(super) fn should_be_visible(&self) -> bool {
        standalone_shell_visible(
            Self::is_mode_active(&self.config),
            self.suspended,
            self.fullscreen_hidden,
            self.shell_suspended,
        )
    }

    pub(super) fn suspend_shell(&mut self) {
        if self.shell_suspended {
            return;
        }
        self.shell_suspended = true;
        self.hide();
        set_glass_island_standalone_active(false);
        register_glass_island_standalone_hwnd(0);
        self.visible = false;
        self.animating = false;
        self.moving = false;
        self.repaint = false;
        self.hovered = false;
        self.tracking_mouse = false;
        self.hover_action = None;
        self.pressed_action = None;
        self.hover_leave_at = None;
        self.revert_at = None;
        self.drag_hover = false;
        self.drag_out_origin = None;
        self.layout_flash = None;
        self.eq_timer_armed = false;
        self.clock_timer_armed = false;
        self.dwell_timer_armed = false;
        self.mixer_timer_armed = false;
        self.lyric_wake = None;
        audio_viz_set_client(VIZ_CLIENT_ISLAND, false);
        self.sync_outside_hook();
        self.sync_timers();
        self.backdrop.hide();
        unsafe {
            for id in [
                TIMER_DEADLINE_ID,
                TIMER_EQ_ID,
                TIMER_CLOCK_ID,
                TIMER_DWELL_ID,
                TIMER_MIXER_ID,
                TIMER_LYRIC_ID,
            ] {
                let _ = KillTimer(self.hwnd, id);
            }
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        report_banner_obstacle(BannerObstacleSource::GlassIsland, None);
    }

    pub(super) fn resume_shell(&mut self) {
        if !self.shell_suspended {
            return;
        }
        self.shell_suspended = false;
        self.animating = false;
        self.moving = false;
        self.sync_visibility();
        if self.visible {
            self.sync_timers();
            self.sync_outside_hook();
        }
    }

    pub(super) fn is_bottom(&self) -> bool {
        self.island_cfg.mode == GlassIslandMode::StandaloneBottom
    }

    pub(super) fn update_window_geometry(&mut self) {
        let mon = island_monitor(self.island_cfg.screen);
        self.mon_rect = mon.work_rect;
        let scale = self.island_cfg.standalone_scale.clamp(0.80, 1.35);
        self.mon_dpi = mon.dpi;
        self.eff_dpi = mon.dpi * scale;
        let px_scale = self.eff_dpi / 96.0;
        let w_px = (CANVAS_W_DIP * px_scale).round().max(1.0) as i32;
        let h_px = (CANVAS_H_DIP * px_scale).round().max(1.0) as i32;
        let offset_px =
            (self.island_cfg.standalone_offset_y.clamp(0.0, 120.0) * mon.dpi / 96.0).round() as i32;
        let dock_clear_dip = glass_island_dock_clearance();
        self.last_dock_clear = dock_clear_dip;
        let dock_clear_px = (dock_clear_dip * mon.dpi / 96.0).round() as i32;

        let x = mon.work_rect.left + (mon.work_rect.right - mon.work_rect.left - w_px) / 2;
        let y = if self.is_bottom() {
            (mon.work_rect.bottom - offset_px - dock_clear_px - h_px).max(mon.work_rect.top)
        } else {
            (mon.work_rect.top + offset_px).min(mon.work_rect.bottom - h_px)
        };
        let size_changed = w_px != self.win_w || h_px != self.win_h;
        self.win_x = x;
        self.win_y = y;
        self.win_w = w_px;
        self.win_h = h_px;

        if size_changed {
            if let Some(surf) = self.surface.as_mut().and_then(Rc::get_mut) {
                let _ = surf.resize(w_px as u32, h_px as u32, self.eff_dpi);
            }
            self.cached_pill_mask = None;
            self.cached_art_clip = None;
            self.last_applied_rgn = None;
        }
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                self.win_x,
                self.win_y,
                self.win_w,
                self.win_h,
                SWP_NOACTIVATE
                    | if self.visible {
                        SWP_SHOWWINDOW
                    } else {
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER
                    },
            );
        }
    }

    pub(super) fn now_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }

    pub(super) fn has_concurrent_activity(&self) -> bool {
        let has_media = self.island_cfg.show_media
            && self.media.as_ref().map(|m| m.has_track()).unwrap_or(false);
        let has_timer = self.island_cfg.show_timers && self.timer_snap.is_some();
        let has_transfer = self.island_cfg.show_transfers && self.transfer_snap.is_some();
        let has_privacy = self.island_cfg.show_camera_mic && (self.mic_active || self.cam_active);
        has_media || has_timer || has_transfer || has_privacy
    }

    pub(super) fn update_retraction(&mut self, in_top_center_4px: bool) {
        self.pq.set_concurrent(self.has_concurrent_activity());
        self.pq
            .set_expanded(matches!(self.view, IslandView::Expanded));
        let transient = matches!(
            self.view,
            IslandView::HoverPeek
                | IslandView::HudToast(_)
                | IslandView::BluetoothCard(_)
                | IslandView::PowerCard(_)
                | IslandView::LevelCard(_)
                | IslandView::Notification { .. }
        ) || self.layout_flash.is_some();
        self.pq.set_transient(transient);

        let should_consider_hide = !self.is_bottom()
            && self.pq.effective() == glass_powertools::IslandPriority::Idle
            && !self.hovered
            && is_foreground_window_maximized_on(self.mon_rect);
        let now_ms = self.now_ms();
        if !should_consider_hide {
            let _ = self.dwell.update(false, now_ms, true);
            if (self.retract_s.target - 1.0).abs() > 0.01 {
                self.retract_s.set_target(1.0);
                self.animating = true;
            }
        } else {
            let wake = self.dwell.update(in_top_center_4px, now_ms, false);
            let target = if wake { 1.0 } else { 0.0 };
            if (self.retract_s.target - target).abs() > 0.01 {
                self.retract_s.set_target(target);
                self.animating = true;
            }
        }
    }

    pub(super) fn resting_width_dip(&self) -> f32 {
        let mut w = 78.0_f32;
        let show_m = self.island_cfg.show_media
            && self.media.as_ref().map(|m| m.has_track()).unwrap_or(false);
        if show_m {
            w = 192.0;
            if self.config.media.visualizer_in_island {
                w += 18.0;
            }
        }
        if self.island_cfg.show_camera_mic && self.mic_active {
            w += 11.0;
        }
        if self.island_cfg.show_camera_mic && self.cam_active {
            w += 11.0;
        }
        if self.island_cfg.show_timers && self.timer_snap.is_some() {
            w += 56.0;
        }
        if self.island_cfg.show_transfers && self.transfer_snap.is_some() {
            w += 42.0;
        }
        w += 40.0 * self.layout_pill_s.value.clamp(0.0, 1.0);
        w.clamp(112.0, CANVAS_W_DIP - 8.0)
    }

    pub(super) fn target_dims(&self) -> (f32, f32, f32, f32, f32) {
        self.dims_of(&self.view)
    }

    /// A card, not the opened Island, is on its way out.
    pub(super) fn card_leaving(&self) -> bool {
        matches!(self.view, IslandView::Resting)
            && !matches!(self.shown, IslandView::Resting | IslandView::Expanded)
    }

    pub(super) fn dims_of(&self, view: &IslandView) -> (f32, f32, f32, f32, f32) {
        let has_media = self.island_cfg.show_media
            && self.media.as_ref().map(|m| m.has_track()).unwrap_or(false);
        match *view {
            IslandView::Resting => (self.resting_width_dip(), REST_H_DIP, REST_R_DIP, 0.0, 1.0),
            IslandView::HoverPeek => (356.0, 60.0, PEEK_R_DIP, 1.0, 1.0),
            IslandView::Expanded => match self.active_tab {
                IslandTab::Home => {
                    if has_media {
                        let h = if self.lyrics_card() {
                            LYRICS_CARD_H
                        } else if self.config.media.visualizer_in_island {
                            279.0
                        } else {
                            239.0
                        };
                        (404.0, h, EXPANDED_R_DIP, 1.0, 1.0)
                    } else if self.island_cfg.show_transfers && self.transfer_snap.is_some() {
                        (404.0, 192.0, EXPANDED_R_DIP, 1.0, 1.0)
                    } else {
                        (404.0, 152.0, EXPANDED_R_DIP, 1.0, 1.0)
                    }
                }
                IslandTab::Shelf => {
                    let has_tr = self.island_cfg.show_transfers && self.transfer_snap.is_some();
                    let rows = self.shelf_items.len().clamp(0, 3) as f32;
                    let list_h = if rows > 0.0 { rows * 44.0 + 4.0 } else { 0.0 };
                    let h = 58.0 + list_h + 40.0 + if has_tr { 52.0 } else { 10.0 };
                    (404.0, h.clamp(160.0, 304.0), EXPANDED_R_DIP, 1.0, 1.0)
                }
                IslandTab::Devices => {
                    let has_tr = self.island_cfg.show_transfers && self.transfer_snap.is_some();
                    (
                        404.0,
                        if has_tr { 254.0 } else { 202.0 },
                        EXPANDED_R_DIP,
                        1.0,
                        1.0,
                    )
                }
                IslandTab::Notifications => {
                    let h = island_notifications::expanded_height();
                    (404.0, h, EXPANDED_R_DIP, 1.0, 1.0)
                }
                IslandTab::Mixer => {
                    let h = island_mixer::expanded_height();
                    (404.0, h, EXPANDED_R_DIP, 1.0, 1.0)
                }
            },
            IslandView::HudToast(ref toast) => {
                let (w, h) = toast_size(toast);
                (w, h, 20.0, 1.0, 1.0)
            }
            IslandView::BluetoothCard(_) => (320.0, 56.0, PEEK_R_DIP, 1.0, 1.0),
            IslandView::PowerCard(_) => (284.0, 52.0, PEEK_R_DIP, 1.0, 1.0),
            IslandView::LevelCard(_) => (256.0, 44.0, PEEK_R_DIP, 1.0, 1.0),
            IslandView::Notification { .. } => (376.0, 78.0, PEEK_R_DIP, 1.0, 1.0),
        }
    }

    /// Computes the `(x0, y0, x1, y1, ellipse)` OS `HRGN` for the Standalone Island.
    /// When retracted (`retract_val <= 0.04` or `ret_op <= 0.02`), top-edge mode shrinks strictly
    /// to a thin wake strip (`<= TOP_EDGE_ZONE_DIP`), and bottom-edge mode collapses to empty `0×0`
    /// so browser tabs/apps underneath are never blocked or covered by a ghost capsule.
    pub(super) fn compute_window_region_rect(
        pill: D2D_RECT_F,
        rad: f32,
        scale: f32,
        is_bottom: bool,
        retract_val: f32,
        ret_op: f32,
    ) -> (i32, i32, i32, i32, i32) {
        if retract_val <= 0.04 || ret_op <= 0.02 {
            if is_bottom {
                return (0, 0, 0, 0, 0);
            }
            let x0 = (pill.left * scale).floor() as i32;
            let x1 = (pill.right * scale).ceil() as i32;
            let y1 = (TOP_EDGE_ZONE_DIP * scale).ceil().max(4.0) as i32;
            return (x0, 0, x1, y1, 2);
        }
        let x0_raw = (pill.left * scale).floor() as i32;
        let y0_raw = (pill.top * scale).floor() as i32;
        let x1_raw = (pill.right * scale).ceil() as i32;
        let y1_raw = (pill.bottom * scale).ceil() as i32;
        let r_px = (rad * scale).round().max(1.0) as i32;
        let (x0, y0, x1, y1, el) =
            glass_gfx::compute_aa_window_rgn_rect(x0_raw, y0_raw, x1_raw, y1_raw, r_px, 3);
        (x0, y0, x1, y1, el)
    }

    pub(super) fn sync_window_region(&mut self, pill: D2D_RECT_F, rad: f32, ret_op: f32) {
        let s = self.eff_dpi / 96.0;
        let (x0, y0, x1, y1, el) = Self::compute_window_region_rect(
            pill,
            rad,
            s,
            self.is_bottom(),
            self.retract_s.value,
            ret_op,
        );
        let key = (x0, y0, x1, y1, el);
        if self.last_applied_rgn == Some(key) {
            return;
        }
        // SAFETY: `SetWindowRgn` assumes ownership of `rgn` when it returns non-zero;
        // on zero return we immediately free `rgn` via `DeleteObject`.
        unsafe {
            let rw = (x1 - x0).max(0);
            let rh = (y1 - y0).max(0);
            let rgn = CreateRoundRectRgn(x0, y0, x1, y1, el.max(0).min(rw), el.max(0).min(rh));
            if rgn.is_invalid() {
                return;
            }
            if SetWindowRgn(self.hwnd, rgn, false) == 0 {
                let _ = DeleteObject(rgn);
            } else {
                self.last_applied_rgn = Some(key);
            }
        }
    }

    pub(super) fn retarget(&mut self) {
        self.update_retraction(false);
        if matches!(self.view, IslandView::Resting) {
            self.inbox.rewind();
            self.mixer.rewind();
            self.browse = LyricsBrowse::default();
        } else {
            self.shown = self.view.clone();
        }
        // Nobody asked a card to go, so it leaves softly.
        let soft = self.card_leaving();
        let expanded = matches!(self.view, IslandView::Expanded);
        if !expanded {
            self.notice.clear();
        }
        let (tw, mut th, tr, ta, ts) = self.target_dims();
        if expanded {
            th = self.notice.grown(th);
        }
        self.read_backdrop(tw, th);
        let cfg = if soft {
            glass_gfx::global_motion().layout_spring
        } else if matches!(self.view, IslandView::Resting) {
            glass_gfx::morph_spring(false)
        } else {
            glass_gfx::morph_spring(true)
        };
        self.width_s.config = cfg;
        self.height_s.config = cfg;
        self.radius_s.config = cfg;
        self.retract_s.config = glass_gfx::morph_spring(true);
        self.scale_s.config = glass_gfx::snappy_spring(true);
        self.content_alpha.config = glass_gfx::paced_spring(if soft {
            SpringConfig::MACOS_FADE
        } else if matches!(self.view, IslandView::Resting) {
            SpringConfig::ISLAND_CONTENT_EXIT
        } else {
            SpringConfig::ISLAND_CONTENT_ENTER
        });
        if !self.tokens.motion.enabled {
            self.width_s.snap(tw);
            self.height_s.snap(th);
            self.radius_s.snap(tr);
            self.scale_s.snap(1.0);
            self.tab_indicator_s.snap(self.tab_indicator_s.target);
            self.tab_fade_s.snap(self.tab_fade_s.target);
            self.layout_pill_s.snap(self.layout_pill_s.target);
            self.transfer_progress_s
                .snap(self.transfer_progress_s.target);
            self.level_s.snap(self.level_s.target);
            self.notice.snap();
            self.retract_s.snap(self.retract_s.target);
            // Under Reduced Motion, keep a short clean ~105 ms opacity fade with zero slides/scales.
            self.content_alpha.set_target(ta);
            if (self.content_alpha.target - self.content_alpha.value).abs() > 0.005 {
                self.last_frame = Instant::now();
                self.animating = true;
            } else {
                self.content_alpha.snap(ta);
                self.animating = false;
            }
        } else {
            self.width_s.set_target(tw);
            self.height_s.set_target(th);
            self.radius_s.set_target(tr);
            self.content_alpha.set_target(ta);
            self.scale_s.set_target(ts);
            self.last_frame = Instant::now();
            self.animating = true;
        }
        self.sync_outside_hook();
        self.sync_timers();
    }

    pub(super) fn live_pill_rect_dip(&self) -> D2D_RECT_F {
        let w = self.width_s.value.clamp(72.0, CANVAS_W_DIP - 4.0);
        let h = self.height_s.value.clamp(28.0, CANVAS_H_DIP - 4.0);
        let left = (CANVAS_W_DIP - w) * 0.5;
        let top = if self.is_bottom() {
            CANVAS_H_DIP - h - 2.0
        } else {
            2.0
        };
        D2D_RECT_F {
            left,
            top,
            right: left + w,
            bottom: top + h,
        }
    }

    pub(super) fn report_obstacle(&self) {
        if !self.visible {
            report_banner_obstacle(BannerObstacleSource::GlassIsland, None);
            return;
        }
        let r = self.live_pill_rect_dip();
        let s = self.eff_dpi / 96.0;
        let screen_r = RECT {
            left: self.win_x + (r.left * s).floor() as i32,
            top: self.win_y + (r.top * s).floor() as i32,
            right: self.win_x + (r.right * s).ceil() as i32,
            bottom: self.win_y + (r.bottom * s).ceil() as i32,
        };
        report_banner_obstacle(BannerObstacleSource::GlassIsland, Some(screen_r));
    }

    pub(super) fn sync_outside_hook(&mut self) {
        let want = self.visible && matches!(self.view, IslandView::Expanded);
        if want && self.outside_hook.0.is_null() {
            STANDALONE_HOOK_HWND.store(self.hwnd.0 as isize, Ordering::Release);
            unsafe {
                if let Ok(hmod) = GetModuleHandleW(None) {
                    if let Ok(h) =
                        SetWindowsHookExW(WH_MOUSE_LL, Some(island_outside_mouse_proc), hmod, 0)
                    {
                        self.outside_hook = h;
                    }
                }
            }
        } else if !want && !self.outside_hook.0.is_null() {
            STANDALONE_HOOK_HWND.store(0, Ordering::Release);
            unsafe {
                let _ = UnhookWindowsHookEx(self.outside_hook);
            }
            self.outside_hook = HHOOK::default();
        }
    }

    pub(super) fn sync_timers(&mut self) {
        if self.shell_suspended {
            self.eq_timer_armed = false;
            self.clock_timer_armed = false;
            self.dwell_timer_armed = false;
            self.mixer_timer_armed = false;
            audio_viz_set_client(VIZ_CLIENT_ISLAND, false);
            unsafe {
                for id in [
                    TIMER_DEADLINE_ID,
                    TIMER_EQ_ID,
                    TIMER_CLOCK_ID,
                    TIMER_DWELL_ID,
                    TIMER_MIXER_ID,
                    TIMER_LYRIC_ID,
                ] {
                    let _ = KillTimer(self.hwnd, id);
                }
            }
            return;
        }
        let want_eq = self.wants_eq_anim();
        audio_viz_set_client(VIZ_CLIENT_ISLAND, want_eq);
        // EQ & beat rim are now stepped smoothly at native 60–360 Hz VSync via `is_animating()` /
        // `step_frame()`, so keep `TIMER_EQ_ID` disarmed for zero redundant timer churn.
        if self.eq_timer_armed {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_EQ_ID);
            }
            self.eq_timer_armed = false;
        }

        if self.visible && !self.clock_timer_armed {
            let now = LocalDateTime::now();
            let ms = ((60u32.saturating_sub(now.second as u32)) * 1000 + 80).clamp(500, 61_000);
            unsafe {
                let _ = SetTimer(self.hwnd, TIMER_CLOCK_ID, ms, None);
            }
            self.clock_timer_armed = true;
        } else if !self.visible && self.clock_timer_armed {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_CLOCK_ID);
            }
            self.clock_timer_armed = false;
        }

        let want_mixer = self.visible && self.mixer_open();
        if want_mixer != self.mixer_timer_armed {
            unsafe {
                if want_mixer {
                    let _ = SetTimer(self.hwnd, TIMER_MIXER_ID, island_mixer::REFRESH_MS, None);
                } else {
                    let _ = KillTimer(self.hwnd, TIMER_MIXER_ID);
                }
            }
            self.mixer_timer_armed = want_mixer;
        }

        let layout_at = self.layout_flash.as_ref().map(|(_, t)| *t);
        let waiting_note =
            (matches!(self.view, IslandView::Resting) && !self.notes.is_empty()).then(Instant::now);
        // The open player's clock advances even when the visualizer is off or quiet.
        let seek_tick = (matches!(self.view, IslandView::Expanded)
            && self
                .media
                .as_ref()
                .is_some_and(|m| m.is_playing && m.has_track()))
        .then(|| Instant::now() + Duration::from_secs(1));
        let next_dl = [
            self.revert_at,
            matches!(self.view, IslandView::Expanded)
                .then(|| self.notice.deadline(&self.notes))
                .flatten(),
            self.hover_leave_at,
            layout_at,
            waiting_note,
            seek_tick,
        ]
        .into_iter()
        .flatten()
        .min();
        if let Some(deadline) = next_dl.filter(|_| self.visible) {
            let rem = deadline
                .saturating_duration_since(Instant::now())
                .as_millis() as u32;
            unsafe {
                let _ = SetTimer(self.hwnd, TIMER_DEADLINE_ID, rem.clamp(20, 35_000), None);
            }
        } else {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_DEADLINE_ID);
            }
        }
        if let Some(rem_ms) = self
            .dwell
            .remaining_ms(self.now_ms())
            .filter(|_| self.visible)
        {
            unsafe {
                let _ = SetTimer(
                    self.hwnd,
                    TIMER_DWELL_ID,
                    rem_ms.clamp(16, TOP_EDGE_DWELL_MS) as u32,
                    None,
                );
            }
            self.dwell_timer_armed = true;
        } else if self.dwell_timer_armed {
            unsafe {
                let _ = KillTimer(self.hwnd, TIMER_DWELL_ID);
            }
            self.dwell_timer_armed = false;
        }
    }

    pub(super) fn show(&mut self) {
        if self.visible {
            return;
        }
        let held = self.tokens.backdrop;
        self.tokens = DesignTokens::over_backdrop(&Self::live_theme(&self.config), held);
        self.battery = get_battery_info();
        // Position off-screen/hidden first so Frame 0 D2D Present completes before SWP_SHOWWINDOW.
        self.update_window_geometry();
        self.visible = true;
        if self.surface.is_none() {
            if let Ok(surf) = GfxSurface::new(
                self.hwnd,
                self.win_w.max(1) as u32,
                self.win_h.max(1) as u32,
                self.eff_dpi,
            ) {
                self.surface = Some(Rc::new(surf));
            }
        }
        self.backdrop.reconfigure(
            self.hwnd,
            self.tokens.dark,
            self.tokens.effects.blur_enabled && !self.tokens.effects.high_contrast,
            SurfaceRole::FloatingPopover.blur_dip(),
        );
        self.media = latest_glass_island_media();
        self.timer_snap = get_glass_island_timer_snapshot();
        self.sync_external_snapshots();
        self.retarget();
        // Render & Present Frame 0 BEFORE revealing the HWND or backdrop visual (zero blank pill flash).
        self.render();
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                self.win_x,
                self.win_y,
                self.win_w,
                self.win_h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        self.sync_timers();
        self.report_obstacle();
    }

    pub(super) fn hide(&mut self) {
        if !self.visible {
            report_banner_obstacle(BannerObstacleSource::GlassIsland, None);
            return;
        }
        self.visible = false;
        self.animating = false;
        self.hovered = false;
        self.tracking_mouse = false;
        self.hover_action = None;
        self.pressed_action = None;
        self.view = IslandView::Resting;
        self.revert_at = None;
        self.hover_leave_at = None;
        self.sync_outside_hook();
        self.sync_timers();
        self.backdrop.hide();
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        self.cached_art_clip = None;
        self.cached_pill_mask = None;
        self.last_applied_rgn = None;
        self.drag_hover = false;
        self.drag_out_origin = None;
        self.shelf_icons.clear();
        self.shelf_icons_pending.clear();
        self.art_bitmap = None;
        self.swap.drop_cover();
        self.surface = None;
        report_banner_obstacle(BannerObstacleSource::GlassIsland, None);
        glass_gfx::trim_gpu_memory();
    }

    pub(super) fn sync_visibility(&mut self) {
        if self.should_be_visible() {
            set_glass_island_standalone_active(true);
            register_glass_island_standalone_hwnd(self.hwnd.0 as isize);
            self.show();
        } else {
            set_glass_island_standalone_active(false);
            self.hide();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::standalone_shell_visible;

    #[test]
    fn standalone_island_hides_for_shell_suspend_and_resumes_when_mode_is_active() {
        assert!(standalone_shell_visible(true, false, false, false));
        assert!(!standalone_shell_visible(true, false, false, true));
        assert!(!standalone_shell_visible(false, false, false, false));
        assert!(!standalone_shell_visible(true, true, false, false));
        assert!(!standalone_shell_visible(true, false, true, false));
    }
}
