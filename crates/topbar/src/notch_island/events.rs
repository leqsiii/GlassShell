//! What the Island hears and when its cards end.

use super::*;

impl NotchIsland {
    pub fn sync_external_snapshots(&mut self) {
        self.transfer_snap = if self.show_transfers {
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
        self.shelf_items = if self.show_shelf {
            glass_island_shelf_items()
        } else {
            Vec::new()
        };
        self.bt_devices = if self.show_devices {
            get_glass_island_bt_devices_snapshot()
        } else {
            Vec::new()
        };
    }

    /// Returns milliseconds until the next revert/hover-leave deadline so TopBar can arm a
    /// single one-shot Win32 timer instead of running the display-synced loop while stationary.
    pub fn next_deadline_ms(&self) -> Option<u32> {
        let now = Instant::now();
        let layout_at = self.layout_flash.as_ref().map(|(_, t)| *t);
        // Tick once per second strictly while Expanded Home is visible & media plays (0% CPU at idle).
        let seek_tick = if self.has_active_media
            && matches!(self.view, NotchView::Expanded)
            && self.active_tab == IslandTab::Home
        {
            Some(now + Duration::from_secs(1))
        } else {
            None
        };
        let waiting_note =
            (matches!(self.view, NotchView::Resting) && !self.notes.is_empty()).then_some(now);
        let notice = if self.is_expanded() {
            self.notice.deadline(&self.notes)
        } else {
            None
        };
        let earliest = [
            self.revert_at,
            notice,
            self.hover_leave_at,
            layout_at,
            seek_tick,
            waiting_note,
        ]
        .into_iter()
        .flatten()
        .min()?;
        let rem = earliest.saturating_duration_since(now).as_millis() as u32;
        Some(rem.clamp(20, 35_000))
    }

    /// Processes any elapsed revert/hover-leave/layout-flash deadlines (called from `WM_TIMER` & `step()`).
    /// Returns `true` if the notch changed target state and needs animation.
    pub fn check_deadlines(&mut self) -> bool {
        let now = Instant::now();
        let mut changed = false;
        if let Some((_, exp)) = self.layout_flash {
            if now >= exp {
                self.layout_flash = None;
                self.layout_pill_s.set_target(0.0);
                changed = true;
            }
        }
        if let Some(leave_at) = self.hover_leave_at {
            if now >= leave_at {
                self.hover_leave_at = None;
                if !self.hovered && matches!(self.view, NotchView::HoverPeek) {
                    self.view = NotchView::Resting;
                    self.retarget();
                    changed = true;
                }
            }
        }
        if let Some(at) = self.revert_at {
            if now >= at {
                self.revert_at = None;
                if !self.hovered && !matches!(self.view, NotchView::Resting) {
                    self.view = NotchView::Resting;
                    self.retarget();
                    changed = true;
                }
            }
        }
        if self.is_expanded() {
            let held = self.hover_action == Some(NotchHitAction::OpenNotice);
            if self.notice.advance(held, NOTIF_TTL, &mut self.notes) {
                self.retarget();
                changed = true;
            }
        }
        if matches!(self.view, NotchView::Resting) {
            if let Some(note) = self.notes.pop() {
                let was_open = self.ext_h.value > 4.0;
                self.present_note(note);
                self.trigger_status_replace_pulse(was_open);
                changed = true;
            }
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
        self.view = NotchView::Notification {
            id: note.id,
            app_name: note.app_name,
            title: note.title,
            body: note.body,
        };
        self.revert_at = Some(Instant::now() + self.notes.dwell(NOTIF_TTL));
        self.retarget();
    }

    pub(super) fn keep_note_for_later(&mut self) {
        if let NotchView::Notification {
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

    pub fn handle_event(&mut self, ev: IslandEvent, media: Option<&MediaTrackInfo>) -> bool {
        match ev {
            IslandEvent::LayoutFlash { code } => {
                // Smooth inline language switch inside Resting trigger or Expanded header
                // (never replaces the Island with a separate detached popup pill).
                if let Some(clean) = sanitize_layout_tag(&code) {
                    self.layout_flash = Some((clean, Instant::now() + LAYOUT_FLASH_TTL));
                    self.layout_pill_s.set_target(1.0);
                    return true;
                }
            }
            IslandEvent::HudToast(toast) => {
                if matches!(self.view, NotchView::Expanded) {
                    self.show_notice(Notice::Message(toast), HUD_TTL);
                    return true;
                }
                if !matches!(self.view, NotchView::Expanded) {
                    let was_open = self.ext_h.value > 4.0;
                    self.keep_note_for_later();
                    self.view = NotchView::HudToast(toast);
                    self.revert_at = Some(Instant::now() + HUD_TTL);
                    self.retarget();
                    self.trigger_status_replace_pulse(was_open);
                    return true;
                }
            }
            IslandEvent::DevicesUpdated => {
                self.sync_external_snapshots();
                return true;
            }
            IslandEvent::MixerUpdated => {
                if !self.mixer_open() {
                    return false;
                }
                self.retarget();
                return true;
            }
            IslandEvent::BluetoothActivity(card) => {
                self.bt_devices = get_glass_island_bt_devices_snapshot();
                if self.show_devices && matches!(self.view, NotchView::Expanded) {
                    self.show_notice(Notice::Device(card), BT_CARD_TTL);
                    return true;
                }
                if self.show_devices && !matches!(self.view, NotchView::Expanded) {
                    let was_open = self.ext_h.value > 4.0;
                    self.keep_note_for_later();
                    self.view = NotchView::BluetoothCard(card);
                    self.revert_at = Some(Instant::now() + BT_CARD_TTL);
                    self.retarget();
                    self.trigger_status_replace_pulse(was_open);
                }
                return true;
            }
            IslandEvent::PowerActivity(card) => {
                if self.show_devices && matches!(self.view, NotchView::Expanded) {
                    self.show_notice(Notice::Power(card), POWER_CARD_TTL);
                    return true;
                }
                if self.show_devices && !matches!(self.view, NotchView::Expanded) {
                    let was_open = self.ext_h.value > 4.0;
                    self.keep_note_for_later();
                    self.view = NotchView::PowerCard(card);
                    self.revert_at = Some(Instant::now() + POWER_CARD_TTL);
                    self.retarget();
                    self.trigger_status_replace_pulse(was_open);
                }
                return true;
            }
            IslandEvent::LevelActivity(card) => {
                if matches!(self.view, NotchView::Expanded) {
                    self.show_notice(Notice::Level(card), LEVEL_CARD_TTL);
                    return true;
                }
                if !matches!(self.view, NotchView::Expanded) {
                    let was_open = self.ext_h.value > 4.0;
                    let same_kind = matches!(
                        &self.view,
                        NotchView::LevelCard(prev) if prev.is_brightness == card.is_brightness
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
                    self.view = NotchView::LevelCard(card);
                    self.revert_at = Some(Instant::now() + LEVEL_CARD_TTL);
                    self.retarget();
                    if was_open && !same_kind {
                        self.trigger_status_replace_pulse(true);
                    }
                    return true;
                }
            }
            IslandEvent::TransferUpdated => {
                self.sync_external_snapshots();
                return true;
            }
            IslandEvent::ShelfUpdated => {
                self.sync_external_snapshots();
                if matches!(self.view, NotchView::Expanded) && self.active_tab == IslandTab::Shelf {
                    self.retarget();
                }
                return true;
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
                let listed = matches!(self.view, NotchView::Expanded)
                    && self.active_tab == IslandTab::Notifications;
                if matches!(self.view, NotchView::Resting | NotchView::HoverPeek)
                    && self.notes.is_empty()
                {
                    self.present_note(note);
                } else if !listed {
                    self.notes.push(note);
                    self.notice.hurry(self.notes.dwell(NOTIF_TTL));
                    // The card on screen makes way sooner, unless the pointer is holding it.
                    if matches!(self.view, NotchView::Notification { .. }) {
                        let soon = Instant::now() + self.notes.dwell(NOTIF_TTL);
                        self.revert_at = self.revert_at.map(|at| at.min(soon));
                    }
                }
                return true;
            }
            IslandEvent::MediaUpdate { track_changed } => {
                self.swap.follow(media);
                self.sync_has_active_media(media.map(|m| m.has_track()).unwrap_or(false));
                if self.show_media
                    && track_changed
                    && media
                        .map(|m| m.is_playing && m.has_track())
                        .unwrap_or(false)
                    && matches!(self.view, NotchView::Resting | NotchView::HoverPeek)
                {
                    self.view = NotchView::HoverPeek;
                    self.hover_leave_at = None;
                    self.revert_at = Some(Instant::now() + MEDIA_GLANCE_TTL);
                    self.retarget();
                    return true;
                }
                return false;
            }
        }
        false
    }

    /// Updates camera activity state without ever blocking the UI thread inside `render()`.
    pub fn refresh_camera_async_if_stale(&mut self) {
        if !self.show_camera_mic {
            self.camera_active = false;
            return;
        }
        if is_camera_event_driven_live() {
            let live = is_camera_in_use();
            CAM_ACTIVE_CACHED.store(live, Ordering::Relaxed);
            self.camera_active = live;
            return;
        }
        self.camera_active = CAM_ACTIVE_CACHED.load(Ordering::Relaxed);
        if !cam_probe_due(self.last_cam_check) {
            return;
        }
        if CAM_PROBE_IN_FLIGHT.swap(true, Ordering::AcqRel) {
            return;
        }
        self.last_cam_check = Some(Instant::now());
        let _ = std::thread::Builder::new()
            .name("glass-cam-probe".into())
            .spawn(|| {
                struct Guard;
                impl Drop for Guard {
                    fn drop(&mut self) {
                        CAM_PROBE_IN_FLIGHT.store(false, Ordering::Release);
                    }
                }
                let _g = Guard;
                CAM_ACTIVE_CACHED.store(is_camera_in_use(), Ordering::Relaxed);
            });
    }

    pub fn can_fetch_artwork(&self, key: &str) -> bool {
        if self.art_bitmap.is_some() && self.last_art_key == key {
            return false;
        }
        if self.last_art_key == key {
            if let Some(after) = self.art_retry_after {
                if Instant::now() < after {
                    return false;
                }
            }
        }
        true
    }

    /// A track without a cover must not keep the one of the track before.
    pub fn note_artwork_miss(&mut self, key: String) {
        self.last_art_key = key;
        self.art_accent = None;
        if self.art_bitmap.is_some() {
            self.swap.set_cover(&mut self.art_bitmap, None);
        }
        self.art_retry_after = Some(Instant::now() + Duration::from_secs(3));
    }
}
