//! Hands the state of this Island to the tabs shared by both.

use super::*;
use crate::island_tabs::{draw_devices_tab, draw_shelf_tab, TabState};

impl StandaloneState {
    pub(super) fn with_tab_state(
        &mut self,
        draw: impl FnOnce(&Self, &TabState, &mut Vec<(D2D_RECT_F, NotchHitAction)>),
    ) {
        let mut hits = std::mem::take(&mut self.hit_rects);
        let state = TabState {
            light: &|act| self.light(act),
            hover_action: self.hover_action,
            bt_devices: &self.bt_devices,
            transfer: self
                .transfer_snap
                .as_ref()
                .filter(|_| self.island_cfg.show_transfers),
            transfer_progress: self.transfer_progress_s.value,
        };
        draw(self, &state, &mut hits);
        self.hit_rects = hits;
    }

    /// # Safety
    /// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
    pub(super) unsafe fn render_devices_tab(
        &mut self,
        paint: &IslandPaint,
        body_r: D2D_RECT_F,
        timer: Option<&IslandTimerSnapshot>,
        battery_pct: Option<u8>,
        mic_muted: bool,
    ) {
        self.with_tab_state(|_, state, hits| {
            draw_devices_tab(paint, body_r, state, timer, battery_pct, mic_muted, hits)
        });
    }

    /// # Safety
    /// Call between `BeginDraw` and `EndDraw` of `paint.surface`.
    pub(super) unsafe fn render_shelf_tab(&mut self, paint: &IslandPaint, body_r: D2D_RECT_F) {
        self.with_tab_state(|island, state, hits| {
            draw_shelf_tab(
                paint,
                body_r,
                state,
                &island.shelf_items,
                island.drag_hover,
                &|path| island.shelf_icons.get(path),
                hits,
            )
        });
    }
}
