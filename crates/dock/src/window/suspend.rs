//! Hard shell suspension for the Dock (Xbox Full Screen Experience).

use super::*;

impl DockHostState {
    /// Leaves no timer, hook, tray icon, appbar reservation or visible window behind.
    /// Called with the host taken out of `HOST`, so the Win32 calls that pump messages
    /// (`Shell_NotifyIconW`, `SHAppBarMessage`, Explorer broadcasts) never run under a borrow.
    pub(super) fn suspend_shell(&mut self) {
        if self.shell_suspended {
            return;
        }
        self.shell_suspended = true;

        self.cancel_pending_preview();
        self.cancel_backdrop_recreate();
        self.cancel_display_settle();
        if let Some(ref p) = self.preview {
            p.hide_now();
        }
        self.model.preview_visible = false;
        self.pending_preview_windows.clear();
        self.pending_preview_icon_rect = None;

        unsafe {
            for id in [
                TIMER_AUTOHIDE_ID,
                TIMER_PREVIEW_SHOW_ID,
                TIMER_WATCHDOG_ID,
                TIMER_BACKDROP_SETTLE_ID,
                TIMER_DRAG_ACTIVATE_ID,
                TIMER_DISPLAY_SETTLE_ID,
                TIMER_REVEAL_ID,
            ] {
                let _ = KillTimer(self.dock_hwnd, id);
            }
            let _ = KillTimer(self.edge_trigger_hwnd, TIMER_REVEAL_ID);
            for &sensor in &self.follow_sensors {
                let _ = KillTimer(sensor, TIMER_REVEAL_ID);
            }
            let _ = ReleaseCapture();
        }
        self.reveal_timer_armed = false;
        self.watchdog_armed = false;
        self.display_settle_pending = false;
        self.display_settle_retries = 0;
        self.backdrop_recreate_pending = false;
        self.backdrop_recreate_force = false;

        self.tracking_mouse = false;
        self.edge_revealed = false;
        self.drag_active = false;
        self.drag_state = DockDragState::default();
        self.drag_hover_item_idx = None;
        self.drag_hover_activated_idx = None;
        self.press_origin_item_idx = None;
        self.press_captured = false;
        self.reorder_candidate_pinned_idx = None;
        self.reorder_dragging = false;
        self.reorder_moved = false;
        self.menu_open = false;
        self.model.menu_locked = false;
        self.model.pressed_index = None;
        self.model.dragging_pinned_idx = None;
        self.model.drag_cursor_x = None;
        self.model.set_mouse_position(None);
        self.is_expanded = false;
        self.animating = false;
        self.only_beat = false;
        self.rim_lit = false;
        self.needs_render = false;
        self.dock_slid_hidden = false;
        self.dock_window_visible = false;
        self.raised_above_start_menu = false;
        self.backdrop_shown = false;
        self.last_pill_rect_px = (0, 0, 0, 0);
        self.last_pill_rect_dip = (0.0, 0.0, 0.0, 0.0);
        self.last_pill_radius_px = 0;
        self.last_fg_hwnd = 0;
        self.last_hit_rgn_px = None;

        self.sync_dock_viz_lease();
        audio_viz_set_client(VIZ_CLIENT_DOCK, false);

        self.drop_follow_sensors();
        self.bottom_appbar = None;
        if let Some(ref mut cb) = self.composition_blur {
            cb.set_visible(false);
        }
        if !self.dock_hwnd.0.is_null() {
            apply_window_hit_region(self.dock_hwnd, None);
        }
        if self.composition_blur.is_some() && !self.backdrop_hwnd.0.is_null() {
            apply_window_hit_region(self.backdrop_hwnd, None);
        }
        unsafe {
            let _ = ShowWindow(self.dock_hwnd, SW_HIDE);
            let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
            let _ = ShowWindow(self.edge_trigger_hwnd, SW_HIDE);
        }

        remove_tray_icon(self.dock_hwnd);
        set_window_list_listener(0, 0);
        self.apps_notify_alive
            .store(false, std::sync::atomic::Ordering::Release);
        self.taskbar_guard.set_hidden(false);
    }

    /// Rebuilds every listener, sensor, window and appbar reservation exactly once.
    pub(super) fn resume_shell(&mut self) {
        if !self.shell_suspended {
            return;
        }
        self.shell_suspended = false;

        self.tracking_mouse = false;
        self.edge_revealed = false;
        self.drag_active = false;
        self.drag_state = DockDragState::default();
        self.drag_hover_item_idx = None;
        self.drag_hover_activated_idx = None;
        self.press_origin_item_idx = None;
        self.press_captured = false;
        self.reorder_candidate_pinned_idx = None;
        self.reorder_dragging = false;
        self.reorder_moved = false;
        self.menu_open = false;
        self.model.menu_locked = false;
        self.model.pressed_index = None;
        self.model.dragging_pinned_idx = None;
        self.model.drag_cursor_x = None;
        self.model.set_mouse_position(None);
        self.is_expanded = false;
        self.animating = false;
        self.only_beat = false;
        self.needs_render = true;
        self.rim_lit = false;
        self.dock_slid_hidden = false;
        self.dock_window_visible = false;
        self.backdrop_shown = false;
        self.raised_above_start_menu = false;
        self.last_pill_rect_px = (0, 0, 0, 0);
        self.last_pill_rect_dip = (0.0, 0.0, 0.0, 0.0);
        self.last_pill_radius_px = 0;
        self.last_hit_rgn_px = None;
        self.last_fg_hwnd = 0;
        self.display_settle_retries = 0;
        self.backdrop_recreate_pending = false;
        self.backdrop_recreate_force = false;
        self.display_settle_pending = false;
        self.watchdog_armed = false;
        self.reveal_timer_armed = false;

        if dock_resume_hides_taskbar(&self.model.config.dock) {
            self.taskbar_guard.set_hidden(true);
        } else {
            self.taskbar_guard.set_hidden(false);
        }

        let lang = glass_win_shell::detect_os_lang(&self.model.config.general.language);
        add_tray_icon(self.dock_hwnd, lang);
        set_window_list_listener(self.dock_hwnd.0 as isize, WM_APP_WINDOWS_CHANGED);
        self.apps_notify_alive = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        glass_win_shell::request_apps_scan_notify(
            self.dock_hwnd.0 as isize,
            WM_APP_WINDOWS_CHANGED,
            std::sync::Arc::clone(&self.apps_notify_alive),
        );

        self.recompute_display_metrics(true);
        if self.model.config.dock.enabled {
            let _ = self.sync_overlay_bounds(false);
            self.sync_bottom_appbar();
            self.refresh_windows_inner(true);
            if !self.model.is_fullscreen_hidden && !self.dock_slid_hidden {
                self.mark_animating();
            }
        } else {
            self.bottom_appbar = None;
            self.arm_edge_trigger(false);
            self.drop_follow_sensors();
            self.refresh_windows_inner(true);
        }
        self.sync_watchdog_timer();
        self.render_step();
        self.ensure_backdrop_below_dock();
    }
}

/// Pure resume taskbar rule, kept testable.
pub(crate) fn dock_resume_hides_taskbar(cfg: &DockConfig) -> bool {
    cfg.enabled && cfg.hide_windows_taskbar
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suspended_dock_only_hides_taskbar_when_enabled_and_configured() {
        let mut cfg = DockConfig::default();
        cfg.enabled = true;
        cfg.hide_windows_taskbar = true;
        assert!(dock_resume_hides_taskbar(&cfg));
        cfg.enabled = false;
        assert!(!dock_resume_hides_taskbar(&cfg));
        cfg.enabled = true;
        cfg.hide_windows_taskbar = false;
        assert!(!dock_resume_hides_taskbar(&cfg));
    }

    #[test]
    fn shell_suspended_watchdog_disarms() {
        // The watchdog policy itself stays pure; suspension is an outside flag.
        assert_eq!(
            compute_dock_watchdog_interval_ms(true, false, true, true),
            Some(750)
        );
        assert_eq!(
            compute_dock_watchdog_interval_ms(true, true, true, true),
            None
        );
    }
}
