use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PopoverId {
    LogoMenu,
    ActiveApp,
    PresetMenu(u8),
    Media,
    TrayOverflow,
    Microphone,
    Bluetooth,
    Wifi,
    Display,
    Battery,
    Volume,
    KeyboardLayout,
    ControlCenter,
    Clock,
    Weather,
    KeepAwake,
    ContextMenu,
}

/// Hover-intent delay before switching an already-open TopBar popover when hovering a neighbor.
pub const HOVER_INTENT_MS: u64 = 90;

/// Coordinates TopBar popovers so at most one popover is active at a time,
/// hover-over-neighbor switches cleanly after hover-intent without flicker,
/// and unavailable/fullscreen popovers dismiss cleanly.
#[derive(Debug, Default)]
pub struct PopoverManager {
    active: Option<PopoverId>,
    hover_candidate: Option<(PopoverId, i32, Instant)>,
    pending_switch: Option<(PopoverId, i32)>,
    last_trigger: Option<PopoverId>,
}

impl PopoverManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn begin_open(&mut self, id: PopoverId) {
        self.active = Some(id);
        self.last_trigger = Some(id);
        self.hover_candidate = None;
    }

    pub fn end_open(&mut self, id: PopoverId) {
        if self.active == Some(id) {
            self.active = None;
        }
        self.hover_candidate = None;
    }

    pub fn active(&self) -> Option<PopoverId> {
        self.active
    }

    pub fn is_open(&self) -> bool {
        self.active.is_some()
    }

    pub fn last_trigger(&self) -> Option<PopoverId> {
        self.last_trigger
    }

    /// Registers pointer hover over a TopBar zone while a popover is open.
    /// Returns `true` when a new hover-intent candidate was armed (caller should arm a ~95ms timer).
    pub fn on_topbar_hover(&mut self, target: Option<(PopoverId, i32)>, now: Instant) -> bool {
        let Some(active) = self.active else {
            self.hover_candidate = None;
            return false;
        };
        if active == PopoverId::ContextMenu {
            return false;
        }
        let Some((target_id, anchor_x_px)) = target else {
            self.hover_candidate = None;
            return false;
        };
        if target_id == active || target_id == PopoverId::ContextMenu {
            self.hover_candidate = None;
            return false;
        }
        match self.hover_candidate {
            Some((cand_id, _, _)) if cand_id == target_id => {
                // Keep original dwell start time while staying inside the same target
                if let Some((_, ref mut ax, _)) = self.hover_candidate {
                    *ax = anchor_x_px;
                }
                false
            }
            _ => {
                self.hover_candidate = Some((target_id, anchor_x_px, now));
                true
            }
        }
    }

    /// Checks whether the armed hover-intent candidate has dwelled past `HOVER_INTENT_MS`.
    pub fn poll_hover_intent(&mut self, now: Instant) -> Option<(PopoverId, i32)> {
        let active = self.active?;
        let (cand_id, anchor_x_px, since) = self.hover_candidate?;
        if cand_id == active {
            self.hover_candidate = None;
            return None;
        }
        if now.saturating_duration_since(since).as_millis() >= HOVER_INTENT_MS as u128 {
            self.hover_candidate = None;
            self.pending_switch = Some((cand_id, anchor_x_px));
            return Some((cand_id, anchor_x_px));
        }
        None
    }

    pub fn set_pending_switch(&mut self, id: PopoverId, anchor_x_px: i32) {
        self.pending_switch = Some((id, anchor_x_px));
    }

    pub fn take_pending_switch(&mut self) -> Option<(PopoverId, i32)> {
        self.pending_switch.take()
    }

    pub fn clear_pending_switch(&mut self) {
        self.hover_candidate = None;
        self.pending_switch = None;
    }

    /// Returns `true` if the active popover must close due to fullscreen or disappearing module.
    pub fn should_dismiss_for_state(&self, fullscreen: bool, visible_ids: &[PopoverId]) -> bool {
        let Some(active) = self.active else {
            return false;
        };
        if fullscreen {
            return true;
        }
        if active == PopoverId::ContextMenu {
            return false;
        }
        !visible_ids.contains(&active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn enforces_single_active_popover_and_hover_intent_delay() {
        let mut mgr = PopoverManager::new();
        assert!(!mgr.is_open());

        let t0 = Instant::now();
        // Hovering while no popover is open never triggers hover-switch
        assert!(!mgr.on_topbar_hover(Some((PopoverId::Wifi, 500)), t0));

        mgr.begin_open(PopoverId::Wifi);
        assert_eq!(mgr.active(), Some(PopoverId::Wifi));

        // Hovering the already-open popover does not arm a switch
        assert!(!mgr.on_topbar_hover(Some((PopoverId::Wifi, 500)), t0));

        // Hovering a neighbor arms the 90ms intent timer
        assert!(mgr.on_topbar_hover(Some((PopoverId::Volume, 540)), t0));
        assert_eq!(mgr.poll_hover_intent(t0 + Duration::from_millis(40)), None);
        assert_eq!(
            mgr.poll_hover_intent(t0 + Duration::from_millis(HOVER_INTENT_MS + 5)),
            Some((PopoverId::Volume, 540))
        );
        assert_eq!(mgr.take_pending_switch(), Some((PopoverId::Volume, 540)));

        mgr.end_open(PopoverId::Wifi);
        assert!(!mgr.is_open());
    }

    #[test]
    fn auto_dismisses_on_fullscreen_or_when_contextual_module_vanishes() {
        let mut mgr = PopoverManager::new();
        mgr.begin_open(PopoverId::Microphone);

        assert!(!mgr.should_dismiss_for_state(false, &[PopoverId::Wifi, PopoverId::Microphone]));
        assert!(mgr.should_dismiss_for_state(true, &[PopoverId::Wifi, PopoverId::Microphone]));
        assert!(mgr.should_dismiss_for_state(false, &[PopoverId::Wifi]));
    }

    #[test]
    fn rapid_hover_replaces_candidate_and_clear_cancels_pending_switch() {
        let mut mgr = PopoverManager::new();
        let t0 = Instant::now();
        mgr.begin_open(PopoverId::PresetMenu(1));

        // Sweeping quickly across tabs replaces the candidate without firing prematurely
        assert!(mgr.on_topbar_hover(Some((PopoverId::PresetMenu(2), 200)), t0));
        let t1 = t0 + Duration::from_millis(30);
        assert!(mgr.on_topbar_hover(Some((PopoverId::PresetMenu(3), 260)), t1));
        assert_eq!(mgr.poll_hover_intent(t0 + Duration::from_millis(95)), None);
        assert_eq!(
            mgr.poll_hover_intent(t1 + Duration::from_millis(HOVER_INTENT_MS + 5)),
            Some((PopoverId::PresetMenu(3), 260))
        );

        // Explicit click cancels any queued hover-switch so they never race
        mgr.clear_pending_switch();
        assert_eq!(mgr.take_pending_switch(), None);
    }
}
