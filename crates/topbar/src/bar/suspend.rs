//! Hard shell suspension of the Top Bar (Xbox Full Screen Experience).

use super::*;

/// Whether a bar must appear when the shell resumes.
pub(super) fn topbar_resume_shows_bar(
    enabled: bool,
    suspended: bool,
    fullscreen_hidden: bool,
) -> bool {
    enabled && !suspended && !fullscreen_hidden
}

/// Extended style after leaving interactive edit mode for hard shell suspension: the bar must
/// never activate or take focus back.
pub(super) fn topbar_exstyle_after_edit(ex_style: isize) -> isize {
    ex_style | (WS_EX_NOACTIVATE.0 as isize)
}

impl TopBarState {
    pub(super) fn suspend_shell(&mut self) {
        if self.shell_suspended {
            return;
        }
        self.shell_suspended = true;

        let was_editing = self.edit_mode;
        self.cancel_adaptive_debounce();
        unsafe {
            for id in [
                TIMER_TELEMETRY_ID,
                TIMER_ADAPTIVE_DEBOUNCE1_ID,
                TIMER_ADAPTIVE_DEBOUNCE2_ID,
                TIMER_NOTCH_REVERT_ID,
                TIMER_DRAG_DESKTOP_ID,
                TIMER_NOTCH_MIXER_ID,
                TIMER_NOTCH_LYRIC_ID,
            ] {
                let _ = KillTimer(self.bar_hwnd, id);
            }
            let _ = ReleaseCapture();
            if was_editing {
                let ex = GetWindowLongPtrW(self.bar_hwnd, GWL_EXSTYLE);
                let next = topbar_exstyle_after_edit(ex);
                if next != ex {
                    SetWindowLongPtrW(self.bar_hwnd, GWL_EXSTYLE, next);
                }
            }
        }
        self.adaptive_burst_since = None;
        self.last_audio_viz_on = false;
        self.painted_eq = EqPaint::default();
        self.eq_slots.clear();
        self.eq_base = None;

        self.edit_mode = false;
        self.edit_drag = None;
        self.edit_hover_target = EditHoverTarget::None;
        self.edit_capsule_shifts.clear();
        self.edit_capsules.clear();
        self.edit_shelf_capsules.clear();
        self.edit_done_rect = None;
        self.edit_reset_rect = None;

        self.tray_drag = None;
        self.tray_hover = None;
        self.tray_expanded = false;
        self.tray_expand_spring.snap(0.0);
        self.tracking_mouse = false;
        self.hover_desktop_corner = false;
        self.drag_on_desktop_corner = false;
        self.hovered_zone_bounds = None;
        self.hovered_zone_kind = None;
        self.pressed_zone_bounds = None;
        self.pressed_zone_kind = None;
        self.pressed_origin_bounds = None;
        self.pressed_armed = false;
        self.active_zone_rect = None;
        self.active_zone_kind = None;
        self.last_popup_zone_tag = None;
        self.pending_deferred_lclick = None;

        self.notch.snap_collapsed();
        self.notch.mixer.release();
        self.notch.pressed_action = None;
        self.notch.hover_action = None;
        self.notch_consumed_down = false;
        self.notch_drag_origin = None;
        self.last_notch_win_h_px = 0;
        if let Some(ref mut nb) = self.notch_blur {
            nb.set_visible(false);
        }

        // Stop the shared background services and the power listener. They are shared via `Rc`
        // across main and extra bars; `suspend`/`resume` are idempotent so only the first bar
        // performs the work.
        self.global_menu.suspend();
        self.tray_mirror.suspend();
        self.media_svc.suspend();
        self.mic_svc.suspend();
        self._power_notify = None;

        if let Some(id) = self.popover_mgr.active() {
            self.popover_mgr.end_open(id);
        }
        self.popover_mgr.clear_dismiss_guard();

        self.animating = false;
        self.springs_moved_last_frame = false;
        self.redraw_requested = false;
        self.bar_window_hidden = true;
        self.backdrop_visible = false;
        self.appbar_guard = None;

        // `shell_suspended` is set: notch_mode_active() is false and the hook comes off.
        self.sync_notch_outside_hook();
        if let Some(ref mut nb) = self.notch_blur {
            nb.set_visible(false);
        }
        unsafe {
            let _ = ShowWindow(self.bar_hwnd, SW_HIDE);
            let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
        }
    }

    pub(super) fn resume_from_shell(&mut self) {
        if !self.shell_suspended {
            return;
        }
        self.shell_suspended = false;
        self.cancel_adaptive_debounce();
        set_tray_maint_interval_ms(
            glass_core::PerformanceProfile::current().tray_maint_interval_ms(),
        );
        glass_win_shell::set_tray_reader_bar_enabled(self.config.topbar.enabled);

        self.tracking_mouse = false;
        self.hover_desktop_corner = false;
        self.drag_on_desktop_corner = false;
        self.hovered_zone_bounds = None;
        self.hovered_zone_kind = None;
        self.pressed_zone_bounds = None;
        self.pressed_zone_kind = None;
        self.pressed_origin_bounds = None;
        self.pressed_armed = false;
        self.active_zone_rect = None;
        self.active_zone_kind = None;
        self.last_popup_zone_tag = None;
        self.pending_deferred_lclick = None;
        self.tray_drag = None;
        self.tray_hover = None;
        self.tray_expanded = false;
        self.notch_consumed_down = false;
        self.notch_drag_origin = None;
        self.notch.pressed_action = None;
        self.notch.hover_action = None;
        self.animating = false;
        self.springs_moved_last_frame = false;
        self.redraw_requested = false;
        self.painted_eq = EqPaint::default();
        self.eq_slots.clear();
        self.eq_base = None;

        let enabled = self.config.topbar.enabled;
        let fullscreen =
            self.config.general.auto_hide_fullscreen && is_monitor_fullscreen(self.monitor_rect);
        self.is_fullscreen_hidden = fullscreen;
        let visible = topbar_resume_shows_bar(enabled, self.suspended, fullscreen);

        if enabled && self.config.topbar.reserve_work_area {
            let height_px = dip_to_px(self.height_dip, self.dpi).max(20);
            self.appbar_guard = Some(TopAppBarGuard::register_on_rect(
                self.bar_hwnd,
                self.monitor_rect,
                height_px,
            ));
        } else {
            self.appbar_guard = None;
        }

        if visible {
            self.bar_window_hidden = false;
            self.slide_y.snap(0.0);
            self.last_slide_px = 0;
            self.backdrop_visible = false;
            self.last_notch_win_h_px = 0;
        } else {
            self.bar_window_hidden = true;
            self.backdrop_visible = false;
            if let Some(ref mut nb) = self.notch_blur {
                nb.set_visible(false);
            }
            unsafe {
                let _ = ShowWindow(self.bar_hwnd, SW_HIDE);
                let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
            }
        }

        self.recompute_display_metrics(true);
        // Resume the shared background services once and re-register the power listener before
        // telemetry refreshes, so the first frame repopulates menu/tray/media/mic data.
        self.global_menu.resume();
        self.tray_mirror.resume();
        self.media_svc.resume();
        self.mic_svc.resume();
        if self._power_notify.is_none() {
            self._power_notify = PowerSettingNotifyGuard::register_energy_saver(self.bar_hwnd);
        }
        if visible {
            self.refresh_telemetry(true, false);
            self.resample_adaptive_color();
            self.schedule_adaptive_debounce();
            self.sync_audio_viz();
            self.render();
        } else {
            self.sync_audio_viz();
        }
        self.sync_telemetry_timer();
        self.sync_notch_outside_hook();
        if self.notch_mode_active() {
            self.sync_notch_deadline_timer();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_shows_bar_only_when_enabled_awake_and_not_fullscreen() {
        assert!(topbar_resume_shows_bar(true, false, false));
        assert!(!topbar_resume_shows_bar(false, false, false));
        assert!(!topbar_resume_shows_bar(true, true, false));
        assert!(!topbar_resume_shows_bar(true, false, true));
    }

    #[test]
    fn edit_mode_suspend_restores_noactivate_extended_style() {
        let noactivate = WS_EX_NOACTIVATE.0 as isize;
        assert_eq!(topbar_exstyle_after_edit(0), noactivate);
        assert_eq!(topbar_exstyle_after_edit(0x20), 0x20 | noactivate);
        // Idempotent once the bit is present.
        assert_eq!(
            topbar_exstyle_after_edit(0x20 | noactivate),
            0x20 | noactivate
        );
    }
}
