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

    /// Semi-implicit Euler integration with sub-stepping for stability on any refresh rate (60..360+ Hz).
    /// Returns `true` if still animating, `false` once settled.
    pub fn step(&mut self, dt: f32) -> bool {
        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }

        // Clamp dt to avoid explosions after sleep/pause
        let clamped_dt = dt.clamp(0.0005, 0.05);
        // Substep to max 4ms so spring stays rock-solid even if a frame drops
        let steps = ((clamped_dt / 0.004).ceil() as u32).max(1);
        let sub_dt = clamped_dt / steps as f32;

        for _ in 0..steps {
            let displacement = self.value - self.target;
            let spring_force = -self.config.stiffness * displacement;
            let damping_force = -self.config.damping * self.velocity;
            let accel = (spring_force + damping_force) / self.config.mass;
            self.velocity += accel * sub_dt;
            self.value += self.velocity * sub_dt;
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
}
