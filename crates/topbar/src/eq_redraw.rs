//! Dirty check for the TopBar media equalizer.
//!
//! The frame loop ticks at VSync while media plays, but the bar is repainted only when something
//! on screen would actually differ from the last painted frame.

use glass_win_shell::{AudioVizFrame, MASTER_VIZ_BARS};

/// Smallest normalised change worth a repaint. Compared against the last *painted* values, so
/// slow drift accumulates until it becomes visible instead of being lost frame by frame.
const EQ_REDRAW_EPSILON: f32 = 0.012;

const BAR_COUNT: usize = 5;
const FALLBACK_FREQS: [f32; BAR_COUNT] = [0.95, 1.35, 1.65, 1.20, 0.85];
const FALLBACK_PHASES: [f32; BAR_COUNT] = [0.0, 0.9, 1.7, 2.6, 3.4];

/// Normalised heights (before the static envelope) of the five TopBar equalizer bars.
pub(crate) fn eq_bar_amps(levels: [f32; 4], real_capture: bool, phase: f32) -> [f32; BAR_COUNT] {
    std::array::from_fn(|i| {
        if real_capture {
            match i {
                0 => levels[0],
                1 => levels[0] * 0.4 + levels[1] * 0.6,
                2 => levels[1] * 0.5 + levels[2] * 0.5,
                3 => levels[2] * 0.6 + levels[3] * 0.4,
                _ => levels[3],
            }
            .clamp(0.0, 1.0)
        } else {
            ((phase * FALLBACK_FREQS[i] + FALLBACK_PHASES[i]).sin() * 0.5 + 0.5).clamp(0.15, 0.95)
        }
    })
}

/// Everything audio-driven that the TopBar (compact bars and notch) paints.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct EqPaint {
    amps: [f32; BAR_COUNT],
    bars: [f32; MASTER_VIZ_BARS],
    beat: f32,
    /// Whole second of the playback position shown by the open notch player (`0` when closed).
    progress_second: u64,
}

impl Default for EqPaint {
    fn default() -> Self {
        Self {
            amps: [0.0; BAR_COUNT],
            bars: [0.0; MASTER_VIZ_BARS],
            beat: 0.0,
            progress_second: 0,
        }
    }
}

impl EqPaint {
    pub(crate) fn capture(vf: &AudioVizFrame, playing: bool, progress_second: u64) -> Self {
        Self {
            // Paused media draws static dots, whatever the phase does.
            amps: if playing {
                eq_bar_amps(vf.mini_bars, vf.real_capture, vf.phase)
            } else {
                [0.0; BAR_COUNT]
            },
            bars: vf.bars,
            beat: vf.beat_pulse,
            progress_second,
        }
    }

    /// Only the compact bars: all that is visible while the notch is closed.
    pub(crate) fn compact_differs_from(&self, painted: &Self) -> bool {
        self.amps
            .iter()
            .zip(&painted.amps)
            .any(|(a, b)| (a - b).abs() >= EQ_REDRAW_EPSILON)
    }

    pub(crate) fn differs_from(&self, painted: &Self) -> bool {
        let moved = |a: f32, b: f32| (a - b).abs() >= EQ_REDRAW_EPSILON;
        self.progress_second != painted.progress_second
            || moved(self.beat, painted.beat)
            || self
                .amps
                .iter()
                .zip(&painted.amps)
                .any(|(&a, &b)| moved(a, b))
            || self
                .bars
                .iter()
                .zip(&painted.bars)
                .any(|(&a, &b)| moved(a, b))
    }
}

/// Why the current animation frame might need a repaint.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct FrameDamage {
    /// The loop is being kept awake by the equalizer.
    pub eq_driven: bool,
    /// A spring is still moving.
    pub motion: bool,
    /// Springs moved on the previous frame: their settled values still need one paint.
    pub motion_ended: bool,
    /// State changed and somebody asked for a frame.
    pub requested: bool,
    /// The equalizer would look different.
    pub eq_changed: bool,
}

impl FrameDamage {
    /// Nothing but the equalizer changed: the rest of the bar can come from a snapshot.
    pub(crate) fn only_eq(self) -> bool {
        self.eq_driven && self.eq_changed && !(self.motion || self.motion_ended || self.requested)
    }

    /// Frames not driven by the equalizer always paint, as before.
    pub(crate) fn needs_render(self) -> bool {
        !self.eq_driven || self.motion || self.motion_ended || self.requested || self.eq_changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(level: f32, real_capture: bool, phase: f32) -> AudioVizFrame {
        AudioVizFrame {
            bars: [level; MASTER_VIZ_BARS],
            mini_bars: [level; 4],
            beat_pulse: 0.0,
            peak_energy: level,
            real_capture,
            phase,
        }
    }

    #[test]
    fn compact_check_ignores_what_only_the_open_notch_shows() {
        let painted = EqPaint::capture(&frame(0.4, true, 0.0), true, 0);
        let mut next = painted;
        next.beat = 1.0;
        next.bars[20] = 1.0;
        assert!(next.differs_from(&painted));
        assert!(!next.compact_differs_from(&painted));
        next.amps[2] = 1.0;
        assert!(next.compact_differs_from(&painted));
    }

    #[test]
    fn only_eq_frames_exclude_motion_and_requests() {
        let eq = FrameDamage {
            eq_driven: true,
            eq_changed: true,
            ..Default::default()
        };
        assert!(eq.only_eq());
        for other in [
            FrameDamage { motion: true, ..eq },
            FrameDamage {
                motion_ended: true,
                ..eq
            },
            FrameDamage {
                requested: true,
                ..eq
            },
            FrameDamage {
                eq_changed: false,
                ..eq
            },
            FrameDamage {
                eq_driven: false,
                ..eq
            },
        ] {
            assert!(!other.only_eq());
        }
    }

    #[test]
    fn identical_frame_is_clean() {
        let a = EqPaint::capture(&frame(0.4, true, 0.0), true, 0);
        // Real capture ignores the phase, which advances on every frame.
        let b = EqPaint::capture(&frame(0.4, true, 1.3), true, 0);
        assert!(!b.differs_from(&a));
    }

    #[test]
    fn sub_threshold_drift_accumulates_against_painted_frame() {
        let painted = EqPaint::capture(&frame(0.400, true, 0.0), true, 0);
        let one_step = EqPaint::capture(&frame(0.408, true, 0.0), true, 0);
        let two_steps = EqPaint::capture(&frame(0.416, true, 0.0), true, 0);
        assert!(!one_step.differs_from(&painted));
        assert!(two_steps.differs_from(&painted));
    }

    #[test]
    fn fallback_wave_repaints_when_phase_moves() {
        let a = EqPaint::capture(&frame(0.0, false, 0.0), true, 0);
        let b = EqPaint::capture(&frame(0.0, false, 0.6), true, 0);
        assert!(b.differs_from(&a));
    }

    #[test]
    fn paused_dots_ignore_phase() {
        let a = EqPaint::capture(&frame(0.0, false, 0.0), false, 0);
        let b = EqPaint::capture(&frame(0.0, false, 2.0), false, 0);
        assert!(!b.differs_from(&a));
    }

    #[test]
    fn open_player_repaints_once_per_second() {
        let a = EqPaint::capture(&frame(0.0, true, 0.0), true, 41);
        assert!(!EqPaint::capture(&frame(0.0, true, 0.1), true, 41).differs_from(&a));
        assert!(EqPaint::capture(&frame(0.0, true, 0.1), true, 42).differs_from(&a));
    }

    #[test]
    fn render_gate() {
        let idle_eq = FrameDamage {
            eq_driven: true,
            ..FrameDamage::default()
        };
        assert!(!idle_eq.needs_render());
        for damage in [
            FrameDamage {
                motion: true,
                ..idle_eq
            },
            FrameDamage {
                motion_ended: true,
                ..idle_eq
            },
            FrameDamage {
                requested: true,
                ..idle_eq
            },
            FrameDamage {
                eq_changed: true,
                ..idle_eq
            },
            FrameDamage::default(),
        ] {
            assert!(damage.needs_render(), "{damage:?}");
        }
    }
}
