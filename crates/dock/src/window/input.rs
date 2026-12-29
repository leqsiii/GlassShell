//! Clicks and files dragged over the Dock.

use super::*;

impl DockHostState {
    pub(super) fn take_left_click_action(&mut self, x_dip: f32, y_dip: f32) -> DockClickAction {
        if let Some(idx) = self.model.hit_test_icon(x_dip, y_dip) {
            self.model.trigger_bounce(idx);
            self.mark_animating();

            let item = self.model.items[idx].clone();
            match &item.kind {
                DockItemKind::StartMenu => DockClickAction::StartMenu,
                DockItemKind::Launchpad => DockClickAction::Launchpad,
                DockItemKind::Search => DockClickAction::Search,
                DockItemKind::Calendar => DockClickAction::Calendar,
                DockItemKind::RecycleBin => DockClickAction::RecycleBin,
                DockItemKind::MinimizedWindow { hwnd, .. } => {
                    self.schedule_backdrop_zorder_settle(380);
                    DockClickAction::ActivateWindow(*hwnd)
                }
                DockItemKind::Pinned { path, args, .. } => {
                    self.schedule_backdrop_zorder_settle(380);
                    if item.windows.len() > 1 {
                        if let Some(pos) = item.windows.iter().position(|w| w.is_active) {
                            let next = &item.windows[(pos + 1) % item.windows.len()];
                            return DockClickAction::FocusWindow(next.hwnd);
                        }
                    }
                    if let Some(hwnd) = item.primary_hwnd() {
                        if item.is_active() {
                            self.capture_minimized_thumb_if_enabled(hwnd);
                        }
                        DockClickAction::ActivateWindow(hwnd)
                    } else {
                        DockClickAction::LaunchApp {
                            path: path.clone(),
                            args: args.clone(),
                        }
                    }
                }
                DockItemKind::RunningApp { .. } => {
                    if item.windows.len() > 1 {
                        if let Some(pos) = item.windows.iter().position(|w| w.is_active) {
                            let next = &item.windows[(pos + 1) % item.windows.len()];
                            self.schedule_backdrop_zorder_settle(380);
                            return DockClickAction::FocusWindow(next.hwnd);
                        }
                    }
                    if let Some(hwnd) = item.primary_hwnd() {
                        if item.is_active() {
                            self.capture_minimized_thumb_if_enabled(hwnd);
                        }
                        self.schedule_backdrop_zorder_settle(380);
                        DockClickAction::ActivateWindow(hwnd)
                    } else {
                        DockClickAction::None
                    }
                }
                DockItemKind::Separator | DockItemKind::UserSeparator { .. } => {
                    DockClickAction::None
                }
            }
        } else {
            DockClickAction::None
        }
    }

    pub(super) fn take_middle_click_action(&mut self, x_dip: f32, y_dip: f32) -> DockClickAction {
        if let Some(idx) = self.model.hit_test_context_item(x_dip, y_dip) {
            let item = self.model.items[idx].clone();
            match &item.kind {
                DockItemKind::Pinned { path, args, .. } => {
                    self.model.trigger_bounce(idx);
                    self.mark_animating();
                    DockClickAction::LaunchApp {
                        path: path.clone(),
                        args: args.clone(),
                    }
                }
                // Our own icon is Settings: a second copy of the shell would only exit.
                DockItemKind::RunningApp { .. } if dock_item_is_own(&item) => DockClickAction::None,
                DockItemKind::RunningApp { exe_path } => {
                    let target = item
                        .primary_hwnd()
                        .and_then(|hwnd| item.windows.iter().find(|w| w.hwnd == hwnd))
                        .or_else(|| item.windows.first())
                        .map(|w| crate::model::resolve_canonical_window_app(w).2);
                    if let Some(pin) = target {
                        if !pin.path.is_empty() {
                            self.model.trigger_bounce(idx);
                            self.mark_animating();
                            return DockClickAction::LaunchApp {
                                path: pin.path,
                                args: pin.args,
                            };
                        }
                    } else if !exe_path.is_empty() {
                        self.model.trigger_bounce(idx);
                        self.mark_animating();
                        return DockClickAction::LaunchApp {
                            path: exe_path.clone(),
                            args: String::new(),
                        };
                    }
                    DockClickAction::None
                }
                DockItemKind::RecycleBin => {
                    self.model.trigger_bounce(idx);
                    self.mark_animating();
                    DockClickAction::RecycleBin
                }
                _ => DockClickAction::None,
            }
        } else {
            DockClickAction::None
        }
    }

    pub(super) fn handle_drag_over_screen(&mut self, screen_x: i32) {
        self.drag_active = true;
        self.edge_revealed = true;
        self.cancel_pending_preview();
        if let Some(ref p) = self.preview {
            p.hide();
        }
        self.model.preview_visible = false;
        self.sync_overlay_bounds(true);
        self.evaluate_auto_hide();
        let x_dip = px_to_dip(screen_x - self.overlay_x_px, self.dpi);
        self.model.set_mouse_position(Some(x_dip));

        // Detect whether cursor is hovering directly over a Dock app icon during OLE drag
        let hit_item_idx = self.model.items.iter().enumerate().find_map(|(i, it)| {
            if it.is_separator() {
                return None;
            }
            let half = (it.layout_size * 0.50).max(18.0);
            ((x_dip - it.layout_cx).abs() <= half).then_some(i)
        });
        self.model.drop_target_item_idx = hit_item_idx;

        let hover_is_running_app = hit_item_idx
            .and_then(|i| self.model.items.get(i))
            .map(|it| {
                it.is_running()
                    || matches!(
                        it.kind,
                        DockItemKind::MinimizedWindow { .. }
                            | DockItemKind::Pinned { .. }
                            | DockItemKind::RunningApp { .. }
                    )
            })
            .unwrap_or(false);

        // Only show pin-insertion gap bar when NOT hovering squarely over a running app
        self.model.drop_hover_x = if hover_is_running_app {
            None
        } else {
            Some(x_dip)
        };

        if hit_item_idx != self.drag_hover_item_idx {
            self.drag_hover_item_idx = hit_item_idx;
            self.drag_hover_activated_idx = None;
            unsafe {
                let _ = KillTimer(self.dock_hwnd, TIMER_DRAG_ACTIVATE_ID);
            }
            if let Some(idx) = hit_item_idx {
                if let Some(it) = self.model.items.get(idx) {
                    let has_window = it.primary_hwnd().is_some()
                        || matches!(it.kind, DockItemKind::MinimizedWindow { .. });
                    if has_window {
                        unsafe {
                            let _ = SetTimer(
                                self.dock_hwnd,
                                TIMER_DRAG_ACTIVATE_ID,
                                DRAG_HOVER_ACTIVATE_MS,
                                None,
                            );
                        }
                    }
                }
            }
        }
        self.mark_animating();
    }

    pub(super) fn fire_drag_hover_activate(&mut self) {
        if !self.drag_active {
            return;
        }
        let Some(idx) = self.drag_hover_item_idx else {
            return;
        };
        if self.drag_hover_activated_idx == Some(idx) {
            return;
        }
        let Some(item) = self.model.items.get(idx).cloned() else {
            return;
        };
        let target_hwnd = match &item.kind {
            DockItemKind::MinimizedWindow { hwnd, .. } => Some(*hwnd),
            _ => item.primary_hwnd(),
        };
        if let Some(hwnd) = target_hwnd {
            self.drag_hover_activated_idx = Some(idx);
            self.model.trigger_bounce(idx);
            self.mark_animating();
            restore_and_focus_window(hwnd);
        }
    }

    pub(super) fn handle_drag_leave(&mut self) {
        self.drag_active = false;
        self.drag_hover_item_idx = None;
        self.drag_hover_activated_idx = None;
        self.model.drop_target_item_idx = None;
        self.model.drop_hover_x = None;
        self.model.set_mouse_position(None);
        unsafe {
            let _ = KillTimer(self.dock_hwnd, TIMER_DRAG_ACTIVATE_ID);
        }
        self.mark_animating();
        if self.model.config.dock.auto_hide || self.model.config.dock.auto_hide_maximized {
            let delay = self.model.config.dock.auto_hide_delay_ms.clamp(80, 1500);
            unsafe {
                let _ = SetTimer(self.dock_hwnd, TIMER_AUTOHIDE_ID, delay, None);
            }
        }
    }

    pub(super) fn handle_dropped_paths(&mut self, screen_x: i32, paths: Vec<String>) {
        self.drag_active = false;
        self.drag_state.on_drop();
        self.drag_hover_item_idx = None;
        self.drag_hover_activated_idx = None;
        unsafe {
            let _ = KillTimer(self.dock_hwnd, TIMER_DRAG_ACTIVATE_ID);
        }
        let x_dip = px_to_dip(screen_x - self.overlay_x_px, self.dpi);
        self.model.drop_hover_x = None;
        self.model.set_mouse_position(None);

        // If dropped directly onto an existing app icon with document/media/folder files
        // (i.e. not pinning a new .exe/.lnk shortcut), open those files directly in that app!
        let all_pin_shortcuts = !paths.is_empty()
            && paths.iter().all(|p| {
                let lower = p.to_ascii_lowercase();
                lower.ends_with(".exe") || lower.ends_with(".lnk") || lower.ends_with(".url")
            });

        let direct_hit_app = self.model.items.iter().enumerate().find_map(|(i, it)| {
            let half = (it.layout_size * 0.50).max(18.0);
            if (x_dip - it.layout_cx).abs() > half {
                return None;
            }
            match &it.kind {
                DockItemKind::Pinned { path, .. } if !path.is_empty() => Some((i, path.clone())),
                DockItemKind::RunningApp { exe_path } if !exe_path.is_empty() => {
                    Some((i, exe_path.clone()))
                }
                _ => None,
            }
        });

        if !all_pin_shortcuts {
            if let Some((idx, app_exe)) = direct_hit_app {
                self.model.trigger_bounce(idx);
                self.mark_animating();
                open_paths_with_app(&app_exe, &paths);
                if self.model.config.dock.auto_hide || self.model.config.dock.auto_hide_maximized {
                    let delay = self.model.config.dock.auto_hide_delay_ms.clamp(120, 1500);
                    unsafe {
                        let _ = SetTimer(self.dock_hwnd, TIMER_AUTOHIDE_ID, delay, None);
                    }
                }
                return;
            }
        }

        let mut insert_idx = self.model.drop_insert_pinned_index(x_dip);
        let pinned_before = self.model.config.dock.pinned_apps.clone();

        let mut added_any = false;
        let mut bounce_entries = Vec::new();
        for raw in paths {
            if let Some(resolved) = resolve_dropped_path(&raw) {
                let entry = PinnedApp {
                    name: resolved.name,
                    path: resolved.path,
                    args: resolved.args,
                    icon_path: resolved.icon_path,
                    aumid: resolved.aumid,
                };
                if self
                    .model
                    .pin_app_entry(entry.clone(), Some(insert_idx))
                    .is_some()
                {
                    added_any = true;
                    insert_idx += 1;
                    bounce_entries.push(entry);
                }
            }
        }

        if added_any {
            trigger_haptic(HapticCue::Snap);
            let cfg = self.model.config.clone();
            self.refresh_windows();
            // Bounce newly pinned icons for joyful macOS feedback!
            for be in &bounce_entries {
                if let Some(i) = self.model.items.iter().position(|it| {
                    matches!(
                        &it.kind,
                        DockItemKind::Pinned { path, args, aumid }
                            if crate::model::pinned_entries_match(
                                &PinnedApp {
                                    name: String::new(),
                                    path: path.clone(),
                                    args: args.clone(),
                                    icon_path: None,
                                    aumid: aumid.clone(),
                                },
                                be,
                            )
                    )
                }) {
                    self.model.trigger_bounce(i);
                }
            }
            self.mark_animating();
            (self.action_callback)(DockAction::ConfigChanged(cfg));
        } else {
            self.mark_animating();
            // An app that was pinned already may have got its icon from the shortcut.
            if self.model.config.dock.pinned_apps != pinned_before {
                let cfg = self.model.config.clone();
                (self.action_callback)(DockAction::ConfigChanged(cfg));
            }
        }

        if self.model.config.dock.auto_hide || self.model.config.dock.auto_hide_maximized {
            let delay = self.model.config.dock.auto_hide_delay_ms.clamp(120, 1500);
            unsafe {
                let _ = SetTimer(self.dock_hwnd, TIMER_AUTOHIDE_ID, delay, None);
            }
        }
    }
}
