//! What a click in Settings does.

use super::*;
use crate::model::{current_usable_width_key, toggle_topbar_usable_width_for_key};

impl SettingsState {
    /// Saves the Spaces file and says how it went. `done` is the text of a success, if it needs one.
    pub(super) fn save_spaces(&mut self, done: Option<&'static str>) {
        let text = match self.spaces_store.save_atomic() {
            Ok(()) => done,
            Err(_) => Some("set.save_failed"),
        };
        if let Some(key) = text {
            self.status_msg = detect_os_lang(&self.config.general.language).t(key).into();
        }
    }

    pub(super) fn handle_click(&mut self, x: f32, y: f32) -> Option<DeferredAction> {
        let Some(act) = self
            .controls
            .iter()
            .find(|c| {
                x >= c.rect.left && x <= c.rect.right && y >= c.rect.top && y <= c.rect.bottom
            })
            .map(|c| c.action.clone())
        else {
            self.commit_usable_width_edit();
            self.search_focused = false;
            return None;
        };
        if !matches!(act, ControlAction::FocusTopBarUsableWidth) {
            self.commit_usable_width_edit();
        }
        if !matches!(
            act,
            ControlAction::FocusSearch | ControlAction::FocusTopBarUsableWidth
        ) {
            self.search_focused = false;
        }
        self.kb_nav = false;
        self.dispatch_action(act)
    }

    fn clean_up(&mut self, options: &CleanupOptions, done: &str) {
        let rep = perform_safe_cleanup(options, None);
        self.refresh_footprint();
        let freed = rep.bytes_freed as f64 / 1024.0;
        self.status_msg = match rep.failures.first() {
            Some(failure) => format!("{done}: {freed:.1} KB. {failure}"),
            None => format!("{done}: {freed:.1} KB"),
        };
    }

    pub(super) fn dispatch_action(&mut self, act: ControlAction) -> Option<DeferredAction> {
        let lang = detect_os_lang(&self.config.general.language);
        self.status_msg.clear();
        let mut live_notify: Option<(AppConfig, ConfigChangeSet)> = None;
        match act {
            ControlAction::FocusSearch => {
                self.search_focused = true;
                self.highlighted_setting = None;
            }
            ControlAction::SelectTab(t) => {
                let prev_tab = self.tab;
                self.tab = t;
                self.snap_scroll(0.0);
                self.search_query.clear();
                self.search_focused = false;
                self.usable_width_edit = None;
                self.search_selected_idx = 0;
                self.highlighted_setting = None;
                self.pending_scroll_to_setting = None;
                self.lang_dropdown_open = false;
                self.focus_idx = None;
                self.reset_tab_control_springs();
                self.start_tab_transition(prev_tab, t);
                if prev_tab == SettingsTab::Wallpaper && t != SettingsTab::Wallpaper {
                    self.evict_wallpaper_bitmaps();
                }
                if t == SettingsTab::Battery {
                    self.refresh_battery_preserve_draft();
                } else if t == SettingsTab::Performance {
                    self.hardware = detect_hardware_capabilities();
                    self.last_perf_poll = Some(Instant::now());
                } else if t == SettingsTab::Wallpaper {
                    self.refresh_wallpaper_tab();
                } else if t == SettingsTab::FootprintCleanup {
                    self.refresh_footprint();
                } else if t == SettingsTab::BackupRestore {
                    self.refresh_backups();
                } else if t == SettingsTab::UpdatesAbout {
                    self.update_history = load_update_history();
                }
            }
            ControlAction::JumpToSetting(t, setting_id) => {
                let prev_tab = self.tab;
                self.tab = t;
                self.snap_scroll(0.0);
                self.search_query.clear();
                self.search_focused = false;
                self.usable_width_edit = None;
                self.search_selected_idx = 0;
                self.draft_mgr.review_open = false;
                self.highlighted_setting = Some(setting_id);
                self.pending_scroll_to_setting = Some(setting_id);
                if tabs::is_advanced_appearance(setting_id) {
                    self.advanced_geometry_open = true;
                }
                self.lang_dropdown_open = false;
                self.focus_idx = None;
                self.reset_tab_control_springs();
                self.start_tab_transition(prev_tab, t);
                if prev_tab == SettingsTab::Wallpaper && t != SettingsTab::Wallpaper {
                    self.evict_wallpaper_bitmaps();
                }
                if t == SettingsTab::Battery {
                    self.refresh_battery_preserve_draft();
                } else if t == SettingsTab::Performance {
                    self.hardware = detect_hardware_capabilities();
                    self.last_perf_poll = Some(Instant::now());
                } else if t == SettingsTab::Wallpaper {
                    self.refresh_wallpaper_tab();
                } else if t == SettingsTab::FootprintCleanup {
                    self.refresh_footprint();
                } else if t == SettingsTab::BackupRestore {
                    self.refresh_backups();
                } else if t == SettingsTab::UpdatesAbout {
                    self.update_history = load_update_history();
                }
            }
            ControlAction::Nothing => {}
            ControlAction::ToggleFootprintList => {
                self.footprint_open = !self.footprint_open;
            }
            ControlAction::Close => self.request_close(),
            ControlAction::Minimize => {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                }
                return None;
            }
            ControlAction::ToggleMaximize => {
                let mon = monitor_from_cursor();
                if self.maximized {
                    if let Some((x, y, w_px, h_px)) = self.restore_rect_px.take() {
                        unsafe {
                            let _ = SetWindowPos(
                                self.hwnd,
                                HWND_TOPMOST,
                                x,
                                y,
                                w_px,
                                h_px,
                                SWP_NOZORDER,
                            );
                        }
                        self.w = w_px as f32 * 96.0 / self.dpi;
                        self.h = h_px as f32 * 96.0 / self.dpi;
                        let _ =
                            self.surface
                                .resize(w_px.max(1) as u32, h_px.max(1) as u32, self.dpi);
                    }
                    self.maximized = false;
                } else {
                    let mut rc = RECT::default();
                    if unsafe { GetWindowRect(self.hwnd, &mut rc).is_ok() } {
                        self.restore_rect_px =
                            Some((rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top));
                    }
                    let wx = mon.work_rect.left;
                    let wy = mon.work_rect.top;
                    let ww = mon.work_rect.right - mon.work_rect.left;
                    let wh = mon.work_rect.bottom - mon.work_rect.top;
                    unsafe {
                        let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, wx, wy, ww, wh, SWP_NOZORDER);
                    }
                    self.w = ww as f32 * 96.0 / self.dpi;
                    self.h = wh as f32 * 96.0 / self.dpi;
                    let _ = self
                        .surface
                        .resize(ww.max(1) as u32, wh.max(1) as u32, self.dpi);
                    self.maximized = true;
                }
            }
            ControlAction::ResetSection(tab) => {
                if self.config.general.confirm_destructive_actions {
                    return Some(DeferredAction::ResetSectionConfirm(tab));
                }
                reset_section_to_defaults(&mut self.config, &mut self.topbar_modules, tab);
                self.on_draft_mutated();
                self.status_msg = detect_os_lang(&self.config.general.language)
                    .t("settings.section_reset")
                    .into();
            }
            ControlAction::ApplyChanges => {
                self.start_async_apply();
                return None;
            }
            ControlAction::DiscardChanges => {
                if self.draft_mgr.apply_state != ApplyBarState::Applying {
                    let prev = self.draft_mgr.discard();
                    self.restore_snapshot(&prev);
                    self.status_msg = lang.t("set.changes_discarded").into();
                }
            }
            ControlAction::ToggleReviewChanges => {
                let snap = self.current_snapshot();
                if self.draft_mgr.is_dirty(&snap) {
                    self.draft_mgr.review_open = !self.draft_mgr.review_open;
                } else {
                    self.draft_mgr.review_open = false;
                }
            }
            ControlAction::CloseReviewChanges => {
                self.draft_mgr.review_open = false;
            }
            ControlAction::ApplyAndClose => {
                self.draft_mgr.close_confirm_open = false;
                self.draft_mgr.pending_close_after_apply = true;
                self.start_async_apply();
                return None;
            }
            ControlAction::DiscardAndClose => {
                let prev = self.draft_mgr.discard();
                self.restore_snapshot(&prev);
                self.closed = true;
                return None;
            }
            ControlAction::CancelClose => {
                self.draft_mgr.close_confirm_open = false;
                self.draft_mgr.pending_close_after_apply = false;
                self.stay();
                if let Some(give_up) = STAY_HANDLER.get() {
                    give_up();
                }
                if let Some(tab) = self.pending_tab.take() {
                    return self.dispatch_action(ControlAction::SelectTab(tab));
                }
            }
            ControlAction::ClearSearch => {
                self.search_query.clear();
                self.search_selected_idx = 0;
                self.scroll_y = 0.0;
            }
            ControlAction::ToggleLangDropdown => {
                self.lang_dropdown_open = !self.lang_dropdown_open;
            }
            ControlAction::SetLanguage(code) => {
                self.config.general.language = code;
                self.lang_dropdown_open = false;
                self.on_draft_mutated();
            }
            ControlAction::ToggleAutostart => {
                let next = !self.autostart_enabled;
                self.autostart_enabled = next;
                self.config.general.autostart = next;
                self.on_draft_mutated();
            }
            ControlAction::SetSplitLeft(screen) => {
                self.config.topbar.split_left = screen;
                self.on_draft_mutated();
            }
            ControlAction::SetSplitRight(screen) => {
                self.config.topbar.split_right = screen;
                self.on_draft_mutated();
            }
            ControlAction::SetSplitCenter(place) => {
                self.config.topbar.split_center = place;
                self.on_draft_mutated();
            }
            ControlAction::ToggleSystemTransparency => tabs::toggle_system_setting(true),
            ControlAction::ToggleSystemAnimations => tabs::toggle_system_setting(false),
            ControlAction::OpenSystemPage(target) => glass_win_shell::launch_app(target, ""),
            ControlAction::ToggleDesktopContextMenu => {
                self.desktop_context_menu_enabled = !self.desktop_context_menu_enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleSpotlight => {
                self.config.general.spotlight_enabled = !self.config.general.spotlight_enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleLaunchpad => {
                self.config.general.launchpad_enabled = !self.config.general.launchpad_enabled;
                self.on_draft_mutated();
            }
            ControlAction::SetWinKeyTarget(target) => {
                self.config.general.win_key_opens_menu = target.is_some();
                if let Some(target) = target {
                    self.config.general.win_key_target = target;
                }
                self.on_draft_mutated();
            }
            ControlAction::ToggleLayoutSwitchAssist => {
                self.config.general.layout_switch_assist =
                    !self.config.general.layout_switch_assist;
                self.on_draft_mutated();
            }
            ControlAction::ToggleConfirmDestructive => {
                self.config.general.confirm_destructive_actions =
                    !self.config.general.confirm_destructive_actions;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWidgetsEnabled => {
                self.config.widgets.enabled = !self.config.widgets.enabled;
                self.on_draft_mutated();
            }
            ControlAction::OpenWidgetGallery => {
                self.request_leave(|st| st.open_widget_gallery_requested = true);
            }
            ControlAction::OpenDataDir => {
                open_folder_in_explorer(&paths::current_paths().data_dir);
            }
            ControlAction::RunFirstRunSetup => {
                return Some(DeferredAction::RunFirstRunSetup);
            }
            ControlAction::ResetDefaults => {
                return Some(DeferredAction::ResetDefaults);
            }
            // Dock
            ControlAction::ToggleHideTaskbar => {
                self.config.dock.hide_windows_taskbar = !self.config.dock.hide_windows_taskbar;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWinTaskbarAutoHide => {
                self.win_taskbar.auto_hide = !self.win_taskbar.auto_hide;
                self.on_draft_mutated();
            }
            ControlAction::SetWinTaskbarAlignment(center) => {
                self.win_taskbar.alignment_center = center;
                self.on_draft_mutated();
            }
            ControlAction::SetWinTaskbarSearchMode(mode) => {
                self.win_taskbar.search_mode = mode.min(2);
                self.on_draft_mutated();
            }
            ControlAction::ToggleWinTaskbarTaskView => {
                self.win_taskbar.show_task_view = !self.win_taskbar.show_task_view;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWinTaskbarWidgets => {
                self.win_taskbar.show_widgets = !self.win_taskbar.show_widgets;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWinTaskbarSmallIcons => {
                self.win_taskbar.small_icons = !self.win_taskbar.small_icons;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWinTaskbarBadges => {
                self.win_taskbar.show_badges = !self.win_taskbar.show_badges;
                self.on_draft_mutated();
            }
            ControlAction::OpenWindowsTaskbarSettings => {
                open_windows_taskbar_settings();
            }
            ControlAction::ToggleDockEnabled => {
                self.config.dock.enabled = !self.config.dock.enabled;
                if !self.config.dock.enabled && !self.config.topbar.enabled {
                    self.config.general.spotlight_enabled = true;
                    self.status_msg = lang.t("set.last_bar_warning").into();
                }
                self.on_draft_mutated();
            }
            ControlAction::SetDockVisibility(vis) => {
                vis.apply_to_config(&mut self.config.dock);
                self.on_draft_mutated();
            }
            ControlAction::SetClockDateStyle(style) => {
                self.config.topbar.clock_date_style = style;
                self.on_draft_mutated();
            }
            ControlAction::SetDockGlint(style) => {
                self.config.dock.cursor_glint = style;
                self.on_draft_mutated();
            }
            ControlAction::SetTopBarStyle(style) => {
                style.apply_to_config(&mut self.config.topbar);
                self.on_draft_mutated();
            }
            ControlAction::ToggleAlwaysOnDesktop => {
                self.config.dock.always_show_on_desktop = !self.config.dock.always_show_on_desktop;
                self.on_draft_mutated();
            }
            ControlAction::ToggleAutoHideFs => {
                self.config.dock.auto_hide_fullscreen = !self.config.dock.auto_hide_fullscreen;
                self.on_draft_mutated();
            }
            ControlAction::ToggleDockReserveWorkArea => {
                self.config.dock.reserve_work_area = !self.config.dock.reserve_work_area;
                self.on_draft_mutated();
            }
            ControlAction::ToggleStartMenuSizeLock => {
                self.config.start_menu.size_locked = !self.config.start_menu.size_locked;
                self.on_draft_mutated();
            }
            ControlAction::ToggleStartMenuRecent => {
                self.config.start_menu.show_recent = !self.config.start_menu.show_recent;
                self.on_draft_mutated();
            }
            ControlAction::ToggleStartMenuDock => {
                self.config.start_menu.always_show_dock = !self.config.start_menu.always_show_dock;
                self.on_draft_mutated();
            }
            ControlAction::ToggleStartBtn => {
                self.config.dock.show_start_button = !self.config.dock.show_start_button;
                self.on_draft_mutated();
            }
            ControlAction::ToggleLaunchpadBtn => {
                self.config.dock.show_launchpad_button = !self.config.dock.show_launchpad_button;
                self.on_draft_mutated();
            }
            ControlAction::ToggleCalendarAndMin => {
                let next = !self.config.dock.show_minimized_windows;
                self.config.dock.show_minimized_windows = next;
                self.config.dock.show_calendar_tile = next;
                self.config.dock.show_right_section = next;
                self.on_draft_mutated();
            }
            // Previews
            ControlAction::TogglePreviews => {
                self.config.dock.show_window_previews = !self.config.dock.show_window_previews;
                self.on_draft_mutated();
            }
            ControlAction::TogglePreviewCompact => {
                self.config.dock.preview_compact_mode = !self.config.dock.preview_compact_mode;
                self.on_draft_mutated();
            }
            ControlAction::TogglePreviewMedia => {
                self.config.dock.preview_media_controls = !self.config.dock.preview_media_controls;
                self.on_draft_mutated();
            }
            // TopBar
            ControlAction::ToggleTopBar => {
                self.config.topbar.enabled = !self.config.topbar.enabled;
                if !self.config.dock.enabled && !self.config.topbar.enabled {
                    self.config.general.spotlight_enabled = true;
                    self.status_msg = lang.t("set.last_bar_warning").into();
                }
                self.on_draft_mutated();
            }
            ControlAction::ToggleReserveWorkArea => {
                self.config.topbar.reserve_work_area = !self.config.topbar.reserve_work_area;
                self.on_draft_mutated();
            }
            ControlAction::ToggleCursorLight => {
                self.config.topbar.cursor_light = !self.config.topbar.cursor_light;
                self.on_draft_mutated();
            }
            ControlAction::ToggleDesktopStrip => {
                self.config.topbar.show_desktop_strip = !self.config.topbar.show_desktop_strip;
                self.on_draft_mutated();
            }
            ControlAction::ToggleAdaptivePreserveBrightDark => {
                self.config.topbar.adaptive_preserve_bright_dark =
                    !self.config.topbar.adaptive_preserve_bright_dark;
                self.on_draft_mutated();
            }
            ControlAction::ToggleTopBarUsableWidth => {
                let key = current_usable_width_key(&self.config);
                let enabled = toggle_topbar_usable_width_for_key(&mut self.config, &key);
                if !enabled {
                    self.usable_width_edit = None;
                }
                self.on_draft_mutated();
            }
            ControlAction::FocusTopBarUsableWidth => {
                if self.usable_width_edit.is_none() {
                    let (min, max) = SliderKind::TopBarUsableWidth.effective_range(&self.config);
                    let key = current_usable_width_key(&self.config);
                    let cur = self
                        .config
                        .topbar
                        .usable_widths
                        .get(&key)
                        .map(|e| e.width)
                        .unwrap_or(glass_core::TOPBAR_USABLE_WIDTH_DEFAULT)
                        .clamp(min, max);
                    self.usable_width_edit = Some(format!("{:.0}", cur));
                    self.search_focused = false;
                    self.kb_nav = false;
                }
            }
            ControlAction::ToggleMediaToast => {
                let next = !self.config.notifications.media_toast;
                self.config.notifications.media_toast = next;
                self.config.media.show_track_toast = next;
                self.on_draft_mutated();
            }
            ControlAction::TogglePlayerVisualizer => {
                self.config.media.visualizer_in_player = !self.config.media.visualizer_in_player;
                self.on_draft_mutated();
            }
            ControlAction::ToggleTopbarVisualizer => {
                self.config.media.visualizer_in_topbar = !self.config.media.visualizer_in_topbar;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandVisualizer => {
                self.config.media.visualizer_in_island = !self.config.media.visualizer_in_island;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWidgetVisualizer => {
                self.config.media.visualizer_in_widget = !self.config.media.visualizer_in_widget;
                self.on_draft_mutated();
            }
            ControlAction::ToggleBannerVisualizer => {
                self.config.media.visualizer_in_banner = !self.config.media.visualizer_in_banner;
                self.on_draft_mutated();
            }
            ControlAction::ToggleVisualizerBeatBorder => {
                self.config.media.visualizer_beat_border =
                    !self.config.media.visualizer_beat_border;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandBeatGlow => {
                self.config.media.beat_border_in_island = !self.config.media.beat_border_in_island;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWidgetBeatGlow => {
                self.config.media.beat_border_in_widget = !self.config.media.beat_border_in_widget;
                self.on_draft_mutated();
            }
            ControlAction::SetBeatRimIntensity(level) => {
                self.config.media.beat_rim_intensity = level;
                self.on_draft_mutated();
            }
            ControlAction::ReplayAnimationPreview => {
                let target = if self.anim_preview_dir >= 0.0 {
                    0.0
                } else {
                    1.0
                };
                self.anim_preview_dir = if target > 0.5 { 1.0 } else { -1.0 };
                // Turned round from where it is, with its speed: a second click never jumps.
                let motion = self.motion_tokens();
                let open = target > 0.5;
                let presets = [
                    motion.snappy_preset(open),
                    motion.popover_preset(open),
                    motion.morph_preset(open),
                ];
                for (spring, config) in self.anim_preview_springs.iter_mut().zip(presets) {
                    spring.config = config;
                    if motion.enabled {
                        spring.set_target(target);
                    } else {
                        spring.snap(target);
                    }
                }
            }
            ControlAction::ToggleDockBeatBorder => {
                self.config.dock.visualizer_beat_border = !self.config.dock.visualizer_beat_border;
                self.on_draft_mutated();
            }
            ControlAction::ToggleGlobalMenu => {
                self.config.topbar.show_global_menu = !self.config.topbar.show_global_menu;
                self.on_draft_mutated();
            }
            ControlAction::ToggleGlassIsland => {
                self.config.topbar.glass_island_enabled = !self.config.topbar.glass_island_enabled;
                self.on_draft_mutated();
            }
            ControlAction::SetGlassIslandMode(mode) => {
                self.config.topbar.glass_island.mode = mode;
                self.on_draft_mutated();
            }
            ControlAction::SetIslandScreen(screen) => {
                self.config.topbar.glass_island.screen = screen;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandClickOnlyExpand => {
                self.config.topbar.glass_island.click_only_expand =
                    !self.config.topbar.glass_island.click_only_expand;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowMedia => {
                self.config.topbar.glass_island.show_media =
                    !self.config.topbar.glass_island.show_media;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowNotifications => {
                self.config.topbar.glass_island.show_notifications =
                    !self.config.topbar.glass_island.show_notifications;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowLayoutFlash => {
                self.config.topbar.glass_island.show_layout_flash =
                    !self.config.topbar.glass_island.show_layout_flash;
                self.on_draft_mutated();
            }
            ControlAction::ToggleLyrics => {
                self.config.media.lyrics_enabled = !self.config.media.lyrics_enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleLyricsWords => {
                self.config.media.lyrics_words = !self.config.media.lyrics_words;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowTimers => {
                self.config.topbar.glass_island.show_timers =
                    !self.config.topbar.glass_island.show_timers;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowCameraMic => {
                self.config.topbar.glass_island.show_camera_mic =
                    !self.config.topbar.glass_island.show_camera_mic;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowTransfers => {
                self.config.topbar.glass_island.show_transfers =
                    !self.config.topbar.glass_island.show_transfers;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowDevices => {
                self.config.topbar.glass_island.show_devices =
                    !self.config.topbar.glass_island.show_devices;
                self.on_draft_mutated();
            }
            ControlAction::ToggleIslandShowShelf => {
                self.config.topbar.glass_island.show_shelf =
                    !self.config.topbar.glass_island.show_shelf;
                self.on_draft_mutated();
            }
            ControlAction::ToggleClockCentered => {
                self.config.topbar.clock_centered = !self.config.topbar.clock_centered;
                self.topbar_modules
                    .sync_clock_centered(self.config.topbar.clock_centered);
                self.on_draft_mutated();
            }
            ControlAction::ToggleClock24h => {
                self.config.topbar.clock_24h = !self.config.topbar.clock_24h;
                self.on_draft_mutated();
            }
            ControlAction::ToggleClockSeconds => {
                self.config.topbar.clock_show_seconds = !self.config.topbar.clock_show_seconds;
                self.on_draft_mutated();
            }
            ControlAction::ToggleClockShowDate => {
                self.config.topbar.clock_show_date = !self.config.topbar.clock_show_date;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWeatherWidget => {
                self.config.topbar.weather.enabled = !self.config.topbar.weather.enabled;
                self.topbar_modules
                    .sync_weather_enabled(self.config.topbar.weather.enabled);
                self.on_draft_mutated();
            }
            ControlAction::ToggleWeatherFahrenheit => {
                self.config.topbar.weather.use_fahrenheit =
                    !self.config.topbar.weather.use_fahrenheit;
                self.on_draft_mutated();
            }
            ControlAction::ToggleDockSearchButton => {
                self.config.dock.show_search_button = !self.config.dock.show_search_button;
                self.on_draft_mutated();
            }
            ControlAction::SetDockMonitor(mode, idx) => {
                self.config.dock.monitor_mode = mode;
                self.config.dock.monitor_index = idx;
                self.on_draft_mutated();
            }
            ControlAction::SetTopBarMonitor(mode, idx) => {
                self.config.topbar.monitor_mode = mode;
                self.config.topbar.monitor_index = idx;
                self.on_draft_mutated();
            }
            ControlAction::SetStartMenuMonitor(mode, idx) => {
                self.config.start_menu.monitor_mode = mode;
                self.config.start_menu.monitor_index = idx;
                self.on_draft_mutated();
            }
            ControlAction::ToggleShowBattery => {
                self.config.topbar.show_battery = !self.config.topbar.show_battery;
                self.topbar_modules.set_mode(
                    TopBarModuleId::Battery.as_str(),
                    if self.config.topbar.show_battery {
                        ModuleVisibility::Show
                    } else {
                        ModuleVisibility::Hidden
                    },
                );
                self.on_draft_mutated();
            }
            ControlAction::SelectTopBarModule(idx) => {
                self.selected_module_idx = Some(idx);
            }
            ControlAction::SetTopBarModuleMode(idx, mode) => {
                if let Some(m) = self.topbar_modules.modules.get_mut(idx) {
                    m.mode = mode;
                    self.selected_module_idx = Some(idx);
                    self.sync_legacy_topbar_flags_from_modules();
                }
            }
            ControlAction::CycleTopBarModuleZone(idx) => {
                if let Some(m) = self.topbar_modules.modules.get_mut(idx) {
                    m.zone = m.zone.next();
                    self.selected_module_idx = Some(idx);
                    self.sync_legacy_topbar_flags_from_modules();
                }
            }
            ControlAction::ResetTopBarModulesDefault => {
                self.topbar_modules = glass_core::new_user_modules();
                self.selected_module_idx = None;
                self.sync_legacy_topbar_flags_from_modules();
                self.status_msg = lang.t("topbar.restore_default").into();
            }
            ControlAction::EnterTopBarEditMode => {
                self.request_leave(|st| st.enter_topbar_edit_requested = true);
            }
            // Appearance
            ControlAction::SetThemeMode(mode) => {
                let os_dark = is_windows_dark_theme_enabled();
                self.config.theme.set_mode(mode, os_dark);
                self.config.powertools.light_switch = mode == ThemeMode::Schedule;
                self.on_draft_mutated();
            }
            ControlAction::AdjustScheduleDayHour(delta) => {
                let cur = self.config.powertools.light_switch_day_hour as i8;
                self.config.powertools.light_switch_day_hour = (cur + delta).rem_euclid(24) as u8;
                self.on_draft_mutated();
            }
            ControlAction::AdjustScheduleNightHour(delta) => {
                let cur = self.config.powertools.light_switch_night_hour as i8;
                self.config.powertools.light_switch_night_hour = (cur + delta).rem_euclid(24) as u8;
                self.on_draft_mutated();
            }
            ControlAction::SetAccentColor(rgba) => {
                self.config.theme.accent_color = rgba;
                // Otherwise the next wallpaper would throw the choice away.
                self.config.wallpaper.auto_accent_from_wallpaper = false;
                self.on_draft_mutated();
            }
            ControlAction::OpenColorEditor => {
                return Some(DeferredAction::OpenColorEditor);
            }
            ControlAction::SetGlassPreset(preset) => {
                self.config.theme.set_glass_preset(preset);
                self.on_draft_mutated();
            }
            ControlAction::SetChromaticEdge(edge) => {
                self.config.theme.chromatic_edge = edge;
                self.on_draft_mutated();
            }
            ControlAction::SetVisualizerPalette(pal) => {
                self.config.media.visualizer_palette = pal;
                self.on_draft_mutated();
            }
            ControlAction::ToggleAdvancedGeometry => {
                self.advanced_geometry_open = !self.advanced_geometry_open;
            }
            ControlAction::SetUiDensity(d) => {
                self.config.theme.ui_density = d;
                self.on_draft_mutated();
            }
            ControlAction::SetCornerPreset(preset) => {
                self.config.theme.set_corner_preset(preset);
                self.on_draft_mutated();
            }
            ControlAction::ToggleDockSyncRadius => {
                self.config.theme.dock_sync_radius = !self.config.theme.dock_sync_radius;
                self.on_draft_mutated();
            }
            ControlAction::ToggleBlur => {
                self.config
                    .theme
                    .toggle_blur_choice(glass_core::PerformanceProfile::current());
                self.on_draft_mutated();
            }
            // Wallpaper Studio
            ControlAction::SetWallpaperMode(mode) => {
                self.config.wallpaper.mode = mode;
                // A picture mode shows the selected picture, so that is the one to apply.
                if mode != WallpaperMode::SolidColor
                    && self.config.wallpaper.active_wallpaper.is_empty()
                {
                    self.config.wallpaper.active_wallpaper = self.wp.selected_path.clone();
                }
                self.on_draft_mutated();
            }
            ControlAction::SetWallpaperFit(fit) => {
                self.config.wallpaper.fit = fit;
                self.on_draft_mutated();
            }
            ControlAction::SetWallpaperMonitor(idx) => {
                self.wp.selected_monitor_idx = idx.min(self.wp.monitors.len());
            }
            ControlAction::SetWallpaperFilter(filter) => {
                self.wp.filter = filter;
            }
            ControlAction::SelectWallpaperThumb(path) => {
                let is_double = self
                    .wp
                    .last_click_thumb
                    .as_ref()
                    .is_some_and(|(prev, ts)| prev == &path && ts.elapsed().as_millis() <= 450);
                self.wp.last_click_thumb = Some((path.clone(), Instant::now()));
                self.choose_wallpaper(&path);
                if is_double {
                    let monitor = self.selected_wallpaper_monitor();
                    self.spawn_wallpaper_apply(path, monitor);
                }
            }
            ControlAction::ExtractWallpaperAccent => {
                if !self.wp.selected_path.is_empty() {
                    return Some(DeferredAction::ExtractWallpaperAccentNow(
                        std::path::PathBuf::from(&self.wp.selected_path),
                    ));
                }
            }
            ControlAction::RestorePreviousWallpaper => self.spawn_wallpaper_restore(),
            ControlAction::OpenWallpaperSolidColorEditor => {
                return Some(DeferredAction::OpenWallpaperSolidColorEditor);
            }
            ControlAction::ImportWallpaperImages => {
                return Some(DeferredAction::ImportWallpaperImages);
            }
            ControlAction::ChooseSlideshowFolder => {
                return Some(DeferredAction::ChooseSlideshowFolder);
            }
            ControlAction::AddSlideshowFolder => {
                return Some(DeferredAction::AddSlideshowFolder);
            }
            ControlAction::SetSlideshowInterval(mins) => {
                self.config.wallpaper.slideshow_interval_mins = mins.clamp(1, 1440);
                self.on_draft_mutated();
            }
            ControlAction::ToggleSlideshowShuffle => {
                self.config.wallpaper.slideshow_shuffle = !self.config.wallpaper.slideshow_shuffle;
                self.on_draft_mutated();
            }
            ControlAction::ToggleSlideshowPauseBattery => {
                self.config.wallpaper.slideshow_pause_on_battery =
                    !self.config.wallpaper.slideshow_pause_on_battery;
                self.on_draft_mutated();
            }
            ControlAction::SlideshowPrevWallpaper => {
                let cands = list_slideshow_candidates(&self.config.wallpaper);
                if let Some(prev) = SlideshowScheduler::pick_prev(&cands, &self.wp.selected_path) {
                    self.wp.selected_path = prev.to_string_lossy().to_string();
                    self.spawn_wallpaper_hero_decode();
                    self.spawn_wallpaper_apply(prev, None);
                }
            }
            ControlAction::SlideshowNextWallpaper => {
                let cands = list_slideshow_candidates(&self.config.wallpaper);
                self.wp.shuffle_seed = self.wp.shuffle_seed.wrapping_add(1);
                if let Some(next) = SlideshowScheduler::pick_next(
                    &cands,
                    &self.wp.selected_path,
                    self.config.wallpaper.slideshow_shuffle,
                    self.wp.shuffle_seed,
                ) {
                    self.wp.selected_path = next.to_string_lossy().to_string();
                    self.spawn_wallpaper_hero_decode();
                    self.spawn_wallpaper_apply(next, None);
                }
            }
            ControlAction::ToggleWallpaperAutoAccent => {
                self.config.wallpaper.auto_accent_from_wallpaper =
                    !self.config.wallpaper.auto_accent_from_wallpaper;
                self.on_draft_mutated();
            }
            ControlAction::ClearDayWallpaper => {
                self.config.wallpaper.day_wallpaper.clear();
                self.on_draft_mutated();
            }
            ControlAction::ClearNightWallpaper => {
                self.config.wallpaper.night_wallpaper.clear();
                self.on_draft_mutated();
            }
            ControlAction::ClearWallpaperFxCache => {
                let freed = clear_wallpaper_caches();
                self.wp.fx_cache_bytes = wallpaper_fx_cache_bytes();
                self.wp.evict_bitmaps();
                self.spawn_wallpaper_decode_worker();
                self.status_msg = format!(
                    "{}: {:.1} KB",
                    lang.t("wp.clear_fx_cache"),
                    freed as f64 / 1024.0
                );
            }
            // Animations
            ControlAction::ToggleAnimations => {
                self.config.animations.enabled = !self.config.animations.enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleReducedMotion => {
                self.config.animations.reduced_motion = !self.config.animations.reduced_motion;
                self.on_draft_mutated();
            }
            ControlAction::ToggleRespectOsMotion => {
                self.config.animations.respect_os_reduced_motion =
                    !self.config.animations.respect_os_reduced_motion;
                self.on_draft_mutated();
            }
            ControlAction::ToggleCursorBlur => {
                self.config.animations.cursor_blur = !self.config.animations.cursor_blur;
                self.on_draft_mutated();
            }
            ControlAction::ToggleCursorBlurFullscreen => {
                self.config.animations.cursor_blur_fullscreen =
                    !self.config.animations.cursor_blur_fullscreen;
                self.on_draft_mutated();
            }
            ControlAction::ToggleHaptics => {
                self.config.general.haptics_enabled = !self.config.general.haptics_enabled;
                self.on_draft_mutated();
            }
            // Performance
            ControlAction::ToggleHardwareAccel => {
                self.config.performance.hardware_acceleration =
                    !self.config.performance.hardware_acceleration;
                self.on_draft_mutated();
                self.status_msg = lang.t("set.gpu_saved").into();
            }
            // Battery
            ControlAction::SetBatDisplayMode(mode) => {
                self.config.battery.set_display_mode(mode);
                self.on_draft_mutated();
            }
            ControlAction::ToggleBatColorize => {
                self.config.battery.colorize_icon = !self.config.battery.colorize_icon;
                self.on_draft_mutated();
            }
            ControlAction::SetPowerMode(mode) => {
                self.battery.power_mode = mode;
                self.on_draft_mutated();
            }
            ControlAction::GenerateBatteryReport => {
                if !self.battery_report_busy {
                    self.battery_report_busy = true;
                    self.status_msg = lang.t("set.generating_report").into();
                    let hwnd_raw = self.hwnd.0 as isize;
                    let alive = Arc::clone(&self.alive);
                    let gen = self.session_gen;
                    std::thread::spawn(move || {
                        let res = generate_and_open_battery_report();
                        if !alive.load(Ordering::Acquire) {
                            return;
                        }
                        if let Ok(mut g) = BATTERY_REPORT_MAILBOX.lock() {
                            *g = Some((gen, res));
                        }
                        if alive.load(Ordering::Acquire) {
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(hwnd_raw as *mut _),
                                    WM_APP_BATTERY_REPORT_DONE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    });
                }
            }
            ControlAction::OpenWinPowerSettings => {
                open_battery_settings();
            }
            // PowerTools
            ControlAction::TogglePtAlwaysOnTop => {
                self.config.powertools.always_on_top = !self.config.powertools.always_on_top;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtAwake => {
                self.config.powertools.awake = !self.config.powertools.awake;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtColorPicker => {
                self.config.powertools.color_picker = !self.config.powertools.color_picker;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtWindowHopper => {
                self.config.powertools.window_hopper = !self.config.powertools.window_hopper;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtPlainPaste => {
                self.config.powertools.plain_text_paste = !self.config.powertools.plain_text_paste;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtScreenRuler => {
                self.config.powertools.screen_ruler = !self.config.powertools.screen_ruler;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtFancyZones => {
                self.config.powertools.fancy_zones = !self.config.powertools.fancy_zones;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtPowerDisplay => {
                self.config.powertools.power_display = !self.config.powertools.power_display;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtGrabMove => {
                self.config.powertools.grab_and_move = !self.config.powertools.grab_and_move;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtClipboardHistory => {
                self.config.powertools.clipboard_history =
                    !self.config.powertools.clipboard_history;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtQuickLook => {
                self.config.powertools.quick_look = !self.config.powertools.quick_look;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtCenterWindow => {
                self.config.powertools.center_window = !self.config.powertools.center_window;
                self.on_draft_mutated();
            }
            ControlAction::TogglePtAltTab => {
                self.config.powertools.alt_tab_switcher = !self.config.powertools.alt_tab_switcher;
                self.on_draft_mutated();
            }
            ControlAction::TogglePauseClipboard5m => {
                let now_unix = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                if glass_win_shell::is_clipboard_paused() {
                    glass_win_shell::set_clipboard_paused_until_unix(None);
                    self.status_msg = detect_os_lang(&self.config.general.language)
                        .t("set.clip_resumed")
                        .into();
                } else {
                    glass_win_shell::set_clipboard_paused_until_unix(Some(
                        now_unix.saturating_add(300),
                    ));
                    self.status_msg = detect_os_lang(&self.config.general.language)
                        .t("set.clip_paused")
                        .into();
                }
            }
            ControlAction::OpenThemeScheduleLink => {
                let prev = self.tab;
                self.tab = SettingsTab::Appearance;
                self.config.theme.set_mode(
                    glass_core::ThemeMode::Schedule,
                    is_windows_dark_theme_enabled(),
                );
                self.config.powertools.light_switch = true;
                self.snap_scroll(0.0);
                self.start_tab_transition(prev, SettingsTab::Appearance);
                self.on_draft_mutated();
            }
            ControlAction::ToggleDevDiagnostics => {
                self.dev_diag_open = !self.dev_diag_open;
            }
            ControlAction::ClearClipboardHistory => {
                if self.config.general.confirm_destructive_actions {
                    return Some(DeferredAction::ClearClipboardHistoryConfirmed);
                }
                let _ = clear_clipboard_history();
                self.refresh_footprint();
                self.status_msg = lang.t("pt_cfg.clear_clipboard_done").into();
            }
            // Notifications & Privacy
            ControlAction::ToggleNotifications => {
                self.config.notifications.enabled = !self.config.notifications.enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleUpdateNotifs => {
                self.config.notifications.update_notifications =
                    !self.config.notifications.update_notifications;
                self.on_draft_mutated();
            }
            ControlAction::ToggleEarPause => {
                self.config.notifications.pause_on_ear_removal =
                    !self.config.notifications.pause_on_ear_removal;
                self.on_draft_mutated();
            }
            ControlAction::ToggleBatteryAlerts => {
                self.config.notifications.battery_alerts =
                    !self.config.notifications.battery_alerts;
                self.on_draft_mutated();
            }
            ControlAction::ToggleSounds => {
                self.config.notifications.sounds_enabled =
                    !self.config.notifications.sounds_enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWinNotifBridge => {
                self.config.notifications.windows_bridge_enabled =
                    !self.config.notifications.windows_bridge_enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleWinNotifBanners => {
                self.config.notifications.show_windows_banners =
                    !self.config.notifications.show_windows_banners;
                self.on_draft_mutated();
            }
            ControlAction::OpenChoices { anchor, items } => {
                return Some(DeferredAction::OpenChoices { anchor, items });
            }
            ControlAction::SetNotifBannerPosition(pos) => {
                self.config.notifications.banner_position = pos;
                self.on_draft_mutated();
            }
            ControlAction::ToggleLayoutFlash => {
                self.config.notifications.layout_flash_enabled =
                    !self.config.notifications.layout_flash_enabled;
                self.on_draft_mutated();
            }
            ControlAction::ToggleLayoutAlwaysOnTop => {
                self.config.notifications.layout_always_on_top =
                    !self.config.notifications.layout_always_on_top;
                self.on_draft_mutated();
            }
            ControlAction::ToggleSpacesInfo => {
                self.spaces_info_open = !self.spaces_info_open;
            }
            ControlAction::OpenWhatsNewPopup => {
                return Some(DeferredAction::ShowWhatsNewPopup);
            }
            ControlAction::CaptureSpace => {
                let next_id = self.spaces_store.next_id.max(1);
                let profile =
                    glass_win_shell::capture_current_space(next_id, format!("Space {next_id}"));
                if profile.slots.is_empty() {
                    self.status_msg = lang.t("spaces.empty_capture").into();
                } else if self
                    .spaces_store
                    .try_add_space(profile.name, profile.slots)
                    .is_some()
                {
                    self.save_spaces(Some("spaces.saved_ok"));
                } else {
                    self.status_msg = lang.t("spaces.limit_reached").into();
                }
            }
            ControlAction::OpenSpacesEditor(tpl_id) => {
                self.request_leave(|st| st.open_spaces_editor_requested = Some(tpl_id));
            }
            ControlAction::ToggleSpacesDragSnap => {
                self.spaces_store.drag_snap_enabled = !self.spaces_store.drag_snap_enabled;
                self.save_spaces(Some("spaces.saved_ok"));
            }
            ControlAction::SelectActiveSnapTemplate(id) => {
                if self.spaces_store.set_active_snap_template(id) {
                    self.save_spaces(Some("spaces.template_saved"));
                }
            }
            ControlAction::CreateSpaceFromTemplate(tpl_id) => {
                if let Some(tpl) = self
                    .spaces_store
                    .templates
                    .iter()
                    .find(|t| t.id == tpl_id)
                    .cloned()
                {
                    let next_id = self.spaces_store.next_id.max(1);
                    let mut profile = glass_win_shell::capture_current_space(
                        next_id,
                        format!("Space {next_id} · {}", tpl.name),
                    );
                    if profile.slots.is_empty() {
                        self.status_msg = lang.t("spaces.empty_capture").into();
                    } else {
                        profile.apply_template(&tpl);
                        if self
                            .spaces_store
                            .try_add_space(profile.name, profile.slots)
                            .is_some()
                        {
                            self.save_spaces(Some("spaces.saved_ok"));
                        } else {
                            self.status_msg = lang.t("spaces.limit_reached").into();
                        }
                    }
                }
            }
            ControlAction::ApplySpaceTemplate(space_id, tpl_id) => {
                if let Some(tpl) = self
                    .spaces_store
                    .templates
                    .iter()
                    .find(|t| t.id == tpl_id)
                    .cloned()
                {
                    if let Some(space) = self
                        .spaces_store
                        .spaces
                        .iter_mut()
                        .find(|s| s.id == space_id)
                    {
                        space.apply_template(&tpl);
                        self.save_spaces(Some("spaces.saved_ok"));
                    }
                }
            }
            ControlAction::DeleteSpaceTemplate(id) => {
                if self.spaces_store.remove_template(id) {
                    self.save_spaces(Some("spaces.template_saved"));
                }
            }
            ControlAction::ResetSpaceTemplates => {
                self.spaces_store.reset_default_templates();
                self.save_spaces(Some("spaces.templates_reset"));
            }
            ControlAction::RestoreSpace(id) => {
                if let Some(space) = self
                    .spaces_store
                    .spaces
                    .iter()
                    .find(|s| s.id == id)
                    .cloned()
                {
                    glass_win_shell::restore_space_layout_async(space);
                    self.status_msg = lang.t("spaces.restored_ok").into();
                }
            }
            ControlAction::DeleteSpace(id) => {
                if self.config.general.confirm_destructive_actions {
                    return Some(DeferredAction::DeleteSpaceConfirmed(id));
                }
                if self.spaces_store.remove_space(id) {
                    self.save_spaces(None);
                }
            }
            ControlAction::OpenWinNotifSettings => {
                // Without access the general page would not help: the switch is on another one.
                if glass_win_shell::current_notification_bridge_status()
                    == glass_win_shell::NotificationBridgeStatus::NeedsAccess
                {
                    glass_win_shell::open_notification_access_settings();
                } else {
                    glass_win_shell::open_notifications_settings();
                }
            }
            ControlAction::SendTestNotification => {
                return Some(DeferredAction::SendTestNotification);
            }
            ControlAction::SetLogLevel(lvl) => {
                self.config.privacy.log_level = lvl;
                self.on_draft_mutated();
            }
            ControlAction::ToggleDiagnosticMode => {
                self.config.privacy.diagnostic_mode = !self.config.privacy.diagnostic_mode;
                self.on_draft_mutated();
            }
            ControlAction::ExportDiagnostics => {
                return Some(DeferredAction::ExportDiagnostics(self.config.clone()));
            }
            ControlAction::CreateQuickBackup => match create_auto_backup(&self.config, "manual") {
                Ok(p) => {
                    self.refresh_backups();
                    self.status_msg = format!(
                        "{}: {}",
                        lang.t("bak.create_now"),
                        p.file_name().unwrap_or_default().to_string_lossy()
                    );
                }
                Err(e) => self.status_msg = e.to_string(),
            },
            ControlAction::ToggleAutoBackupBeforeUpdate => {
                let next = !self.config.backup.auto_backup_before_update;
                self.config.backup.auto_backup_before_update = next;
                self.config.updates.auto_backup_before_update = next;
                self.on_draft_mutated();
            }
            ControlAction::ExportBackupZip => {
                return Some(DeferredAction::ExportBackupZip(self.config.clone()));
            }
            ControlAction::ImportBackupFile => {
                return Some(DeferredAction::ImportBackupFile);
            }
            ControlAction::OpenBackupsDir => {
                let d = active_backups_dir(&self.config);
                let _ = fs::create_dir_all(&d);
                open_folder_in_explorer(&d);
            }
            ControlAction::RestoreLocalBackup(p) => {
                return Some(DeferredAction::RestoreLocalBackupModal(p));
            }
            ControlAction::DeleteLocalBackup(p) => {
                return Some(DeferredAction::DeleteLocalBackup(p));
            }
            // Footprint & Cleanup
            ControlAction::OpenFootprintPath(p) => {
                open_folder_in_explorer(&p);
            }
            ControlAction::ExportManifest => {
                return Some(DeferredAction::ExportManifest(self.manifest.clone()));
            }
            ControlAction::RemoveAutostartIntegration => {
                let failures = remove_all_registry_entries();
                let left = !failures.is_empty() && is_autostart_enabled();
                self.autostart_enabled = left;
                self.config.general.autostart = left;
                // Only this: the other edits stay a draft.
                let committed = &mut self.draft_mgr.committed;
                let before = committed.config.clone();
                committed.config.general.autostart = left;
                committed.system.autostart_enabled = left;
                let saved = committed.config.save();
                let next = committed.config.clone();
                self.refresh_footprint();
                self.on_draft_mutated();
                self.status_msg = match (failures.into_iter().next(), saved) {
                    (Some(failure), _) => failure,
                    (None, Ok(())) => lang.t("set.registry_removed").into(),
                    (None, Err(_)) => lang.t("set.save_failed").into(),
                };
                live_notify = Some((next.clone(), before.diff(&next)));
            }
            ControlAction::MigrateLegacyAppData => {
                let p = paths::current_paths();
                if let Some((legacy_dir, legacy_bytes)) =
                    paths::has_migratable_legacy_appdata(&p.data_dir)
                {
                    if sheets::show_legacy_migration_sheet(legacy_bytes, lang, &self.config.theme) {
                        match paths::migrate_and_cleanup_legacy_appdata(&legacy_dir, &p.data_dir) {
                            Ok(rep) => {
                                if rep.imported_config {
                                    self.config = AppConfig::load_or_create();
                                }
                                self.config.rebase_paths(&legacy_dir, &p.data_dir);
                                self.config.general.legacy_appdata_prompt_dismissed = true;
                                let saved = self.config.save();
                                self.reload_external_stores();
                                self.refresh_footprint();
                                let (cfg, diff) = self.sync_committed_from_current();
                                self.status_msg = match saved {
                                    Ok(()) => format!(
                                        "{} ({} files)",
                                        lang.t("sheet.legacy_migrate_btn"),
                                        rep.copied_files
                                    ),
                                    Err(e) => e,
                                };
                                live_notify = Some((cfg, diff));
                            }
                            Err(e) => {
                                self.status_msg = e;
                            }
                        }
                    }
                }
            }
            ControlAction::ClearCache => {
                let options = CleanupOptions {
                    clear_cache: true,
                    ..Default::default()
                };
                self.clean_up(&options, lang.t("fp.clear_cache"));
            }
            ControlAction::ClearLogs => {
                let options = CleanupOptions {
                    clear_logs: true,
                    ..Default::default()
                };
                self.clean_up(&options, lang.t("fp.clear_logs"));
            }
            ControlAction::ClearUpdates => {
                let options = CleanupOptions {
                    clear_updates: true,
                    ..Default::default()
                };
                self.clean_up(&options, lang.t("fp.clear_updates"));
            }
            ControlAction::CleanUninstall => {
                return Some(DeferredAction::CleanUninstall);
            }
            // Updates & About
            ControlAction::SetUpdateChannel(ch) => {
                self.config.updates.channel = ch;
                self.on_draft_mutated();
            }
            ControlAction::ToggleAutoCheckUpdates => {
                self.config.updates.auto_check = !self.config.updates.auto_check;
                self.on_draft_mutated();
            }
            ControlAction::CheckForUpdates => {
                if !matches!(
                    self.update_status,
                    UpdateUiStatus::Checking | UpdateUiStatus::Downloading { .. }
                ) {
                    self.update_status = UpdateUiStatus::Checking;
                    self.upd_spinner_phase = 0.0;
                    self.last_anim_tick = Some(Instant::now());
                    let upd_cfg = self.config.updates.clone();
                    let hwnd_raw = self.hwnd.0 as isize;
                    let alive = Arc::clone(&self.alive);
                    let gen = self.session_gen;
                    std::thread::spawn(move || {
                        let res = check_for_updates_sync(&upd_cfg);
                        if !alive.load(Ordering::Acquire) {
                            return;
                        }
                        if let Ok(mut g) = UPD_CHECK_MAILBOX.lock() {
                            *g = Some((gen, res));
                        }
                        if alive.load(Ordering::Acquire) {
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(hwnd_raw as *mut _),
                                    WM_APP_UPD_CHECK_DONE,
                                    WPARAM(0),
                                    LPARAM(0),
                                );
                            }
                        }
                    });
                }
            }
            ControlAction::DownloadAndStageUpdate => {
                if self.staged_install.is_some() {
                    self.closed = true;
                    return None;
                }
                if let Some(rel) = self.latest_release.clone() {
                    if !matches!(self.update_status, UpdateUiStatus::Downloading { .. }) {
                        self.update_status = UpdateUiStatus::Downloading {
                            downloaded: 0,
                            total: 0,
                        };
                        self.upd_spinner_phase = 0.0;
                        self.upd_progress_spring.snap(0.0);
                        self.last_anim_tick = Some(Instant::now());
                        let cfg_clone = self.config.clone();
                        let hwnd_raw = self.hwnd.0 as isize;
                        let alive = Arc::clone(&self.alive);
                        let gen = self.session_gen;
                        std::thread::spawn(move || {
                            let res = stage_portable_update(&rel, &cfg_clone, |dl, tot| {
                                if !alive.load(Ordering::Acquire) {
                                    return;
                                }
                                if let Ok(mut g) = UPD_PROGRESS_MAILBOX.lock() {
                                    *g = Some((gen, (dl, tot)));
                                }
                                if alive.load(Ordering::Acquire) {
                                    unsafe {
                                        let _ = PostMessageW(
                                            HWND(hwnd_raw as *mut _),
                                            WM_APP_UPD_PROGRESS,
                                            WPARAM(0),
                                            LPARAM(0),
                                        );
                                    }
                                }
                            });
                            if !alive.load(Ordering::Acquire) {
                                return;
                            }
                            if let Ok(mut g) = UPD_STAGE_MAILBOX.lock() {
                                *g = Some((gen, res));
                            }
                            if alive.load(Ordering::Acquire) {
                                unsafe {
                                    let _ = PostMessageW(
                                        HWND(hwnd_raw as *mut _),
                                        WM_APP_UPD_STAGE_DONE,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            }
                        });
                    }
                }
            }
            ControlAction::SkipLatestVersion => {
                if let Some(ref rel) = self.latest_release {
                    self.config.updates.skipped_version = rel.version.to_string();
                    self.draft_mgr.committed.config.updates.skipped_version =
                        rel.version.to_string();
                    let _ = self.draft_mgr.committed.config.save();
                    set_discovered_update(None);
                    self.status_msg = format!("v{} — {}", rel.version, lang.t("upd.skip_version"));
                }
            }
            ControlAction::OpenGitHubReleases => {
                open_url_in_browser(GITHUB_RELEASES_URL);
            }
            ControlAction::OpenStoreUpdates => {
                glass_win_shell::package::open_store_updates();
            }
            ControlAction::OpenChangelog => {
                let target = self
                    .latest_release
                    .as_ref()
                    .map(|r| r.html_url.as_str())
                    .filter(|u| u.starts_with("https://"))
                    .unwrap_or(GITHUB_CHANGELOG_URL);
                open_url_in_browser(target);
            }
            ControlAction::ReportBug => {
                let storage_mode = paths::current_paths().mode_label().to_string();
                std::thread::spawn(move || {
                    let specs = get_system_specs();
                    let os_summary = format!("{} {}", specs.os_name, specs.os_build);
                    let url = build_bug_report_url(os_summary.trim(), &storage_mode);
                    open_url_in_browser(&url);
                });
            }
            ControlAction::RequestFeature => {
                open_url_in_browser(GITHUB_FEATURE_REQUEST_URL);
            }
            ControlAction::OpenDonate => {
                open_url_in_browser(DONATE_URL);
            }
            ControlAction::OpenDiscussions => {
                open_url_in_browser(GITHUB_DISCUSSIONS_URL);
            }
        }
        if !self.closed {
            self.render();
        }
        live_notify.map(|(cfg, diff)| DeferredAction::NotifyLive(cfg, diff))
    }
}
