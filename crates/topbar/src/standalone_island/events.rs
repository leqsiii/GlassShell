//! What the Island hears and when its cards end.

use super::*;

impl StandaloneState {
    pub(super) fn sync_external_snapshots(&mut self) {
        self.transfer_snap = if self.island_cfg.show_transfers {
            get_glass_island_transfer_snapshot()
        } else {
            None
        };
        let tgt = self
            .transfer_snap
            .as_ref()
            .and_then(|t| t.percent)
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        self.transfer_progress_s.set_target(tgt);
        self.shelf_items = if self.island_cfg.show_shelf {
            glass_island_shelf_items()
        } else {
            Vec::new()
        };
        self.bt_devices = if self.island_cfg.show_devices {
            get_glass_island_bt_devices_snapshot()
        } else {
            Vec::new()
        };
        if self.visible {
            self.queue_missing_shelf_icons();
        }
    }

    pub(super) fn queue_missing_shelf_icons(&mut self) {
        let mut to_fetch = Vec::new();
        for item in self.shelf_items.iter().take(MAX_SHELF_ICONS) {
            if !self.shelf_icons.contains_key(&item.path)
                && self.shelf_icons_pending.insert(item.path.clone())
            {
                to_fetch.push(item.path.clone());
            }
        }
        if to_fetch.is_empty() {
            return;
        }
        let target_hwnd = self.hwnd.0 as isize;
        let _ = std::thread::Builder::new()
            .name("glass-island-icons".into())
            .spawn(move || {
                for path in to_fetch {
                    let item = extract_icon_from_path(&path, 32);
                    if let Ok(mut q) = PENDING_SHELF_ICONS.lock() {
                        if q.len() >= MAX_SHELF_ICONS {
                            q.remove(0);
                        }
                        q.push((path, item));
                    }
                    // SAFETY: `IsWindow` guards against recycled or destroyed HWND.
                    unsafe {
                        let h = HWND(target_hwnd as *mut _);
                        if windows::Win32::UI::WindowsAndMessaging::IsWindow(h).as_bool() {
                            let _ = PostMessageW(h, WM_APP_ISLAND_SHELF_ICON, WPARAM(0), LPARAM(0));
                        }
                    }
                }
            });
    }

    pub(super) fn refresh_camera_async(&mut self) {
        if !self.island_cfg.show_camera_mic {
            self.cam_active = false;
            return;
        }
        if is_camera_event_driven_live() {
            let live = is_camera_in_use();
            CAM_ACTIVE.store(live, Ordering::Relaxed);
            self.cam_active = live;
            return;
        }
        self.cam_active = CAM_ACTIVE.load(Ordering::Relaxed);
        if !cam_probe_due(self.last_cam_probe) || CAM_IN_FLIGHT.swap(true, Ordering::AcqRel) {
            return;
        }
        self.last_cam_probe = Some(Instant::now());
        let _ = std::thread::Builder::new()
            .name("glass-island-cam".into())
            .spawn(|| {
                struct Guard;
                impl Drop for Guard {
                    fn drop(&mut self) {
                        CAM_IN_FLIGHT.store(false, Ordering::Release);
                    }
                }
                let _g = Guard;
                CAM_ACTIVE.store(is_camera_in_use(), Ordering::Relaxed);
            });
    }

    pub(super) fn maybe_fetch_artwork(&mut self) {
        let Some(ref m) = self.media else {
            self.art_key.clear();
            self.art_bitmap = None;
            self.swap.drop_cover();
            self.art_accent = None;
            return;
        };
        if !m.has_track() {
            self.art_key.clear();
            self.art_bitmap = None;
            self.swap.drop_cover();
            self.art_accent = None;
            return;
        }
        let key = format!("{}|{}|{}", m.source_app, m.title, m.artist);
        if self.art_key == key
            && (self.art_bitmap.is_some()
                || self
                    .art_retry_after
                    .map(|t| Instant::now() < t)
                    .unwrap_or(false))
        {
            return;
        }
        if ART_IN_FLIGHT.swap(true, Ordering::AcqRel) {
            return;
        }
        let target_hwnd = self.hwnd.0 as isize;
        let expected_source = m.source_app.clone();
        let expected_title = m.title.clone();
        self.art_key = key.clone();
        self.art_retry_after = Some(Instant::now() + Duration::from_secs(3));
        std::thread::spawn(move || {
            struct Guard;
            impl Drop for Guard {
                fn drop(&mut self) {
                    ART_IN_FLIGHT.store(false, Ordering::Release);
                }
            }
            let _g = Guard;
            if let Some(item) = query_primary_media_with_artwork() {
                if item.info.source_app == expected_source && item.info.title == expected_title {
                    if let Some(thumb) = item.thumbnail {
                        if let Ok(mut slot) = PENDING_ART.lock() {
                            *slot = Some((key, thumb));
                        }
                        unsafe {
                            let h = HWND(target_hwnd as *mut _);
                            if windows::Win32::UI::WindowsAndMessaging::IsWindow(h).as_bool() {
                                let _ =
                                    PostMessageW(h, WM_APP_ISLAND_ART_READY, WPARAM(0), LPARAM(0));
                            }
                        }
                    }
                }
            }
        });
    }

    pub(super) fn drain_events(&mut self) {
        self.island_cfg = current_glass_island_config();
        self.media = latest_glass_island_media();
        self.swap.follow(self.media.as_ref());
        let timer_snap = get_glass_island_timer_snapshot();
        let timer_changed = timer_snap != self.timer_snap;
        self.timer_snap = timer_snap;
        let transfer_snap = self.transfer_snap.clone();
        self.sync_external_snapshots();
        let transfer_changed = transfer_snap != self.transfer_snap;
        self.mic_active = self.island_cfg.show_camera_mic && crate::bar::shared_mic_active();
        self.refresh_camera_async();
        let events = drain_glass_island_events();
        let mut changed = !events.is_empty() || timer_changed || transfer_changed;
        // Following the cursor: an idle pill moves over before it shows something new.
        if changed
            && self.visible
            && self.island_cfg.screen == IslandScreen::All
            && matches!(self.view, IslandView::Resting)
            && monitor_from_cursor().work_rect != self.mon_rect
        {
            self.update_window_geometry();
        }
        for ev in events {
            match ev {
                IslandEvent::LayoutFlash { code } => {
                    // Smooth inline language switch inside Resting pill or Expanded header.
                    if let Some(clean) = sanitize_layout_tag(&code) {
                        self.layout_flash = Some((clean, Instant::now() + LAYOUT_FLASH_TTL));
                        self.layout_pill_s.set_target(1.0);
                    }
                }
                IslandEvent::HudToast(toast) => {
                    if matches!(self.view, IslandView::Expanded) {
                        self.show_notice(Notice::Message(toast), HUD_TTL);
                        continue;
                    }
                    if !matches!(self.view, IslandView::Expanded) {
                        let replaced = matches!(
                            self.view,
                            IslandView::HudToast(_)
                                | IslandView::BluetoothCard(_)
                                | IslandView::PowerCard(_)
                                | IslandView::LevelCard(_)
                        );
                        self.keep_note_for_later();
                        self.view = IslandView::HudToast(toast);
                        self.revert_at = Some(Instant::now() + HUD_TTL);
                        self.trigger_status_replace_pulse(replaced);
                    }
                }
                IslandEvent::DevicesUpdated => {
                    self.sync_external_snapshots();
                }
                // Fits the card to the new row count.
                IslandEvent::MixerUpdated => {
                    if self.mixer_open() {
                        self.retarget();
                    }
                }
                IslandEvent::BluetoothActivity(card) => {
                    self.bt_devices = get_glass_island_bt_devices_snapshot();
                    if self.island_cfg.show_devices && matches!(self.view, IslandView::Expanded) {
                        self.show_notice(Notice::Device(card), BT_CARD_TTL);
                        continue;
                    }
                    if self.island_cfg.show_devices && !matches!(self.view, IslandView::Expanded) {
                        let replaced = matches!(
                            self.view,
                            IslandView::HudToast(_)
                                | IslandView::BluetoothCard(_)
                                | IslandView::PowerCard(_)
                                | IslandView::LevelCard(_)
                        );
                        self.keep_note_for_later();
                        self.view = IslandView::BluetoothCard(card);
                        self.revert_at = Some(Instant::now() + BT_CARD_TTL);
                        self.trigger_status_replace_pulse(replaced);
                    }
                }
                IslandEvent::PowerActivity(card) => {
                    if self.island_cfg.show_devices && matches!(self.view, IslandView::Expanded) {
                        self.show_notice(Notice::Power(card), POWER_CARD_TTL);
                        continue;
                    }
                    if self.island_cfg.show_devices && !matches!(self.view, IslandView::Expanded) {
                        let replaced = matches!(
                            self.view,
                            IslandView::HudToast(_)
                                | IslandView::BluetoothCard(_)
                                | IslandView::PowerCard(_)
                                | IslandView::LevelCard(_)
                        );
                        self.keep_note_for_later();
                        self.view = IslandView::PowerCard(card);
                        self.revert_at = Some(Instant::now() + POWER_CARD_TTL);
                        self.trigger_status_replace_pulse(replaced);
                    }
                }
                IslandEvent::LevelActivity(card) => {
                    if matches!(self.view, IslandView::Expanded) {
                        self.show_notice(Notice::Level(card), LEVEL_CARD_TTL);
                        continue;
                    }
                    if !matches!(self.view, IslandView::Expanded) {
                        let same_kind = matches!(
                            &self.view,
                            IslandView::LevelCard(prev) if prev.is_brightness == card.is_brightness
                        );
                        let replaced = !same_kind
                            && matches!(
                                self.view,
                                IslandView::HudToast(_)
                                    | IslandView::BluetoothCard(_)
                                    | IslandView::PowerCard(_)
                                    | IslandView::LevelCard(_)
                            );
                        let target_lvl = if card.muted {
                            0.0
                        } else {
                            card.level.clamp(0.0, 1.0)
                        };
                        if !same_kind {
                            self.level_s.snap(target_lvl);
                        } else {
                            self.level_s.set_target(target_lvl);
                        }
                        self.keep_note_for_later();
                        self.view = IslandView::LevelCard(card);
                        self.revert_at = Some(Instant::now() + LEVEL_CARD_TTL);
                        if replaced {
                            self.trigger_status_replace_pulse(true);
                        }
                    }
                }
                IslandEvent::TransferUpdated | IslandEvent::ShelfUpdated => {
                    self.sync_external_snapshots();
                }
                IslandEvent::Notification {
                    id,
                    app_name,
                    title,
                    body,
                } => {
                    let note = IslandNote {
                        id,
                        app_name,
                        title,
                        body,
                    };
                    // An open list already shows it: queueing a card for later would repeat it.
                    let listed = matches!(self.view, IslandView::Expanded)
                        && self.active_tab == IslandTab::Notifications;
                    if matches!(self.view, IslandView::Resting | IslandView::HoverPeek)
                        && self.notes.is_empty()
                    {
                        self.present_note(note);
                    } else if !listed {
                        self.notes.push(note);
                        self.notice.hurry(self.notes.dwell(NOTIF_TTL));
                        // The card on screen makes way sooner, unless the pointer is holding it.
                        if matches!(self.view, IslandView::Notification { .. }) {
                            let soon = Instant::now() + self.notes.dwell(NOTIF_TTL);
                            self.revert_at = self.revert_at.map(|at| at.min(soon));
                        }
                    }
                }
                IslandEvent::MediaUpdate { track_changed } => {
                    self.maybe_fetch_artwork();
                    if self.island_cfg.show_media
                        && track_changed
                        && self
                            .media
                            .as_ref()
                            .map(|m| m.is_playing && m.has_track())
                            .unwrap_or(false)
                        && matches!(self.view, IslandView::Resting | IslandView::HoverPeek)
                    {
                        self.view = IslandView::HoverPeek;
                        self.hover_leave_at = None;
                        self.revert_at = Some(Instant::now() + MEDIA_GLANCE_TTL);
                    }
                }
            }
        }
        if (glass_island_dock_clearance() - self.last_dock_clear).abs() > 0.5 && self.visible {
            self.update_window_geometry();
            changed = true;
        }
        if changed && self.visible {
            self.retarget();
            if !self.animating {
                self.render();
            }
            self.report_obstacle();
        } else if self.visible {
            self.sync_timers();
        }
    }

    pub(super) fn check_deadlines(&mut self) -> bool {
        let now = Instant::now();
        let mut changed = false;
        if let Some((_, exp)) = self.layout_flash {
            if now >= exp {
                self.layout_flash = None;
                self.layout_pill_s.set_target(0.0);
                changed = true;
            }
        }
        if let Some(leave) = self.hover_leave_at {
            if now >= leave {
                self.hover_leave_at = None;
                if !self.hovered && matches!(self.view, IslandView::HoverPeek) {
                    self.view = IslandView::Resting;
                    changed = true;
                }
            }
        }
        if let Some(at) = self.revert_at {
            if now >= at {
                self.revert_at = None;
                if !self.hovered && !matches!(self.view, IslandView::Resting) {
                    self.view = IslandView::Resting;
                    changed = true;
                }
            }
        }
        if matches!(self.view, IslandView::Expanded) {
            let held = self.hover_action == Some(NotchHitAction::OpenNotice);
            if self.notice.advance(held, NOTIF_TTL, &mut self.notes) {
                self.retarget();
                changed = true;
            }
        }
        if matches!(self.view, IslandView::Resting) {
            if let Some(note) = self.notes.pop() {
                self.present_note(note);
                changed = true;
            }
        }
        if changed {
            self.retarget();
        }
        changed
    }

    /// Something came in while the Island is open. The Sound page shows levels itself.
    fn show_notice(&mut self, notice: Notice, stay: Duration) {
        if matches!(notice, Notice::Level(_)) && self.active_tab == IslandTab::Mixer {
            return;
        }
        self.notice.show(notice, stay, &mut self.notes);
        self.retarget();
    }

    pub(super) fn present_note(&mut self, note: IslandNote) {
        self.view = IslandView::Notification {
            id: note.id,
            app_name: note.app_name,
            title: note.title,
            body: note.body,
        };
        self.revert_at = Some(Instant::now() + self.notes.dwell(NOTIF_TTL));
    }

    pub(super) fn keep_note_for_later(&mut self) {
        if let IslandView::Notification {
            id,
            app_name,
            title,
            body,
        } = &self.view
        {
            self.notes.resume_later(IslandNote {
                id: *id,
                app_name: app_name.clone(),
                title: title.clone(),
                body: body.clone(),
            });
        }
    }
}
