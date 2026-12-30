//! Hit testing and what a click does.

use super::*;

impl NotchIsland {
    pub fn shelf_paths_at(&self, act: NotchHitAction) -> Option<Vec<String>> {
        match act {
            NotchHitAction::ShelfItem(idx) => {
                self.shelf_items.get(idx).map(|it| vec![it.path.clone()])
            }
            _ => None,
        }
    }

    pub fn point_in_notch(&self, x_dip: f32, y_dip: f32, _bar_h_dip: f32) -> bool {
        if self.ext_h.value <= 0.5 {
            return false;
        }
        let r = self.last_notch_rect;
        y_dip >= r.top - 1.0 && y_dip <= r.bottom + 2.0 && x_dip >= r.left && x_dip <= r.right
    }

    pub fn point_in_inline_indicators(&self, x_dip: f32, y_dip: f32, bar_h_dip: f32) -> bool {
        let r = self.last_inline_rect;
        r.right > r.left && y_dip <= bar_h_dip && x_dip >= r.left - 4.0 && x_dip <= r.right + 4.0
    }

    pub fn hit_test(&self, x_dip: f32, y_dip: f32) -> Option<NotchHitAction> {
        if let Some((sr, dur)) = self.seek_bar_rect {
            if dur > 0
                && x_dip >= sr.left
                && x_dip <= sr.right
                && y_dip >= sr.top - 7.0
                && y_dip <= sr.bottom + 7.0
            {
                let frac = ((x_dip - sr.left) / (sr.right - sr.left).max(1.0)).clamp(0.0, 1.0);
                return Some(NotchHitAction::SeekAt((frac * dur as f32).round() as u32));
            }
        }
        for &(r, act) in self.hit_rects.iter().rev() {
            if x_dip >= r.left && x_dip <= r.right && y_dip >= r.top && y_dip <= r.bottom {
                return Some(act);
            }
        }
        if self.ext_h.value > 8.0
            && x_dip >= self.last_notch_rect.left
            && x_dip <= self.last_notch_rect.right
            && y_dip >= self.last_notch_rect.top
            && y_dip <= self.last_notch_rect.bottom
        {
            return match self.view {
                NotchView::Notification { .. } => Some(NotchHitAction::OpenNotificationCenter),
                _ => Some(NotchHitAction::ToggleExpand),
            };
        }
        None
    }

    pub fn execute_action(
        &mut self,
        act: NotchHitAction,
        media: Option<&MediaTrackInfo>,
    ) -> NotchActionResult {
        match act {
            NotchHitAction::ToggleExpand => {
                self.toggle_expand();
                NotchActionResult::Redraw
            }
            NotchHitAction::SelectTab(i) => {
                let tab = IslandTab::from_index(i);
                self.select_tab(tab);
                NotchActionResult::Redraw
            }
            NotchHitAction::ToggleMicMute => NotchActionResult::ToggleMicMute,
            NotchHitAction::Mixer(hit) => {
                self.mixer.click(hit);
                NotchActionResult::Redraw
            }
            NotchHitAction::ToggleFocus => {
                // A new round opens its row, with pause and reset.
                if glass_powertools::toggle_focus_timer() {
                    self.select_tab(IslandTab::Devices);
                }
                NotchActionResult::Redraw
            }
            NotchHitAction::LyricsMode => {
                self.toggle_lyrics_card();
                NotchActionResult::Redraw
            }
            NotchHitAction::CycleSource => {
                if let Some(m) = media {
                    pick_next_media_source(&m.source_app);
                }
                NotchActionResult::Redraw
            }
            NotchHitAction::Inbox(InboxHit::Open(id)) => {
                self.view = NotchView::Resting;
                self.retarget();
                NotchActionResult::OpenNotification(Some(id))
            }
            NotchHitAction::Inbox(InboxHit::Dismiss(id)) => {
                glass_win_shell::request_dismiss_bridged_notification(id);
                self.retarget();
                NotchActionResult::Redraw
            }
            NotchHitAction::Inbox(InboxHit::ClearAll) => {
                glass_win_shell::request_clear_all_bridged_notifications();
                self.retarget();
                NotchActionResult::Redraw
            }
            NotchHitAction::ShelfItem(_) => NotchActionResult::None,
            NotchHitAction::ShelfCopyItem(idx) => {
                if let Some(item) = self.shelf_items.get(idx) {
                    NotchActionResult::CopyShelf(vec![item.path.clone()])
                } else {
                    NotchActionResult::None
                }
            }
            NotchHitAction::ShelfRemove(idx) => {
                if let Some(item) = self.shelf_items.get(idx).cloned() {
                    let _ = glass_island_shelf_remove(&item.path);
                    self.sync_external_snapshots();
                    return NotchActionResult::Redraw;
                }
                NotchActionResult::None
            }
            NotchHitAction::OpenSpotlight => {
                self.collapse_to_resting();
                NotchActionResult::OpenSpotlight
            }
            NotchHitAction::OpenControlCenter => {
                self.collapse_to_resting();
                NotchActionResult::OpenControlCenter
            }
            NotchHitAction::OpenWidgets => {
                self.collapse_to_resting();
                NotchActionResult::OpenWidgets
            }
            NotchHitAction::OpenSettings => {
                self.collapse_to_resting();
                NotchActionResult::OpenSettings
            }
            NotchHitAction::OpenNotice => {
                let id = self.notice.note_id();
                self.collapse_to_resting();
                NotchActionResult::OpenNotification(id)
            }
            NotchHitAction::DismissNotice => {
                self.notice.hide();
                self.retarget();
                NotchActionResult::Redraw
            }
            NotchHitAction::OpenNotificationCenter => {
                let id = if let NotchView::Notification { id, .. } = self.view {
                    Some(id)
                } else {
                    None
                };
                // The center lists everything that was waiting.
                self.notes.clear();
                self.collapse_to_resting();
                NotchActionResult::OpenNotification(id)
            }
            NotchHitAction::OpenTransfer => {
                self.collapse_to_resting();
                NotchActionResult::OpenTransfer
            }
            NotchHitAction::FocusMediaApp => {
                if let Some(m) = media {
                    NotchActionResult::FocusMediaApp {
                        source_app: m.source_app.clone(),
                        title: m.title.clone(),
                    }
                } else {
                    NotchActionResult::None
                }
            }
            NotchHitAction::ToggleShuffle => {
                if let Some(m) = media.filter(|m| m.shuffle_supported) {
                    let target = !m.is_shuffle;
                    let mut synced = m.clone();
                    synced.is_shuffle = target;
                    glass_powertools::glass_island_update_media_info(Some(synced), false);
                    control_media_session_async_notify(
                        &m.source_app,
                        MediaControlCmd::SetShuffle(target),
                        Some(Box::new(|_ok| {
                            poke_active_media_session_monitor();
                        })),
                    );
                }
                NotchActionResult::Redraw
            }
            NotchHitAction::CycleRepeat => {
                if let Some(m) = media.filter(|m| m.repeat_supported) {
                    let next_mode = match m.repeat_mode {
                        MediaRepeatMode::None => MediaRepeatMode::List,
                        MediaRepeatMode::List => MediaRepeatMode::Track,
                        MediaRepeatMode::Track => MediaRepeatMode::None,
                    };
                    let mut synced = m.clone();
                    synced.repeat_mode = next_mode;
                    glass_powertools::glass_island_update_media_info(Some(synced), false);
                    control_media_session_async_notify(
                        &m.source_app,
                        MediaControlCmd::SetRepeat(next_mode),
                        Some(Box::new(|_ok| {
                            poke_active_media_session_monitor();
                        })),
                    );
                }
                NotchActionResult::Redraw
            }
            NotchHitAction::Prev => {
                if let Some(m) = media.filter(|m| m.prev_enabled) {
                    self.swap.dir = -1.0;
                    control_media_session_async(&m.source_app, MediaControlCmd::Previous);
                }
                NotchActionResult::None
            }
            NotchHitAction::PlayPause => {
                if let Some(m) = media.filter(|m| m.play_pause_enabled) {
                    control_media_session_async(&m.source_app, MediaControlCmd::TogglePlayPause);
                }
                NotchActionResult::None
            }
            NotchHitAction::TimerTogglePause => NotchActionResult::TimerTogglePause,
            NotchHitAction::TimerReset => NotchActionResult::TimerReset,
            NotchHitAction::Next => {
                if let Some(m) = media.filter(|m| m.next_enabled) {
                    self.swap.dir = 1.0;
                    control_media_session_async(&m.source_app, MediaControlCmd::Next);
                }
                NotchActionResult::None
            }
            NotchHitAction::SeekAt(sec) | NotchHitAction::PlayLineAt(sec) => {
                self.browse.follow();
                if let Some(m) =
                    media.filter(|m| !m.is_live && m.seek_enabled && m.duration_secs > 0)
                {
                    self.media_pos_base_secs = sec.min(m.duration_secs) as f64;
                    self.media_pos_anchor = Instant::now();
                    seek_media_session(&m.source_app, sec.min(m.duration_secs));
                }
                NotchActionResult::Redraw
            }
        }
    }
}
