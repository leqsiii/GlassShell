//! Draft, saving and leaving.

use super::*;

impl SettingsState {
    pub(super) fn current_snapshot(&self) -> SettingsSnapshot {
        SettingsSnapshot {
            config: self.config.clone(),
            topbar_modules: self.topbar_modules.clone(),
            system: SystemDraft::from_full_state(
                self.autostart_enabled,
                self.desktop_context_menu_enabled,
                self.win_taskbar,
                &self.battery,
            ),
        }
    }

    pub(super) fn restore_snapshot(&mut self, snap: &SettingsSnapshot) {
        self.config = snap.config.clone();
        self.topbar_modules = snap.topbar_modules.clone();
        self.autostart_enabled = snap.system.autostart_enabled;
        self.desktop_context_menu_enabled = snap.system.desktop_context_menu_enabled;
        self.win_taskbar = snap.system.win_taskbar;
        snap.system.apply_to_battery(&mut self.battery);
        if !self.wp.selected_path.is_empty() {
            self.wp.selected_path = if self.config.wallpaper.active_wallpaper.is_empty() {
                self.wp.current_os.wallpaper_path.clone()
            } else {
                self.config.wallpaper.active_wallpaper.clone()
            };
            self.spawn_wallpaper_hero_decode();
        }
    }

    /// Re-reads the files kept outside `config.toml` after a restore or migration replaced them.
    pub(super) fn reload_external_stores(&mut self) {
        self.topbar_modules = TopBarModulesConfig::load_or_create();
        self.spaces_store = glass_core::SpacesStore::load();
        self.spaces_reloaded = true;
    }

    pub(super) fn sync_committed_from_current(&mut self) -> (AppConfig, ConfigChangeSet) {
        let prev_cfg = self.draft_mgr.committed.config.clone();
        let prev_mods = self.draft_mgr.committed.topbar_modules.clone();
        let snap = self.current_snapshot();
        let mut diff = prev_cfg.diff(&snap.config);
        // Spaces live in their own file, which the shell re-reads with PowerTools.
        diff.powertools |= std::mem::take(&mut self.spaces_reloaded);
        if prev_mods != snap.topbar_modules {
            diff.topbar_modules = true;
        }
        self.draft_mgr.commit_external(snap.clone());
        (snap.config, diff)
    }

    /// Takes over what a restore of `category` has saved. Unsaved edits of the other sections stay
    /// unsaved edits.
    pub(super) fn adopt_restored(
        &mut self,
        saved: AppConfig,
        category: BackupCategory,
    ) -> (AppConfig, ConfigChangeSet) {
        let mut committed = self.draft_mgr.committed.clone();
        let mut diff = committed.config.diff(&saved);
        if matches!(
            category,
            BackupCategory::All | BackupCategory::DockAndTopBar
        ) {
            self.topbar_modules = TopBarModulesConfig::load_or_create();
            diff.topbar_modules |= committed.topbar_modules != self.topbar_modules;
            committed.topbar_modules = self.topbar_modules.clone();
        }
        if matches!(
            category,
            BackupCategory::All | BackupCategory::PerformanceAndPowerTools
        ) {
            self.spaces_store = glass_core::SpacesStore::load();
            // Spaces live in their own file, which the shell re-reads with PowerTools.
            diff.powertools = true;
        }
        self.config = merge_restored_config(&self.config, &saved, category);
        committed.config = saved.clone();
        self.draft_mgr.commit_external(committed);
        self.on_draft_mutated();
        (saved, diff)
    }

    pub(super) fn on_draft_mutated(&mut self) {
        let lang = detect_os_lang(&self.config.general.language);
        let snap = self.current_snapshot();
        self.draft_mgr.sync_dirty_state(&snap, lang);
    }

    pub(super) fn settings_window_radius_dip(&self) -> f32 {
        DesignTokens::solid_window(&self.config.theme)
            .radii
            .window
            .clamp(6.0, R_WINDOW + 8.0)
    }

    pub(super) fn commit_usable_width_edit(&mut self) {
        let Some(buf) = self.usable_width_edit.take() else {
            return;
        };
        let Ok(parsed) = buf.trim().parse::<f32>() else {
            return;
        };
        let (min, max) = SliderKind::TopBarUsableWidth.effective_range(&self.config);
        let value = parsed.round().clamp(min, max);
        let cur = SliderKind::TopBarUsableWidth.read(&self.config, &self.battery);
        if (cur - value).abs() > 0.1 {
            let bat = &mut self.battery;
            SliderKind::TopBarUsableWidth.write(&mut self.config, bat, value);
            self.on_draft_mutated();
        }
    }

    pub(super) fn request_close(&mut self) {
        if self.closed {
            return;
        }
        self.pending_tab = None;
        if self.draft_mgr.apply_state == ApplyBarState::Applying {
            return;
        }
        self.stay();
        let snap = self.current_snapshot();
        if self.draft_mgr.is_dirty(&snap) {
            self.draft_mgr.close_confirm_open = true;
            self.draft_mgr.review_open = false;
        } else {
            self.closed = true;
        }
    }
    /// Closes at once without asking about unsaved edits (Xbox mode / shell suspension).
    /// When an apply is running the close waits for its result, so the live config stays in sync.
    /// Returns `true` when the close is handled, `false` when it must wait for the apply to end.
    pub(super) fn force_close(&mut self) -> bool {
        if self.draft_mgr.apply_state == ApplyBarState::Applying {
            self.pending_tab = None;
            self.forced_close = true;
            self.draft_mgr.close_confirm_open = false;
            self.draft_mgr.review_open = false;
            self.draft_mgr.pending_close_after_apply = false;
            return false;
        }
        self.forced_close = true;
        self.stay();
        self.pending_tab = None;
        self.draft_mgr.close_confirm_open = false;
        self.draft_mgr.review_open = false;
        self.draft_mgr.pending_close_after_apply = false;
        self.uninstall_requested = false;
        self.staged_install = None;
        self.closed = true;
        true
    }
    /// Closes the window to show something else. Unsaved edits get the same question as on closing;
    /// where to go is kept until the answer.
    pub(super) fn request_leave(&mut self, to: impl FnOnce(&mut Self)) {
        self.request_close();
        if self.closed || self.draft_mgr.close_confirm_open {
            to(self);
        }
    }

    /// The window is to be followed by the gallery, the bar editor or the layout editor.
    pub(super) fn leaving(&self) -> bool {
        self.open_widget_gallery_requested
            || self.enter_topbar_edit_requested
            || self.open_spaces_editor_requested.is_some()
    }

    pub(super) fn stay(&mut self) {
        self.open_widget_gallery_requested = false;
        self.enter_topbar_edit_requested = false;
        self.open_spaces_editor_requested = None;
    }

    pub(super) fn start_async_apply(&mut self) {
        struct WinApplyBackend;

        impl ApplyBackend for WinApplyBackend {
            fn save_config(&mut self, cfg: &AppConfig) -> Result<(), String> {
                cfg.save_transaction()
            }

            fn save_topbar_modules(&mut self, mods: &TopBarModulesConfig) -> Result<(), String> {
                mods.save_atomic()
            }

            fn set_autostart(&mut self, enabled: bool) -> Result<(), String> {
                set_autostart(enabled)?;
                let man = collect_system_footprint_full(
                    enabled,
                    glass_win_shell::has_app_registry_key(),
                    is_desktop_context_menu_enabled(),
                    None,
                );
                let _ = save_manifest(&man);
                Ok(())
            }

            fn set_desktop_context_menu(&mut self, enabled: bool) -> Result<(), String> {
                set_desktop_context_menu_enabled(enabled)?;
                let man = collect_system_footprint_full(
                    is_autostart_enabled(),
                    glass_win_shell::has_app_registry_key(),
                    enabled,
                    None,
                );
                let _ = save_manifest(&man);
                Ok(())
            }

            fn apply_windows_taskbar(
                &mut self,
                prev: &WindowsTaskbarSettings,
                next: &WindowsTaskbarSettings,
            ) -> Result<(), String> {
                apply_windows_taskbar_settings(prev, next)
            }

            fn set_power_mode(&mut self, mode: glass_win_shell::PowerMode) -> Result<(), String> {
                if set_power_mode(mode) {
                    Ok(())
                } else {
                    Err("power mode change failed".into())
                }
            }

            fn set_screen_timeout_dc(&mut self, min: u32) -> Result<(), String> {
                if set_screen_timeout_dc_minutes(min) {
                    Ok(())
                } else {
                    Err("screen timeout change failed".into())
                }
            }

            fn set_sleep_timeout_dc(&mut self, min: u32) -> Result<(), String> {
                if set_sleep_timeout_dc_minutes(min) {
                    Ok(())
                } else {
                    Err("sleep timeout change failed".into())
                }
            }

            fn set_battery_saver_threshold(&mut self, pct: u8) -> Result<(), String> {
                if set_battery_saver_threshold(pct) {
                    Ok(())
                } else {
                    Err("battery saver threshold change failed".into())
                }
            }

            fn apply_wallpaper(
                &mut self,
                prev: &WallpaperConfig,
                next: &WallpaperConfig,
            ) -> Result<(), String> {
                send_wallpaper(prev, next)
            }
        }

        let snap = self.current_snapshot();
        let Some(mut payload) = self.draft_mgr.begin_apply(&snap) else {
            return;
        };
        self.status_msg.clear();
        self.render();
        let hwnd_raw = self.hwnd.0 as isize;
        let alive = Arc::clone(&self.alive);
        let gen = self.session_gen;
        std::thread::spawn(move || {
            let mut backend = WinApplyBackend;
            let accent = take_wallpaper_accent(&mut payload);
            let res = execute_apply_transaction(&payload, &mut backend);
            if !alive.load(Ordering::Acquire) {
                return;
            }
            if let Ok(mut g) = APPLY_RESULT_MAILBOX.lock() {
                *g = Some((gen, res, accent));
            }
            if alive.load(Ordering::Acquire) {
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_APP_APPLY_DONE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        });
    }
}
