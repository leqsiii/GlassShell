/// Critically / lightly damped spring physics matching macOS motion curves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringConfig {
    pub stiffness: f32,
    pub damping: f32,
    pub mass: f32,
    pub epsilon: f32,
}

impl SpringConfig {
    /// Snappy, silky macOS dock icon magnification (zero overshoot, sub-pixel tail).
    pub const MACOS_MAGNIFY: Self = Self {
        stiffness: 430.0,
        damping: 41.0,
        mass: 1.0,
        epsilon: 0.015,
    };

    /// Playful macOS launch bounce.
    pub const MACOS_BOUNCE: Self = Self {
        stiffness: 320.0,
        damping: 12.0,
        mass: 1.0,
        epsilon: 0.1,
    };

    /// Smooth hide/show slide for dock and tooltips.
    pub const MACOS_SLIDE: Self = Self {
        stiffness: 290.0,
        damping: 33.4,
        mass: 1.0,
        epsilon: 0.02,
    };

    /// Returns a critically-damped slide spring scaled by user speed multiplier (`0.4..=2.5`).
    pub fn scaled_slide(speed: f32) -> Self {
        let s = speed.clamp(0.4, 2.5);
        // Keeping damping ~ 2 * sqrt(stiffness) preserves crisp zero-overshoot macOS feel at any speed
        let stiffness = 290.0 * s * s;
        let damping = 2.0 * stiffness.sqrt() * 0.96;
        Self {
            stiffness,
            damping,
            mass: 1.0,
            epsilon: 0.05,
        }
    }

    /// Ultra-smooth opacity transitions.
    pub const MACOS_FADE: Self = Self {
        stiffness: 240.0,
        damping: 30.0,
        mass: 1.0,
        epsilon: 0.002,
    };

    /// High-refresh normalized [0..1] open & page transition spring (critically damped ~185ms).
    pub const NORMALIZED_SMOOTH: Self = Self {
        stiffness: 280.0,
        damping: 33.5,
        mass: 1.0,
        epsilon: 0.0008,
    };

    /// Crisp high-refresh normalized [0..1] popup & hover scale spring.
    pub const NORMALIZED_SNAPPY: Self = Self {
        stiffness: 340.0,
        damping: 36.8,
        mass: 1.0,
        epsilon: 0.0008,
    };

    /// Fast, silky normalized [0..1] dismiss spring (~95ms, asymmetric exit, never blocks clicks).
    pub const NORMALIZED_CLOSE: Self = Self {
        stiffness: 500.0,
        damping: 44.7,
        mass: 1.0,
        epsilon: 0.001,
    };

    /// Organic macOS-inspired tab content spring (zeta ≈ 0.78, lively settle ~250ms).
    pub const MACOS_TAB_SPRING: Self = Self {
        stiffness: 420.0,
        damping: 32.0,
        mass: 1.0,
        epsilon: 0.001,
    };

    /// Snappy floating glass sidebar pill glide (zeta ≈ 0.80, ~210ms settle).
    pub const MACOS_PILL_GLIDE: Self = Self {
        stiffness: 460.0,
        damping: 34.5,
        mass: 1.0,
        epsilon: 0.15,
    };
}

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub config: SpringConfig,
}

impl Spring {
    pub fn new(initial: f32, config: SpringConfig) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            config,
        }
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn impulse(&mut self, velocity: f32) {
        self.velocity += velocity;
    }

    pub fn is_settled(&self) -> bool {
        (self.target - self.value).abs() <= self.config.epsilon
            && self.velocity.abs() <= self.config.epsilon * 2.0
    }

    /// Exact closed-form analytical damped harmonic oscillator integration in `f64` precision.
    /// Mathematically frame-rate-invariant across ANY refresh rate (60, 120, 240, 360, 480, 540, 720+ Hz)
    /// with zero substep drift, matching iOS/macOS `CASpringAnimation` physics.
    /// Returns `true` if still animating, `false` once settled.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }

        // Support up to ~5000 Hz frame intervals while guarding against sleep/pause spikes.
        let t = (dt as f64).clamp(0.0002, 0.05);
        let mass = (self.config.mass as f64).max(1e-4);
        let k = (self.config.stiffness as f64).max(1e-4);
        let c = (self.config.damping as f64).max(0.0);
        let target = self.target as f64;
        let x0 = self.value as f64 - target;
        let v0 = self.velocity as f64;

        let omega_n = (k / mass).sqrt();
        let zeta = c / (2.0 * (k * mass).sqrt());

        let (x, v) = if zeta < 1.0 - 1e-6 {
            // Underdamped (smooth macOS bounce / soft spring tail)
            let omega_d = omega_n * (1.0 - zeta * zeta).sqrt();
            let decay = (-zeta * omega_n * t).exp();
            let cos_t = (omega_d * t).cos();
            let sin_t = (omega_d * t).sin();
            let b = (v0 + zeta * omega_n * x0) / omega_d;
            let pos = decay * (x0 * cos_t + b * sin_t);
            let vel = decay
                * ((-zeta * omega_n * x0 + b * omega_d) * cos_t
                    - (x0 * omega_d + zeta * omega_n * b) * sin_t);
            (pos, vel)
        } else if zeta <= 1.0 + 1e-6 {
            // Critically damped (fastest possible zero-overshoot convergence)
            let decay = (-omega_n * t).exp();
            let coeff = v0 + omega_n * x0;
            let pos = decay * (x0 + coeff * t);
            let vel = decay * (v0 - omega_n * coeff * t);
            (pos, vel)
        } else {
            // Overdamped
            let root = (zeta * zeta - 1.0).sqrt();
            let r1 = -omega_n * (zeta - root);
            let r2 = -omega_n * (zeta + root);
            let c2 = (v0 - r1 * x0) / (r2 - r1);
            let c1 = x0 - c2;
            let e1 = (r1 * t).exp();
            let e2 = (r2 * t).exp();
            (c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
        };

        if x.is_finite() && v.is_finite() {
            self.value = (target + x) as f32;
            self.velocity = v as f32;
        } else {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }

        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_converges_to_target_and_settles() {
        let mut s = Spring::new(54.0, SpringConfig::MACOS_MAGNIFY);
        s.set_target(90.0);
        let mut steps = 0;
        while s.step(1.0 / 240.0) && steps < 2000 {
            steps += 1;
        }
        assert!(s.is_settled());
        assert!((s.value - 90.0).abs() < 0.1);
        assert!(steps < 500, "spring took too long to settle: {steps}");
    }

    #[test]
    fn spring_bounce_returns_to_rest() {
        let mut s = Spring::new(0.0, SpringConfig::MACOS_BOUNCE);
        s.impulse(-680.0);
        let mut saw_jump = false;
        let mut steps = 0;
        while s.step(1.0 / 120.0) && steps < 2000 {
            if s.value < -18.0 {
                saw_jump = true;
            }
            steps += 1;
        }
        assert!(saw_jump);
        assert!(s.is_settled());
        assert!(s.value.abs() < 0.2);
    }

    #[test]
    fn scaled_slide_speed_and_extreme_dt_are_stable() {
        let mut slow = Spring::new(0.0, SpringConfig::scaled_slide(0.5));
        let mut fast = Spring::new(0.0, SpringConfig::scaled_slide(2.0));
        slow.set_target(100.0);
        fast.set_target(100.0);

        // Simulate PC wake from sleep (huge dt = 5.0s) — must never produce NaN or explode
        slow.step(5.0);
        fast.step(5.0);
        assert!(slow.value.is_finite() && slow.value >= 0.0 && slow.value <= 120.0);
        assert!(fast.value.is_finite() && fast.value >= 0.0 && fast.value <= 120.0);

        let mut slow_steps = 0;
        while slow.step(1.0 / 240.0) && slow_steps < 3000 {
            slow_steps += 1;
        }
        let mut fast_steps = 0;
        while fast.step(1.0 / 240.0) && fast_steps < 3000 {
            fast_steps += 1;
        }
        assert!(fast_steps < slow_steps);
        assert!(slow.is_settled() && fast.is_settled());
    }

    #[test]
    fn normalized_springs_converge_smoothly_at_240hz() {
        for cfg in [
            SpringConfig::NORMALIZED_SMOOTH,
            SpringConfig::NORMALIZED_SNAPPY,
        ] {
            let mut s = Spring::new(0.0, cfg);
            s.set_target(1.0);
            let mut steps = 0;
            let mut prev_err = 1.0f32;
            let mut monotonic_near_end = true;
            while s.step(1.0 / 240.0) && steps < 1000 {
                let err = (1.0 - s.value).abs();
                if steps > 120 && err > prev_err + 0.01 {
                    monotonic_near_end = false;
                }
                prev_err = err;
                steps += 1;
            }
            assert!(s.is_settled(), "did not settle in {steps} steps");
            assert!(monotonic_near_end);
            assert!((s.value - 1.0).abs() < 0.001);
        }
    }

    #[test]
    fn analytical_spring_is_identical_across_60_240_720hz() {
        for cfg in [
            SpringConfig::MACOS_MAGNIFY,
            SpringConfig::MACOS_BOUNCE,
            SpringConfig::MACOS_SLIDE,
            SpringConfig::NORMALIZED_SMOOTH,
        ] {
            let mut s60 = Spring::new(0.0, cfg);
            let mut s240 = Spring::new(0.0, cfg);
            let mut s720 = Spring::new(0.0, cfg);
            s60.set_target(100.0);
            s240.set_target(100.0);
            s720.set_target(100.0);

            // Simulate exact 0.25s elapsed time at 60 Hz, 240 Hz, and 720 Hz
            for _ in 0..15 {
                s60.step(1.0 / 60.0);
            }
            for _ in 0..60 {
                s240.step(1.0 / 240.0);
            }
            for _ in 0..180 {
                s720.step(1.0 / 720.0);
            }
            assert!(
                (s60.value - s720.value).abs() < 0.02,
                "60 vs 720 Hz drift too large for {cfg:?}: {} vs {}",
                s60.value,
                s720.value
            );
            assert!(
                (s240.value - s720.value).abs() < 0.02,
                "240 vs 720 Hz drift too large for {cfg:?}: {} vs {}",
                s240.value,
                s720.value
            );
        }
    }
}
