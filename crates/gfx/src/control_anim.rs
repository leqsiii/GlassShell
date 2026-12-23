//! Springs for switches and segmented controls in dialogs that otherwise paint on demand.

use glass_core::{Spring, SpringConfig};
use std::time::Instant;

/// One spring per control, created at rest the first time the control is drawn.
#[derive(Default)]
pub struct ControlAnims {
    springs: Vec<(u32, Spring)>,
    last: Option<Instant>,
}

impl ControlAnims {
    /// A key for a switch known by its label, so it stays the same when rows move.
    pub fn key_of(label: &str) -> u32 {
        label.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        })
    }

    /// Position of control `key` on its way to `target`.
    pub fn value(&mut self, key: u32, target: f32, config: SpringConfig) -> f32 {
        match self.springs.iter_mut().find(|(k, _)| *k == key) {
            Some((_, spring)) => {
                spring.set_target(target);
                spring.value
            }
            None => {
                self.springs.push((key, Spring::new(target, config)));
                target
            }
        }
    }

    pub fn is_moving(&self) -> bool {
        self.springs.iter().any(|(_, s)| !s.is_settled())
    }

    /// Advances every spring by one frame; `true` while any of them still moves.
    pub fn step(&mut self, motion: &crate::MotionTokens) -> bool {
        let now = Instant::now();
        let dt = self
            .last
            .map_or(1.0 / 120.0, |at| (now - at).as_secs_f32())
            .clamp(0.0002, 0.025);
        let mut moving = false;
        for (_, spring) in &mut self.springs {
            moving |= motion.step_spring(spring, dt);
        }
        self.last = moving.then_some(now);
        moving
    }
}

/// Hover highlight of rows and buttons in a popup that paints on demand: it comes fast, leaves
/// slower, and the one being left fades while the next one lights up.
pub struct HoverFade<T> {
    hovered: Option<T>,
    glows: Vec<Glow<T>>,
    in_ms: f32,
    out_ms: f32,
}

struct Glow<T> {
    target: T,
    from: f32,
    to: f32,
    since: Instant,
}

/// Steps between dark and lit, so that a fade does not fill the brush cache with colors.
const GLOW_STEPS: f32 = 16.0;

impl<T> Default for HoverFade<T> {
    fn default() -> Self {
        Self {
            hovered: None,
            glows: Vec::new(),
            in_ms: 0.0,
            out_ms: 0.0,
        }
    }
}

impl<T: Copy + PartialEq> HoverFade<T> {
    /// Call it when painting starts, with what is under the pointer now.
    pub fn follow(&mut self, hovered: Option<T>, motion: &crate::MotionTokens) {
        self.follow_at(hovered, motion, Instant::now());
    }

    fn follow_at(&mut self, hovered: Option<T>, motion: &crate::MotionTokens, now: Instant) {
        (self.in_ms, self.out_ms) = (motion.hover_in_ms, motion.hover_out_ms);
        if hovered != self.hovered {
            for (target, to) in [(self.hovered, 0.0), (hovered, 1.0)] {
                let Some(target) = target else { continue };
                let from = self.level_at(target, now);
                self.glows.retain(|g| g.target != target);
                self.glows.push(Glow {
                    target,
                    from,
                    to,
                    since: now,
                });
            }
            self.hovered = hovered;
        }
        let out_ms = self.out_ms;
        self.glows
            .retain(|g| g.to > 0.0 || ms_since(g.since, now) < out_ms);
    }

    /// How lit `target` is, from `0.0` to `1.0`.
    pub fn level(&self, target: T) -> f32 {
        (self.level_at(target, Instant::now()) * GLOW_STEPS).round() / GLOW_STEPS
    }

    fn level_at(&self, target: T, now: Instant) -> f32 {
        let Some(g) = self.glows.iter().find(|g| g.target == target) else {
            return 0.0;
        };
        let ms = if g.to > 0.0 { self.in_ms } else { self.out_ms };
        let t = if ms > 0.0 {
            (ms_since(g.since, now) / ms).min(1.0)
        } else {
            1.0
        };
        g.from + (g.to - g.from) * crate::motion::ease_out_cubic(t)
    }

    /// While `true` the popup has to keep painting.
    pub fn is_moving(&self) -> bool {
        let now = Instant::now();
        self.glows.iter().any(|g| {
            ms_since(g.since, now) < if g.to > 0.0 { self.in_ms } else { self.out_ms }
                || g.to == 0.0
        })
    }
}

fn ms_since(since: Instant, now: Instant) -> f32 {
    now.saturating_duration_since(since).as_secs_f32() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_control_rests_and_a_changed_one_moves() {
        let config = SpringConfig::NORMALIZED_SNAPPY;
        let mut anims = ControlAnims::default();
        assert_eq!(anims.value(1, 1.0, config), 1.0);
        assert!(!anims.is_moving());
        assert_eq!(anims.value(1, 0.0, config), 1.0);
        assert!(anims.is_moving());
    }
    #[test]
    fn a_highlight_fades_and_a_quick_return_does_not_jump() {
        let motion = crate::MotionTokens::default();
        let t0 = Instant::now();
        let at = |ms: u64| t0 + std::time::Duration::from_millis(ms);
        let mut fade = HoverFade::default();
        fade.follow_at(Some(1), &motion, at(0));
        assert_eq!(fade.level_at(1, at(0)), 0.0);
        assert_eq!(fade.level_at(1, at(200)), 1.0);
        fade.follow_at(Some(2), &motion, at(200));
        let leaving = fade.level_at(1, at(230));
        assert!(leaving > 0.0 && leaving < 1.0);
        fade.follow_at(Some(1), &motion, at(230));
        assert!((fade.level_at(1, at(230)) - leaving).abs() < 0.001);
        fade.follow_at(None, &motion, at(500));
        fade.follow_at(None, &motion, at(900));
        assert!(fade.glows.is_empty());
    }

    #[test]
    fn reduced_motion_switches_the_highlight_at_once() {
        let motion =
            crate::MotionTokens::from_config(&glass_core::AnimationConfig::default(), true);
        let mut fade = HoverFade::default();
        fade.follow(Some(1), &motion);
        assert_eq!(fade.level(1), 1.0);
        fade.follow(None, &motion);
        assert_eq!(fade.level(1), 0.0);
        assert!(!fade.is_moving());
    }
}
