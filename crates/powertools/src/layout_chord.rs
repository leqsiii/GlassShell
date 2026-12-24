//! Recognizes the shortcuts that switch the keyboard layout, for the layout keyboard hook.
//!
//! Windows drops the switch now and then: a busy window, a key released in an unusual order,
//! another program with a keyboard hook. The hook only reports a finished shortcut; the UI thread
//! then looks whether the layout changed and asks for the same switch if it did not.

use glass_win_shell::keyboard_layout::LayoutChord;

pub(crate) const SHIFT_L: u8 = 1;
pub(crate) const SHIFT_R: u8 = 1 << 1;
pub(crate) const ALT_L: u8 = 1 << 2;
pub(crate) const ALT_R: u8 = 1 << 3;
pub(crate) const CTRL_L: u8 = 1 << 4;
pub(crate) const CTRL_R: u8 = 1 << 5;
pub(crate) const WIN: u8 = 1 << 6;
const SHIFT: u8 = SHIFT_L | SHIFT_R;
const CTRL: u8 = CTRL_L | CTRL_R;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChordKey {
    /// One of the modifier bits above.
    Modifier(u8),
    Grave,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Chord {
    pub kind: LayoutChord,
    /// The right `Shift` goes through the list backwards, as in Windows.
    pub backward: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChordStep {
    None,
    /// All keys are down: the layout has not changed yet.
    Armed,
    /// A key went up with no other key in between.
    Done(Chord),
}

/// Follows one shortcut at a time.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ChordTracker {
    armed: Option<Chord>,
    /// `Alt+Tab`, `Ctrl+C`...: the modifiers still held belong to that shortcut.
    in_other_shortcut: bool,
}

impl ChordTracker {
    pub(crate) const fn new() -> Self {
        Self {
            armed: None,
            in_other_shortcut: false,
        }
    }

    /// `held` is the modifiers that were down before this event.
    pub(crate) fn on_key(&mut self, key: ChordKey, down: bool, held: u8) -> ChordStep {
        if held == 0 {
            self.in_other_shortcut = false;
        }
        if !down {
            let done = match (key, self.armed) {
                (ChordKey::Modifier(_), Some(c)) => c.kind != LayoutChord::Grave,
                (ChordKey::Grave, Some(c)) => c.kind == LayoutChord::Grave,
                _ => false,
            };
            return match self.armed.take_if(|_| done) {
                Some(chord) => ChordStep::Done(chord),
                None => ChordStep::None,
            };
        }
        let chord = match key {
            // Auto-repeat of a key that is already down.
            ChordKey::Modifier(bit) if held & bit != 0 => return ChordStep::None,
            ChordKey::Modifier(bit) => modifier_chord(held | bit),
            ChordKey::Grave if held == 0 => Some(Chord {
                kind: LayoutChord::Grave,
                backward: false,
            }),
            ChordKey::Grave | ChordKey::Other => {
                self.in_other_shortcut |= held & !SHIFT != 0;
                None
            }
        };
        let was_armed = self.armed.is_some();
        self.armed = chord.filter(|_| !self.in_other_shortcut);
        if self.armed.is_some() && !was_armed {
            ChordStep::Armed
        } else {
            ChordStep::None
        }
    }
}

/// The right `Alt` is left out: it is `AltGr` on many layouts and arrives as `Ctrl+Alt`.
fn modifier_chord(held: u8) -> Option<Chord> {
    let kind = match held & !SHIFT {
        ALT_L => LayoutChord::LeftAltShift,
        ctrl if ctrl != 0 && ctrl & !CTRL == 0 => LayoutChord::CtrlShift,
        _ => return None,
    };
    (held & SHIFT != 0).then_some(Chord {
        kind,
        backward: held & SHIFT == SHIFT_R,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays `(key, down)` events and returns the finished shortcuts.
    fn play(events: &[(ChordKey, bool)]) -> Vec<(LayoutChord, bool)> {
        let mut tracker = ChordTracker::new();
        let mut held = 0;
        let mut done = Vec::new();
        for &(key, down) in events {
            if let ChordStep::Done(c) = tracker.on_key(key, down, held) {
                done.push((c.kind, c.backward));
            }
            if let ChordKey::Modifier(bit) = key {
                held = if down { held | bit } else { held & !bit };
            }
        }
        done
    }

    const fn m(bit: u8) -> ChordKey {
        ChordKey::Modifier(bit)
    }

    #[test]
    fn any_order_of_press_and_release_counts_once() {
        for (first, second) in [(ALT_L, SHIFT_L), (SHIFT_L, ALT_L)] {
            for (up1, up2) in [(first, second), (second, first)] {
                let events = [
                    (m(first), true),
                    (m(second), true),
                    (m(up1), false),
                    (m(up2), false),
                ];
                assert_eq!(play(&events), [(LayoutChord::LeftAltShift, false)]);
            }
        }
    }

    #[test]
    fn repeated_shift_with_alt_held_switches_each_time() {
        let events = [
            (m(ALT_L), true),
            (m(SHIFT_L), true),
            (m(SHIFT_L), true),
            (m(SHIFT_L), false),
            (m(SHIFT_R), true),
            (m(SHIFT_R), false),
            (m(ALT_L), false),
        ];
        assert_eq!(
            play(&events),
            [
                (LayoutChord::LeftAltShift, false),
                (LayoutChord::LeftAltShift, true)
            ]
        );
    }

    #[test]
    fn other_shortcuts_never_switch_the_layout() {
        // Ctrl+Shift+S
        let save_as = [
            (m(CTRL_L), true),
            (m(SHIFT_L), true),
            (ChordKey::Other, true),
            (ChordKey::Other, false),
            (m(SHIFT_L), false),
            (m(CTRL_L), false),
        ];
        // Alt+Tab, then Shift to go back
        let alt_tab = [
            (m(ALT_L), true),
            (ChordKey::Other, true),
            (ChordKey::Other, false),
            (m(SHIFT_L), true),
            (m(SHIFT_L), false),
            (m(ALT_L), false),
        ];
        // Shift with AltGr, which arrives as left Ctrl and right Alt
        let alt_gr = [
            (m(SHIFT_L), true),
            (m(CTRL_L), true),
            (m(ALT_R), true),
            (m(ALT_R), false),
            (m(CTRL_L), false),
            (m(SHIFT_L), false),
        ];
        let win = [
            (m(WIN), true),
            (m(ALT_L), true),
            (m(SHIFT_L), true),
            (m(SHIFT_L), false),
        ];
        for events in [&save_as[..], &alt_tab, &alt_gr, &win] {
            assert_eq!(play(events), []);
        }
    }

    #[test]
    fn a_capital_letter_before_the_shortcut_does_not_block_it() {
        let events = [
            (m(SHIFT_L), true),
            (ChordKey::Other, true),
            (ChordKey::Other, false),
            (m(ALT_L), true),
            (m(ALT_L), false),
            (m(SHIFT_L), false),
        ];
        assert_eq!(play(&events), [(LayoutChord::LeftAltShift, false)]);
    }

    #[test]
    fn grave_counts_only_on_its_own() {
        let alone = [(ChordKey::Grave, true), (ChordKey::Grave, false)];
        assert_eq!(play(&alone), [(LayoutChord::Grave, false)]);
        let tilde = [
            (m(SHIFT_L), true),
            (ChordKey::Grave, true),
            (ChordKey::Grave, false),
            (m(SHIFT_L), false),
        ];
        assert_eq!(play(&tilde), []);
    }
}
