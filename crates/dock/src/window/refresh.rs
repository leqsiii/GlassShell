//! Window list, watchdog and settings.

use super::*;

impl DockHostState {
    pub(super) fn refresh_windows(&mut self) {
        self.refresh_windows_inner(false);
    }

    pub(super) fn refresh_windows_inner(&mut self, force_redraw: bool) {
        if self.shell_suspended {
            return;
        }
        if self.last_cache_prune.elapsed() >= Duration::from_secs(60) {
            self.prune_caches_now();
        }
        self.raise_covered_sensors();
        let fg_now = unsafe { GetForegroundWindow() };
        let fg_raw = fg_now.0 as isize;
        if fg_raw != self.last_fg_hwnd {
            self.last_fg_hwnd = fg_raw;
            if fg_raw != 0 {
                let mut fg_pid = 0u32;
                unsafe {
                    GetWindowThreadProcessId(fg_now, Some(&mut fg_pid));
                }
                if fg_pid != std::process::id() {
                    self.cancel_pending_preview();
                    if let Some(ref p) = self.preview {
                        p.hide();
                    }
                    self.model.preview_visible = false;
                }
            }
        }
        let fullscreen =
            self.model.config.dock.auto_hide_fullscreen && is_monitor_fullscreen(self.monitor_rect);
        let fs_changed = fullscreen != self.model.is_fullscreen_hidden;
        if fs_changed {
            self.model.is_fullscreen_hidden = fullscreen;
            if fullscreen {
                self.tracking_mouse = false;
                self.edge_revealed = false;
                self.model.set_mouse_position(None);
                self.cancel_pending_preview();
                if let Some(ref p) = self.preview {
                    p.hide();
                }
                self.model.preview_visible = false;
                self.prune_caches_now();
                glass_gfx::trim_gpu_memory();
            }
        }

        let mut live = enumerate_dock_windows();
        let prev_on_desktop = self.on_desktop;
        let prev_max = self.has_maximized_or_overlapping;
        (self.on_desktop, self.has_maximized_or_overlapping) =
            check_desktop_and_dock_overlap_on_monitor(
                self.dock_resting_top_px(),
                self.monitor_rect,
            );
        // Settings gets an icon, but does not hide the Dock.
        live.extend(open_settings_window());

        let active_min_hwnds: Vec<isize> = live
            .iter()
            .filter(|w| w.is_minimized)
            .map(|w| w.hwnd)
            .collect();
        self.renderer.prune_minimized_thumbs(&active_min_hwnds);

        let items_changed = self.model.sync_windows(&live);
        let mut hover_reset = false;
        if !self.menu_open
            && !self.drag_active
            && (self.tracking_mouse || self.edge_revealed)
            && !self.is_cursor_in_dock_or_bottom_edge()
        {
            self.tracking_mouse = false;
            self.edge_revealed = false;
            self.model.set_mouse_position(None);
            hover_reset = true;
        }
        let prev_slide_target = self.model.visible_slide.target;
        let prev_hidden = self.dock_slid_hidden;
        self.evaluate_auto_hide();
        let hide_changed = prev_hidden != self.dock_slid_hidden
            || (prev_slide_target - self.model.visible_slide.target).abs() > 0.1
            || prev_on_desktop != self.on_desktop
            || prev_max != self.has_maximized_or_overlapping;

        // Only resize/repaint when visible items or hide state ACTUALLY changed -> zero idle twitching!
        if (force_redraw || items_changed || fs_changed || hide_changed || hover_reset)
            && !self.model.is_fullscreen_hidden
            && self.model.config.dock.enabled
            && !self.dock_slid_hidden
            && self.sync_overlay_bounds(self.is_expanded)
        {
            self.mark_animating();
        }
        let desktop_transition = prev_on_desktop != self.on_desktop
            || prev_max != self.has_maximized_or_overlapping
            || fs_changed
            || hide_changed;
        if desktop_transition {
            self.schedule_backdrop_zorder_settle(380);
        }
    }

    /// Lightweight check for window move/resize/fullscreen changes without forcing a dock redraw.
    pub(super) fn check_window_bounds_lightweight(&mut self) {
        if self.shell_suspended || !self.model.config.dock.enabled {
            return;
        }
        if self.last_cache_prune.elapsed() >= Duration::from_secs(60) {
            self.prune_caches_now();
        }
        let fg_now = unsafe { GetForegroundWindow() };
        let fg_raw = fg_now.0 as isize;
        if fg_raw != self.last_fg_hwnd {
            self.last_fg_hwnd = fg_raw;
            if fg_raw != 0 {
                let mut fg_pid = 0u32;
                unsafe {
                    GetWindowThreadProcessId(fg_now, Some(&mut fg_pid));
                }
                if fg_pid != std::process::id() {
                    self.cancel_pending_preview();
                    if let Some(ref p) = self.preview {
                        p.hide();
                    }
                    self.model.preview_visible = false;
                }
            }
        }
        let fullscreen =
            self.model.config.dock.auto_hide_fullscreen && is_monitor_fullscreen(self.monitor_rect);
        if fullscreen != self.model.is_fullscreen_hidden {
            self.refresh_windows_inner(false);
            return;
        }
        if self.model.is_fullscreen_hidden || self.menu_open || self.drag_active {
            return;
        }
        let prev_on_desk = self.on_desktop;
        let prev_max_cov = self.has_maximized_or_overlapping;
        let (on_desk, max_cov) = check_desktop_and_dock_overlap_on_monitor(
            self.dock_resting_top_px(),
            self.monitor_rect,
        );
        let desktop_transition = on_desk != prev_on_desk || max_cov != prev_max_cov;
        if desktop_transition {
            self.on_desktop = on_desk;
            self.has_maximized_or_overlapping = max_cov;
            self.evaluate_auto_hide();
            self.schedule_backdrop_zorder_settle(380);
        }
    }

    pub(super) fn sync_watchdog_timer(&mut self) {
        let desired = compute_dock_watchdog_interval_ms(
            self.model.config.dock.enabled && !self.shell_suspended,
            self.model.is_fullscreen_hidden,
            self.tracking_mouse,
            self.edge_revealed,
        );
        match (desired, self.watchdog_armed) {
            (Some(ms), false) => {
                unsafe {
                    let _ = SetTimer(self.dock_hwnd, TIMER_WATCHDOG_ID, ms, None);
                }
                self.watchdog_armed = true;
            }
            (None, true) => {
                unsafe {
                    let _ = KillTimer(self.dock_hwnd, TIMER_WATCHDOG_ID);
                }
                self.watchdog_armed = false;
            }
            _ => {}
        }
    }

    /// Adaptive hover/edge watchdog (only armed while hovering or edge-revealed; disarmed at idle).
    pub(super) fn watchdog_tick(&mut self) {
        if self.shell_suspended {
            self.sync_watchdog_timer();
            return;
        }
        if self.taskbar_guard.is_hidden() {
            enforce_taskbar_hidden();
        }
        if !self.model.config.dock.enabled {
            self.sync_watchdog_timer();
            return;
        }
        self.recompute_display_metrics(false);
        if self.refresh_battery_saver_state() {
            self.mark_animating();
        }

        if self.last_cache_prune.elapsed() >= Duration::from_secs(60) {
            self.prune_caches_now();
        }
        let fg_now = unsafe { GetForegroundWindow() };
        let fg_raw = fg_now.0 as isize;
        if fg_raw != self.last_fg_hwnd {
            self.last_fg_hwnd = fg_raw;
            if fg_raw != 0 {
                let mut fg_pid = 0u32;
                unsafe {
                    GetWindowThreadProcessId(fg_now, Some(&mut fg_pid));
                }
                if fg_pid != std::process::id() {
                    self.cancel_pending_preview();
                    if let Some(ref p) = self.preview {
                        p.hide();
                    }
                    self.model.preview_visible = false;
                }
            }
        }
        let fullscreen =
            self.model.config.dock.auto_hide_fullscreen && is_monitor_fullscreen(self.monitor_rect);
        if fullscreen != self.model.is_fullscreen_hidden {
            self.refresh_windows_inner(false);
            self.sync_watchdog_timer();
            return;
        }
        if self.model.is_fullscreen_hidden {
            self.sync_watchdog_timer();
            return;
        }

        // Catch dropped WM_MOUSELEAVE or stuck edge_revealed
        if !self.menu_open
            && !self.drag_active
            && (self.tracking_mouse || self.edge_revealed)
            && !self.is_cursor_in_dock_or_bottom_edge()
        {
            self.tracking_mouse = false;
            self.edge_revealed = false;
            self.model.set_mouse_position(None);
            self.cancel_pending_preview();
            if let Some(ref p) = self.preview {
                p.schedule_hide_if_left();
            }
            self.evaluate_auto_hide();
            self.sync_watchdog_timer();
            self.mark_animating();
            return;
        }

        // Always heal any external Win32/DWM Z-order drift so backdrop never covers dock icons
        self.ensure_backdrop_below_dock();

        // Catch maximize/unmaximize/window-drag over dock
        if !self.dock_slid_hidden && !self.menu_open && !self.drag_active {
            let (on_desk, max_cov) = check_desktop_and_dock_overlap_on_monitor(
                self.dock_resting_top_px(),
                self.monitor_rect,
            );
            if on_desk != self.on_desktop || max_cov != self.has_maximized_or_overlapping {
                self.on_desktop = on_desk;
                self.has_maximized_or_overlapping = max_cov;
                self.evaluate_auto_hide();
            }
        }
        self.sync_watchdog_timer();
    }

    pub(super) fn apply_config(&mut self, cfg: AppConfig) {
        if self.shell_suspended {
            let old_budget = self.model.config.performance.memory_budget();
            self.model.config = cfg;
            let budget = self.model.config.performance.memory_budget();
            if old_budget != budget {
                self.renderer.update_memory_budget(budget);
            }
            self.battery_saver_active = is_energy_saver_effective();
            let lang = glass_win_shell::detect_os_lang(&self.model.config.general.language);
            if let Some(ref p) = self.preview {
                p.update_settings_themed_ex(
                    &self.model.config.dock,
                    &self.model.config.theme,
                    self.effective_blur_enabled(),
                );
                p.set_language(lang);
            }
            // Never hide the taskbar or reserve work area while the shell is suspended.
            self.taskbar_guard.set_hidden(false);
            self.bottom_appbar = None;
            return;
        }
        let old_hide = self.model.config.dock.hide_windows_taskbar;
        let old_blur = self.effective_blur_enabled();
        let old_dark = self.model.config.theme.dark_mode;
        let old_enabled = self.model.config.dock.enabled;
        let old_mon_mode = self.model.config.dock.monitor_mode;
        let old_mon_idx = self.model.config.dock.monitor_index;
        let old_budget = self.model.config.performance.memory_budget();
        let system_buttons_changed = self.model.config.dock.show_start_button
            != cfg.dock.show_start_button
            || self.model.config.dock.show_launchpad_button != cfg.dock.show_launchpad_button
            || self.model.config.dock.show_search_button != cfg.dock.show_search_button;
        let dark = cfg.theme.dark_mode;
        let enabled = cfg.dock.enabled;
        let reenable_tx =
            plan_dock_enabled_transition(old_enabled, enabled, self.model.is_fullscreen_hidden);
        let monitor_changed =
            old_mon_mode != cfg.dock.monitor_mode || old_mon_idx != cfg.dock.monitor_index;
        if system_buttons_changed {
            self.press_origin_item_idx = None;
            self.reorder_candidate_pinned_idx = None;
            self.reorder_dragging = false;
            self.reorder_moved = false;
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_hit_rgn_px = None;
        }
        if !cfg.dock.enabled {
            // Never strand Windows taskbar hidden when the user disables GlassShell Dock.
            self.taskbar_guard.set_hidden(false);
        } else if old_hide != cfg.dock.hide_windows_taskbar
            || reenable_tx.map(|t| t.sync_taskbar_hidden).unwrap_or(false)
        {
            self.taskbar_guard.set_hidden(cfg.dock.hide_windows_taskbar);
        }
        let slide_closing = self.model.visible_slide.target > self.model.visible_slide.value;
        self.model.visible_slide.config = glass_core::SpringConfig::scaled_dock_hide(
            cfg.dock.slide_speed * cfg.animations.effective_intensity(),
            slide_closing,
        );
        let old_lang = glass_win_shell::detect_os_lang(&self.model.config.general.language);
        self.model.config = cfg;
        let lang = glass_win_shell::detect_os_lang(&self.model.config.general.language);
        if lang != old_lang {
            add_tray_icon(self.dock_hwnd, lang);
        }
        let budget = self.model.config.performance.memory_budget();
        if old_budget != budget {
            self.renderer.update_memory_budget(budget);
        }
        self.refresh_battery_saver_state();
        let blur = self.effective_blur_enabled();
        let backdrop_dirty = old_blur != blur || old_dark != dark || old_enabled != enabled;
        if self.composition_blur.is_none() && backdrop_dirty {
            apply_backdrop_ex(
                self.backdrop_hwnd,
                if blur {
                    BackdropStyle::BlurBehind
                } else {
                    BackdropStyle::None
                },
                dark,
                true,
            );
        } else if !blur {
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            }
            if self.backdrop_shown {
                unsafe {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
            self.backdrop_shown = false;
        }
        if let Some(ref p) = self.preview {
            p.update_settings_themed_ex(&self.model.config.dock, &self.model.config.theme, blur);
            p.set_language(lang);
        }
        if backdrop_dirty {
            unsafe {
                if !enabled {
                    if let Some(ref mut cb) = self.composition_blur {
                        cb.set_visible(false);
                    }
                    self.backdrop_shown = false;
                    self.dock_window_visible = false;
                    self.tracking_mouse = false;
                    self.edge_revealed = false;
                    if self.watchdog_armed {
                        let _ = KillTimer(self.dock_hwnd, TIMER_WATCHDOG_ID);
                        self.watchdog_armed = false;
                    }
                    let _ = ShowWindow(self.dock_hwnd, SW_HIDE);
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                    glass_gfx::trim_gpu_memory();
                } else if let Some(tx) = reenable_tx {
                    if tx.clear_slid_hidden {
                        self.dock_slid_hidden = false;
                    }
                    if tx.force_edge_reveal {
                        self.edge_revealed = true;
                    }
                    self.backdrop_shown = false;
                    self.last_pill_rect_px = (0, 0, 0, 0);
                    self.last_pill_radius_px = 0;
                    if tx.show_immediately {
                        self.dock_window_visible = true;
                        if !glass_gfx::global_motion().reduced_motion {
                            let hide_dist = self.hide_slide_distance_dip();
                            self.model.visible_slide.snap(hide_dist);
                        } else {
                            self.model.visible_slide.snap(0.0);
                        }
                        self.model.visible_slide.set_target(0.0);
                        let _ = SetWindowPos(
                            self.dock_hwnd,
                            HWND_TOPMOST,
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    }
                } else if !self.model.is_fullscreen_hidden && !self.dock_slid_hidden {
                    self.dock_window_visible = true;
                    let _ = ShowWindow(self.dock_hwnd, SW_SHOWNOACTIVATE);
                    if blur && self.composition_blur.is_none() {
                        let _ = ShowWindow(self.backdrop_hwnd, SW_SHOWNOACTIVATE);
                    } else if !blur {
                        let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                    }
                }
            }
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
        }
        if !enabled || !blur {
            self.cancel_backdrop_recreate();
        }
        if monitor_changed {
            self.recompute_display_metrics(true);
            self.schedule_backdrop_recreate(180);
        } else {
            self.sync_bottom_appbar();
            self.refresh_windows_inner(true);
        }
        // Turning the Dock off or changing its screen mode also adds or removes the strips.
        self.sync_follow_sensors();
        if let Some(tx) = reenable_tx {
            if tx.show_immediately {
                self.sync_overlay_bounds(false);
                self.mark_animating();
                self.render_step();
            }
        }
    }
}
