//! Where the Dock stands: screen, work area, hit region.

use super::*;

/// `true` when the surface pixel size or DPI differs from the target overlay geometry.
pub(super) fn surface_needs_resize(
    surface_w: u32,
    surface_h: u32,
    surface_dpi: f32,
    target_w: i32,
    target_h: i32,
    target_dpi: f32,
) -> bool {
    target_w <= 0
        || target_h <= 0
        || surface_w != target_w as u32
        || surface_h != target_h as u32
        || (surface_dpi - target_dpi).abs() > 0.01
}

impl DockHostState {
    pub(super) fn bottom_clearance_dip(&self) -> f32 {
        if self.shell_suspended {
            return 0.0;
        }
        compute_dock_bottom_clearance_dip(
            &self.model.config.dock,
            self.model.is_fullscreen_hidden,
            self.dock_slid_hidden,
        )
    }

    pub(super) fn resting_reserved_height_px(&self) -> i32 {
        let h_dip = compute_dock_resting_reserved_height_dip(&self.model.config.dock);
        dip_to_px(h_dip, self.dpi).max(24)
    }

    pub(super) fn sync_bottom_appbar(&mut self) {
        if self.shell_suspended {
            self.bottom_appbar = None;
            return;
        }
        if should_dock_reserve_work_area(&self.model.config.dock) {
            let h_px = self.resting_reserved_height_px();
            if let Some(ref mut guard) = self.bottom_appbar {
                guard.update_rect(self.monitor_rect, h_px);
            } else {
                self.bottom_appbar = Some(BottomAppBarGuard::register_on_rect(
                    self.dock_hwnd,
                    self.monitor_rect,
                    h_px,
                ));
            }
        } else {
            self.bottom_appbar = None;
        }
    }

    pub(super) fn dock_resting_top_px(&self) -> i32 {
        let cfg = self.model.fit();
        let pill_h_dip = cfg.icon_size + cfg.padding_y * 2.0 + cfg.bottom_margin + 6.0;
        self.monitor_rect.bottom - dip_to_px(pill_h_dip, self.dpi)
    }

    /// Dynamically adapts Dock, Backdrop, Edge Trigger, and Preview whenever monitor layout,
    /// configured target monitor, resolution, or DPI scaling changes. Returns `true` when changed.
    pub(super) fn recompute_display_metrics(&mut self, force: bool) -> bool {
        if self.shell_suspended {
            return false;
        }
        let mon = resolve_dock_monitor(&self.model.config.dock);
        let screen_w = mon.width().max(320);
        let screen_h = mon.height().max(240);
        let dpi = (mon.dpi as f32).max(96.0);
        let changed = force
            || mon.rect != self.monitor_rect
            || screen_w != self.screen_w_px
            || screen_h != self.screen_h_px
            || (dpi - self.dpi).abs() > 0.5;
        if !changed {
            // Another screen may have been plugged in or removed.
            let cfg = &self.model.config.dock;
            if cfg.enabled
                && cfg.monitor_mode == DockMonitorMode::Follow
                && enumerate_monitors().len() != self.follow_sensors.len() + 1
            {
                self.sync_follow_sensors();
            }
            return false;
        }

        self.monitor_rect = mon.rect;
        self.screen_w_px = screen_w;
        self.screen_h_px = screen_h;
        self.dpi = dpi;
        self.last_pill_rect_px = (0, 0, 0, 0);
        self.last_pill_radius_px = 0;
        self.last_hit_rgn_px = None;

        self.cancel_pending_preview();
        if let Some(ref p) = self.preview {
            p.hide();
        }
        self.model.preview_visible = false;

        if self.dock_slid_hidden
            && !self.model.is_fullscreen_hidden
            && self.model.config.dock.enabled
        {
            self.arm_edge_trigger(true);
        }
        // Before anything can fail: without a strip on the screen it left, the Dock cannot come back.
        self.sync_follow_sensors();
        if !self.sync_overlay_bounds(self.is_expanded) {
            // `sync_overlay_bounds` logged the failure and armed the retry timer.
            return true;
        }
        self.sync_bottom_appbar();
        self.refresh_windows_inner(true);
        true
    }

    /// Windows moves windows by itself when a screen goes away or changes its mode, even if the
    /// screen comes back the same and the Dock's own numbers did not change.
    fn window_was_moved(&self) -> bool {
        let mut r = RECT::default();
        // SAFETY: the Dock's own window and a valid out pointer.
        if let Err(e) = unsafe { GetWindowRect(self.dock_hwnd, &mut r) } {
            log_msg(
                LogLevel::Warn,
                "dock",
                &format!("Dock position not read: {e}"),
            );
            return false;
        }
        (r.left, r.top, r.right - r.left, r.bottom - r.top)
            != (
                self.overlay_x_px,
                self.overlay_y_px,
                self.overlay_w_px,
                self.overlay_h_px,
            )
    }

    /// Arms (or re-arms) the one-shot timer that re-syncs the Dock once Windows has finished
    /// the display mode change. Consecutive display messages push the single timer forward.
    pub(super) fn schedule_display_settle(&mut self, delay_ms: u32) {
        self.display_settle_pending = true;
        unsafe {
            let _ = KillTimer(self.dock_hwnd, TIMER_DISPLAY_SETTLE_ID);
            let armed = SetTimer(self.dock_hwnd, TIMER_DISPLAY_SETTLE_ID, delay_ms, None);
            if armed == 0 {
                self.display_settle_pending = false;
                log_msg(LogLevel::Warn, "dock", "Display settle timer not armed");
            }
        }
    }

    pub(super) fn cancel_display_settle(&mut self) {
        if self.display_settle_pending {
            unsafe {
                let _ = KillTimer(self.dock_hwnd, TIMER_DISPLAY_SETTLE_ID);
            }
            self.display_settle_pending = false;
        }
    }

    /// Final pass after a display/DPI change: re-reads monitor/DPI/resolution, resizes and
    /// redraws the surface, then rebuilds the backdrop in the same tick. If the resize failed,
    /// `sync_overlay_bounds` has already armed the retry timer and left the old frame intact.
    pub(super) fn settle_after_display_change(&mut self) {
        self.cancel_backdrop_recreate();
        self.recompute_display_metrics(true);
        if self.display_settle_retries > 0 {
            return;
        }
        self.render_step();
        if self.is_backdrop_active() {
            self.settle_backdrop_window(true);
        }
    }

    pub(super) fn drop_follow_sensors(&mut self) {
        if !self.follow_sensors.is_empty() {
            // A sensor that goes away under the pointer never reports that the pointer left.
            self.reveal_timer_armed = false;
        }
        for hwnd in self.follow_sensors.drain(..) {
            // SAFETY: windows this host created on this thread.
            unsafe {
                let _ = RevokeDragDrop(hwnd);
            }
            // SAFETY: as above.
            if let Err(e) = unsafe { DestroyWindow(hwnd) } {
                log_msg(
                    LogLevel::Warn,
                    "dock",
                    &format!("Sensor not destroyed: {e}"),
                );
            }
        }
    }

    /// One invisible strip per screen the Dock is not on. Idle costs nothing.
    pub(super) fn sync_follow_sensors(&mut self) {
        if self.shell_suspended {
            return;
        }
        self.drop_follow_sensors();
        let cfg = &self.model.config.dock;
        if !cfg.enabled || cfg.monitor_mode != DockMonitorMode::Follow {
            return;
        }
        for mon in enumerate_monitors() {
            if mon.rect == self.monitor_rect {
                continue;
            }
            let (left, width) = cfg.reveal_strip_px(mon.rect.left, mon.width());
            // SAFETY: the class is registered before the host exists; the window is owned here.
            unsafe {
                let Ok(module) = GetModuleHandleW(None) else {
                    return;
                };
                match CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                    w!("GlassShellEdgeTrigger"),
                    w!(""),
                    WS_POPUP,
                    left,
                    mon.rect.bottom - 3,
                    width,
                    3,
                    HWND::default(),
                    HMENU::default(),
                    HINSTANCE::from(module),
                    None,
                ) {
                    Ok(hwnd) => {
                        if let Err(e) = SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA)
                        {
                            log_msg(LogLevel::Warn, "dock", &format!("Sensor not set up: {e}"));
                        }
                        let target = DockDropTarget::new(SensorDropCallbacks(hwnd));
                        if let Err(e) = RegisterDragDrop(hwnd, &target) {
                            log_msg(
                                LogLevel::Warn,
                                "dock",
                                &format!("Sensor takes no files: {e}"),
                            );
                        }
                        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                        self.follow_sensors.push(hwnd);
                    }
                    Err(e) => log_msg(LogLevel::Warn, "dock", &format!("No edge sensor: {e}")),
                }
            }
        }
    }

    /// A taskbar or another topmost window may rise over a strip, which then feels no pointer.
    pub(super) fn raise_covered_sensors(&self) {
        for &sensor in &self.follow_sensors {
            let mut r = RECT::default();
            // SAFETY: windows this host owns and a valid out pointer.
            unsafe {
                if GetWindowRect(sensor, &mut r).is_err() {
                    continue;
                }
                let mid = POINT {
                    x: (r.left + r.right) / 2,
                    y: (r.top + r.bottom) / 2,
                };
                if windows::Win32::UI::WindowsAndMessaging::WindowFromPoint(mid) == sensor
                    || glass_win_shell::is_monitor_in_fullscreen_game(
                        glass_gfx::monitor_from_point(mid).rect,
                    )
                {
                    continue;
                }
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                if let Err(e) = SetWindowPos(sensor, HWND_TOPMOST, 0, 0, 0, 0, flags) {
                    log_msg(LogLevel::Warn, "dock", &format!("Sensor not raised: {e}"));
                }
            }
        }
    }

    /// Moves the Dock to the screen whose sensor the pointer is resting on.
    pub(super) fn follow_to(&mut self, sensor: HWND) {
        if self.shell_suspended {
            return;
        }
        let mut pt = POINT::default();
        // SAFETY: a valid out pointer.
        if unsafe { GetCursorPos(&mut pt) }.is_err() || !self.follow_sensors.contains(&sensor) {
            return;
        }
        let Some(mon) = enumerate_monitors().into_iter().find(|m| {
            pt.x >= m.rect.left
                && pt.x < m.rect.right
                && pt.y >= m.rect.bottom - 4
                && pt.y < m.rect.bottom
        }) else {
            return;
        };
        if glass_win_shell::is_monitor_in_fullscreen_game(mon.rect) {
            return;
        }
        FOLLOWED_MONITOR.set(mon.hmonitor);
        self.recompute_display_metrics(true);
        self.edge_revealed = true;
        self.evaluate_auto_hide();
        self.sync_watchdog_timer();
        self.mark_animating();
    }

    /// Keeps `dock_hwnd` at a FIXED full expanded height so hovering/unhovering NEVER resizes
    /// the DXGI swapchain or moves `dock_hwnd` vertically (completely eliminating the 1ms ghost
    /// copy above the dock and rapid hover blinking!).
    /// Input click-through above the resting dock is handled cleanly by `sync_dock_hit_region`.
    pub(super) fn sync_overlay_bounds(&mut self, expanded: bool) -> bool {
        if self.shell_suspended {
            return true;
        }
        self.model.available_width = px_to_dip(self.screen_w_px, self.dpi) - 16.0;
        let cfg = self.model.fit();
        let max_w_dip = self
            .model
            .max_possible_pill_width()
            .min(px_to_dip(self.screen_w_px, self.dpi) - 16.0);
        // Always allocate the full expanded height so hover NEVER calls SetWindowPos / ResizeBuffers!
        let full_h_dip = (cfg.max_icon_size + cfg.bottom_margin + 64.0)
            .max(cfg.icon_size + cfg.padding_y * 2.0 + cfg.bottom_margin + 44.0);

        let new_w_px = dip_to_px(max_w_dip, self.dpi).max(200);
        let new_h_px = dip_to_px(full_h_dip, self.dpi).max(80);
        let new_x_px = self.monitor_rect.left + (self.screen_w_px - new_w_px) / 2;
        let new_y_px = self.monitor_rect.bottom - new_h_px;

        self.is_expanded = expanded;

        // The surface can lag the overlay geometry after a failed resize or a DPI change.
        let surface_stale = surface_needs_resize(
            self.surface.width_px(),
            self.surface.height_px(),
            self.surface.dpi(),
            new_w_px,
            new_h_px,
            self.dpi,
        );
        if new_w_px != self.overlay_w_px
            || new_h_px != self.overlay_h_px
            || new_x_px != self.overlay_x_px
            || new_y_px != self.overlay_y_px
            || surface_stale
            || self.window_was_moved()
        {
            // Render fresh content BEFORE resizing/moving the HWND so DWM never stretches stale pixels!
            // A failed resize keeps the old surface, window and overlay geometry untouched: no
            // frame is drawn or stretched for a size the surface does not have yet.
            if let Err(e) = self
                .surface
                .resize(new_w_px as u32, new_h_px as u32, self.dpi)
            {
                log_msg(
                    LogLevel::Warn,
                    "dock",
                    &format!(
                        "Dock surface resize failed ({}x{} at {:.0} dpi): {e}; retrying",
                        new_w_px, new_h_px, self.dpi
                    ),
                );
                self.surface_drawn_once = false;
                self.needs_render = true;
                self.last_pill_rect_px = (0, 0, 0, 0);
                self.last_pill_radius_px = 0;
                if self.last_hit_rgn_px.take().is_some() {
                    apply_window_hit_region(self.dock_hwnd, None);
                    if self.composition_blur.is_some() {
                        apply_window_hit_region(self.backdrop_hwnd, None);
                    }
                }
                if self.display_settle_retries < DISPLAY_SETTLE_MAX_RETRIES {
                    self.display_settle_retries += 1;
                    self.schedule_display_settle(DISPLAY_SETTLE_RETRY_MS);
                }
                return false;
            }
            self.display_settle_retries = 0;

            self.overlay_x_px = new_x_px;
            self.overlay_y_px = new_y_px;
            self.overlay_w_px = new_w_px;
            self.overlay_h_px = new_h_px;
            if self.last_hit_rgn_px.is_some() {
                self.last_hit_rgn_px = None;
                apply_window_hit_region(self.dock_hwnd, None);
                if self.composition_blur.is_some() {
                    apply_window_hit_region(self.backdrop_hwnd, None);
                }
            }

            self.surface_drawn_once = false;
            self.last_visual_slide_px = f32::NAN;
            let canvas_w = px_to_dip(new_w_px, self.dpi);
            let canvas_h = px_to_dip(new_h_px, self.dpi);
            let (_, metrics) = self.model.update_and_layout(0.001, canvas_w, canvas_h);
            let effective_blur = self.effective_blur_enabled();
            match self.renderer.draw(
                &self.surface,
                &self.model,
                &metrics,
                self.dock_hwnd,
                WM_APP_DOCK_ICON_READY,
                effective_blur,
            ) {
                Ok(()) => {
                    self.surface_drawn_once = true;
                    self.needs_render = false;
                }
                Err(e) => {
                    if self
                        .surface
                        .recover_after_error(self.dock_hwnd, e.code().0)
                        .unwrap_or(false)
                    {
                        self.renderer.clear_gpu_bitmaps();
                        self.surface_drawn_once = false;
                        self.last_visual_slide_px = f32::NAN;
                        self.needs_render = true;
                    }
                }
            }
            self.sync_visual_slide_offset();

            unsafe {
                if self.composition_blur.is_some() {
                    defer_window_pos_pair(
                        (
                            self.dock_hwnd,
                            HWND_TOPMOST,
                            new_x_px,
                            new_y_px,
                            new_w_px,
                            new_h_px,
                            SWP_NOACTIVATE | SWP_NOREDRAW,
                        ),
                        (
                            self.backdrop_hwnd,
                            self.dock_hwnd,
                            new_x_px,
                            new_y_px,
                            new_w_px,
                            new_h_px,
                            SWP_NOACTIVATE | SWP_NOREDRAW,
                        ),
                    );
                } else {
                    let _ = SetWindowPos(
                        self.dock_hwnd,
                        HWND_TOPMOST,
                        new_x_px,
                        new_y_px,
                        new_w_px,
                        new_h_px,
                        SWP_NOACTIVATE | SWP_NOREDRAW,
                    );
                }
            }
        }

        self.sync_dock_hit_region(expanded);
        true
    }

    /// Updates ONLY the Win32 hit-test/clip region of `dock_hwnd` and the full-overlay backdrop:
    /// - Expanded (hover/drag/animating): `None` -> full overlay active for magnified icons & tooltips
    /// - Resting idle: tight rectangle around the resting pill so clicks above the Dock pass through to apps!
    pub(super) fn sync_dock_hit_region(&mut self, expanded: bool) {
        if self.shell_suspended {
            return;
        }
        if self.overlay_w_px <= 0 || self.overlay_h_px <= 0 {
            return;
        }
        let any_magnified = self.model.items.iter().any(|it| {
            !it.is_separator() && it.size_spring.value > self.model.fit().icon_size + 0.5
        });
        let preview_open = self
            .preview
            .as_ref()
            .map(|p| p.is_visible())
            .unwrap_or(false);
        let keep_visible = glass_gfx::start_menu_keep_dock_visible();
        let keep_unclipped = dock_hit_region_may_unclip(
            keep_visible,
            expanded,
            any_magnified,
            preview_open,
            self.model.mouse_x.is_some(),
            self.model.drop_hover_x.is_some(),
        );

        // Only the Win11 DComp backdrop spans the whole overlay; the Win10 fallback backdrop is
        // pill-sized and owns its own rounded region.
        let full_overlay_backdrop = self.composition_blur.is_some();
        if keep_unclipped {
            if self.last_hit_rgn_px.is_some() {
                self.last_hit_rgn_px = None;
                apply_window_hit_region(self.dock_hwnd, None);
                if full_overlay_backdrop {
                    apply_window_hit_region(self.backdrop_hwnd, None);
                }
            }
            return;
        }
        let canvas_h_dip = px_to_dip(self.overlay_h_px, self.dpi);
        let (left, mut top, right, bottom) = self.model.resting_region(
            px_to_dip(self.overlay_w_px, self.dpi),
            canvas_h_dip,
            self.last_pill_rect_dip.2,
        );
        // While the Start Menu is open and the cursor is outside the Dock, ignore still-magnified
        // or bouncing icons so the region collapses to the pill immediately instead of covering
        // the pager above it.
        if keep_visible && self.model.mouse_x.is_none() {
            let fit = self.model.fit();
            let pill_h = fit.icon_size + fit.padding_y * 2.0 + 4.0;
            top = canvas_h_dip - fit.bottom_margin - pill_h - 8.0;
        }
        let l = dip_to_px(left, self.dpi).max(0);
        let r = dip_to_px(right, self.dpi).min(self.overlay_w_px);
        let t = dip_to_px(top, self.dpi).max(0);
        let b = dip_to_px(bottom, self.dpi).min(self.overlay_h_px).max(t);

        let next = Some((l, t, r, b));
        if next != self.last_hit_rgn_px {
            self.last_hit_rgn_px = next;
            apply_window_hit_region(self.dock_hwnd, next);
            if full_overlay_backdrop {
                apply_window_hit_region(self.backdrop_hwnd, next);
            }
        }
    }

    pub(super) fn hide_slide_distance_dip(&self) -> f32 {
        let cfg = self.model.fit();
        cfg.icon_size + cfg.padding_y * 2.0 + cfg.bottom_margin + 18.0
    }

    pub(super) fn is_point_in_active_dock_dip(&self, x_dip: f32, y_dip: f32) -> bool {
        let cfg = self.model.fit();
        let canvas_w = px_to_dip(self.overlay_w_px, self.dpi);
        let canvas_h = px_to_dip(self.overlay_h_px, self.dpi);
        let pill_w = self
            .last_pill_rect_dip
            .2
            .max(self.model.resting_pill_width());
        let pill_l = (canvas_w - pill_w) * 0.5;
        let pill_h = cfg.icon_size + cfg.padding_y * 2.0 + 4.0;
        let active_h = dock_active_height_dip(
            pill_h,
            cfg.max_icon_size,
            cfg.bottom_margin,
            self.tracking_mouse || self.is_expanded,
            glass_gfx::start_menu_keep_dock_visible(),
        );
        let dist_from_bottom = canvas_h - y_dip;
        if x_dip >= pill_l - 14.0
            && x_dip <= pill_l + pill_w + 14.0
            && dist_from_bottom >= 0.0
            && dist_from_bottom <= active_h
        {
            return true;
        }
        self.model.hit_test_icon(x_dip, y_dip).is_some()
    }

    pub(super) fn is_cursor_in_dock_or_bottom_edge(&self) -> bool {
        let mut pt = POINT::default();
        unsafe {
            if GetCursorPos(&mut pt).is_err() {
                return false;
            }
        }
        let edge_pad_px = dip_to_px(6.0, self.dpi).max(4);
        let (edge_left, edge_width) = self
            .model
            .config
            .dock
            .reveal_strip_px(self.monitor_rect.left, self.screen_w_px);
        let in_bottom_edge = pt.x >= edge_left
            && pt.x <= edge_left + edge_width
            && pt.y >= self.monitor_rect.bottom - edge_pad_px
            && pt.y <= self.monitor_rect.bottom;
        let in_dock = if !self.dock_slid_hidden {
            let cfg = self.model.fit();
            let pill_w_dip = self
                .last_pill_rect_dip
                .2
                .max(self.model.resting_pill_width());
            let pill_w_px = dip_to_px(pill_w_dip, self.dpi);
            let pill_left_px = self.monitor_rect.left + (self.screen_w_px - pill_w_px) / 2;
            let pill_h_dip = cfg.icon_size + cfg.padding_y * 2.0 + 4.0;
            let active_h_dip = dock_active_height_dip(
                pill_h_dip,
                cfg.max_icon_size,
                cfg.bottom_margin,
                self.tracking_mouse || self.is_expanded,
                glass_gfx::start_menu_keep_dock_visible(),
            );
            let active_h_px = dip_to_px(active_h_dip, self.dpi);
            let slop_x = dip_to_px(14.0, self.dpi);
            pt.x >= pill_left_px - slop_x
                && pt.x <= pill_left_px + pill_w_px + slop_x
                && pt.y >= self.monitor_rect.bottom - active_h_px
                && pt.y <= self.monitor_rect.bottom
        } else {
            false
        };
        let in_preview = self
            .preview
            .as_ref()
            .map(|p| p.is_cursor_over_preview())
            .unwrap_or(false);
        in_bottom_edge || in_dock || in_preview
    }

    pub(super) fn arm_edge_trigger(&mut self, show: bool) {
        if show && self.shell_suspended {
            return;
        }
        unsafe {
            if show {
                let (trig_x, trig_w) = self
                    .model
                    .config
                    .dock
                    .reveal_strip_px(self.monitor_rect.left, self.screen_w_px);
                let trig_h = 4;
                let _ = SetWindowPos(
                    self.edge_trigger_hwnd,
                    HWND_TOPMOST,
                    trig_x,
                    self.monitor_rect.bottom - trig_h,
                    trig_w,
                    trig_h,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            } else {
                self.reveal_timer_armed = false;
                let _ = KillTimer(self.edge_trigger_hwnd, TIMER_REVEAL_ID);
                let _ = ShowWindow(self.edge_trigger_hwnd, SW_HIDE);
            }
        }
    }

    /// Evaluates smart macOS / MyDockFinder Auto-Hide:
    /// - Fullscreen game / F11 / video -> everything hidden (including bottom edge trigger)
    /// - Free desktop (Win+D / no open window on this monitor) -> ALWAYS visible (when enabled)
    /// - Maximized or overlapping window (or auto_hide=true) -> smoothly slides off-screen, reappears on bottom edge hover or Desktop drag-drop
    pub(super) fn raise_above_start_menu_if_needed(&mut self) {
        if self.shell_suspended {
            return;
        }
        let keep_visible = glass_gfx::start_menu_keep_dock_visible();
        if !keep_visible {
            if self.raised_above_start_menu {
                self.raised_above_start_menu = false;
                // Restore the normal hit region (unclipped if still expanded/hovered) on close.
                self.sync_dock_hit_region(self.is_expanded);
            }
            return;
        }
        let visible =
            self.dock_window_visible && !self.dock_slid_hidden && !self.model.is_fullscreen_hidden;
        let active = self.is_expanded
            || self.drag_active
            || self.reorder_dragging
            || self.edge_revealed
            || self.menu_open;
        let should = should_raise_dock_above_start_menu(keep_visible, visible, active);
        if should && !self.raised_above_start_menu {
            // SAFETY: topmost z-order change on the Dock window, no activation or geometry change.
            unsafe {
                let _ = SetWindowPos(
                    self.dock_hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW,
                );
            }
            self.ensure_backdrop_below_dock();
            self.raised_above_start_menu = true;
        } else if !should {
            self.raised_above_start_menu = false;
        }
        // Apply the tight hit region now: refresh_windows_inner skips it while expanded/animating.
        self.sync_dock_hit_region(self.is_expanded);
    }

    pub(super) fn evaluate_auto_hide(&mut self) {
        if self.shell_suspended {
            return;
        }
        if self.model.is_fullscreen_hidden || !self.model.config.dock.enabled {
            self.arm_edge_trigger(false);
            self.cancel_pending_preview();
            if let Some(ref p) = self.preview {
                p.hide();
            }
            self.model.preview_visible = false;
            self.dock_window_visible = false;
            self.backdrop_shown = false;
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            }
            self.cancel_backdrop_recreate();
            unsafe {
                let _ = KillTimer(self.dock_hwnd, TIMER_AUTOHIDE_ID);
                let _ = ShowWindow(self.dock_hwnd, SW_HIDE);
                let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
            }
            return;
        }

        let cfg = &self.model.config.dock;
        let preview_hover = self
            .preview
            .as_ref()
            .map(|p| p.is_cursor_over_preview())
            .unwrap_or(false);

        let held = self.tracking_mouse
            || self.edge_revealed
            || self.drag_active
            || self.menu_open
            || preview_hover
            || glass_gfx::start_menu_keep_dock_visible();
        let should_be_visible = dock_should_show(
            cfg,
            self.on_desktop,
            self.has_maximized_or_overlapping,
            held,
        );

        if should_be_visible {
            self.arm_edge_trigger(false);
            if self.dock_slid_hidden || !self.dock_window_visible {
                if self.taskbar_guard.is_hidden() {
                    enforce_taskbar_hidden();
                }
                let was_slid_hidden = self.dock_slid_hidden;
                self.dock_slid_hidden = false;
                self.dock_window_visible = true;
                self.backdrop_shown = false;
                self.last_pill_rect_px = (0, 0, 0, 0);
                self.last_pill_radius_px = 0;
                if was_slid_hidden {
                    let hide_dist = self.hide_slide_distance_dip();
                    self.model.visible_slide.snap(hide_dist);
                    let canvas_w = px_to_dip(self.overlay_w_px, self.dpi);
                    let canvas_h = px_to_dip(self.overlay_h_px, self.dpi);
                    let (_, metrics) = self.model.update_and_layout(0.001, canvas_w, canvas_h);
                    let surface_ready = !surface_needs_resize(
                        self.surface.width_px(),
                        self.surface.height_px(),
                        self.surface.dpi(),
                        self.overlay_w_px,
                        self.overlay_h_px,
                        self.dpi,
                    );
                    if surface_ready && (!self.surface_drawn_once || self.needs_render) {
                        let effective_blur = self.effective_blur_enabled();
                        match self.renderer.draw(
                            &self.surface,
                            &self.model,
                            &metrics,
                            self.dock_hwnd,
                            WM_APP_DOCK_ICON_READY,
                            effective_blur,
                        ) {
                            Ok(()) => {
                                self.surface_drawn_once = true;
                                self.needs_render = false;
                            }
                            Err(e) => {
                                if self
                                    .surface
                                    .recover_after_error(self.dock_hwnd, e.code().0)
                                    .unwrap_or(false)
                                {
                                    self.renderer.clear_gpu_bitmaps();
                                    self.surface_drawn_once = false;
                                    self.last_visual_slide_px = f32::NAN;
                                    self.needs_render = true;
                                }
                            }
                        }
                    }
                    self.sync_visual_slide_offset();
                    if self.composition_blur.is_some() && self.effective_blur_enabled() {
                        if let Some(ref mut cb) = self.composition_blur {
                            cb.set_visible(false);
                        }
                        self.backdrop_shown = true;
                        unsafe {
                            defer_window_pos_pair(
                                (
                                    self.dock_hwnd,
                                    HWND_TOPMOST,
                                    0,
                                    0,
                                    0,
                                    0,
                                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                                ),
                                (
                                    self.backdrop_hwnd,
                                    self.dock_hwnd,
                                    self.overlay_x_px,
                                    self.overlay_y_px,
                                    self.overlay_w_px,
                                    self.overlay_h_px,
                                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                                ),
                            );
                        }
                    } else {
                        unsafe {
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
                        self.sync_backdrop_window(
                            metrics.pill_left,
                            metrics.pill_top,
                            metrics.pill_width,
                            metrics.pill_height,
                        );
                    }
                } else {
                    unsafe {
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
                }
                self.ensure_backdrop_below_dock();
                self.mark_slide_animating();
            }
            let slide_speed = self.model.config.dock.slide_speed
                * self.model.config.animations.effective_intensity();
            if (self.model.visible_slide.target - 0.0).abs() > 0.1 {
                self.model.visible_slide.config =
                    glass_core::SpringConfig::scaled_dock_hide(slide_speed, false);
                self.model.visible_slide.set_target(0.0);
                self.mark_slide_animating();
            }
        } else {
            // Immediately close DWM preview the moment Dock decides to hide so preview
            // NEVER lingers on screen after the Dock slides away!
            self.cancel_pending_preview();
            if let Some(ref p) = self.preview {
                if p.is_visible() {
                    p.hide();
                }
            }
            self.model.preview_visible = false;

            let hide_dist = self.hide_slide_distance_dip();
            if !self.dock_window_visible && !self.dock_slid_hidden {
                self.dock_slid_hidden = true;
                self.arm_edge_trigger(true);
            } else if self.dock_slid_hidden {
                // Re-arm bottom edge trigger (e.g. after returning from fullscreen game/video)
                self.arm_edge_trigger(true);
            } else if (self.model.visible_slide.target - hide_dist).abs() > 0.1 {
                let slide_speed = self.model.config.dock.slide_speed
                    * self.model.config.animations.effective_intensity();
                self.model.visible_slide.config =
                    glass_core::SpringConfig::scaled_dock_hide(slide_speed, true);
                self.model.visible_slide.set_target(hide_dist);
                self.mark_slide_animating();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::surface_needs_resize;

    #[test]
    fn surface_resize_needed_when_pixels_or_dpi_differ() {
        assert!(!surface_needs_resize(800, 160, 96.0, 800, 160, 96.0));
        assert!(surface_needs_resize(800, 160, 96.0, 1000, 160, 96.0));
        assert!(surface_needs_resize(800, 160, 96.0, 800, 200, 96.0));
        assert!(surface_needs_resize(800, 160, 96.0, 800, 160, 120.0));
        assert!(surface_needs_resize(800, 160, 96.0, 0, 160, 96.0));
        assert!(surface_needs_resize(800, 160, 96.0, 800, -1, 96.0));
    }
}
