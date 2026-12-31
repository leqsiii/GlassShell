//! Unified GlassShell motion system: spring presets, duration tokens,
//! frame-rate-independent smoothing, and Reduced Motion support.

use glass_core::{AnimationConfig, Spring, SpringConfig};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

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
/// Clean opacity-only fade duration used by overlays when Reduced Motion is active (ms).
pub const REDUCED_MOTION_FADE_MS: f32 = 105.0;
/// The whole screen dissolving from one theme into the other. Long enough to run together with
/// the wallpaper, which Windows fades for about 950 ms.
pub const THEME_FADE_MS: f32 = 600.0;
/// One line of song lyrics making way for the next.
pub const LYRIC_SWAP_MS: f32 = 260.0;
/// How long the glass follows a wallpaper change. Windows fades for about 950 ms.
pub const WALLPAPER_FOLLOW_MS: f32 = 1_300.0;
/// Lower bound on per-frame `dt` passed into analytical springs (seconds).
pub const FRAME_CLOCK_MIN_DT_SECS: f32 = 0.0002;
/// Upper bound on per-frame `dt` so system sleeps or stalls never teleport animations (50 ms).
pub const FRAME_CLOCK_MAX_DT_SECS: f32 = 0.05;
/// Anchor-aligned enter/exit slide distance for floating cards and banners (DIPs).
pub const CARD_ENTER_SLIDE_DIP: f32 = 14.0;
/// How far a popover under the Top Bar slides while it opens (DIP).
pub const POPOVER_ENTER_SLIDE_DIP: f32 = 6.0;
/// How small the content of a window starts when its blur is a window of its own. That blur cannot
/// scale along, so this stays closer to 1 than [`POPOVER_ENTER_SCALE`].
pub const WINDOW_ENTER_SCALE: f32 = 0.96;
/// Starting scale of a panel that grows out of its anchor.
pub const POPOVER_ENTER_SCALE: f32 = 0.92;
/// Delay between neighbouring rows of an entrance cascade.
pub const STAGGER_MS: f32 = 30.0;
/// How long the shutter of the motion blur stays open: half a frame of a 60 Hz film camera.
pub const MOTION_BLUR_SHUTTER_SECS: f32 = 1.0 / 120.0;
/// Strongest motion blur (standard deviation, DIP). More hides what is moving.
pub const MOTION_BLUR_MAX_DIP: f32 = 6.0;
/// Below this the blur is not visible, only soft text (DIP).
pub const MOTION_BLUR_MIN_DIP: f32 = 0.5;
/// Velocity given to a list per DIP pushed past its end.
pub const SCROLL_BOUNCE: f32 = 6.0;
/// Subtle starting/ending scale for floating cards and banners (`0.94 -> 1.0`).
pub const CARD_ENTER_SCALE: f32 = 0.94;
/// Tactile pointer press compression scale (`1.0 -> 0.985`).
pub const CARD_PRESS_SCALE: f32 = 0.985;
/// Subtle replace-in-place micro-pulse peak delta (`1.0 -> 1.025 -> 1.0`).
pub const CARD_PULSE_PEAK_DELTA: f32 = 0.025;
/// Repeated pulses add up to this at most. A window that is cut to its card needs this much room.
pub const CARD_PULSE_MAX_DELTA: f32 = 2.0 * CARD_PULSE_PEAK_DELTA;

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

/// A dialog appearing and leaving: how long it takes and how much it grows or shrinks.
pub const DIALOG_IN_MS: f32 = 280.0;
pub const DIALOG_OUT_MS: f32 = 220.0;
pub const DIALOG_IN_SCALE: f32 = 0.95;
pub const DIALOG_OUT_SCALE: f32 = 0.97;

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
        let base = Self {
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
            open_spring: SpringConfig::SPRING_SPACE,
            close_spring: SpringConfig::SPRING_SPACE_CLOSE,
            snappy_spring: SpringConfig::SPRING_SNAPPY,
            toggle_spring: SpringConfig::SPRING_SNAPPY,
            // These two move in DIP, so they rest earlier.
            layout_spring: SpringConfig {
                epsilon: 0.25,
                ..SpringConfig::SPRING_SPACE
            },
            tab_spring: SpringConfig::SPRING_MORPH,
            // The pill travels together with the page it belongs to.
            pill_spring: SpringConfig {
                epsilon: 0.15,
                ..SpringConfig::SPRING_MORPH
            },
        };
        if !enabled {
            return base;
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
            open_spring: scale_spring(base.open_spring, intensity),
            close_spring: scale_spring(base.close_spring, intensity),
            snappy_spring: scale_spring(base.snappy_spring, intensity),
            toggle_spring: scale_spring(base.toggle_spring, intensity),
            layout_spring: scale_spring(base.layout_spring, intensity),
            tab_spring: scale_spring(base.tab_spring, intensity),
            pill_spring: scale_spring(base.pill_spring, intensity),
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

    /// Advances how present a window is, from `0.0` (gone) to `1.0` (shown). With Reduced Motion it
    /// is a plain fade over [`REDUCED_MOTION_FADE_MS`]; the way itself is dropped by [`Self::travel`].
    pub fn step_presence(&self, spring: &mut Spring, dt: f32) -> bool {
        if self.enabled {
            return spring.step(dt);
        }
        let step = FrameClock::clamp_dt(dt) * 1000.0 / REDUCED_MOTION_FADE_MS;
        let diff = spring.target - spring.value;
        if !diff.is_finite() || diff.abs() <= step {
            spring.snap(spring.target);
            return false;
        }
        spring.value += step.copysign(diff);
        spring.velocity = 0.0;
        true
    }

    /// How much of its slide or zoom a window has done at this `presence`: all of it with Reduced
    /// Motion, which keeps the fade only.
    pub fn travel(&self, presence: f32) -> f32 {
        if self.enabled {
            presence
        } else {
            1.0
        }
    }

    /// Zoom at this `presence` for something that grows from `from` to its full size.
    pub fn enter_scale(&self, from: f32, presence: f32) -> f32 {
        from + (1.0 - from) * self.travel(presence)
    }

    /// Motion blur of content that moves at `(vx, vy)` DIP per second: standard deviation in DIP and
    /// direction in degrees. `None` when it is too slow to see, and with Reduced Motion.
    pub fn motion_blur(&self, vx: f32, vy: f32) -> Option<(f32, f32)> {
        // A streak of even brightness of length L has a deviation of L / sqrt(12).
        let deviation = vx.hypot(vy) * MOTION_BLUR_SHUTTER_SECS / 12.0_f32.sqrt();
        if !self.enabled || !deviation.is_finite() || deviation < MOTION_BLUR_MIN_DIP {
            return None;
        }
        // D2D counts the angle counter-clockwise, the screen has y pointing down.
        let angle = (-vy).atan2(vx).to_degrees();
        Some((deviation.min(MOTION_BLUR_MAX_DIP), angle))
    }

    /// Color or opacity change in place. Unlike [`Self::approach`] it stays with Reduced Motion, as
    /// a fade over [`REDUCED_MOTION_FADE_MS`]. It ends when what is left is less than one level of
    /// an 8-bit color: those last frames would look the same.
    pub fn crossfade(&self, current: f32, target: f32, dt: f32, duration_ms: f32) -> (f32, bool) {
        let (next, moving) = if self.enabled {
            self.approach(current, target, dt, duration_ms)
        } else {
            Self {
                enabled: true,
                ..*self
            }
            .approach(current, target, dt, REDUCED_MOTION_FADE_MS)
        };
        if (target - next).abs() < 1.0 / 255.0 {
            (target, false)
        } else {
            (next, moving)
        }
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

    /// Canonical v2.2 `SPRING_SNAPPY` (`0.20s / ζ 0.90` open, `0.16s / ζ 0.95` close), honoring `intensity`.
    pub fn snappy_preset(&self, open: bool) -> SpringConfig {
        let base = if open {
            SpringConfig::SPRING_SNAPPY
        } else {
            SpringConfig::SPRING_SNAPPY_CLOSE
        };
        if !self.enabled {
            base
        } else {
            scale_spring(base, self.intensity)
        }
    }

    /// A spring of a surface's own, such as the fade of the Island's content, at the speed the user
    /// chose. It keeps its character and stays in step with the presets.
    pub fn paced(&self, base: SpringConfig) -> SpringConfig {
        if self.enabled {
            scale_spring(base, self.intensity)
        } else {
            base
        }
    }

    /// Canonical v2.2 `SPRING_DOCK_HIDE` (`0.20s / ζ 0.90` reveal, `0.18s / ζ 0.96` dismiss),
    /// scaled by `slide_speed * self.intensity`.
    pub fn dock_hide_preset(&self, open: bool, slide_speed: f32) -> SpringConfig {
        let base = if open {
            SpringConfig::SPRING_DOCK_HIDE
        } else {
            SpringConfig::SPRING_DOCK_HIDE_CLOSE
        };
        let speed = if slide_speed.is_finite() {
            slide_speed.clamp(0.4, 2.5)
        } else {
            1.0
        };
        if !self.enabled {
            base
        } else {
            scale_spring(base, speed * self.intensity)
        }
    }

    /// Canonical v2.2 `SPRING_POPOVER` (`0.27s / ζ 0.85` open, `0.17s / ζ 0.98` close), honoring `intensity`.
    pub fn popover_preset(&self, open: bool) -> SpringConfig {
        let base = if open {
            SpringConfig::SPRING_POPOVER
        } else {
            SpringConfig::SPRING_POPOVER_CLOSE
        };
        if !self.enabled {
            base
        } else {
            scale_spring(base, self.intensity)
        }
    }

    /// Canonical v2.2 `SPRING_MORPH` (`0.34s / ζ 0.78` open, `0.26s / ζ 0.88` close), honoring `intensity`.
    pub fn morph_preset(&self, open: bool) -> SpringConfig {
        let base = if open {
            SpringConfig::SPRING_MORPH
        } else {
            SpringConfig::SPRING_MORPH_CLOSE
        };
        if !self.enabled {
            base
        } else {
            scale_spring(base, self.intensity)
        }
    }

    /// Canonical v2.2 `SPRING_SPACE` (`0.38s / ζ 0.92` open, `0.24s / ζ 0.96` close), honoring `intensity`.
    pub fn space_preset(&self, open: bool) -> SpringConfig {
        let base = if open {
            SpringConfig::SPRING_SPACE
        } else {
            SpringConfig::SPRING_SPACE_CLOSE
        };
        if !self.enabled {
            base
        } else {
            scale_spring(base, self.intensity)
        }
    }
}

/// [`MotionTokens::paced`] with the global `MotionTokens`.
pub fn paced_spring(base: SpringConfig) -> SpringConfig {
    global_motion().paced(base)
}

/// Free-function builder for canonical v2.2 `SPRING_SNAPPY` honoring global `MotionTokens`.
pub fn snappy_spring(open: bool) -> SpringConfig {
    global_motion().snappy_preset(open)
}

/// Free-function builder for canonical v2.2 `SPRING_DOCK_HIDE` honoring global `MotionTokens`.
pub fn dock_hide_spring(open: bool, slide_speed: f32) -> SpringConfig {
    global_motion().dock_hide_preset(open, slide_speed)
}

/// Free-function builder for canonical v2.2 `SPRING_POPOVER` honoring global `MotionTokens`.
pub fn popover_spring(open: bool) -> SpringConfig {
    global_motion().popover_preset(open)
}

/// Free-function builder for canonical v2.2 `SPRING_MORPH` honoring global `MotionTokens`.
pub fn morph_spring(open: bool) -> SpringConfig {
    global_motion().morph_preset(open)
}

/// Free-function builder for canonical v2.2 `SPRING_SPACE` honoring global `MotionTokens`.
pub fn space_spring(open: bool) -> SpringConfig {
    global_motion().space_preset(open)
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

/// Snaps a DIP coordinate to the nearest integer physical pixel boundary for sharp DirectWrite text.
#[inline]
pub fn snap_dip_to_physical_px(dip: f32, dpi: f32) -> f32 {
    let scale = if dpi.is_finite() && dpi >= 48.0 {
        dpi / 96.0
    } else {
        1.0
    };
    (dip * scale).round() / scale
}

/// Computes the exact initial velocity impulse for a critically damped spring (`zeta = 1.0`,
/// `mass = 1.0`) resting at `0` so its single smooth peak reaches `peak_delta` without undershoot.
#[inline]
pub fn pulse_velocity_for_peak(stiffness: f32, peak_delta: f32) -> f32 {
    let omega = stiffness.max(1.0).sqrt();
    peak_delta * std::f32::consts::E * omega
}

/// Hard upper bound (seconds) on any single continuous overlay animation before the watchdog
/// snaps springs to their finite targets and disarms `FrameClock` (prevents stuck/NaN CPU loops).
pub const FRAME_CLOCK_WATCHDOG_SECS: f32 = 3.0;

/// Shared monotonic frame clock that runs ONLY while armed and disarms to strictly zero ticks
/// once all animations settle. Clamps `dt` to `<= 50 ms` so sleeps/stalls never teleport motion,
/// and enforces a hard `3.0 s` continuous-run watchdog failsafe.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameClock {
    armed: bool,
    last_tick: Option<Instant>,
    armed_since: Option<Instant>,
    watchdog_tripped: bool,
}

impl FrameClock {
    pub const fn new() -> Self {
        Self {
            armed: false,
            last_tick: None,
            armed_since: None,
            watchdog_tripped: false,
        }
    }

    pub fn is_armed(&self) -> bool {
        self.armed
    }

    /// Arms the clock for an active transition and refreshes the watchdog deadline so new
    /// transitions or user interactions get a fresh `3.0 s` budget.
    pub fn arm(&mut self, now: Instant) {
        if !self.armed {
            self.armed = true;
            self.last_tick = Some(now);
        }
        self.armed_since = Some(now);
        self.watchdog_tripped = false;
    }

    /// Refreshes the watchdog origin without disrupting the monotonic `last_tick` cadence.
    pub fn refresh_watchdog(&mut self, now: Instant) {
        if self.armed {
            self.armed_since = Some(now);
            self.watchdog_tripped = false;
        }
    }

    /// Disarms the clock completely so subsequent frames do zero work and sleep at 0% idle CPU.
    pub fn disarm(&mut self) {
        self.armed = false;
        self.last_tick = None;
        self.armed_since = None;
    }

    /// Returns `true` once when the `3.0 s` watchdog disarmed a stuck animation.
    pub fn take_watchdog_tripped(&mut self) -> bool {
        let was = self.watchdog_tripped;
        self.watchdog_tripped = false;
        was
    }

    /// Computes a clamped monotonic `dt` (in seconds) when armed, or `None` when disarmed
    /// (or when the `3.0 s` watchdog triggers and disarms the clock).
    pub fn tick(&mut self, now: Instant) -> Option<f32> {
        if !self.armed {
            return None;
        }
        if let Some(since) = self.armed_since {
            if now.saturating_duration_since(since).as_secs_f32() >= FRAME_CLOCK_WATCHDOG_SECS {
                self.watchdog_tripped = true;
                self.disarm();
                return None;
            }
        }
        let raw_dt = self
            .last_tick
            .map(|prev| now.saturating_duration_since(prev).as_secs_f32())
            .unwrap_or(1.0 / 120.0);
        self.last_tick = Some(now);
        Some(Self::clamp_dt(raw_dt))
    }

    /// Sanitizes an arbitrary raw `dt` to `[FRAME_CLOCK_MIN_DT_SECS, FRAME_CLOCK_MAX_DT_SECS]`.
    #[inline]
    pub fn clamp_dt(dt: f32) -> f32 {
        if dt.is_finite() && dt > 0.0 {
            dt.clamp(FRAME_CLOCK_MIN_DT_SECS, FRAME_CLOCK_MAX_DT_SECS)
        } else {
            FRAME_CLOCK_MIN_DT_SECS
        }
    }
}

/// Direction from which an overlay card enters and back toward which it exits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnchorSlideAxis {
    #[default]
    FromRight,
    FromLeft,
    FromTop,
    FromBottom,
    None,
}

impl AnchorSlideAxis {
    /// Returns the initial `(dx_dip, dy_dip)` offset for an entering/exiting card.
    pub const fn offset_dip(self, distance_dip: f32) -> (f32, f32) {
        match self {
            Self::FromRight => (distance_dip, 0.0),
            Self::FromLeft => (-distance_dip, 0.0),
            Self::FromTop => (0.0, -distance_dip),
            Self::FromBottom => (0.0, distance_dip),
            Self::None => (0.0, 0.0),
        }
    }

    /// Returns the preferred horizontal swipe direction (`+1.0` right, `-1.0` left).
    pub const fn swipe_sign(self) -> f32 {
        match self {
            Self::FromLeft => -1.0,
            _ => 1.0,
        }
    }
}

/// Explicit lifecycle state machine for an interruptible overlay card/slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CardLifecycleState {
    #[default]
    Hidden,
    Preparing,
    Entering,
    Visible,
    Replacing,
    Dragging,
    Exiting,
    Exited,
    Cooldown,
    Released,
}

/// Compact 4-sample ring buffer computing horizontal pointer release velocity (`dip/sec`)
/// for 1:1 drag/swipe-to-dismiss handoff into analytical springs.
#[derive(Debug, Clone, Copy, Default)]
pub struct SwipeVelocityTracker {
    samples: [(f32, Option<Instant>); 4],
    len: usize,
    cursor: usize,
}

impl SwipeVelocityTracker {
    pub const fn new() -> Self {
        Self {
            samples: [(0.0, None); 4],
            len: 0,
            cursor: 0,
        }
    }

    pub fn clear(&mut self) {
        self.samples = [(0.0, None); 4];
        self.len = 0;
        self.cursor = 0;
    }

    pub fn push(&mut self, x_dip: f32, now: Instant) {
        if !x_dip.is_finite() {
            return;
        }
        self.samples[self.cursor] = (x_dip, Some(now));
        self.cursor = (self.cursor + 1) % self.samples.len();
        if self.len < self.samples.len() {
            self.len += 1;
        }
    }

    /// Estimates horizontal velocity in DIPs/second from samples within the last 120 ms.
    pub fn velocity_dip_per_sec(&self, now: Instant) -> f32 {
        if self.len < 2 {
            return 0.0;
        }
        let mut oldest: Option<(f32, Instant)> = None;
        let mut newest: Option<(f32, Instant)> = None;
        for &(x, t_opt) in &self.samples {
            let Some(t) = t_opt else { continue };
            if now.saturating_duration_since(t).as_secs_f32() > 0.12 {
                continue;
            }
            if oldest.map(|(_, ot)| t < ot).unwrap_or(true) {
                oldest = Some((x, t));
            }
            if newest.map(|(_, nt)| t >= nt).unwrap_or(true) {
                newest = Some((x, t));
            }
        }
        let (Some((x0, t0)), Some((x1, t1))) = (oldest, newest) else {
            return 0.0;
        };
        let dt = t1.saturating_duration_since(t0).as_secs_f32();
        if dt < 0.002 {
            return 0.0;
        }
        ((x1 - x0) / dt).clamp(-4200.0, 4200.0)
    }
}

/// Complete interruptible per-card spring controller shared across Glass Banners,
/// replaceable status slot, action offers, and fallback HUD pills.
///
/// Guarantees:
/// - Mid-flight interrupts preserve BOTH current position AND velocity.
/// - Analytical `f64` springs produce identical trajectories at any display refresh rate.
/// - Horizontal pointer drags track 1:1 and hand off release velocity to exit or snap-back springs.
/// - Under Reduced Motion, switches cleanly to a ~105 ms opacity fade with zero slides/scales/springs.
#[derive(Debug, Clone)]
pub struct CardMotion {
    pub state: CardLifecycleState,
    pub axis: AnchorSlideAxis,
    pub opacity: Spring,
    pub scale: Spring,
    pub slide_x: Spring,
    pub slide_y: Spring,
    pub slot_y: Spring,
    pub pulse_scale: Spring,
    pub press_scale: Spring,
    pub hover_t: Spring,
    pub content_fade: Spring,
    pub dragging: bool,
    pub drag_x_dip: f32,
    pub active_elapsed_secs: f32,
    drag_tracker: SwipeVelocityTracker,
}

impl CardMotion {
    /// Creates a card starting in `Preparing` until its first validated frame paints cleanly.
    pub fn new_preparing(slot_y_dip: f32, axis: AnchorSlideAxis, reduced_motion: bool) -> Self {
        let mut m = Self::new_entering(slot_y_dip, axis, reduced_motion);
        m.state = CardLifecycleState::Preparing;
        m
    }

    /// Creates a card starting in its anchor-aligned entering state.
    pub fn new_entering(slot_y_dip: f32, axis: AnchorSlideAxis, reduced_motion: bool) -> Self {
        let safe_slot_y = if slot_y_dip.is_finite() {
            slot_y_dip
        } else {
            0.0
        };
        let (init_dx, init_dy) = if reduced_motion {
            (0.0, 0.0)
        } else {
            axis.offset_dip(CARD_ENTER_SLIDE_DIP)
        };
        let init_scale = if reduced_motion {
            1.0
        } else {
            CARD_ENTER_SCALE
        };
        let mut opacity = Spring::new(0.0, SpringConfig::CARD_OPACITY_ENTER);
        opacity.set_target(1.0);
        let mut scale = Spring::new(
            init_scale,
            SpringConfig {
                epsilon: 0.0008,
                ..SpringConfig::CARD_ENTER
            },
        );
        scale.set_target(1.0);
        let mut slide_x = Spring::new(init_dx, SpringConfig::CARD_ENTER);
        slide_x.set_target(0.0);
        let mut slide_y = Spring::new(init_dy, SpringConfig::CARD_ENTER);
        slide_y.set_target(0.0);
        let slot_y = Spring::new(safe_slot_y, SpringConfig::CARD_REFLOW);
        let pulse_scale = Spring::new(1.0, SpringConfig::CARD_PULSE);
        let press_scale = Spring::new(1.0, SpringConfig::CARD_PRESS);
        let hover_t = Spring::new(0.0, SpringConfig::CARD_CONTENT_FADE);
        let content_fade = Spring::new(1.0, SpringConfig::CARD_CONTENT_FADE);
        Self {
            state: CardLifecycleState::Entering,
            axis,
            opacity,
            scale,
            slide_x,
            slide_y,
            slot_y,
            pulse_scale,
            press_scale,
            hover_t,
            content_fade,
            dragging: false,
            drag_x_dip: 0.0,
            active_elapsed_secs: 0.0,
            drag_tracker: SwipeVelocityTracker::new(),
        }
    }

    /// Transitions `Preparing -> Entering` strictly after the first valid frame has been painted.
    pub fn mark_prepared_entering(&mut self) {
        if self.state == CardLifecycleState::Preparing {
            self.state = CardLifecycleState::Entering;
            self.active_elapsed_secs = 0.0;
        }
    }

    /// Re-enters or interrupts an exiting card back to `Entering`, preserving current position & velocity.
    pub fn begin_enter(&mut self, axis: AnchorSlideAxis, reduced_motion: bool) {
        self.axis = axis;
        self.state = CardLifecycleState::Entering;
        self.dragging = false;
        self.drag_x_dip = 0.0;
        self.active_elapsed_secs = 0.0;
        self.drag_tracker.clear();
        self.opacity.config = SpringConfig::CARD_OPACITY_ENTER;
        self.opacity.set_target(1.0);
        if reduced_motion {
            self.scale.snap(1.0);
            self.slide_x.snap(0.0);
            self.slide_y.snap(0.0);
            self.pulse_scale.snap(1.0);
            self.press_scale.snap(1.0);
        } else {
            self.scale.config = SpringConfig {
                epsilon: 0.0008,
                ..SpringConfig::CARD_ENTER
            };
            self.scale.set_target(1.0);
            self.slide_x.config = SpringConfig::CARD_ENTER;
            self.slide_x.set_target(0.0);
            self.slide_y.config = SpringConfig::CARD_ENTER;
            self.slide_y.set_target(0.0);
        }
    }

    /// Starts a crisp anchor-aligned exit from the current position and velocity (never resets to 0).
    pub fn begin_exit(&mut self, reduced_motion: bool) {
        if matches!(
            self.state,
            CardLifecycleState::Exited
                | CardLifecycleState::Hidden
                | CardLifecycleState::Cooldown
                | CardLifecycleState::Released
        ) {
            return;
        }
        self.state = CardLifecycleState::Exiting;
        self.dragging = false;
        self.active_elapsed_secs = 0.0;
        self.press_scale.set_target(1.0);
        self.hover_t.set_target(0.0);
        self.opacity.config = SpringConfig::CARD_OPACITY_EXIT;
        self.opacity.set_target(0.0);
        if reduced_motion {
            self.scale.snap(1.0);
            self.slide_x.snap(0.0);
            self.slide_y.snap(0.0);
            self.pulse_scale.snap(1.0);
            self.press_scale.snap(1.0);
        } else {
            let (exit_dx, exit_dy) = self.axis.offset_dip(CARD_ENTER_SLIDE_DIP);
            self.scale.config = SpringConfig {
                epsilon: 0.0008,
                ..SpringConfig::CARD_EXIT
            };
            self.scale.set_target(CARD_ENTER_SCALE);
            self.slide_x.config = SpringConfig::CARD_EXIT;
            self.slide_x.set_target(exit_dx);
            self.slide_y.config = SpringConfig::CARD_EXIT;
            self.slide_y.set_target(exit_dy);
        }
    }

    /// Triggers a smooth replace-in-place micro-pulse (`1.0 -> 1.025 -> 1.0`) and content crossfade
    /// without resetting position or jerking mid-flight.
    pub fn trigger_replace_pulse(&mut self, reduced_motion: bool) {
        if matches!(
            self.state,
            CardLifecycleState::Exiting
                | CardLifecycleState::Exited
                | CardLifecycleState::Hidden
                | CardLifecycleState::Cooldown
                | CardLifecycleState::Released
        ) {
            self.begin_enter(self.axis, reduced_motion);
        } else {
            self.state = CardLifecycleState::Replacing;
            self.active_elapsed_secs = 0.0;
        }
        if reduced_motion {
            self.pulse_scale.snap(1.0);
            self.content_fade.snap(0.35);
            self.content_fade.set_target(1.0);
            return;
        }
        let v_impulse =
            pulse_velocity_for_peak(SpringConfig::CARD_PULSE.stiffness, CARD_PULSE_PEAK_DELTA);
        self.pulse_scale.config = SpringConfig::CARD_PULSE;
        self.pulse_scale.set_target(1.0);
        // Preserve ongoing motion while capping repeated rapid impulses so scale stays tasteful.
        self.pulse_scale.velocity =
            (self.pulse_scale.velocity.clamp(0.0, 0.6) + v_impulse).min(v_impulse * 1.25);
        self.content_fade.config = SpringConfig::CARD_CONTENT_FADE;
        self.content_fade.value = self.content_fade.value.min(0.35);
        self.content_fade.set_target(1.0);
    }

    /// Updates target vertical slot position, preserving current `y` position and velocity.
    /// Returns `true` when the target slot changed meaningfully (so callers can arm reflow misclick grace).
    pub fn set_slot_y(&mut self, target_y_dip: f32, reduced_motion: bool) -> bool {
        if !target_y_dip.is_finite() {
            return false;
        }
        let changed = (self.slot_y.target - target_y_dip).abs() > 1.0;
        if changed {
            self.active_elapsed_secs = 0.0;
        }
        if reduced_motion {
            self.slot_y.snap(target_y_dip);
        } else {
            self.slot_y.config = SpringConfig::CARD_REFLOW;
            self.slot_y.set_target(target_y_dip);
        }
        changed
    }

    pub fn set_hovered(&mut self, hovered: bool, reduced_motion: bool) {
        let tgt = if hovered { 1.0 } else { 0.0 };
        if (self.hover_t.target - tgt).abs() > 0.01 {
            self.active_elapsed_secs = 0.0;
        }
        if reduced_motion {
            self.hover_t.snap(tgt);
        } else {
            self.hover_t.config = SpringConfig::CARD_CONTENT_FADE;
            self.hover_t.set_target(tgt);
        }
    }

    pub fn set_pressed(&mut self, pressed: bool, reduced_motion: bool) {
        let tgt = if pressed && !reduced_motion {
            CARD_PRESS_SCALE
        } else {
            1.0
        };
        if (self.press_scale.target - tgt).abs() > 0.001 {
            self.active_elapsed_secs = 0.0;
        }
        if reduced_motion {
            self.press_scale.snap(1.0);
        } else {
            self.press_scale.config = SpringConfig::CARD_PRESS;
            self.press_scale.set_target(tgt);
        }
    }

    /// Starts 1:1 horizontal pointer drag tracking from current slide position.
    pub fn begin_drag(&mut self, start_x_dip: f32, now: Instant) {
        self.state = CardLifecycleState::Dragging;
        self.dragging = true;
        self.active_elapsed_secs = 0.0;
        self.drag_x_dip = if self.slide_x.value.is_finite() {
            self.slide_x.value
        } else {
            0.0
        };
        self.drag_tracker.clear();
        self.drag_tracker.push(start_x_dip, now);
    }

    /// Updates 1:1 horizontal drag offset relative to pointer delta.
    pub fn update_drag(&mut self, delta_x_dip: f32, pointer_x_dip: f32, now: Instant) {
        if !self.dragging || !delta_x_dip.is_finite() {
            return;
        }
        self.drag_x_dip = delta_x_dip.clamp(-420.0, 420.0);
        self.slide_x.value = self.drag_x_dip;
        self.slide_x.target = self.drag_x_dip;
        self.slide_x.velocity = 0.0;
        self.drag_tracker.push(pointer_x_dip, now);
    }

    /// Cancels an active pointer drag cleanly (e.g. `WM_CAPTURECHANGED`, `WM_CANCELMODE`,
    /// Alt+Tab, monitor unplug, or session lock) so a card never remains stuck to the cursor.
    pub fn cancel_drag(&mut self, reduced_motion: bool) {
        if !self.dragging && self.state != CardLifecycleState::Dragging {
            return;
        }
        self.dragging = false;
        self.drag_tracker.clear();
        let dx = if self.drag_x_dip.is_finite() {
            self.drag_x_dip
        } else {
            0.0
        };
        self.drag_x_dip = 0.0;
        self.state = CardLifecycleState::Visible;
        self.active_elapsed_secs = 0.0;
        self.press_scale.set_target(1.0);
        if reduced_motion {
            self.slide_x.snap(0.0);
        } else {
            self.slide_x.config = SpringConfig::CARD_ENTER;
            self.slide_x.value = dx;
            self.slide_x.velocity = 0.0;
            self.slide_x.set_target(0.0);
        }
    }

    /// Ends pointer drag, handing off current position AND release velocity into either the
    /// exit-dismiss spring or the snap-back spring. Returns `true` when dismissed.
    pub fn end_drag(&mut self, card_w_dip: f32, now: Instant, reduced_motion: bool) -> bool {
        if !self.dragging {
            return false;
        }
        self.dragging = false;
        self.active_elapsed_secs = 0.0;
        let vel = self.drag_tracker.velocity_dip_per_sec(now);
        self.drag_tracker.clear();
        let dx = if self.drag_x_dip.is_finite() {
            self.drag_x_dip
        } else {
            0.0
        };
        self.drag_x_dip = 0.0;
        let dismiss_by_dist = dx.abs() >= (card_w_dip * 0.30).max(72.0);
        let dismiss_by_vel = vel.abs() >= 520.0 && dx * vel > 0.0 && dx.abs() >= 18.0;
        if dismiss_by_dist || dismiss_by_vel {
            let dir = if dx.abs() > 1.0 {
                dx.signum()
            } else if vel.abs() > 1.0 {
                vel.signum()
            } else {
                self.axis.swipe_sign()
            };
            self.state = CardLifecycleState::Exiting;
            self.press_scale.set_target(1.0);
            self.hover_t.set_target(0.0);
            self.opacity.config = SpringConfig::CARD_OPACITY_EXIT;
            self.opacity.set_target(0.0);
            if reduced_motion {
                self.slide_x.snap(0.0);
                self.slide_y.snap(0.0);
                self.scale.snap(1.0);
            } else {
                self.slide_x.config = SpringConfig::CARD_EXIT;
                self.slide_x.value = dx;
                self.slide_x.velocity = vel;
                self.slide_x.set_target(dir * (card_w_dip + 48.0));
                self.scale.config = SpringConfig {
                    epsilon: 0.0008,
                    ..SpringConfig::CARD_EXIT
                };
                self.scale.set_target(CARD_ENTER_SCALE);
            }
            true
        } else {
            self.state = CardLifecycleState::Visible;
            // Snap back smoothly preserving current drag position AND release velocity.
            if reduced_motion {
                self.slide_x.snap(0.0);
            } else {
                self.slide_x.config = SpringConfig::CARD_ENTER;
                self.slide_x.value = dx;
                self.slide_x.velocity = vel;
                self.slide_x.set_target(0.0);
            }
            false
        }
    }

    fn has_non_finite_state(&self) -> bool {
        let springs = [
            &self.opacity,
            &self.scale,
            &self.slide_x,
            &self.slide_y,
            &self.slot_y,
            &self.pulse_scale,
            &self.press_scale,
            &self.hover_t,
            &self.content_fade,
        ];
        springs
            .iter()
            .any(|s| !s.value.is_finite() || !s.velocity.is_finite() || !s.target.is_finite())
            || !self.drag_x_dip.is_finite()
    }

    /// Force-snaps all springs to finite clamped targets (used by the `3.0 s` watchdog and NaN guard).
    pub fn force_snap_to_finite_targets(&mut self) {
        let safe = |v: f32, fallback: f32| if v.is_finite() { v } else { fallback };
        let op_t = safe(self.opacity.target, 1.0).clamp(0.0, 1.0);
        let sc_t = safe(self.scale.target, 1.0).clamp(0.85, 1.10);
        let sx_t = safe(self.slide_x.target, 0.0).clamp(-600.0, 600.0);
        let sy_t = safe(self.slide_y.target, 0.0).clamp(-200.0, 200.0);
        let slot_t = safe(self.slot_y.target, 0.0).clamp(-200.0, 4000.0);
        let hov_t = safe(self.hover_t.target, 0.0).clamp(0.0, 1.0);
        self.opacity.snap(op_t);
        self.scale.snap(sc_t);
        self.slide_x.snap(sx_t);
        self.slide_y.snap(sy_t);
        self.slot_y.snap(slot_t);
        self.pulse_scale.snap(1.0);
        self.press_scale.snap(1.0);
        self.hover_t.snap(hov_t);
        self.content_fade.snap(1.0);
        self.dragging = false;
        self.drag_x_dip = 0.0;
        self.active_elapsed_secs = 0.0;
        match self.state {
            CardLifecycleState::Exiting => {
                self.opacity.snap(0.0);
                self.state = CardLifecycleState::Exited;
            }
            CardLifecycleState::Entering
            | CardLifecycleState::Replacing
            | CardLifecycleState::Dragging => {
                self.opacity.snap(1.0);
                self.state = CardLifecycleState::Visible;
            }
            _ => {}
        }
    }

    /// Advances all card springs (or the ~105 ms opacity-only Reduced Motion fade) by `dt` seconds.
    /// Enforces finite-value and `3.0 s` watchdog failsafes so a NaN or stuck spring never spins CPU.
    /// Returns `true` while still animating, `false` once completely settled.
    pub fn step(&mut self, dt: f32, reduced_motion: bool) -> bool {
        if matches!(
            self.state,
            CardLifecycleState::Hidden
                | CardLifecycleState::Preparing
                | CardLifecycleState::Exited
                | CardLifecycleState::Cooldown
                | CardLifecycleState::Released
        ) {
            return false;
        }
        if !dt.is_finite() || self.has_non_finite_state() {
            self.force_snap_to_finite_targets();
            return false;
        }
        let clamped_dt = FrameClock::clamp_dt(dt);
        if !self.dragging {
            self.active_elapsed_secs += clamped_dt;
            if self.active_elapsed_secs >= FRAME_CLOCK_WATCHDOG_SECS {
                self.force_snap_to_finite_targets();
                return false;
            }
        }
        let mut active = false;

        if reduced_motion {
            // Short clean opacity fade (~105 ms) with zero slides, scales, pulses, or springs.
            self.scale.snap(1.0);
            self.slide_x.snap(0.0);
            self.slide_y.snap(0.0);
            self.slot_y.snap(self.slot_y.target);
            self.pulse_scale.snap(1.0);
            self.press_scale.snap(1.0);
            self.hover_t.snap(self.hover_t.target);
            let step_alpha = (clamped_dt * 1000.0) / REDUCED_MOTION_FADE_MS.max(1.0);
            let op_tgt = self.opacity.target.clamp(0.0, 1.0);
            let op_diff = op_tgt - self.opacity.value;
            if op_diff.abs() <= step_alpha {
                self.opacity.snap(op_tgt);
            } else {
                self.opacity.value =
                    (self.opacity.value + op_diff.signum() * step_alpha).clamp(0.0, 1.0);
                self.opacity.velocity = 0.0;
                active = true;
            }
            let cf_tgt = self.content_fade.target.clamp(0.0, 1.0);
            let cf_diff = cf_tgt - self.content_fade.value;
            if cf_diff.abs() <= step_alpha * 1.4 {
                self.content_fade.snap(cf_tgt);
            } else {
                self.content_fade.value =
                    (self.content_fade.value + cf_diff.signum() * step_alpha * 1.4).clamp(0.0, 1.0);
                self.content_fade.velocity = 0.0;
                active = true;
            }
        } else {
            active |= self.opacity.step(clamped_dt);
            active |= self.scale.step(clamped_dt);
            if !self.dragging {
                active |= self.slide_x.step(clamped_dt);
            }
            active |= self.slide_y.step(clamped_dt);
            active |= self.slot_y.step(clamped_dt);
            active |= self.pulse_scale.step(clamped_dt);
            active |= self.press_scale.step(clamped_dt);
            active |= self.hover_t.step(clamped_dt);
            active |= self.content_fade.step(clamped_dt);
        }

        if self.has_non_finite_state() {
            self.force_snap_to_finite_targets();
            return false;
        }

        match self.state {
            CardLifecycleState::Entering | CardLifecycleState::Replacing => {
                if !active && self.opacity.value >= 0.995 {
                    self.state = CardLifecycleState::Visible;
                    self.active_elapsed_secs = 0.0;
                }
            }
            CardLifecycleState::Exiting => {
                if self.opacity.value <= 0.01 || (!active && self.opacity.target <= 0.01) {
                    self.opacity.snap(0.0);
                    self.state = CardLifecycleState::Exited;
                    self.active_elapsed_secs = 0.0;
                    return false;
                }
            }
            CardLifecycleState::Visible if !active => {
                self.active_elapsed_secs = 0.0;
            }
            _ => {}
        }
        active
    }

    pub fn is_animating(&self) -> bool {
        if matches!(
            self.state,
            CardLifecycleState::Hidden
                | CardLifecycleState::Preparing
                | CardLifecycleState::Exited
                | CardLifecycleState::Cooldown
                | CardLifecycleState::Released
        ) {
            return false;
        }
        if self.state == CardLifecycleState::Exiting {
            return true;
        }
        !self.opacity.is_settled()
            || !self.scale.is_settled()
            || (!self.dragging && !self.slide_x.is_settled())
            || !self.slide_y.is_settled()
            || !self.slot_y.is_settled()
            || !self.pulse_scale.is_settled()
            || !self.press_scale.is_settled()
            || !self.hover_t.is_settled()
            || !self.content_fade.is_settled()
    }

    pub fn is_exited(&self) -> bool {
        matches!(
            self.state,
            CardLifecycleState::Exited
                | CardLifecycleState::Hidden
                | CardLifecycleState::Cooldown
                | CardLifecycleState::Released
        )
    }

    /// Combined scale multiplier (`enter/exit * micro-pulse * press compression`).
    pub fn effective_scale(&self) -> f32 {
        let pulse = self.pulse_scale.value.min(1.0 + CARD_PULSE_MAX_DELTA);
        let raw = self.scale.value * pulse * self.press_scale.value;
        if raw.is_finite() {
            raw.clamp(0.75, 1.12)
        } else {
            1.0
        }
    }

    /// Combined opacity including gentle attenuation during horizontal swipe-to-dismiss.
    pub fn effective_opacity(&self, card_w_dip: f32) -> f32 {
        let base = if self.opacity.value.is_finite() {
            self.opacity.value.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let drag_fade = if self.dragging && card_w_dip > 1.0 && self.drag_x_dip.is_finite() {
            1.0 - (self.drag_x_dip.abs() / card_w_dip * 0.55).clamp(0.0, 0.65)
        } else {
            1.0
        };
        (base * drag_fade).clamp(0.0, 1.0)
    }

    /// Returns `(dx_dip, dy_dip)` snapped to integer physical pixels when settled for sharp text.
    pub fn offset_dip(&self, dpi: f32) -> (f32, f32) {
        let sx = if self.slide_x.value.is_finite() {
            self.slide_x.value
        } else {
            0.0
        };
        let sy = if self.slide_y.value.is_finite() {
            self.slide_y.value
        } else {
            0.0
        };
        let dx = if !self.dragging && self.slide_x.is_settled() {
            snap_dip_to_physical_px(sx, dpi)
        } else {
            sx
        };
        let dy = if self.slide_y.is_settled() {
            snap_dip_to_physical_px(sy, dpi)
        } else {
            sy
        };
        (dx, dy)
    }

    /// Returns vertical slot Y snapped to integer physical pixels when settled.
    pub fn slot_y_dip(&self, dpi: f32) -> f32 {
        let sy = if self.slot_y.value.is_finite() {
            self.slot_y.value
        } else {
            0.0
        };
        if self.slot_y.is_settled() {
            snap_dip_to_physical_px(sy, dpi)
        } else {
            sy
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reduced() -> MotionTokens {
        MotionTokens::from_config(&AnimationConfig::default(), true)
    }

    fn frames_until_settled(motion: MotionTokens, hz: f32) -> u32 {
        let mut spring = Spring::new(0.0, motion.popover_preset(true));
        spring.set_target(1.0);
        let mut frames = 1;
        while motion.step_presence(&mut spring, 1.0 / hz) {
            frames += 1;
            assert!(frames < 10_000);
        }
        assert_eq!(spring.value, 1.0);
        frames
    }

    #[test]
    fn reduced_motion_keeps_a_short_fade_without_the_way() {
        for hz in [60.0, 144.0, 360.0] {
            let ms = frames_until_settled(reduced(), hz) as f32 * 1000.0 / hz;
            assert!(
                (ms - REDUCED_MOTION_FADE_MS).abs() <= 1000.0 / hz + 0.1,
                "{hz} Hz: {ms}"
            );
        }
        assert_eq!(reduced().travel(0.3), 1.0);
        assert_eq!(reduced().enter_scale(WINDOW_ENTER_SCALE, 0.0), 1.0);
        let (next, moving) = reduced().crossfade(0.0, 1.0, 1.0 / 60.0, 120.0);
        assert!(moving && next > 0.0 && next < 1.0);
    }

    #[test]
    fn a_fade_ends_when_the_rest_is_invisible() {
        let full = MotionTokens::from_config(&AnimationConfig::default(), false);
        assert_eq!(full.crossfade(0.997, 1.0, 1.0 / 240.0, 240.0), (1.0, false));
        assert!(full.crossfade(0.98, 1.0, 1.0 / 240.0, 240.0).1);
    }

    #[test]
    fn a_popover_takes_the_same_time_at_every_refresh_rate() {
        let full = MotionTokens::from_config(&AnimationConfig::default(), false);
        let at_60 = frames_until_settled(full, 60.0) as f32 / 60.0;
        for hz in [30.0, 120.0, 240.0, 360.0] {
            let secs = frames_until_settled(full, hz) as f32 / hz;
            assert!(
                (secs - at_60).abs() < 0.05,
                "{hz} Hz: {secs} s, 60 Hz: {at_60} s"
            );
        }
    }

    #[test]
    fn a_reversed_popover_continues_from_where_it_is() {
        let full = MotionTokens::from_config(&AnimationConfig::default(), false);
        let mut spring = Spring::new(0.0, full.popover_preset(true));
        spring.set_target(1.0);
        for _ in 0..8 {
            full.step_presence(&mut spring, 1.0 / 120.0);
        }
        let before = spring.value;
        spring.config = full.popover_preset(false);
        spring.set_target(0.0);
        full.step_presence(&mut spring, 1.0 / 240.0);
        assert!(
            (spring.value - before).abs() < 0.1,
            "{before} -> {}",
            spring.value
        );
    }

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
    fn motion_blur_grows_with_speed_and_never_softens_slow_content() {
        let m = MotionTokens::default();
        assert_eq!(m.motion_blur(0.0, 0.0), None);
        assert_eq!(m.motion_blur(100.0, 0.0), None);
        assert_eq!(m.motion_blur(f32::NAN, 0.0), None);
        assert_eq!(reduced().motion_blur(5_000.0, 0.0), None);
        let (slow, angle) = m.motion_blur(600.0, 0.0).unwrap();
        let (fast, _) = m.motion_blur(-1_200.0, 0.0).unwrap();
        assert!(slow < fast && fast < MOTION_BLUR_MAX_DIP);
        assert_eq!(angle, 0.0);
        assert_eq!(m.motion_blur(1e6, 0.0).unwrap().0, MOTION_BLUR_MAX_DIP);
        assert_eq!(m.motion_blur(0.0, 900.0).unwrap().1, -90.0);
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

    /// Seconds until a spring has made 90% of the way from 0 to 1.
    fn time_to_90(config: SpringConfig) -> f32 {
        let mut s = Spring::new(0.0, config);
        s.set_target(1.0);
        let mut t = 0.0;
        while s.value < 0.9 && t < 10.0 {
            s.step(0.002);
            t += 0.002;
        }
        t
    }

    #[test]
    fn island_content_and_shape_keep_their_order_at_every_speed() {
        let ratio = |speed: f32, content: SpringConfig| {
            let mut cfg = AnimationConfig::default();
            cfg.intensity = speed;
            let m = MotionTokens::from_config(&cfg, false);
            time_to_90(m.paced(content)) / time_to_90(m.morph_preset(true))
        };
        for content in [
            SpringConfig::NOTCH_CONTENT_ENTER,
            SpringConfig::ISLAND_CONTENT_ENTER,
            SpringConfig::MACOS_FADE,
        ] {
            let normal = ratio(1.0, content);
            for speed in [0.25, 0.5, 1.5] {
                let r = ratio(speed, content);
                assert!((r - normal).abs() < 0.06, "{speed}: {r} and {normal}");
            }
        }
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

    #[test]
    fn card_motion_is_frame_rate_independent_across_60_144_240_360() {
        let simulate = |steps_per_sec: usize| -> (f32, f32, f32) {
            let mut m = CardMotion::new_entering(12.0, AnchorSlideAxis::FromRight, false);
            m.set_slot_y(110.0, false);
            let dt = 1.0 / steps_per_sec as f32;
            // Exact elapsed 1/6 s (~166.67 ms): 10, 24, 40, and 60 integer steps respectively.
            let n = steps_per_sec / 6;
            for _ in 0..n {
                m.step(dt, false);
            }
            (m.opacity.value, m.slide_x.value, m.slot_y.value)
        };
        let (o60, x60, y60) = simulate(60);
        let (o144, x144, y144) = simulate(144);
        let (o240, x240, y240) = simulate(240);
        let (o360, x360, y360) = simulate(360);

        for (o, x, y) in [(o60, x60, y60), (o144, x144, y144), (o240, x240, y240)] {
            assert!((o - o360).abs() < 0.015, "opacity drift: {o} vs {o360}");
            assert!((x - x360).abs() < 0.15, "slide_x drift: {x} vs {x360}");
            assert!((y - y360).abs() < 0.25, "slot_y drift: {y} vs {y360}");
        }
    }

    #[test]
    fn mid_flight_interrupt_and_swipe_preserve_position_and_velocity() {
        let mut m = CardMotion::new_entering(0.0, AnchorSlideAxis::FromRight, false);
        for _ in 0..8 {
            m.step(1.0 / 120.0, false);
        }
        let mid_op = m.opacity.value;
        let mid_x = m.slide_x.value;
        let mid_vx = m.slide_x.velocity;
        assert!(mid_op > 0.1 && mid_op < 0.99);
        assert!(mid_vx.abs() > 1.0);

        // Interrupt mid-enter -> exit must preserve exact position and velocity (no jump/reset).
        m.begin_exit(false);
        assert!((m.opacity.value - mid_op).abs() < 1e-5);
        assert!((m.slide_x.value - mid_x).abs() < 1e-5);
        assert!((m.slide_x.velocity - mid_vx).abs() < 1e-5);

        // Interrupt mid-exit -> re-enter must preserve current position and velocity too.
        for _ in 0..4 {
            m.step(1.0 / 120.0, false);
        }
        let ex_op = m.opacity.value;
        let ex_vx = m.slide_x.velocity;
        m.begin_enter(AnchorSlideAxis::FromRight, false);
        assert!((m.opacity.value - ex_op).abs() < 1e-5);
        assert!((m.slide_x.velocity - ex_vx).abs() < 1e-5);

        // Swipe velocity handoff: fast rightward flick hands velocity into exit spring.
        let t0 = Instant::now();
        m.begin_drag(100.0, t0);
        m.update_drag(32.0, 132.0, t0 + std::time::Duration::from_millis(20));
        m.update_drag(64.0, 164.0, t0 + std::time::Duration::from_millis(40));
        let dismissed = m.end_drag(376.0, t0 + std::time::Duration::from_millis(45), false);
        assert!(dismissed);
        assert_eq!(m.state, CardLifecycleState::Exiting);
        assert!(m.slide_x.velocity > 900.0);
        assert!((m.slide_x.value - 64.0).abs() < 1e-4);

        // Small slow drag snaps back smoothly with preserved velocity.
        let mut snap = CardMotion::new_entering(0.0, AnchorSlideAxis::FromRight, false);
        for _ in 0..120 {
            snap.step(1.0 / 120.0, false);
        }
        snap.begin_drag(100.0, t0);
        snap.update_drag(18.0, 118.0, t0 + std::time::Duration::from_millis(40));
        let dismissed2 = snap.end_drag(376.0, t0 + std::time::Duration::from_millis(80), false);
        assert!(!dismissed2);
        assert_eq!(snap.slide_x.target, 0.0);
        assert!((snap.slide_x.value - 18.0).abs() < 1e-4);
    }

    #[test]
    fn frame_clock_clamps_dt_and_disarms_to_zero_idle_ticks() {
        let mut clock = FrameClock::new();
        let t0 = Instant::now();
        assert!(!clock.is_armed());
        assert_eq!(clock.tick(t0), None);

        clock.arm(t0);
        assert!(clock.is_armed());
        // Simulate a 450 ms driver/UI stall -> dt must clamp strictly to <= 50 ms.
        let dt_after_stall = clock
            .tick(t0 + std::time::Duration::from_millis(450))
            .expect("armed clock must tick");
        assert!((dt_after_stall - FRAME_CLOCK_MAX_DT_SECS).abs() < 1e-6);

        // Step a card until fully settled, then disarm and verify zero idle ticks.
        let mut card = CardMotion::new_entering(0.0, AnchorSlideAxis::FromRight, false);
        let mut steps = 0;
        while card.step(1.0 / 120.0, false) && steps < 600 {
            steps += 1;
        }
        assert!(!card.is_animating());
        clock.disarm();
        assert!(!clock.is_armed());
        assert_eq!(
            clock.tick(t0 + std::time::Duration::from_secs(5)),
            None,
            "disarmed clock must yield zero idle ticks"
        );
    }

    #[test]
    fn reduced_motion_uses_short_opacity_fade_with_zero_slides_or_scales() {
        let mut m = CardMotion::new_entering(24.0, AnchorSlideAxis::FromRight, true);
        assert_eq!(m.slide_x.value, 0.0);
        assert_eq!(m.slide_y.value, 0.0);
        assert_eq!(m.scale.value, 1.0);
        assert_eq!(m.opacity.value, 0.0);

        // Mid-fade (~52 ms) should be ~50% opacity with zero slide/scale/pulse.
        assert!(m.step(0.05, true));
        assert!(m.opacity.value > 0.35 && m.opacity.value < 0.65);
        assert_eq!(m.slide_x.value, 0.0);
        assert_eq!(m.effective_scale(), 1.0);

        // Press and replace pulse stay strictly at scale 1.0 under Reduced Motion.
        m.set_pressed(true, true);
        m.trigger_replace_pulse(true);
        assert_eq!(m.effective_scale(), 1.0);

        // By ~120 ms total, enter fade settles completely.
        for _ in 0..5 {
            m.step(0.025, true);
        }
        assert!(!m.is_animating());
        assert_eq!(m.opacity.value, 1.0);
        assert_eq!(m.state, CardLifecycleState::Visible);

        // Exit fade also completes cleanly in ~105 ms without slide/scale.
        m.begin_exit(true);
        assert!(m.step(0.05, true));
        assert_eq!(m.slide_x.value, 0.0);
        assert_eq!(m.scale.value, 1.0);
        for _ in 0..5 {
            m.step(0.025, true);
        }
        assert!(m.is_exited());
        assert_eq!(m.opacity.value, 0.0);
    }

    #[test]
    fn replace_in_place_micro_pulse_reaches_subtle_peak_and_settles_at_one() {
        let mut m = CardMotion::new_entering(0.0, AnchorSlideAxis::FromRight, false);
        for _ in 0..240 {
            m.step(1.0 / 240.0, false);
        }
        m.trigger_replace_pulse(false);
        let mut peak = 1.0_f32;
        let mut min_seen = 1.0_f32;
        for _ in 0..180 {
            m.step(1.0 / 240.0, false);
            peak = peak.max(m.pulse_scale.value);
            min_seen = min_seen.min(m.pulse_scale.value);
        }
        assert!(
            (peak - 1.025).abs() < 0.004,
            "expected ~1.025 micro-pulse peak, got {peak}"
        );
        assert!(
            min_seen >= 0.999,
            "critically damped pulse must not dip below 1.0"
        );
        assert!(m.pulse_scale.is_settled());
        assert!((m.pulse_scale.value - 1.0).abs() < 0.001);

        // A held volume key at 100%: the strip must not outgrow the room its window leaves.
        let mut largest = 1.0_f32;
        for step in 0..480 {
            if step % 8 == 0 {
                m.trigger_replace_pulse(false);
            }
            m.step(1.0 / 240.0, false);
            largest = largest.max(m.effective_scale());
        }
        assert!(largest > 1.025 && largest <= 1.0 + CARD_PULSE_MAX_DELTA + 1e-4);
    }

    #[test]
    fn nan_and_three_second_watchdog_snap_cleanly_and_disarm_frame_clock() {
        // 1. FrameClock 3.0 s watchdog disarms cleanly so a stuck animation can never spin CPU.
        let mut clock = FrameClock::new();
        let t0 = Instant::now();
        clock.arm(t0);
        assert!(clock
            .tick(t0 + std::time::Duration::from_millis(16))
            .is_some());
        assert_eq!(
            clock.tick(t0 + std::time::Duration::from_millis(3_100)),
            None,
            "clock exceeding 3.0 s without reset must disarm"
        );
        assert!(!clock.is_armed());
        assert!(clock.take_watchdog_tripped());

        // 2. Non-finite spring or dt immediately snaps to finite targets and stops animating.
        let mut m = CardMotion::new_entering(10.0, AnchorSlideAxis::FromRight, false);
        m.slide_x.value = f32::NAN;
        assert!(!m.step(1.0 / 120.0, false));
        assert!(!m.is_animating());
        assert!(m.slide_x.value.is_finite());
        assert!(m.opacity.value.is_finite());
        assert_eq!(m.state, CardLifecycleState::Visible);

        // 3. CardMotion 3.0 s hard cap force-snaps a perpetually disturbed exiting card to Exited.
        let mut ex = CardMotion::new_entering(0.0, AnchorSlideAxis::FromRight, false);
        ex.begin_exit(false);
        for _ in 0..80 {
            // Keep nudging opacity slightly away from 0 to simulate a stuck spring.
            if ex.state == CardLifecycleState::Exiting {
                ex.opacity.value = 0.25;
            }
            ex.step(0.05, false);
        }
        assert!(ex.is_exited());
        assert!(!ex.is_animating());
    }
}
