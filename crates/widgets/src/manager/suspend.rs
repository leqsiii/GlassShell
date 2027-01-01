//! Hard shell suspension for desktop widgets (Xbox Full Screen Experience).

use super::*;

/// Whether widgets may be on screen right now.
pub(super) fn widget_shell_visible(
    enabled: bool,
    hide_in_fullscreen: bool,
    fullscreen_hidden: bool,
    pause_all_occluded: bool,
    shell_suspended: bool,
) -> bool {
    enabled
        && !shell_suspended
        && !((fullscreen_hidden || pause_all_occluded) && hide_in_fullscreen)
}

impl WidgetsHost {
    /// Cancels every timer and releases the audio visualizer client.
    pub(super) fn stop_shell_timers(&mut self) {
        unsafe {
            let _ = KillTimer(self.coord_hwnd, TIMER_FAST_TICK_ID);
            let _ = KillTimer(self.coord_hwnd, TIMER_SLOW_TICK_ID);
            let _ = KillTimer(self.coord_hwnd, TIMER_CLOCK_SEC_ID);
            let _ = KillTimer(self.coord_hwnd, TIMER_CALC_COPIED_ID);
            let _ = KillTimer(self.coord_hwnd, TIMER_STACK_SAVE_ID);
            let _ = KillTimer(self.coord_hwnd, TIMER_MEDIA_VIZ_ID);
            let _ = KillTimer(self.coord_hwnd, TIMER_MEDIA_REFRESH_ID);
            let _ = KillTimer(self.coord_hwnd, TIMER_MEDIA_TICK_ID);
            let _ = KillTimer(self.coord_hwnd, TIMER_MEDIA_LYRIC_ID);
            let _ = KillTimer(self.coord_hwnd, TIMER_DAY_ID);
        }
        self.fast_timer_ms = 0;
        self.clock_sec_timer_active = false;
        self.slow_timer_active = false;
        self.day_timer_on = false;
        self.media_viz_timer_on = false;
        self.media_tick_on = false;
        self.lyric_timer_on = false;
        if self.media_viz_client_on || self.wants_media_viz() {
            audio_viz_set_client(VIZ_CLIENT_WIDGET, false);
        }
        self.media_viz_client_on = false;
        self.media_viz_bars = [MEDIA_VIZ_REST_BAR; 24];
        self.media_viz_pulse = 0.0;
        self.drop_media_layers();
    }

    pub(super) fn suspend_shell(&mut self) {
        if self.shell_suspended {
            return;
        }
        self.shell_suspended = true;
        self.weather_fetching = false;
        if let Some(ref mut ov) = self.guide_overlay {
            ov.hide_and_release();
        }
        hide_edit_mode_toolbar();
        for lw in self.live.values_mut() {
            lw.glide = None;
            lw.dragging = false;
            lw.resizing = None;
            lw.drop_slot = None;
            lw.tracking_mouse = false;
            lw.hovered = false;
            lw.hovered_action = None;
            lw.pressed_action = None;
            lw.locked_click_body = false;
            lw.seek_drag = None;
            lw.hide_window();
        }
        self.stop_shell_timers();
        self.last_emitted_timer_snapshot = None;
        glass_gfx::trim_gpu_memory();
    }

    pub(super) fn resume_shell(&mut self) {
        if !self.shell_suspended {
            return;
        }
        self.shell_suspended = false;
        self.now = LocalDateTime::now();
        self.energy_saver_active = is_energy_saver_effective();
        self.tokens = build_widget_tokens(&self.config, self.energy_saver_active);
        self.flipped_tokens = build_flipped_tokens(&self.config, self.energy_saver_active);
        self.reconcile_windows();
        // The suspend cleared the island's timer cell; send the running timer/stopwatch back.
        self.emit_timer_snapshot_ex(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_suspend_hides_widgets_regardless_of_fullscreen_setting() {
        assert!(widget_shell_visible(true, false, false, false, false));
        assert!(!widget_shell_visible(true, false, false, false, true));
        assert!(!widget_shell_visible(false, false, false, false, false));
        assert!(!widget_shell_visible(true, true, true, false, false));
        assert!(widget_shell_visible(true, false, true, false, false));
    }
}
