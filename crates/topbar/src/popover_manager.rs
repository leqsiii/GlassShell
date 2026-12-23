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

/// Toggle-close guard window (`ms`) preventing a popover dismissed by clicking its owning
/// Top Bar trigger (`WM_LBUTTONDOWN`) from immediately reopening on `WM_LBUTTONUP`.
pub const TRIGGER_TOGGLE_GUARD_MS: u64 = 140;

/// Coordinates TopBar popovers so at most one L3 popover is active at a time,
/// switching happens strictly on explicit clicks (never on pointer hover),
/// trigger-click toggle-close never reopens within `TRIGGER_TOGGLE_GUARD_MS`,
/// and unavailable/fullscreen popovers dismiss cleanly.
#[derive(Debug, Default)]
pub struct PopoverManager {
    active: Option<PopoverId>,
    last_trigger: Option<PopoverId>,
    dismissed: Option<(PopoverId, u64)>,
}

impl PopoverManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Marks `id` active and enforces strict L3 mutual exclusion.
    /// Returns the previously active popover if a different L3 popover was open
    /// (caller should dismiss it immediately with `SPRING_POPOVER_CLOSE`).
    pub fn begin_open_exclusive(&mut self, id: PopoverId) -> Option<PopoverId> {
        let preempted = self.active.filter(|&prev| prev != id);
        self.active = Some(id);
        self.last_trigger = Some(id);
        self.dismissed = None;
        preempted
    }

    pub fn begin_open(&mut self, id: PopoverId) {
        let _ = self.begin_open_exclusive(id);
    }

    pub fn end_open(&mut self, id: PopoverId) {
        if self.active == Some(id) {
            self.active = None;
        }
    }

    /// Records that `id` was dismissed at monotonic tick `now_ms` so the 140 ms
    /// Trigger Toggle Guard suppresses immediate reopen on the matching `WM_LBUTTONUP`.
    pub fn record_dismiss(&mut self, id: PopoverId, now_ms: u64) {
        if self.active == Some(id) {
            self.active = None;
        }
        self.dismissed = Some((id, now_ms));
    }

    /// Returns `true` if `id` was dismissed within `TRIGGER_TOGGLE_GUARD_MS` of `now_ms`.
    /// Consumes the guard once matched or expired.
    pub fn should_suppress_reopen(&mut self, id: PopoverId, now_ms: u64) -> bool {
        let Some((dismissed_id, dismiss_tick_ms)) = self.dismissed else {
            return false;
        };
        if now_ms.saturating_sub(dismiss_tick_ms) > TRIGGER_TOGGLE_GUARD_MS {
            self.dismissed = None;
            return false;
        }
        if dismissed_id == id {
            self.dismissed = None;
            return true;
        }
        false
    }

    pub fn dismissed_guard(&self) -> Option<(PopoverId, u64)> {
        self.dismissed
    }

    pub fn clear_dismiss_guard(&mut self) {
        self.dismissed = None;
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

    /// Returns `true` if the active popover must close due to fullscreen or disappearing module.
    pub fn should_dismiss_for_state(&self, fullscreen: bool, visible_ids: &[PopoverId]) -> bool {
        let Some(active) = self.active else {
            return false;
        };
        if fullscreen {
            return true;
        }
        if active == PopoverId::ContextMenu || active == PopoverId::LogoMenu {
            return false;
        }
        !visible_ids.contains(&active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_single_active_popover_lifecycle() {
        let mut mgr = PopoverManager::new();
        assert!(!mgr.is_open());

        mgr.begin_open(PopoverId::Wifi);
        assert_eq!(mgr.active(), Some(PopoverId::Wifi));
        assert_eq!(mgr.last_trigger(), Some(PopoverId::Wifi));

        mgr.end_open(PopoverId::Wifi);
        assert!(!mgr.is_open());
        assert_eq!(mgr.active(), None);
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
    fn trigger_toggle_guard_suppresses_same_trigger_within_140ms_only() {
        let mut mgr = PopoverManager::new();
        mgr.begin_open(PopoverId::Wifi);
        mgr.record_dismiss(PopoverId::Wifi, 1_000);
        assert_eq!(mgr.active(), None);
        assert_eq!(mgr.dismissed_guard(), Some((PopoverId::Wifi, 1_000)));

        // Different trigger is NOT suppressed (clicking another TopBar icon opens it cleanly).
        assert!(!mgr.should_suppress_reopen(PopoverId::Volume, 1_050));

        // Same trigger inside 140 ms IS suppressed once, consuming the guard.
        assert!(mgr.should_suppress_reopen(PopoverId::Wifi, 1_000 + TRIGGER_TOGGLE_GUARD_MS));
        assert_eq!(mgr.dismissed_guard(), None);
        assert!(!mgr.should_suppress_reopen(PopoverId::Wifi, 1_000 + TRIGGER_TOGGLE_GUARD_MS));

        // Past 140 ms the guard expires and the trigger opens normally.
        mgr.record_dismiss(PopoverId::ControlCenter, 2_000);
        assert!(!mgr.should_suppress_reopen(
            PopoverId::ControlCenter,
            2_000 + TRIGGER_TOGGLE_GUARD_MS + 1
        ));
        assert_eq!(mgr.dismissed_guard(), None);
    }

    #[test]
    fn l3_mutual_exclusion_preempts_previous_active_popover_on_click() {
        let mut mgr = PopoverManager::new();

        assert_eq!(mgr.begin_open_exclusive(PopoverId::Wifi), None);
        assert_eq!(mgr.active(), Some(PopoverId::Wifi));

        // Opening the same popover is idempotent.
        assert_eq!(mgr.begin_open_exclusive(PopoverId::Wifi), None);

        // Clicking a different L3 popover returns the preempted popover.
        assert_eq!(
            mgr.begin_open_exclusive(PopoverId::ControlCenter),
            Some(PopoverId::Wifi)
        );
        assert_eq!(mgr.active(), Some(PopoverId::ControlCenter));

        // Closing the preempted popover must NOT clear the newly active popover.
        mgr.end_open(PopoverId::Wifi);
        assert_eq!(mgr.active(), Some(PopoverId::ControlCenter));
    }
}
