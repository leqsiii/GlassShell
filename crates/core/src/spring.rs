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

    /// A picker wheel coasting to its row: critically damped, long enough to read as inertia.
    pub const WHEEL: Self = Self {
        stiffness: 170.0,
        damping: 26.0,
        mass: 1.0,
        epsilon: 0.002,
    };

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

    /// Snappy critically-damped exit for popups and Island states (zeta = 1.00).
    pub const MACOS_DISMISS: Self = Self {
        stiffness: 580.0,
        damping: 48.2,
        mass: 1.0,
        epsilon: 0.002,
    };

    /// Subtle organic iOS Dynamic Island spring morph for standalone pill <-> peek <-> expanded.
    pub const IOS_ISLAND_MORPH: Self = Self {
        stiffness: 410.0,
        damping: 33.5,
        mass: 1.0,
        epsilon: 0.12,
    };

    /// Tactile button/tile/icon press spring (`1.0 -> 0.96 -> 1.0`, zeta ≈ 0.90).
    pub const MACOS_PRESS: Self = Self {
        stiffness: 650.0,
        damping: 46.0,
        mass: 1.0,
        epsilon: 0.002,
    };

    /// Constructs a `SpringConfig` from Apple-style `(response_s, damping_ratio)` parameters:
    /// `omega_n = 2π / response_s`, `stiffness = omega_n²`, `damping = 2 * zeta * omega_n`, `mass = 1.0`.
    pub fn from_response(response_s: f32, damping_ratio: f32, epsilon: f32) -> Self {
        let r = if response_s.is_finite() {
            response_s.clamp(0.04, 5.0)
        } else {
            0.25
        };
        let z = if damping_ratio.is_finite() {
            damping_ratio.clamp(0.1, 2.5)
        } else {
            1.0
        };
        let omega = std::f32::consts::TAU / r;
        Self {
            stiffness: omega * omega,
            damping: 2.0 * z * omega,
            mass: 1.0,
            epsilon: epsilon.max(1e-5),
        }
    }

    // -----------------------------------------------------------------------
    // Canonical GlassShell OS v2.2 VSync spring presets (`MOTION.md` §5)
    // -----------------------------------------------------------------------

    /// `SPRING_SNAPPY` open (`0.20s / ζ 0.90`).
    pub const SPRING_SNAPPY: Self = Self {
        stiffness: 986.9604,
        damping: 56.5487,
        mass: 1.0,
        epsilon: 0.001,
    };
    /// `SPRING_SNAPPY` close (`0.16s / ζ 0.95`).
    pub const SPRING_SNAPPY_CLOSE: Self = Self {
        stiffness: 1542.1257,
        damping: 74.6128,
        mass: 1.0,
        epsilon: 0.001,
    };

    /// `SPRING_DOCK_HIDE` reveal (`0.20s / ζ 0.90`).
    pub const SPRING_DOCK_HIDE: Self = Self {
        stiffness: 986.9604,
        damping: 56.5487,
        mass: 1.0,
        epsilon: 0.001,
    };
    /// `SPRING_DOCK_HIDE` dismiss (`0.18s / ζ 0.96`).
    pub const SPRING_DOCK_HIDE_CLOSE: Self = Self {
        stiffness: 1218.4697,
        damping: 67.0206,
        mass: 1.0,
        epsilon: 0.001,
    };

    /// Returns `SPRING_DOCK_HIDE` (open) or `SPRING_DOCK_HIDE_CLOSE` (dismiss) scaled by
    /// `effective_response = base_response / speed` (`MOTION.md` §3).
    pub fn scaled_dock_hide(speed: f32, closing: bool) -> Self {
        let sp = if speed.is_finite() {
            speed.clamp(0.35, 3.0)
        } else {
            1.0
        };
        let (base_response, zeta) = if closing {
            (0.18_f32, 0.96_f32)
        } else {
            (0.20_f32, 0.90_f32)
        };
        Self::from_response((base_response / sp).clamp(0.06, 0.80), zeta, 0.05)
    }

    /// `SPRING_POPOVER` open (`0.27s / ζ 0.85`).
    pub const SPRING_POPOVER: Self = Self {
        stiffness: 541.5421,
        damping: 39.5608,
        mass: 1.0,
        epsilon: 0.001,
    };
    /// `SPRING_POPOVER` close (`0.17s / ζ 0.98`).
    pub const SPRING_POPOVER_CLOSE: Self = Self {
        stiffness: 1366.0352,
        damping: 72.4414,
        mass: 1.0,
        epsilon: 0.001,
    };

    /// `SPRING_MORPH` open (`0.34s / ζ 0.78`).
    pub const SPRING_MORPH: Self = Self {
        stiffness: 341.5088,
        damping: 28.8287,
        mass: 1.0,
        epsilon: 0.001,
    };
    /// `SPRING_MORPH` close (`0.26s / ζ 0.88`).
    pub const SPRING_MORPH_CLOSE: Self = Self {
        stiffness: 584.0003,
        damping: 42.5323,
        mass: 1.0,
        epsilon: 0.001,
    };

    /// `SPRING_SPACE` open (`0.38s / ζ 0.92`).
    pub const SPRING_SPACE: Self = Self {
        stiffness: 273.3962,
        damping: 30.4238,
        mass: 1.0,
        epsilon: 0.001,
    };
    /// `SPRING_SPACE` close (`0.24s / ζ 0.96`).
    pub const SPRING_SPACE_CLOSE: Self = Self {
        stiffness: 685.3892,
        damping: 50.2655,
        mass: 1.0,
        epsilon: 0.001,
    };

    /// Calm follow of the light under the pointer along the Dock: opacity.
    pub const POINTER_LIGHT: Self = Self {
        stiffness: 140.0,
        damping: 24.0,
        mass: 1.0,
        epsilon: 0.005,
    };

    /// Same light, position in DIP.
    pub const POINTER_LIGHT_X: Self = Self {
        stiffness: 140.0,
        damping: 24.0,
        mass: 1.0,
        epsilon: 0.05,
    };

    /// Hover light of the Island and the notch.
    pub const ISLAND_HOVER_LIGHT: Self = Self {
        stiffness: 150.0,
        damping: 24.0,
        mass: 1.0,
        epsilon: 0.005,
    };

    /// Toggle knob glide.
    pub const TOGGLE_GLIDE: Self = Self {
        stiffness: 380.0,
        damping: 36.0,
        mass: 1.0,
        epsilon: 0.001,
    };

    /// Top Bar tray overflow expand and collapse.
    pub const TRAY_EXPAND: Self = Self {
        stiffness: 280.0,
        damping: 32.0,
        mass: 1.0,
        epsilon: 0.002,
    };

    /// Chips making room for a dragged one in Top Bar edit mode (DIP).
    pub const EDIT_SHIFT: Self = Self {
        stiffness: 340.0,
        damping: 34.0,
        mass: 1.0,
        epsilon: 0.05,
    };

    /// Notch content fading in.
    pub const NOTCH_CONTENT_ENTER: Self = Self {
        stiffness: 620.0,
        damping: 49.0,
        mass: 1.0,
        epsilon: 0.004,
    };

    /// Notch content fading out, faster than it came.
    pub const NOTCH_CONTENT_EXIT: Self = Self {
        stiffness: 780.0,
        damping: 55.8,
        mass: 1.0,
        epsilon: 0.004,
    };

    /// Standalone Island content fading in.
    pub const ISLAND_CONTENT_ENTER: Self = Self {
        stiffness: 560.0,
        damping: 46.0,
        mass: 1.0,
        epsilon: 0.004,
    };

    /// Standalone Island content fading out when it returns to rest.
    pub const ISLAND_CONTENT_EXIT: Self = Self {
        stiffness: 760.0,
        damping: 55.0,
        mass: 1.0,
        epsilon: 0.004,
    };

    /// Faster opacity ramp on floating card enter so text becomes crisp ahead of slide settle.
    pub const CARD_OPACITY_ENTER: Self = Self {
        stiffness: 1800.0,
        damping: 81.5,
        mass: 1.0,
        epsilon: 0.002,
    };

    /// Snappy exit opacity ramp (slightly faster than enter).
    pub const CARD_OPACITY_EXIT: Self = Self {
        stiffness: 2200.0,
        damping: 91.0,
        mass: 1.0,
        epsilon: 0.002,
    };

    /// Smooth anchor-aligned enter slide & scale (`response ~0.22s, zeta ~0.88`).
    pub const CARD_ENTER: Self = Self {
        stiffness: 816.0,
        damping: 50.3,
        mass: 1.0,
        epsilon: 0.02,
    };

    /// Crisp exit slide & shrink (`response ~0.15s, zeta ~0.96`, faster than enter).
    pub const CARD_EXIT: Self = Self {
        stiffness: 1750.0,
        damping: 80.3,
        mass: 1.0,
        epsilon: 0.02,
    };

    /// Smooth vertical stack reflow spring (`response ~0.25s, zeta ~0.90`).
    pub const CARD_REFLOW: Self = Self {
        stiffness: 632.0,
        damping: 45.2,
        mass: 1.0,
        epsilon: 0.12,
    };

    /// Critically damped micro-pulse spring (`zeta = 1.0`) for `1.0 -> 1.025 -> 1.0` updates.
    pub const CARD_PULSE: Self = Self {
        stiffness: 720.0,
        damping: 53.6656,
        mass: 1.0,
        epsilon: 0.0005,
    };

    /// Fast content crossfade spring for replace-in-place status/Island updates.
    pub const CARD_CONTENT_FADE: Self = Self {
        stiffness: 1950.0,
        damping: 88.3,
        mass: 1.0,
        epsilon: 0.003,
    };

    /// Tactile card press compression spring (`1.0 -> 0.985 -> 1.0`).
    pub const CARD_PRESS: Self = Self {
        stiffness: 1200.0,
        damping: 62.0,
        mass: 1.0,
        epsilon: 0.0008,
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

        let before = self.value;
        if x.is_finite() && v.is_finite() {
            self.value = (target + x) as f32;
            self.velocity = v as f32;
        } else {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }

        // Near large coordinates a short step (fast display) can round back to the same `f32`: the
        // spring would hover a fraction of a pixel away forever and keep the frame loop awake.
        let stalled = self.value == before && x.abs() <= target.abs() * f32::EPSILON as f64 * 32.0;
        if stalled || self.is_settled() {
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
    fn springs_settle_at_screen_coordinates_on_fast_displays() {
        // On a 360 Hz screen one step near `x = 1900` can be smaller than `f32` resolves there.
        let configs = [
            ("snappy", SpringConfig::SPRING_SNAPPY),
            ("popover", SpringConfig::SPRING_POPOVER),
            ("morph", SpringConfig::SPRING_MORPH),
            ("space", SpringConfig::SPRING_SPACE),
            ("fade", SpringConfig::MACOS_FADE),
        ];
        let mut stuck = Vec::new();
        for (name, config) in configs {
            for hz in [60.0, 144.0, 360.0, 540.0, 720.0] {
                for target in [1.0, 240.3, 1903.7, 5120.4] {
                    let mut s = Spring::new(target - 60.0, config);
                    s.set_target(target);
                    let limit = (hz * 3.0) as usize;
                    if !(0..limit).any(|_| !s.step(1.0 / hz)) {
                        stuck.push(format!(
                            "{name} {hz} Hz at {target}: v={} x={}",
                            s.velocity, s.value
                        ));
                    }
                }
            }
        }
        assert!(stuck.is_empty(), "{stuck:#?}");
    }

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

        // Simulate PC wake from sleep (huge dt = 5.0s) - must never produce NaN or explode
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

    #[test]
    fn canonical_v22_presets_match_formulas_and_converge_identically_at_60_144_360hz() {
        let specs = [
            (
                "SPRING_SNAPPY",
                SpringConfig::SPRING_SNAPPY,
                0.20_f32,
                0.90_f32,
            ),
            (
                "SPRING_SNAPPY_CLOSE",
                SpringConfig::SPRING_SNAPPY_CLOSE,
                0.16,
                0.95,
            ),
            (
                "SPRING_DOCK_HIDE",
                SpringConfig::SPRING_DOCK_HIDE,
                0.20,
                0.90,
            ),
            (
                "SPRING_DOCK_HIDE_CLOSE",
                SpringConfig::SPRING_DOCK_HIDE_CLOSE,
                0.18,
                0.96,
            ),
            ("SPRING_POPOVER", SpringConfig::SPRING_POPOVER, 0.27, 0.85),
            (
                "SPRING_POPOVER_CLOSE",
                SpringConfig::SPRING_POPOVER_CLOSE,
                0.17,
                0.98,
            ),
            ("SPRING_MORPH", SpringConfig::SPRING_MORPH, 0.34, 0.78),
            (
                "SPRING_MORPH_CLOSE",
                SpringConfig::SPRING_MORPH_CLOSE,
                0.26,
                0.88,
            ),
            ("SPRING_SPACE", SpringConfig::SPRING_SPACE, 0.38, 0.92),
            (
                "SPRING_SPACE_CLOSE",
                SpringConfig::SPRING_SPACE_CLOSE,
                0.24,
                0.96,
            ),
        ];

        for (name, preset, response_s, zeta) in specs {
            let expected = SpringConfig::from_response(response_s, zeta, 0.001);
            assert!(
                (preset.stiffness - expected.stiffness).abs() < 0.01
                    && (preset.damping - expected.damping).abs() < 0.01,
                "{name} mismatch: got {preset:?}, expected {expected:?}"
            );

            // Compare progress at exact t = 0.25s across 60 Hz (15 steps), 144 Hz (36 steps), 360 Hz (90 steps).
            let mut s60 = Spring::new(0.0, preset);
            let mut s144 = Spring::new(0.0, preset);
            let mut s360 = Spring::new(0.0, preset);
            for s in [&mut s60, &mut s144, &mut s360] {
                s.set_target(1.0);
            }
            for _ in 0..15 {
                s60.step(1.0 / 60.0);
            }
            for _ in 0..36 {
                s144.step(1.0 / 144.0);
            }
            for _ in 0..90 {
                s360.step(1.0 / 360.0);
            }
            assert!(
                (s60.value - s360.value).abs() < 0.01 && (s144.value - s360.value).abs() < 0.01,
                "{name} refresh-rate drift >1%: 60={}, 144={}, 360={}",
                s60.value,
                s144.value,
                s360.value
            );

            // Verify convergence within 1% by t = 1.0s.
            let mut sc = Spring::new(0.0, preset);
            sc.set_target(1.0);
            for _ in 0..360 {
                sc.step(1.0 / 360.0);
            }
            assert!(
                (sc.value - 1.0).abs() < 0.01 && sc.is_settled(),
                "{name} failed to converge cleanly: val={}, vel={}",
                sc.value,
                sc.velocity
            );
        }
    }
}
