//! Charge of multi-part earphones (two buds and a case), shared by the reader and the UI.

use std::collections::HashSet;
use std::time::Duration;

/// Charge at or below this shows as low everywhere.
pub const LOW_BATTERY_PCT: u8 = 20;

/// Charge of one part (a bud, the case, or an over-ear headset).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartBattery {
    pub pct: u8,
    pub charging: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PodsBattery {
    pub left: Option<PartBattery>,
    pub right: Option<PartBattery>,
    pub case: Option<PartBattery>,
    /// Over-ear models report a single value.
    pub single: Option<PartBattery>,
}

impl PodsBattery {
    /// The one number for compact UI: the weakest bud, or the headset itself.
    pub fn headline_pct(&self) -> Option<u8> {
        [self.single, self.left, self.right]
            .into_iter()
            .flatten()
            .map(|p| p.pct)
            .min()
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Keeps the last known value of parts the newer reading did not report
    /// (the case is silent while its lid is closed).
    pub fn filled_from(mut self, prev: &Self) -> Self {
        self.left = self.left.or(prev.left);
        self.right = self.right.or(prev.right);
        self.case = self.case.or(prev.case);
        self.single = self.single.or(prev.single);
        self
    }

    /// One line such as `L 80% · R 70% · Case 90%`; only the known parts.
    pub fn summary(&self, case_label: &str) -> String {
        [
            ("L", self.left),
            ("R", self.right),
            (case_label, self.case),
            ("", self.single),
        ]
        .into_iter()
        .filter_map(|(label, part)| {
            part.map(|p| format!("{label} {}%", p.pct).trim_start().to_string())
        })
        .collect::<Vec<_>>()
        .join(" · ")
    }
}

/// How long one earphone scan listens. The broadcasts repeat several times a second.
pub const PODS_SCAN_WINDOW: Duration = Duration::from_secs(10);

/// What the machine is doing, as far as battery reading cares.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProbeContext {
    pub fullscreen_game: bool,
    pub session_locked: bool,
    pub display_off: bool,
    pub on_battery: bool,
    pub energy_saver: bool,
}

/// How often to read wireless batteries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeCadence {
    pub mouse: Duration,
    /// Pause between the starts of two earphone scans.
    pub pods: Duration,
}

/// `None` means read nothing at all: a game must keep the radio and the mouse receiver
/// to itself, and nobody sees the numbers on a dark or locked screen.
pub fn probe_cadence(ctx: ProbeContext) -> Option<ProbeCadence> {
    if ctx.fullscreen_game || ctx.session_locked || ctx.display_off {
        return None;
    }
    let (mouse_min, pods_secs) = if ctx.energy_saver {
        (20, 600)
    } else if ctx.on_battery {
        (10, 180)
    } else {
        (5, 60)
    };
    Some(ProbeCadence {
        mouse: Duration::from_secs(mouse_min * 60),
        pods: Duration::from_secs(pods_secs),
    })
}

/// `true` once per discharge. A warning that cannot be shown now stays due, and a level
/// hovering around the threshold does not warn again.
pub fn low_battery_due(
    warned: &mut HashSet<u64>,
    device: u64,
    pct: u8,
    charging: bool,
    can_show: bool,
) -> bool {
    if charging || pct > LOW_BATTERY_PCT + 5 {
        warned.remove(&device);
        return false;
    }
    pct <= LOW_BATTERY_PCT && can_show && warned.insert(device)
}

/// What an icon or a battery gauge stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceGlyph {
    Computer,
    Left,
    Right,
    Case,
    /// A pair of buds, as a whole.
    Earbuds,
    Headset,
    Speaker,
    Mouse,
    Keyboard,
    Gamepad,
    Phone,
    Other,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probing_stops_in_games_and_slows_on_battery() {
        let idle = ProbeContext::default();
        let plugged = probe_cadence(idle).expect("cadence");
        let unplugged = probe_cadence(ProbeContext {
            on_battery: true,
            ..idle
        })
        .expect("cadence");
        assert!(unplugged.pods > plugged.pods && unplugged.mouse > plugged.mouse);
        assert!(plugged.pods > PODS_SCAN_WINDOW);
        for paused in [
            ProbeContext {
                fullscreen_game: true,
                ..idle
            },
            ProbeContext {
                session_locked: true,
                ..idle
            },
            ProbeContext {
                display_off: true,
                ..idle
            },
        ] {
            assert_eq!(probe_cadence(paused), None);
        }
    }

    #[test]
    fn low_battery_warns_once_and_waits_for_a_visible_moment() {
        let mut warned = HashSet::new();
        assert!(!low_battery_due(&mut warned, 1, 10, false, false));
        assert!(low_battery_due(&mut warned, 1, 10, false, true));
        assert!(!low_battery_due(&mut warned, 1, 10, false, true));
        assert!(!low_battery_due(&mut warned, 1, 23, false, true));
        assert!(!low_battery_due(&mut warned, 1, 90, false, true));
        assert!(low_battery_due(&mut warned, 1, 20, false, true));
    }

    #[test]
    fn summary_lists_known_parts_only() {
        let part = |pct| {
            Some(PartBattery {
                pct,
                charging: false,
            })
        };
        let b = PodsBattery {
            right: part(100),
            case: part(40),
            ..Default::default()
        };
        assert_eq!(b.summary("Case"), "R 100% · Case 40%");
        assert_eq!(b.headline_pct(), Some(100));
        let headset = PodsBattery {
            single: part(60),
            ..Default::default()
        };
        assert_eq!(headset.summary("Case"), "60%");
    }
}
