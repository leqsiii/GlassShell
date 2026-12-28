//! The context menu of an item and its commands.

use super::*;

impl DockHostState {
    pub(super) fn prepare_context_menu(
        &mut self,
        x_dip: f32,
        y_dip: f32,
    ) -> (
        i32,
        i32,
        ThemeConfig,
        bool,
        Option<crate::model::DockItem>,
        Vec<PopoverEntry>,
    ) {
        if let Some(ref mut p) = self.preview {
            p.hide();
        }

        let hit_idx = if x_dip >= 0.0 {
            self.model.hit_test_context_item(x_dip, y_dip)
        } else {
            None
        };
        let hit_item = hit_idx.and_then(|i| self.model.items.get(i).cloned());

        let (anchor_x, anchor_y) = if let Some(ref item) = hit_item {
            let ax = self.overlay_x_px + dip_to_px(item.layout_cx, self.dpi);
            let dock_top_dip = if self.last_pill_rect_dip.2 > 1.0 {
                self.last_pill_rect_dip.1
            } else {
                px_to_dip(self.overlay_h_px, self.dpi)
                    - self.model.config.dock.bottom_margin
                    - (self.model.fit().icon_size + self.model.config.dock.padding_y * 2.0 + 4.0)
            };
            let hovered_icon_top_dip = (!item.is_separator() && item.layout_size > 1.0)
                .then_some(item.layout_bottom - item.layout_size);
            let ay_dip = compute_dock_menu_anchor_y_dip(dock_top_dip, hovered_icon_top_dip);
            let ay = self.overlay_y_px + dip_to_px(ay_dip, self.dpi);
            (ax, ay)
        } else {
            let mut pt = windows::Win32::Foundation::POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut pt);
            }
            // A disabled Dock never gets overlay bounds, so there is no top edge to clear.
            let dock_top_px = self.model.config.dock.enabled.then(|| {
                self.overlay_y_px
                    + dip_to_px(
                        if self.last_pill_rect_dip.2 > 1.0 {
                            self.last_pill_rect_dip.1
                        } else {
                            px_to_dip(self.overlay_h_px, self.dpi)
                                - self.model.config.dock.bottom_margin
                                - (self.model.fit().icon_size
                                    + self.model.config.dock.padding_y * 2.0
                                    + 4.0)
                        },
                        self.dpi,
                    )
            });
            let gap_px = dip_to_px(10.0, self.dpi);
            (
                pt.x,
                compute_dock_free_menu_anchor_y_px(pt.y, dock_top_px, gap_px),
            )
        };

        let theme = self.model.config.theme.clone();
        let lang = glass_win_shell::detect_os_lang(&self.model.config.general.language);

        // Menu 1 — `Start` (`Win+X`) & Menu 2 — `Launchpad`: share the exact same Win+X entries
        // and single command dispatcher (`is_winx = true`) so both menus stay 100% in sync.
        if let Some(ref item) = hit_item {
            if matches!(item.kind, DockItemKind::StartMenu) {
                let has_wt = find_windows_terminal_exe().is_some();
                let entries = build_start_winx_menu(lang, has_wt);
                return (anchor_x, anchor_y, theme, true, hit_item, entries);
            }
            if matches!(item.kind, DockItemKind::Launchpad) {
                let has_wt = find_windows_terminal_exe().is_some();
                let entries = build_launchpad_menu(lang, has_wt);
                return (anchor_x, anchor_y, theme, true, hit_item, entries);
            }
        }

        let mut entries = Vec::new();
        if let Some(ref item) = hit_item {
            match &item.kind {
                DockItemKind::Pinned { .. } => {
                    let has_real_path = dock_item_has_real_file_path(item);
                    if item.is_running() {
                        // Menu 4a — Running Pinned App
                        if item.windows.len() > 1 {
                            for (wi, w) in
                                item.windows.iter().take(MAX_WINDOW_MENU_ITEMS).enumerate()
                            {
                                let title = if w.title.trim().is_empty() {
                                    item.label.clone()
                                } else {
                                    menu_label(&w.title)
                                };
                                entries.push(PopoverEntry::action(
                                    CMD_ACTIVATE_WIN_BASE + wi,
                                    title,
                                    None,
                                    w.is_active,
                                    false,
                                ));
                            }
                            entries.push(PopoverEntry::action(
                                CMD_CLOSE_ALL_WINS,
                                format!(
                                    "{} ({})",
                                    lang.t("dock.close_all_windows"),
                                    item.windows.len()
                                ),
                                None,
                                false,
                                false,
                            ));
                            entries.push(PopoverEntry::Separator);
                        }
                        entries.push(PopoverEntry::action(
                            CMD_ACTIVATE,
                            lang.t("dock.show_minimize"),
                            None,
                            false,
                            false,
                        ));
                        let is_aot = item.primary_hwnd().is_some_and(is_window_topmost);
                        entries.push(PopoverEntry::action(
                            CMD_TOGGLE_ALWAYS_ON_TOP,
                            lang.t("dock.always_on_top"),
                            Some("Win+Ctrl+T"),
                            is_aot,
                            false,
                        ));
                        entries.push(PopoverEntry::action(
                            CMD_LAUNCH_NEW,
                            lang.t("dock.new_window"),
                            None,
                            false,
                            false,
                        ));
                        entries.push(PopoverEntry::action(
                            CMD_HIDE_TO_TRAY,
                            lang.t("dock.hide_to_tray"),
                            None,
                            false,
                            false,
                        ));
                        entries.push(PopoverEntry::Separator);
                        if has_real_path {
                            entries.push(PopoverEntry::action(
                                CMD_OPEN_LOCATION,
                                lang.t("lp.open_location"),
                                None,
                                false,
                                false,
                            ));
                            entries.push(PopoverEntry::action(
                                CMD_RUN_AS_ADMIN,
                                lang.t("lp.run_admin"),
                                None,
                                false,
                                false,
                            ));
                        }
                        entries.push(PopoverEntry::action(
                            CMD_PIN_TOGGLE,
                            lang.t("dock.remove_from_dock"),
                            None,
                            false,
                            false,
                        ));
                        entries.push(PopoverEntry::Separator);
                        entries.push(PopoverEntry::action(
                            CMD_CLOSE_WIN,
                            lang.t("dock.close_window"),
                            None,
                            false,
                            false,
                        ));
                        if dock_item_can_force_quit(item) {
                            entries.push(PopoverEntry::action(
                                CMD_FORCE_QUIT,
                                lang.t("dock.force_quit"),
                                None,
                                false,
                                true,
                            ));
                        }
                    } else {
                        // Menu 4b — Pinned Non-Running App
                        entries.push(PopoverEntry::action(
                            CMD_LAUNCH_NEW,
                            lang.t("common.open_verb"),
                            None,
                            false,
                            false,
                        ));
                        if has_real_path {
                            entries.push(PopoverEntry::action(
                                CMD_RUN_AS_ADMIN,
                                lang.t("lp.run_admin"),
                                None,
                                false,
                                false,
                            ));
                            entries.push(PopoverEntry::action(
                                CMD_OPEN_LOCATION,
                                lang.t("lp.open_location"),
                                None,
                                false,
                                false,
                            ));
                        }
                        entries.push(PopoverEntry::Separator);
                        entries.push(PopoverEntry::action(
                            CMD_PIN_TOGGLE,
                            lang.t("dock.remove_from_dock"),
                            None,
                            false,
                            true,
                        ));
                    }
                    return (anchor_x, anchor_y, theme, false, hit_item, entries);
                }
                DockItemKind::RunningApp { .. } => {
                    let has_real_path = dock_item_has_real_file_path(item);
                    if item.windows.len() > 1 {
                        for (wi, w) in item.windows.iter().take(MAX_WINDOW_MENU_ITEMS).enumerate() {
                            let title = if w.title.trim().is_empty() {
                                item.label.clone()
                            } else if w.title.chars().count() > 42 {
                                let mut s: String = w.title.chars().take(41).collect();
                                s.push('…');
                                s
                            } else {
                                w.title.clone()
                            };
                            entries.push(PopoverEntry::action(
                                CMD_ACTIVATE_WIN_BASE + wi,
                                title,
                                None,
                                w.is_active,
                                false,
                            ));
                        }
                        entries.push(PopoverEntry::action(
                            CMD_CLOSE_ALL_WINS,
                            format!(
                                "{} ({})",
                                lang.t("dock.close_all_windows"),
                                item.windows.len()
                            ),
                            None,
                            false,
                            false,
                        ));
                        entries.push(PopoverEntry::Separator);
                    }
                    entries.push(PopoverEntry::action(
                        CMD_ACTIVATE,
                        lang.t("dock.show_minimize"),
                        None,
                        false,
                        false,
                    ));
                    let is_aot = item.primary_hwnd().is_some_and(is_window_topmost);
                    entries.push(PopoverEntry::action(
                        CMD_TOGGLE_ALWAYS_ON_TOP,
                        lang.t("dock.always_on_top"),
                        Some("Win+Ctrl+T"),
                        is_aot,
                        false,
                    ));
                    if dock_item_executable_path(item).is_some() {
                        entries.push(PopoverEntry::action(
                            CMD_LAUNCH_NEW,
                            lang.t("dock.new_window"),
                            None,
                            false,
                            false,
                        ));
                    }
                    entries.push(PopoverEntry::action(
                        CMD_HIDE_TO_TRAY,
                        lang.t("dock.hide_to_tray"),
                        None,
                        false,
                        false,
                    ));
                    entries.push(PopoverEntry::Separator);
                    if has_real_path {
                        entries.push(PopoverEntry::action(
                            CMD_OPEN_LOCATION,
                            lang.t("lp.open_location"),
                            None,
                            false,
                            false,
                        ));
                        entries.push(PopoverEntry::action(
                            CMD_RUN_AS_ADMIN,
                            lang.t("lp.run_admin"),
                            None,
                            false,
                            false,
                        ));
                    }
                    entries.push(PopoverEntry::action(
                        CMD_PIN_TOGGLE,
                        lang.t("dock.keep_in_dock"),
                        None,
                        false,
                        false,
                    ));
                    entries.push(PopoverEntry::Separator);
                    entries.push(PopoverEntry::action(
                        CMD_CLOSE_WIN,
                        lang.t("dock.close_window"),
                        None,
                        false,
                        false,
                    ));
                    if dock_item_can_force_quit(item) {
                        entries.push(PopoverEntry::action(
                            CMD_FORCE_QUIT,
                            lang.t("dock.force_quit"),
                            None,
                            false,
                            true,
                        ));
                    }
                    return (anchor_x, anchor_y, theme, false, hit_item, entries);
                }
                DockItemKind::MinimizedWindow { .. } => {
                    let has_real_path = dock_item_has_real_file_path(item);
                    entries.push(PopoverEntry::action(
                        CMD_ACTIVATE,
                        lang.t("dock.restore_window"),
                        None,
                        false,
                        false,
                    ));
                    let is_aot = item.primary_hwnd().is_some_and(is_window_topmost);
                    entries.push(PopoverEntry::action(
                        CMD_TOGGLE_ALWAYS_ON_TOP,
                        lang.t("dock.always_on_top"),
                        Some("Win+Ctrl+T"),
                        is_aot,
                        false,
                    ));
                    entries.push(PopoverEntry::action(
                        CMD_HIDE_TO_TRAY,
                        lang.t("dock.hide_to_tray"),
                        None,
                        false,
                        false,
                    ));
                    if has_real_path {
                        entries.push(PopoverEntry::Separator);
                        entries.push(PopoverEntry::action(
                            CMD_OPEN_LOCATION,
                            lang.t("lp.open_location"),
                            None,
                            false,
                            false,
                        ));
                    }
                    entries.push(PopoverEntry::Separator);
                    entries.push(PopoverEntry::action(
                        CMD_CLOSE_WIN,
                        lang.t("dock.close_window"),
                        None,
                        false,
                        false,
                    ));
                    if dock_item_can_force_quit(item) {
                        entries.push(PopoverEntry::action(
                            CMD_FORCE_QUIT,
                            lang.t("dock.force_quit"),
                            None,
                            false,
                            true,
                        ));
                    }
                    return (anchor_x, anchor_y, theme, false, hit_item, entries);
                }
                DockItemKind::Search => {
                    // Menu 3 — `Spotlight`
                    return (
                        anchor_x,
                        anchor_y,
                        theme,
                        false,
                        hit_item,
                        build_spotlight_menu(lang),
                    );
                }
                DockItemKind::RecycleBin => {
                    entries.push(PopoverEntry::action(
                        CMD_ACTIVATE,
                        lang.t("dock.open_trash"),
                        None,
                        false,
                        false,
                    ));
                    entries.push(PopoverEntry::Separator);
                    entries.push(PopoverEntry::action(
                        CMD_EMPTY_RECYCLE_BIN,
                        lang.t("tb.empty_trash"),
                        None,
                        false,
                        true,
                    ));
                    return (anchor_x, anchor_y, theme, false, hit_item, entries);
                }
                _ => {}
            }
        }

        // Menu 5 — Dock Empty Space / Separator (`Visibility ▸`, `Hover Magnification`, `+ Add Item ▸`, ...)
        let on_separator = matches!(
            hit_item.as_ref().map(|i| &i.kind),
            Some(DockItemKind::UserSeparator { .. })
        );
        let vis_always =
            !self.model.config.dock.auto_hide && !self.model.config.dock.auto_hide_maximized;
        let vis_max =
            !self.model.config.dock.auto_hide && self.model.config.dock.auto_hide_maximized;
        let vis_auto = self.model.config.dock.auto_hide;
        let visibility_items = vec![
            PopoverEntry::action(
                CMD_VIS_ALWAYS,
                lang.t("dock.vis_always"),
                None,
                vis_always,
                false,
            ),
            PopoverEntry::action(
                CMD_VIS_MAXIMIZED,
                lang.t("dock.vis_maximized"),
                None,
                vis_max,
                false,
            ),
            PopoverEntry::action(
                CMD_VIS_AUTOHIDE,
                lang.t("dock.vis_auto"),
                None,
                vis_auto,
                false,
            ),
        ];
        let add_items = vec![
            PopoverEntry::action(
                CMD_ADD_START,
                lang.t("dock.start_menu"),
                None,
                self.model.config.dock.show_start_button,
                false,
            ),
            PopoverEntry::action(
                CMD_ADD_LAUNCHPAD,
                lang.t("set.launchpad_title"),
                None,
                self.model.config.dock.show_launchpad_button,
                false,
            ),
            PopoverEntry::action(
                CMD_ADD_SPOTLIGHT,
                "Spotlight",
                None,
                self.model.config.dock.show_search_button,
                false,
            ),
            PopoverEntry::action(
                CMD_ADD_SEPARATOR,
                lang.t("dock.separator"),
                None,
                false,
                false,
            ),
        ];
        let mag_on = self.model.config.dock.max_icon_size > self.model.config.dock.icon_size + 1.0;

        entries.push(PopoverEntry::submenu(
            lang.t("settings.dock_visibility"),
            visibility_items,
        ));
        entries.push(PopoverEntry::action(
            CMD_TOGGLE_MAGNIFICATION,
            lang.t("dock_cfg.magnification"),
            None,
            mag_on,
            false,
        ));
        entries.push(PopoverEntry::submenu(lang.t("dock.add_item"), add_items));
        if on_separator {
            entries.push(PopoverEntry::action(
                CMD_REMOVE_SEPARATOR,
                lang.t("dock.remove_sep"),
                None,
                false,
                true,
            ));
        }
        entries.push(PopoverEntry::action(
            CMD_OPEN_DOCK_SETTINGS,
            lang.t("dock.dock_settings"),
            None,
            false,
            false,
        ));
        entries.push(PopoverEntry::Separator);
        entries.push(PopoverEntry::action(
            CMD_OPEN_WIDGETS,
            lang.t("widgets.menu_open"),
            None,
            false,
            false,
        ));
        entries.push(PopoverEntry::action(
            CMD_SHOW_DESKTOP,
            lang.t("dock.show_desktop"),
            None,
            false,
            false,
        ));
        entries.push(PopoverEntry::Separator);
        entries.push(PopoverEntry::action(
            CMD_TOGGLE_TASKBAR,
            if self.taskbar_guard.is_hidden() {
                lang.t("dock.show_taskbar")
            } else {
                lang.t("dock.hide_taskbar")
            },
            None,
            false,
            false,
        ));
        entries.push(PopoverEntry::action(
            CMD_OPEN_SETTINGS,
            lang.t("dock.settings_menu"),
            None,
            false,
            false,
        ));
        entries.push(PopoverEntry::action(
            CMD_DISABLE_DOCK,
            if self.model.config.dock.enabled {
                lang.t("dock.disable_dock")
            } else {
                lang.t("dock.enable_dock")
            },
            None,
            false,
            self.model.config.dock.enabled,
        ));

        (anchor_x, anchor_y, theme, false, hit_item, entries)
    }

    /// Applies Dock-state-only context menu commands while returning any deferred `DockAction`
    /// so external callbacks and Win32 operations always execute after dropping the `HOST` borrow.
    pub(super) fn execute_menu_command_state_only(
        &mut self,
        cmd_id: usize,
        hit_item: Option<crate::model::DockItem>,
    ) -> Option<DockAction> {
        match cmd_id {
            CMD_PIN_TOGGLE => {
                let item = hit_item?;
                match item.kind {
                    DockItemKind::Pinned { path, args, aumid } => {
                        self.model.unpin_app_entry(&path, &args, aumid.as_deref());
                        trigger_haptic(HapticCue::Snap);
                        let cfg = self.model.config.clone();
                        self.refresh_windows();
                        Some(DockAction::ConfigChanged(cfg))
                    }
                    DockItemKind::RunningApp { ref exe_path } => {
                        let pin_opt = item
                            .primary_hwnd()
                            .and_then(|hwnd| item.windows.iter().find(|w| w.hwnd == hwnd))
                            .or_else(|| item.windows.first())
                            .map(|w| crate::model::resolve_canonical_window_app(w).2)
                            .filter(|p| !p.path.is_empty());
                        if let Some(pin) = pin_opt {
                            self.model.pin_app_entry(pin, None);
                        } else if !exe_path.is_empty() {
                            self.model.pin_app(item.label, exe_path.clone());
                        } else {
                            return None;
                        }
                        trigger_haptic(HapticCue::Snap);
                        let cfg = self.model.config.clone();
                        self.refresh_windows();
                        Some(DockAction::ConfigChanged(cfg))
                    }
                    _ => None,
                }
            }
            CMD_ADD_SEPARATOR => {
                let insert_after = hit_item.and_then(|item| {
                    if let DockItemKind::Pinned { path, args, aumid } = item.kind {
                        let probe = PinnedApp {
                            name: String::new(),
                            path,
                            args,
                            icon_path: None,
                            aumid,
                        };
                        self.model
                            .config
                            .dock
                            .pinned_apps
                            .iter()
                            .position(|p| crate::model::pinned_entries_match(p, &probe))
                    } else if let DockItemKind::UserSeparator { pinned_idx } = item.kind {
                        Some(pinned_idx)
                    } else {
                        None
                    }
                });
                apply_dock_add_item_cmd(&mut self.model.config, CMD_ADD_SEPARATOR, insert_after);
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                self.refresh_windows_inner(true);
                Some(DockAction::ConfigChanged(cfg))
            }
            CMD_REMOVE_SEPARATOR => {
                let item = hit_item?;
                if let DockItemKind::UserSeparator { pinned_idx } = item.kind {
                    self.model.remove_separator(pinned_idx);
                    let _ = self.model.config.save();
                    let cfg = self.model.config.clone();
                    self.refresh_windows_inner(true);
                    return Some(DockAction::ConfigChanged(cfg));
                }
                None
            }
            CMD_HIDE_TO_TRAY => {
                let item = hit_item?;
                let hwnd = item.primary_hwnd()?;
                if hide_window_to_tray(hwnd).is_some() {
                    self.refresh_windows_inner(true);
                    return Some(DockAction::TopBarRefresh);
                }
                None
            }
            CMD_DISABLE_DOCK => {
                let mut cfg = self.model.config.clone();
                cfg.dock.enabled = !cfg.dock.enabled;
                let _ = cfg.save();
                Some(DockAction::ConfigChanged(cfg))
            }
            CMD_TOGGLE_MAGNIFICATION => {
                let icon_sz = self.model.config.dock.icon_size;
                let mag_on = self.model.config.dock.max_icon_size > icon_sz + 1.0;
                self.model.config.dock.max_icon_size = if mag_on {
                    icon_sz
                } else {
                    (icon_sz * 1.48)
                        .round()
                        .clamp(icon_sz + 12.0, (icon_sz + 12.0).max(128.0))
                };
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                self.sync_overlay_bounds(false);
                self.render_step();
                Some(DockAction::ConfigChanged(cfg))
            }
            CMD_TOGGLE_TASKBAR => {
                let next = !self.taskbar_guard.is_hidden();
                self.taskbar_guard.set_hidden(next);
                self.model.config.dock.hide_windows_taskbar = next;
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                Some(DockAction::ConfigChanged(cfg))
            }
            CMD_TOGGLE_AUTOHIDE => {
                self.model.config.dock.auto_hide = !self.model.config.dock.auto_hide;
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                self.sync_bottom_appbar();
                self.evaluate_auto_hide();
                Some(DockAction::ConfigChanged(cfg))
            }
            CMD_REMOVE_SEARCH => {
                self.model.config.dock.show_search_button = false;
                let _ = self.model.config.save();
                let cfg = self.model.config.clone();
                self.refresh_windows();
                Some(DockAction::ConfigChanged(cfg))
            }
            _ => None,
        }
    }
}
