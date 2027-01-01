//! Window previews over the Dock.

use super::*;

impl DockHostState {
    pub(super) fn cancel_pending_preview(&mut self) {
        if self.pending_preview_id.take().is_some() {
            self.pending_preview_windows.clear();
            unsafe {
                let _ = KillTimer(self.dock_hwnd, TIMER_PREVIEW_SHOW_ID);
            }
        }
    }

    pub(super) fn update_dwm_preview(&mut self) {
        if self.shell_suspended {
            self.cancel_pending_preview();
            if let Some(ref preview) = self.preview {
                preview.hide_now();
            }
            self.model.preview_visible = false;
            return;
        }
        if self.preview.is_none() {
            self.model.preview_visible = false;
            return;
        }
        if !glass_core::PerformanceProfile::current()
            .allow_live_previews(self.model.config.dock.show_window_previews)
            || self.model.is_fullscreen_hidden
            || self.dock_slid_hidden
            || self.drag_active
            || self.reorder_dragging
            || self.menu_open
            // The preview would cover the volume read-out above the icon.
            || self.model.volume_note.is_some()
        {
            self.cancel_pending_preview();
            if let Some(ref preview) = self.preview {
                preview.hide();
            }
            self.model.preview_visible = false;
            return;
        }
        if let Some(idx) = self.model.hovered_index {
            let preview_info = self.model.items.get(idx).and_then(|item| {
                if item.windows.is_empty()
                    || matches!(item.kind, DockItemKind::MinimizedWindow { .. })
                {
                    return None;
                }
                let anchor_x_px = self.overlay_x_px + dip_to_px(item.layout_cx, self.dpi);
                let anchor_top_px = self.overlay_y_px
                    + dip_to_px(item.layout_bottom - item.layout_size - 10.0, self.dpi);
                let icon_rect_px = Some(preview_icon_column_rect_px(
                    self.overlay_x_px,
                    self.overlay_y_px,
                    item.layout_cx,
                    item.layout_bottom,
                    item.layout_size,
                    self.monitor_rect.bottom,
                    self.dpi,
                ));
                Some((idx, anchor_x_px, anchor_top_px, icon_rect_px))
            });
            if let Some((item_idx, anchor_x_px, anchor_top_px, icon_rect_px)) = preview_info {
                let item_id = self.model.items[item_idx].id.as_str();
                let cur_group = self.preview.as_ref().and_then(|p| p.current_group_key());
                let is_vis = self
                    .preview
                    .as_ref()
                    .map(|p| p.is_visible())
                    .unwrap_or(false);

                // Already showing this exact app's preview -> avoid cloning `Vec<WindowInfo>`
                // on unchanged 240 Hz frames.
                if cur_group.as_deref() == Some(item_id) {
                    if self.pending_preview_id.is_some() {
                        self.cancel_pending_preview();
                    }
                    // Keep the watchdog's icon column fresh (extended to the monitor bottom)
                    // even when the early return skips re-showing the same preview.
                    if let Some(ref preview) = self.preview {
                        preview.set_hovered_icon_rect(icon_rect_px);
                    }
                    let same_anchor = self.pending_preview_icon_rect == icon_rect_px
                        && (self.pending_preview_anchor.0 - anchor_x_px).abs() <= 4
                        && (self.pending_preview_anchor.1 - anchor_top_px).abs() <= 4;
                    if !same_anchor {
                        self.pending_preview_anchor = (anchor_x_px, anchor_top_px);
                        self.pending_preview_icon_rect = icon_rect_px;
                        if let Some(ref preview) = self.preview {
                            preview.show_for_windows_with_icon_rect(
                                &self.model.items[item_idx].id,
                                &self.model.items[item_idx].windows,
                                anchor_x_px,
                                anchor_top_px,
                                icon_rect_px,
                            );
                            self.model.preview_visible = preview.is_visible();
                        }
                    }
                    return;
                }

                // Already armed timer for this exact app -> just keep anchor/icon rect fresh
                if self.pending_preview_id.as_deref() == Some(item_id) {
                    self.pending_preview_anchor = (anchor_x_px, anchor_top_px);
                    self.pending_preview_icon_rect = icon_rect_px;
                    self.model.preview_visible = is_vis;
                    return;
                }

                // Arm balanced configurable hover delay (snappier when scrubbing between open previews)
                let base_delay = self.model.config.dock.preview_show_delay_ms;
                let delay = if is_vis {
                    base_delay.min(120)
                } else {
                    base_delay
                };

                let item_id_owned = self.model.items[item_idx].id.clone();
                let item_wins = self.model.items[item_idx].windows.clone();
                if delay <= 10 {
                    self.cancel_pending_preview();
                    if let Some(ref preview) = self.preview {
                        preview.show_for_windows_with_icon_rect(
                            &item_id_owned,
                            &item_wins,
                            anchor_x_px,
                            anchor_top_px,
                            icon_rect_px,
                        );
                        self.model.preview_visible = preview.is_visible();
                    }
                } else {
                    self.pending_preview_id = Some(item_id_owned);
                    self.pending_preview_windows = item_wins;
                    self.pending_preview_anchor = (anchor_x_px, anchor_top_px);
                    self.pending_preview_icon_rect = icon_rect_px;
                    unsafe {
                        let _ = SetTimer(
                            self.dock_hwnd,
                            TIMER_PREVIEW_SHOW_ID,
                            delay.clamp(10, 2000),
                            None,
                        );
                    }
                    self.model.preview_visible = is_vis;
                }
                return;
            }
        }
        self.cancel_pending_preview();
        if let Some(ref preview) = self.preview {
            preview.set_hovered_icon_rect(None);
            if !preview.is_cursor_over_preview() {
                preview.schedule_hide_if_left();
            }
            self.model.preview_visible = preview.is_visible();
        }
    }

    pub(super) fn fire_pending_preview(&mut self) {
        let Some(target_id) = self.pending_preview_id.take() else {
            return;
        };
        let wins = std::mem::take(&mut self.pending_preview_windows);
        let (ax, ay) = self.pending_preview_anchor;
        let icon_rect_px = self.pending_preview_icon_rect.take();
        if self.model.is_fullscreen_hidden
            || self.shell_suspended
            || self.dock_slid_hidden
            || self.drag_active
            || self.menu_open
            || !self.model.config.dock.show_window_previews
        {
            return;
        }
        // Only show if cursor is still hovering that exact icon!
        let still_hovered = self
            .model
            .hovered_index
            .and_then(|i| self.model.items.get(i))
            .map(|it| it.id == target_id && !it.windows.is_empty())
            .unwrap_or(false);
        if !still_hovered {
            return;
        }
        if let Some(ref preview) = self.preview {
            preview.show_for_windows_with_icon_rect(&target_id, &wins, ax, ay, icon_rect_px);
            self.model.preview_visible = preview.is_visible();
            self.needs_render = true;
        }
    }
}
