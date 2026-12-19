//! Unified GlassShell motion system: spring presets, duration tokens,
//! frame-rate-independent smoothing, and Reduced Motion support.

use glass_core::{AnimationConfig, Spring, SpringConfig};
use std::sync::{Mutex, OnceLock};

static GLOBAL_MOTION: OnceLock<Mutex<MotionTokens>> = OnceLock::new();

/// Snappy cursor-enter hover response (ms).
pub const HOVER_IN_MS: f32 = 70.0;
/// Softer cursor-exit hover fade trail (ms).
pub const HOVER_OUT_MS: f32 = 160.0;
/// Subtle background recession scale behind modal dialogs / confirm sheets.
pub const RECEDE_SCALE: f32 = 0.988;
/// Paint-only lift scale for hovered cards and previews (no layout reflow).
pub const LIFT_SCALE: f32 = 1.04;
/// Default intentional hold duration for destructive Hold-to-Confirm controls (ms).
pub const HOLD_TO_CONFIRM_DEFAULT_MS: f32 = 900.0;
/// Fast asymmetric rollback duration when releasing a Hold-to-Confirm control early (ms).
pub const HOLD_TO_CONFIRM_RELEASE_MS: f32 = 200.0;

fn safe_unit(t: f32) -> f32 {
    if t.is_nan() {
        0.0
    } else {
        t.clamp(0.0, 1.0)
    }
}

fn global_motion_cell() -> &'static Mutex<MotionTokens> {
    GLOBAL_MOTION.get_or_init(|| Mutex::new(MotionTokens::default()))
}

/// Updates the process-wide runtime [`MotionTokens`] derived from user settings and OS Reduced Motion.
pub fn set_global_motion(anim: &AnimationConfig, os_reduced_motion: bool) {
    let tokens = MotionTokens::from_config(anim, os_reduced_motion);
    if let Ok(mut guard) = global_motion_cell().lock() {
        *guard = tokens;
    }
}

/// Returns the current process-wide runtime [`MotionTokens`].
pub fn global_motion() -> MotionTokens {
    global_motion_cell().lock().map(|g| *g).unwrap_or_default()
}

/// Centralized motion and animation tokens derived from [`AnimationConfig`] and OS Reduced Motion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionTokens {
    pub enabled: bool,
    pub reduced_motion: bool,
    pub intensity: f32,
    pub press_scale: f32,
    pub recede_scale: f32,
    pub lift_scale: f32,
    pub hover_in_ms: f32,
    pub hover_out_ms: f32,
    pub fast_ms: f32,
    pub normal_ms: f32,
    pub emphasized_ms: f32,
    pub open_spring: SpringConfig,
    pub close_spring: SpringConfig,
    pub snappy_spring: SpringConfig,
    pub toggle_spring: SpringConfig,
    pub layout_spring: SpringConfig,
    pub tab_spring: SpringConfig,
    pub pill_spring: SpringConfig,
}

impl Default for MotionTokens {
    fn default() -> Self {
        Self::from_config(&AnimationConfig::default(), false)
    }
}

fn scale_spring(base: SpringConfig, speed: f32) -> SpringConfig {
    let s = speed.clamp(0.25, 1.5);
    let stiffness = base.stiffness * s * s;
    let base_ratio = base.damping / (2.0 * (base.stiffness * base.mass).sqrt().max(1e-4));
    let damping = 2.0 * (stiffness * base.mass).sqrt() * base_ratio;
    SpringConfig {
        stiffness,
        damping,
        mass: base.mass,
        epsilon: base.epsilon,
    }
}

impl MotionTokens {
    /// Builds [`MotionTokens`] from user [`AnimationConfig`] and OS reduced-motion preference.
    pub fn from_config(anim: &AnimationConfig, os_reduced_motion: bool) -> Self {
        let enabled = anim.effective_enabled(os_reduced_motion);
        let intensity = anim.effective_intensity();
        if !enabled {
            return Self {
                enabled: false,
                reduced_motion: true,
                intensity,
                press_scale: 1.0,
                recede_scale: 1.0,
                lift_scale: 1.0,
                hover_in_ms: 0.0,
                hover_out_ms: 0.0,
                fast_ms: 0.0,
                normal_ms: 0.0,
                emphasized_ms: 0.0,
                open_spring: SpringConfig::NORMALIZED_SMOOTH,
                close_spring: SpringConfig::NORMALIZED_CLOSE,
                snappy_spring: SpringConfig::NORMALIZED_SNAPPY,
                toggle_spring: SpringConfig::NORMALIZED_SNAPPY,
                layout_spring: SpringConfig {
                    epsilon: 0.25,
                    ..SpringConfig::MACOS_SLIDE
                },
                tab_spring: SpringConfig::MACOS_TAB_SPRING,
                pill_spring: SpringConfig::MACOS_PILL_GLIDE,
            };
        }

        let inv_speed = 1.0 / intensity;
        Self {
            enabled: true,
            reduced_motion: false,
            intensity,
            press_scale: 0.96,
            recede_scale: RECEDE_SCALE,
            lift_scale: LIFT_SCALE,
            hover_in_ms: (HOVER_IN_MS * inv_speed).clamp(35.0, 140.0),
            hover_out_ms: (HOVER_OUT_MS * inv_speed).clamp(80.0, 320.0),
            fast_ms: (120.0 * inv_speed).clamp(60.0, 320.0),
            normal_ms: (180.0 * inv_speed).clamp(90.0, 480.0),
            emphasized_ms: (240.0 * inv_speed).clamp(120.0, 640.0),
            open_spring: scale_spring(SpringConfig::NORMALIZED_SMOOTH, intensity),
            close_spring: scale_spring(SpringConfig::NORMALIZED_CLOSE, intensity),
            snappy_spring: scale_spring(SpringConfig::NORMALIZED_SNAPPY, intensity),
            toggle_spring: scale_spring(
                SpringConfig {
                    stiffness: 380.0,
                    damping: 36.0,
                    mass: 1.0,
                    epsilon: 0.001,
                },
                intensity,
            ),
            layout_spring: scale_spring(
                SpringConfig {
                    epsilon: 0.25,
                    ..SpringConfig::MACOS_SLIDE
                },
                intensity,
            ),
            tab_spring: scale_spring(SpringConfig::MACOS_TAB_SPRING, intensity),
            pill_spring: scale_spring(SpringConfig::MACOS_PILL_GLIDE, intensity),
        }
    }

    /// Returns the asymmetric hover transition duration (`hover_in_ms` on enter, `hover_out_ms` on exit).
    pub fn hover_duration_ms(&self, hovered: bool) -> f32 {
        if hovered {
            self.hover_in_ms
        } else {
            self.hover_out_ms
        }
    }

    /// Advances a [`Spring`] by `dt` seconds, snapping immediately when motion is disabled.
    /// Returns `true` while still animating, `false` once settled.
    pub fn step_spring(&self, spring: &mut Spring, dt: f32) -> bool {
        if !self.enabled {
            spring.snap(spring.target);
            return false;
        }
        spring.step(dt)
    }

    /// Frame-rate-independent exponential smoothing toward `target`.
    /// Returns `(next_value, still_animating)`. Snaps immediately when motion is disabled.
    pub fn approach(&self, current: f32, target: f32, dt: f32, duration_ms: f32) -> (f32, bool) {
        if !self.enabled || duration_ms <= 0.0 {
            return (target, false);
        }
        let diff = target - current;
        if diff.abs() <= 0.001 {
            return (target, false);
        }
        let clamped_dt = dt.clamp(0.0002, 0.05);
        // tau = duration / 3 reaches ~95% at `duration_ms` smoothly at any refresh rate.
        let tau = (duration_ms / 1000.0 / 3.0).max(0.005);
        let alpha = 1.0 - (-clamped_dt / tau).exp();
        let next = current + diff * alpha;
        if (target - next).abs() <= 0.001 {
            (target, false)
        } else {
            (next, true)
        }
    }
}

/// Returns the asymmetric hover transition duration for `hovered` respecting `motion`.
pub fn hover_duration_ms(hovered: bool, motion: &MotionTokens) -> f32 {
    motion.hover_duration_ms(hovered)
}

/// Parametric CSS-style cubic-bezier curve evaluated via 6-step guarded Newton-Raphson iteration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubicBezier {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl CubicBezier {
    /// Crisp decelerating entrance curve (`cubic-bezier(0.16, 1.0, 0.3, 1.0)`).
    pub const ENTER: Self = Self::new(0.16, 1.0, 0.3, 1.0);
    /// Smooth low-overshoot glide curve (`cubic-bezier(0.2, 0.0, 0.0, 1.0)`).
    pub const GLIDE: Self = Self::new(0.2, 0.0, 0.0, 1.0);

    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }

    fn eval_axis(p1: f32, p2: f32, u: f32) -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
    }

    fn eval_deriv(p1: f32, p2: f32, u: f32) -> f32 {
        let inv = 1.0 - u;
        3.0 * inv * inv * p1 + 6.0 * inv * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
    }

    /// Evaluates the curve at normalized progress `t` in `[0.0, 1.0]`.
    /// Guards against `NaN`/`Inf` before clamping and falls back to bisection if the slope vanishes.
    pub fn sample(&self, t: f32) -> f32 {
        if t.is_nan() {
            return 0.0;
        }
        let x = t.clamp(0.0, 1.0);
        if x == 0.0 {
            return 0.0;
        }
        if x == 1.0 {
            return 1.0;
        }
        let x1 = safe_unit(self.x1);
        let x2 = safe_unit(self.x2);
        let mut lo = 0.0_f32;
        let mut hi = 1.0_f32;
        let mut u = x;
        for _ in 0..6 {
            let err = Self::eval_axis(x1, x2, u) - x;
            if err.abs() < 1e-5 {
                break;
            }
            if err < 0.0 {
                lo = u;
            } else {
                hi = u;
            }
            let dx = Self::eval_deriv(x1, x2, u);
            let next = if dx.is_finite() && dx.abs() >= 1e-6 {
                u - err / dx
            } else {
                0.5 * (lo + hi)
            };
            u = if next.is_finite() && next > lo && next < hi {
                next
            } else {
                0.5 * (lo + hi)
            };
        }
        let y = Self::eval_axis(self.y1, self.y2, u);
        safe_unit(y)
    }
}

/// Evaluates [`CubicBezier::ENTER`] at normalized progress `t`.
pub fn bezier_enter(t: f32) -> f32 {
    CubicBezier::ENTER.sample(t)
}

/// Evaluates [`CubicBezier::GLIDE`] at normalized progress `t`.
pub fn bezier_glide(t: f32) -> f32 {
    CubicBezier::GLIDE.sample(t)
}

/// State helper for destructive Hold-to-Confirm interactions.
///
/// Honors Reduced Motion on release (instant snap back to `0.0`) while still requiring the full
/// intentional hold duration during press so a stray tap can never confirm a destructive action.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HoldToConfirm {
    progress: f32,
    hold_ms: f32,
    release_ms: f32,
    holding: bool,
    confirmed: bool,
}

impl Default for HoldToConfirm {
    fn default() -> Self {
        Self::new(HOLD_TO_CONFIRM_DEFAULT_MS)
    }
}

impl HoldToConfirm {
    pub fn new(hold_ms: f32) -> Self {
        let safe_hold = if hold_ms.is_finite() {
            hold_ms.clamp(250.0, 5_000.0)
        } else {
            HOLD_TO_CONFIRM_DEFAULT_MS
        };
        Self {
            progress: 0.0,
            hold_ms: safe_hold,
            release_ms: HOLD_TO_CONFIRM_RELEASE_MS,
            holding: false,
            confirmed: false,
        }
    }

    /// Updates pointer/keyboard hold state. Releasing clears the latch so re-triggering requires a fresh hold.
    pub fn set_holding(&mut self, holding: bool) {
        self.holding = holding;
        if !holding {
            self.confirmed = false;
        }
    }

    pub fn is_holding(&self) -> bool {
        self.holding
    }

    pub fn progress(&self) -> f32 {
        safe_unit(self.progress)
    }

    /// Returns the progress value to paint (`0.0..=1.0`).
    pub fn visual_progress(&self, _motion: &MotionTokens) -> f32 {
        self.progress()
    }

    pub fn reset(&mut self) {
        self.progress = 0.0;
        self.holding = false;
        self.confirmed = false;
    }

    /// Advances the hold/rewind state by `dt` seconds.
    /// Returns `(still_animating, just_confirmed)`.
    pub fn step(&mut self, dt: f32, motion: &MotionTokens) -> (bool, bool) {
        let clamped_dt = if dt.is_finite() && dt > 0.0 {
            dt.clamp(0.0002, 0.05)
        } else {
            0.0
        };
        if self.holding {
            if self.confirmed {
                self.progress = 1.0;
                return (false, false);
            }
            let step_p = (clamped_dt * 1000.0) / self.hold_ms.max(1.0);
            self.progress = safe_unit(self.progress + step_p);
            if self.progress >= 1.0 {
                self.confirmed = true;
                return (false, true);
            }
            return (true, false);
        }
        if self.progress <= 0.0 {
            self.progress = 0.0;
            return (false, false);
        }
        if !motion.enabled || self.release_ms <= 0.0 {
            self.progress = 0.0;
            return (false, false);
        }
        let rewind_p = (clamped_dt * 1000.0) / self.release_ms;
        self.progress = safe_unit(self.progress - rewind_p);
        (self.progress > 0.0, false)
    }
}

/// Smooth cubic ease-out for normalized `t` in `[0.0, 1.0]`.
pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - safe_unit(t);
    1.0 - u * u * u
}

/// Smooth cubic ease-in-out for normalized `t` in `[0.0, 1.0]`.
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let x = safe_unit(t);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) * 0.5
    }
}

/// Crisp quintic ease-out for normalized `t` in `[0.0, 1.0]`.
pub fn ease_out_quint(t: f32) -> f32 {
    let u = 1.0 - safe_unit(t);
    1.0 - u * u * u * u * u
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduced_motion_snaps_springs_and_approach_immediately() {
        let mut cfg = AnimationConfig::default();
        cfg.reduced_motion = true;
        let m = MotionTokens::from_config(&cfg, false);
        assert!(!m.enabled);
        assert!(m.reduced_motion);
        assert_eq!(m.fast_ms, 0.0);

        let mut s = Spring::new(0.0, m.open_spring);
        s.set_target(1.0);
        assert!(!m.step_spring(&mut s, 1.0 / 60.0));
        assert_eq!(s.value, 1.0);

        let (v, anim) = m.approach(0.2, 0.95, 1.0 / 60.0, 180.0);
        assert!(!anim);
        assert_eq!(v, 0.95);
    }

    #[test]
    fn os_reduced_motion_is_respected_when_configured() {
        let mut cfg = AnimationConfig::default();
        cfg.respect_os_reduced_motion = true;
        let m_os = MotionTokens::from_config(&cfg, true);
        assert!(!m_os.enabled);

        cfg.respect_os_reduced_motion = false;
        let m_override = MotionTokens::from_config(&cfg, true);
        assert!(m_override.enabled);
    }

    #[test]
    fn normal_motion_converges_smoothly_across_refresh_rates() {
        let m = MotionTokens::default();
        assert!(m.enabled);
        for dt in [1.0 / 60.0_f32, 1.0 / 120.0, 1.0 / 240.0] {
            let mut s = Spring::new(0.0, m.open_spring);
            s.set_target(1.0);
            let mut steps = 0;
            while m.step_spring(&mut s, dt) && steps < 1000 {
                steps += 1;
            }
            assert!(s.is_settled());
            assert!((s.value - 1.0).abs() < 0.002);

            let mut v = 0.0_f32;
            let mut a_steps = 0;
            loop {
                let (next, moving) = m.approach(v, 1.0, dt, m.fast_ms);
                v = next;
                a_steps += 1;
                if !moving || a_steps > 1000 {
                    break;
                }
            }
            assert!((v - 1.0).abs() < 0.002);
        }
    }

    #[test]
    fn global_motion_updates_and_restores_cleanly() {
        let mut cfg = AnimationConfig::default();
        cfg.reduced_motion = true;
        set_global_motion(&cfg, false);
        let reduced = global_motion();
        assert!(!reduced.enabled);
        assert!(reduced.reduced_motion);

        set_global_motion(&AnimationConfig::default(), false);
        let restored = global_motion();
        assert!(restored.enabled);
        assert!(!restored.reduced_motion);
    }

    #[test]
    fn intensity_scales_durations_and_convergence_speed() {
        let mut slow_cfg = AnimationConfig::default();
        slow_cfg.intensity = 0.5;
        let mut fast_cfg = AnimationConfig::default();
        fast_cfg.intensity = 1.5;

        let slow = MotionTokens::from_config(&slow_cfg, false);
        let fast = MotionTokens::from_config(&fast_cfg, false);
        assert!(fast.normal_ms < slow.normal_ms);
        assert!(fast.open_spring.stiffness > slow.open_spring.stiffness);
    }

    #[test]
    fn easing_curves_are_bounded_and_monotonic() {
        for f in [
            ease_out_cubic,
            ease_in_out_cubic,
            ease_out_quint,
            bezier_enter,
            bezier_glide,
        ] {
            assert_eq!(f(f32::NAN), 0.0);
            assert_eq!(f(f32::NEG_INFINITY), 0.0);
            assert_eq!(f(f32::INFINITY), 1.0);
            assert_eq!(f(-1.0), 0.0);
            assert_eq!(f(0.0), 0.0);
            assert_eq!(f(1.0), 1.0);
            assert_eq!(f(2.0), 1.0);
            let mut prev = 0.0;
            for i in 1..=20 {
                let v = f(i as f32 / 20.0);
                assert!(v.is_finite() && v >= prev && v <= 1.0);
                prev = v;
            }
        }
        // Enter curve decelerates sharply (well past 0.5 by t=0.25).
        assert!(bezier_enter(0.25) > 0.6);
        assert!(bezier_glide(0.25) > bezier_glide(0.1));
    }

    #[test]
    fn micro_polish_tokens_and_hold_to_confirm_respect_reduced_motion() {
        let normal = MotionTokens::default();
        assert_eq!(normal.hover_in_ms, HOVER_IN_MS);
        assert_eq!(normal.hover_out_ms, HOVER_OUT_MS);
        assert_eq!(hover_duration_ms(true, &normal), HOVER_IN_MS);
        assert_eq!(hover_duration_ms(false, &normal), HOVER_OUT_MS);
        assert_eq!(normal.recede_scale, RECEDE_SCALE);
        assert_eq!(normal.lift_scale, LIFT_SCALE);

        let mut reduced_cfg = AnimationConfig::default();
        reduced_cfg.reduced_motion = true;
        let reduced = MotionTokens::from_config(&reduced_cfg, false);
        assert_eq!(reduced.hover_in_ms, 0.0);
        assert_eq!(reduced.hover_out_ms, 0.0);
        assert_eq!(reduced.recede_scale, 1.0);
        assert_eq!(reduced.lift_scale, 1.0);

        // Holding never fires immediately even under reduced motion; releasing snaps under reduced motion.
        let mut h = HoldToConfirm::new(400.0);
        h.set_holding(true);
        let (anim, fired) = h.step(0.05, &reduced);
        assert!(anim);
        assert!(!fired);
        assert!(h.progress() > 0.0 && h.progress() < 1.0);

        // Early release under reduced motion snaps cleanly to 0 in one frame.
        h.set_holding(false);
        let (anim_rel, fired_rel) = h.step(0.016, &reduced);
        assert!(!anim_rel);
        assert!(!fired_rel);
        assert_eq!(h.progress(), 0.0);

        // Full hold under normal motion confirms exactly once, and early release rewinds asymmetrically.
        h.set_holding(true);
        let mut confirmed_count = 0;
        for _ in 0..20 {
            let (_, just) = h.step(0.05, &normal);
            if just {
                confirmed_count += 1;
            }
        }
        assert_eq!(confirmed_count, 1);
        assert_eq!(h.progress(), 1.0);
        h.set_holding(false);
        let (anim_back, _) = h.step(0.05, &normal);
        assert!(anim_back);
        assert!(h.progress() > 0.6 && h.progress() < 0.9);
        assert!(!h.step(f32::NAN, &normal).1);
    }
}
