//! The blur behind the Dock.

use super::*;

impl DockHostState {
    pub(super) fn apply_blur_backdrop_transition(&mut self, blur: bool, dark: bool) {
        if self.composition_blur.is_none() {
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
            unsafe {
                if blur
                    && self.model.config.dock.enabled
                    && !self.model.is_fullscreen_hidden
                    && !self.dock_slid_hidden
                {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_SHOWNOACTIVATE);
                } else {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                    self.backdrop_shown = false;
                }
            }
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
            self.cancel_backdrop_recreate();
        }
        self.last_pill_rect_px = (0, 0, 0, 0);
        self.last_pill_radius_px = 0;
        self.needs_render = true;
    }

    pub(super) fn effective_blur_enabled(&self) -> bool {
        self.model.config.effective_blur(self.battery_saver_active)
    }

    /// The saved theme with the blur as it should be right now, for menus and dialogs.
    pub(super) fn effective_theme(&self) -> ThemeConfig {
        ThemeConfig {
            blur_enabled: self.effective_blur_enabled(),
            ..self.model.config.theme.clone()
        }
    }

    pub(super) fn is_backdrop_active(&self) -> bool {
        self.model.config.dock.enabled
            && self.dock_window_visible
            && !self.dock_slid_hidden
            && !self.model.is_fullscreen_hidden
            && self.backdrop_shown
            && self.effective_blur_enabled()
    }

    /// Guarantees `backdrop_hwnd` is strictly below `dock_hwnd` in the TOPMOST Z-order band so
    /// the blur layer can NEVER float in front of `dock_hwnd` and blur the Dock icons.
    pub(super) fn ensure_backdrop_below_dock(&self) {
        if !self.is_backdrop_active()
            || self.dock_hwnd.0.is_null()
            || self.backdrop_hwnd.0.is_null()
        {
            return;
        }
        unsafe {
            if !IsWindowVisible(self.dock_hwnd).as_bool() {
                return;
            }
            let next_below = GetWindow(self.dock_hwnd, GW_HWNDNEXT).unwrap_or_default();
            if next_below == self.backdrop_hwnd {
                return;
            }
            let _ = SetWindowPos(
                self.dock_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW,
            );
            let _ = SetWindowPos(
                self.backdrop_hwnd,
                self.dock_hwnd,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW,
            );
        }
    }

    pub(super) fn cancel_backdrop_recreate(&mut self) {
        if self.backdrop_recreate_pending {
            unsafe {
                let _ = KillTimer(self.dock_hwnd, TIMER_BACKDROP_SETTLE_ID);
            }
            self.backdrop_recreate_pending = false;
            self.backdrop_recreate_force = false;
        }
    }

    pub(super) fn schedule_backdrop_zorder_settle(&mut self, delay_ms: u32) {
        if self.model.config.dock.enabled
            && !self.model.is_fullscreen_hidden
            && self.effective_blur_enabled()
        {
            self.backdrop_recreate_pending = true;
            unsafe {
                let _ = SetTimer(self.dock_hwnd, TIMER_BACKDROP_SETTLE_ID, delay_ms, None);
            }
        }
    }

    pub(super) fn schedule_backdrop_recreate(&mut self, delay_ms: u32) {
        if self.model.config.dock.enabled
            && !self.model.is_fullscreen_hidden
            && self.effective_blur_enabled()
        {
            self.backdrop_recreate_pending = true;
            self.backdrop_recreate_force = true;
            unsafe {
                let _ = SetTimer(self.dock_hwnd, TIMER_BACKDROP_SETTLE_ID, delay_ms, None);
            }
        }
    }

    pub(super) fn settle_backdrop_window(&mut self, force_recreate: bool) {
        if !self.is_backdrop_active()
            || self.overlay_w_px <= 0
            || self.overlay_h_px <= 0
            || self.last_pill_rect_dip.2 <= 1.0
            || self.last_pill_rect_dip.3 <= 1.0
        {
            return;
        }
        let backdrop_valid =
            !self.backdrop_hwnd.0.is_null() && unsafe { IsWindow(self.backdrop_hwnd).as_bool() };
        if self.composition_blur.is_some() && !force_recreate && backdrop_valid {
            // Avoid destroying and recreating WinRT Composition targets/brushes on ordinary
            // window transitions or Dock clicks (which leaks/churns GPU shader & visual memory).
            self.ensure_backdrop_below_dock();
            self.nudge_backdrop();
            return;
        }
        self.recreate_backdrop_window();
    }

    /// DWM keeps the last frame of a minimize animation in the host backdrop: the glass goes on
    /// showing a window that is gone. Only a move makes it read the desktop again, so the backdrop
    /// steps 1 px aside and comes back on the next settle tick.
    pub(super) fn nudge_backdrop(&mut self) {
        self.backdrop_nudged = !self.backdrop_nudged;
        let aside = i32::from(self.backdrop_nudged);
        // SAFETY: the caller checked that `backdrop_hwnd` is a live window of this thread.
        let moved = unsafe {
            SetWindowPos(
                self.backdrop_hwnd,
                HWND::default(),
                self.overlay_x_px + aside,
                self.overlay_y_px,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOREDRAW,
            )
        };
        if let Err(e) = moved {
            log_msg(
                LogLevel::Warn,
                "dock",
                &format!("Cannot refresh the backdrop: {e}"),
            );
        }
        if self.backdrop_nudged {
            self.schedule_backdrop_zorder_settle(BACKDROP_NUDGE_MS);
        }
    }

    pub(super) fn recreate_backdrop_window(&mut self) {
        if !self.is_backdrop_active()
            || self.overlay_w_px <= 0
            || self.overlay_h_px <= 0
            || self.last_pill_rect_dip.2 <= 1.0
            || self.last_pill_rect_dip.3 <= 1.0
        {
            return;
        }
        if self.composition_blur.is_some() {
            unsafe {
                let Ok(hinstance) = GetModuleHandleW(None) else {
                    return;
                };
                let Ok(new_hwnd) = CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP
                        | WS_EX_TOOLWINDOW
                        | WS_EX_NOACTIVATE
                        | WS_EX_TRANSPARENT
                        | WS_EX_TOPMOST,
                    w!("GlassShellBackdrop"),
                    w!(""),
                    WS_POPUP,
                    self.overlay_x_px,
                    self.overlay_y_px,
                    self.overlay_w_px,
                    self.overlay_h_px,
                    HWND::default(),
                    HMENU::default(),
                    hinstance,
                    None,
                ) else {
                    return;
                };
                let Ok(mut new_cb) = RoundedBlurBackdrop::new(
                    new_hwnd,
                    glass_core::SurfaceRole::DesktopChrome.blur_dip(),
                ) else {
                    let _ = DestroyWindow(new_hwnd);
                    return;
                };
                let (x_px, y_px, w_px, h_px, r_px) = compute_backdrop_pill_px(
                    self.last_pill_rect_dip,
                    self.effective_dock_radius_dip(self.last_pill_rect_dip.3),
                    self.dpi,
                );
                new_cb.set_dark(self.model.config.theme.dark_mode);
                new_cb.update_pill(x_px, y_px, w_px, h_px, r_px);
                let _ = SetWindowPos(
                    self.dock_hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW,
                );
                let _ = SetWindowPos(
                    new_hwnd,
                    self.dock_hwnd,
                    self.overlay_x_px,
                    self.overlay_y_px,
                    self.overlay_w_px,
                    self.overlay_h_px,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                let old_cb = self.composition_blur.replace(new_cb);
                let old_hwnd = std::mem::replace(&mut self.backdrop_hwnd, new_hwnd);
                // Keep the recreated full-overlay backdrop clipped to the active hit region.
                if let Some(rect) = self.last_hit_rgn_px {
                    apply_window_hit_region(new_hwnd, Some(rect));
                }
                drop(old_cb);
                if !old_hwnd.0.is_null() {
                    let _ = DestroyWindow(old_hwnd);
                }
                self.ensure_backdrop_below_dock();
            }
        } else {
            self.ensure_backdrop_below_dock();
            unsafe {
                let _ = InvalidateRect(self.backdrop_hwnd, None, false);
            }
        }
    }

    pub(super) fn effective_dock_radius_dip(&self, pill_h_dip: f32) -> f32 {
        let tokens = glass_gfx::DesignTokens::from_theme(&self.model.config.theme);
        tokens.radii.for_dock(
            self.model.config.theme.dock_sync_radius,
            self.model.config.dock.corner_radius,
            pill_h_dip,
        )
    }

    pub(super) fn sync_backdrop_window(
        &mut self,
        pill_left_dip: f32,
        pill_top_dip: f32,
        pill_w_dip: f32,
        pill_h_dip: f32,
    ) {
        if self.shell_suspended {
            return;
        }
        self.last_pill_rect_dip = (pill_left_dip, pill_top_dip, pill_w_dip, pill_h_dip);

        // Glass never stands alone: without a drawn Dock on top of it, it stays hidden.
        if !self.effective_blur_enabled()
            || !self.surface_drawn_once
            || !self.dock_window_visible
            || self.model.is_fullscreen_hidden
            || self.dock_slid_hidden
        {
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            }
            if self.backdrop_shown {
                self.backdrop_shown = false;
                unsafe {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
            self.cancel_backdrop_recreate();
            return;
        }

        let x = self.overlay_x_px + dip_to_px(pill_left_dip, self.dpi);
        let y = self.overlay_y_px + dip_to_px(pill_top_dip, self.dpi);
        let w = dip_to_px(pill_w_dip, self.dpi).max(4);
        let full_h = dip_to_px(pill_h_dip, self.dpi).max(4);
        let visible_h = (self.monitor_rect.bottom - y).min(full_h);
        if visible_h <= 2 {
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
            if let Some(ref mut cb) = self.composition_blur {
                cb.set_visible(false);
            } else if self.backdrop_shown {
                self.backdrop_shown = false;
                unsafe {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
            self.cancel_backdrop_recreate();
            return;
        }

        let h = visible_h;
        let radius_dip = self.effective_dock_radius_dip(pill_h_dip);
        if let Some(ref mut cb) = self.composition_blur {
            let was_shown = self.backdrop_shown;
            if !was_shown {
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
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOREDRAW,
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
            }
            let (x_px, y_px, w_px, h_px, r_px) =
                compute_backdrop_pill_px(self.last_pill_rect_dip, radius_dip, self.dpi);
            cb.set_dark(self.model.config.theme.dark_mode);
            cb.update_pill(x_px, y_px, w_px, h_px, r_px);
            if !was_shown {
                self.ensure_backdrop_below_dock();
            }
            return;
        }

        let radius_px = dip_to_px(radius_dip, self.dpi).max(0);
        let (inset_x, inset_y, needs_win10_rgn) =
            compute_backdrop_inset_for_os(radius_px, self.dpi, is_windows_11_or_newer());
        let bx = x + inset_x;
        let by = y + inset_y;
        let bw = w - inset_x * 2;
        let bh = h - inset_y * 2;
        if bw <= 2 || bh <= 2 {
            self.last_pill_rect_px = (0, 0, 0, 0);
            self.last_pill_radius_px = 0;
            if self.backdrop_shown {
                self.backdrop_shown = false;
                unsafe {
                    let _ = ShowWindow(self.backdrop_hwnd, SW_HIDE);
                }
            }
            self.cancel_backdrop_recreate();
            return;
        }

        if !self.backdrop_shown
            || (bx, by, bw, bh) != self.last_pill_rect_px
            || radius_px != self.last_pill_radius_px
        {
            let size_or_rad_changed = (bw, bh)
                != (self.last_pill_rect_px.2, self.last_pill_rect_px.3)
                || radius_px != self.last_pill_radius_px;
            if needs_win10_rgn && (!self.backdrop_shown || size_or_rad_changed) {
                if radius_px > 0 {
                    apply_rounded_window_region(self.backdrop_hwnd, bw, bh, radius_px);
                } else {
                    unsafe {
                        let _ = windows::Win32::Graphics::Gdi::SetWindowRgn(
                            self.backdrop_hwnd,
                            windows::Win32::Graphics::Gdi::HRGN::default(),
                            true,
                        );
                    }
                }
            }
            // The fallback blur window has no client pixels worth preserving. Let
            // WM_PAINT clear it as magnification moves and resizes the pill.
            let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOCOPYBITS;
            self.last_pill_rect_px = (bx, by, bw, bh);
            self.last_pill_radius_px = radius_px;
            self.backdrop_shown = true;
            unsafe {
                let _ = SetWindowPos(self.backdrop_hwnd, self.dock_hwnd, bx, by, bw, bh, flags);
            }
        }
    }
}
