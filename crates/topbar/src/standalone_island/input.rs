//! Hit testing and what a click does.

use super::*;

impl StandaloneState {
    /// Whether a wheel notch at this client point turns the player's page.
    pub(super) fn turns_page_at(&self, lparam: LPARAM) -> bool {
        let zone = self.pages_zone;
        if !matches!(self.view, IslandView::Expanded)
            || self.active_tab != IslandTab::Home
            || zone.right <= zone.left
        {
            return false;
        }
        let mut pt = windows::Win32::Foundation::POINT {
            x: i32::from(lparam.0 as u16 as i16),
            y: i32::from((lparam.0 >> 16) as u16 as i16),
        };
        // SAFETY: the island window belongs to this thread; `pt` is a local.
        if !unsafe { windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut pt) }.as_bool() {
            return false;
        }
        let x = pt.x as f32 * 96.0 / self.eff_dpi;
        let y = pt.y as f32 * 96.0 / self.eff_dpi;
        x >= zone.left && x <= zone.right && y >= zone.top && y <= zone.bottom
    }

    pub(super) fn hit_test(&self, x: f32, y: f32) -> Option<NotchHitAction> {
        if let Some((sr, dur)) = self.seek_bar_rect {
            if dur > 0 && x >= sr.left && x <= sr.right && y >= sr.top - 7.0 && y <= sr.bottom + 7.0
            {
                let frac = ((x - sr.left) / (sr.right - sr.left).max(1.0)).clamp(0.0, 1.0);
                return Some(NotchHitAction::SeekAt((frac * dur as f32).round() as u32));
            }
        }
        for &(r, act) in self.hit_rects.iter().rev() {
            if x >= r.left && x <= r.right && y >= r.top && y <= r.bottom {
                return Some(act);
            }
        }
        let pill = self.live_pill_rect_dip();
        if x >= pill.left && x <= pill.right && y >= pill.top && y <= pill.bottom {
            return match self.view {
                IslandView::Notification { .. } => Some(NotchHitAction::OpenNotificationCenter),
                _ => Some(NotchHitAction::ToggleExpand),
            };
        }
        None
    }

    pub(super) fn execute_hit(&mut self, act: NotchHitAction) -> IslandHitOutcome {
        match act {
            NotchHitAction::ToggleExpand => {
                self.revert_at = None;
                self.hover_leave_at = None;
                self.view = match self.view {
                    IslandView::Expanded => IslandView::Resting,
                    _ => {
                        self.battery_pct = get_battery_info().map(|(pct, _)| pct);
                        self.sync_external_snapshots();
                        IslandView::Expanded
                    }
                };
                self.scale_s.impulse(-0.65);
                self.retarget();
                IslandHitOutcome::None
            }
            NotchHitAction::SelectTab(i) => {
                let tab = IslandTab::from_index(i);
                // The bell and the speaker are toggles: pressing again goes back.
                if tab.index() >= 3 && self.active_tab == tab {
                    self.select_tab(IslandTab::Home);
                } else {
                    self.select_tab(tab);
                }
                IslandHitOutcome::None
            }
            NotchHitAction::ToggleMicMute => IslandHitOutcome::ToggleMicMute,
            NotchHitAction::ToggleFocus => {
                // A new round opens its row, with pause and reset.
                if glass_powertools::toggle_focus_timer() {
                    self.select_tab(IslandTab::Devices);
                }
                self.timer_snap = get_glass_island_timer_snapshot();
                self.render();
                IslandHitOutcome::None
            }
            NotchHitAction::Mixer(hit) => {
                self.mixer.click(hit);
                IslandHitOutcome::None
            }
            NotchHitAction::TurnPage => {
                self.turn_page();
                IslandHitOutcome::None
            }
            NotchHitAction::CycleSource => {
                if let Some(ref m) = self.media {
                    pick_next_media_source(&m.source_app);
                }
                IslandHitOutcome::None
            }
            NotchHitAction::Inbox(InboxHit::Open(id)) => {
                self.view = IslandView::Resting;
                self.retarget();
                IslandHitOutcome::NotificationClick(id)
            }
            NotchHitAction::Inbox(InboxHit::Dismiss(id)) => {
                glass_win_shell::request_dismiss_bridged_notification(id);
                self.retarget();
                IslandHitOutcome::None
            }
            NotchHitAction::Inbox(InboxHit::ClearAll) => {
                glass_win_shell::request_clear_all_bridged_notifications();
                self.retarget();
                IslandHitOutcome::None
            }
            NotchHitAction::ShelfItem(_) => IslandHitOutcome::None,
            NotchHitAction::ShelfCopyItem(idx) => {
                if let Some(it) = self.shelf_items.get(idx) {
                    IslandHitOutcome::CopyShelf(vec![it.path.clone()])
                } else {
                    IslandHitOutcome::None
                }
            }
            NotchHitAction::ShelfRemove(idx) => {
                if let Some(it) = self.shelf_items.get(idx).cloned() {
                    let _ = glass_island_shelf_remove(&it.path);
                    self.shelf_icons.remove(&it.path);
                    self.sync_external_snapshots();
                    self.retarget();
                }
                IslandHitOutcome::None
            }
            NotchHitAction::OpenSpotlight => {
                self.view = IslandView::Resting;
                self.retarget();
                IslandHitOutcome::Action(StandaloneIslandAction::OpenSpotlight)
            }
            NotchHitAction::OpenControlCenter => {
                self.view = IslandView::Resting;
                self.retarget();
                IslandHitOutcome::Action(StandaloneIslandAction::OpenControlCenter)
            }
            NotchHitAction::OpenWidgets => {
                self.view = IslandView::Resting;
                self.retarget();
                IslandHitOutcome::Action(StandaloneIslandAction::OpenWidgets)
            }
            NotchHitAction::OpenSettings => {
                self.view = IslandView::Resting;
                self.retarget();
                IslandHitOutcome::Action(StandaloneIslandAction::OpenSettings)
            }
            NotchHitAction::OpenNotificationCenter => {
                // The center lists everything that was waiting.
                self.notes.clear();
                let id = match self.view {
                    IslandView::Notification { id, .. } => Some(id),
                    _ => None,
                };
                self.view = IslandView::Resting;
                self.retarget();
                if let Some(nid) = id {
                    IslandHitOutcome::NotificationClick(nid)
                } else {
                    open_windows_notification_center();
                    IslandHitOutcome::None
                }
            }
            NotchHitAction::FocusMediaApp => {
                if let Some(ref m) = self.media {
                    focus_media_source_window(&m.source_app, &m.title);
                }
                IslandHitOutcome::None
            }
            NotchHitAction::ToggleShuffle => {
                if let Some(ref mut m) = self.media.as_mut().filter(|m| m.shuffle_supported) {
                    let target = !m.is_shuffle;
                    m.is_shuffle = target;
                    let src = m.source_app.clone();
                    let synced = m.clone();
                    glass_powertools::glass_island_update_media_info(Some(synced), false);
                    control_media_session_async_notify(
                        &src,
                        MediaControlCmd::SetShuffle(target),
                        Some(Box::new(|_ok| {
                            poke_active_media_session_monitor();
                        })),
                    );
                }
                IslandHitOutcome::None
            }
            NotchHitAction::CycleRepeat => {
                if let Some(ref mut m) = self.media.as_mut().filter(|m| m.repeat_supported) {
                    let next_mode = match m.repeat_mode {
                        MediaRepeatMode::None => MediaRepeatMode::List,
                        MediaRepeatMode::List => MediaRepeatMode::Track,
                        MediaRepeatMode::Track => MediaRepeatMode::None,
                    };
                    m.repeat_mode = next_mode;
                    let src = m.source_app.clone();
                    let synced = m.clone();
                    glass_powertools::glass_island_update_media_info(Some(synced), false);
                    control_media_session_async_notify(
                        &src,
                        MediaControlCmd::SetRepeat(next_mode),
                        Some(Box::new(|_ok| {
                            poke_active_media_session_monitor();
                        })),
                    );
                }
                IslandHitOutcome::None
            }
            NotchHitAction::Prev => {
                if let Some(m) = self.media.as_ref().filter(|m| m.prev_enabled) {
                    control_media_session_async(&m.source_app, MediaControlCmd::Previous);
                }
                IslandHitOutcome::None
            }
            NotchHitAction::PlayPause => {
                if let Some(m) = self.media.as_ref().filter(|m| m.play_pause_enabled) {
                    control_media_session_async(&m.source_app, MediaControlCmd::TogglePlayPause);
                }
                IslandHitOutcome::None
            }
            NotchHitAction::TimerTogglePause => {
                dispatch_glass_island_timer_command(IslandTimerCommand::TogglePause);
                self.timer_snap = get_glass_island_timer_snapshot();
                self.render();
                IslandHitOutcome::None
            }
            NotchHitAction::TimerReset => {
                dispatch_glass_island_timer_command(IslandTimerCommand::Reset);
                self.timer_snap = get_glass_island_timer_snapshot();
                self.render();
                IslandHitOutcome::None
            }
            NotchHitAction::Next => {
                if let Some(m) = self.media.as_ref().filter(|m| m.next_enabled) {
                    control_media_session_async(&m.source_app, MediaControlCmd::Next);
                }
                IslandHitOutcome::None
            }
            NotchHitAction::SeekAt(sec) => {
                if let Some(m) = self
                    .media
                    .as_ref()
                    .filter(|m| !m.is_live && m.seek_enabled && m.duration_secs > 0)
                {
                    let clamped = sec.min(m.duration_secs);
                    self.media_pos_base_secs = clamped as f64;
                    self.media_pos_anchor = Instant::now();
                    seek_media_session(&m.source_app, clamped);
                }
                IslandHitOutcome::None
            }
        }
    }

    pub(super) fn shelf_paths_at(&self, act: NotchHitAction) -> Option<Vec<String>> {
        match act {
            NotchHitAction::ShelfItem(idx) => {
                self.shelf_items.get(idx).map(|it| vec![it.path.clone()])
            }
            _ => None,
        }
    }
}
