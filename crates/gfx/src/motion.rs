//! Unified GlassShell motion system: spring presets, duration tokens,
//! frame-rate-independent smoothing, and Reduced Motion support.

use glass_core::{AnimationConfig, Spring, SpringConfig};
use std::sync::{Mutex, OnceLock};

static GLOBAL_MOTION: OnceLock<Mutex<MotionTokens>> = OnceLock::new();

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
    global_motion_cell()
        .lock()
        .map(|g| *g)
        .unwrap_or_default()
}

/// Centralized motion and animation tokens derived from [`AnimationConfig`] and OS Reduced Motion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionTokens {
    pub enabled: bool,
    pub reduced_motion: bool,
    pub intensity: f32,
    pub press_scale: f32,
    pub fast_ms: f32,
    pub normal_ms: f32,
    pub emphasized_ms: f32,
    pub open_spring: SpringConfig,
    pub close_spring: SpringConfig,
    pub snappy_spring: SpringConfig,
    pub toggle_spring: SpringConfig,
    pub layout_spring: SpringConfig,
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
            };
        }

        let inv_speed = 1.0 / intensity;
        Self {
            enabled: true,
            reduced_motion: false,
            intensity,
            press_scale: 0.96,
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
        let clamped_dt = dt.clamp(0.0005, 0.05);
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

/// Smooth cubic ease-out for normalized `t` in `[0.0, 1.0]`.
pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// Smooth cubic ease-in-out for normalized `t` in `[0.0, 1.0]`.
pub fn ease_in_out_cubic(t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0);
    if x < 0.5 {
        4.0 * x * x * x
    } else {
        1.0 - (-2.0 * x + 2.0).powi(3) * 0.5
    }
}

/// Crisp quintic ease-out for normalized `t` in `[0.0, 1.0]`.
pub fn ease_out_quint(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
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
        for f in [ease_out_cubic, ease_in_out_cubic, ease_out_quint] {
            assert_eq!(f(-1.0), 0.0);
            assert_eq!(f(0.0), 0.0);
            assert_eq!(f(1.0), 1.0);
            assert_eq!(f(2.0), 1.0);
            let mut prev = 0.0;
            for i in 1..=20 {
                let v = f(i as f32 / 20.0);
                assert!(v >= prev && v <= 1.0);
                prev = v;
            }
        }
    }
}
