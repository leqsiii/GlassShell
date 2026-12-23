//! Turns `WM_MOUSEWHEEL` deltas into whole steps.
//!
//! A precision touchpad sends dozens of small deltas per swipe; taking only their sign turned each
//! of them into a full step. Deltas are collected per target window until they add up to a notch.

use std::cell::RefCell;
use std::time::{Duration, Instant};

const WHEEL_NOTCH: i32 = 120;
/// Touchpad travel per step of a level slider: a third faster than list rows.
const SLIDER_NOTCH: i32 = 90;
/// A pause this long ends the gesture: a leftover fraction must not leak into the next one.
const IDLE_RESET: Duration = Duration::from_millis(300);
/// Minimum spacing of page flips, so one swipe does not run through every page.
const PAGE_COOLDOWN: Duration = Duration::from_millis(250);

#[derive(Default)]
struct WheelAccumulator {
    target: isize,
    remainder: i32,
    last_event: Option<Instant>,
    last_page: Option<Instant>,
}

impl WheelAccumulator {
    fn notches(&mut self, target: isize, delta: i32, threshold: i32, now: Instant) -> i32 {
        let idle = self
            .last_event
            .is_none_or(|at| now.saturating_duration_since(at) > IDLE_RESET);
        if target != self.target {
            *self = Self::default();
            self.target = target;
        } else if idle || self.remainder.signum() == -delta.signum() {
            self.remainder = 0;
        }
        self.last_event = Some(now);
        // Whole notches come from a mouse wheel and stay one step each, whatever the threshold.
        if delta % WHEEL_NOTCH == 0 {
            self.remainder = 0;
            return delta / WHEEL_NOTCH;
        }
        self.remainder += delta;
        let notches = self.remainder / threshold;
        self.remainder %= threshold;
        notches
    }

    fn page(&mut self, target: isize, delta: i32, now: Instant) -> i32 {
        let notches = self.notches(target, delta, WHEEL_NOTCH, now);
        if notches == 0 || !self.page_ready(now) {
            return 0;
        }
        notches.signum()
    }

    /// Claims the next page flip if the previous one is old enough.
    fn page_ready(&mut self, now: Instant) -> bool {
        if self
            .last_page
            .is_some_and(|at| now.saturating_duration_since(at) < PAGE_COOLDOWN)
        {
            return false;
        }
        self.last_page = Some(now);
        true
    }
}

thread_local! {
    static WHEEL: RefCell<WheelAccumulator> = RefCell::new(WheelAccumulator::default());
    // Separate remainder, so a handler can ask for both before it knows what is under the cursor.
    static SLIDER: RefCell<WheelAccumulator> = RefCell::new(WheelAccumulator::default());
}

/// Whole notches (signed) completed by this `delta` over the window `target`; `0` while collecting.
pub fn wheel_notches(target: isize, delta: i16) -> i32 {
    WHEEL.with(|w| {
        w.try_borrow_mut().map_or(0, |mut w| {
            w.notches(target, delta.into(), WHEEL_NOTCH, Instant::now())
        })
    })
}

/// Like [`wheel_notches`], for volume, brightness and other level sliders.
pub fn wheel_slider_notches(target: isize, delta: i16) -> i32 {
    SLIDER.with(|w| {
        w.try_borrow_mut().map_or(0, |mut w| {
            w.notches(target, delta.into(), SLIDER_NOTCH, Instant::now())
        })
    })
}

/// Like [`wheel_notches`], for paged content: `-1`, `0` or `1`, rate limited.
pub fn wheel_page(target: isize, delta: i16) -> i32 {
    WHEEL.with(|w| {
        w.try_borrow_mut()
            .map_or(0, |mut w| w.page(target, delta.into(), Instant::now()))
    })
}

/// For a handler that learns only after [`wheel_notches`] that the notch flips a page.
pub fn wheel_page_ready() -> bool {
    WHEEL.with(|w| {
        w.try_borrow_mut()
            .is_ok_and(|mut w| w.page_ready(Instant::now()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_notch_is_one_step() {
        let mut w = WheelAccumulator::default();
        let t = Instant::now();
        assert_eq!(w.notches(1, 120, WHEEL_NOTCH, t), 1);
        assert_eq!(w.notches(1, -120, WHEEL_NOTCH, t), -1);
        assert_eq!(w.notches(1, 360, WHEEL_NOTCH, t), 3);
    }

    #[test]
    fn touchpad_deltas_add_up_to_a_notch() {
        let mut w = WheelAccumulator::default();
        let t = Instant::now();
        let total: i32 = (0..40).map(|_| w.notches(1, 9, WHEEL_NOTCH, t)).sum();
        assert_eq!(total, 3);
    }

    #[test]
    fn sliders_step_sooner_on_a_touchpad_but_not_on_a_mouse() {
        let mut w = WheelAccumulator::default();
        let t = Instant::now();
        let total: i32 = (0..40).map(|_| w.notches(1, 9, SLIDER_NOTCH, t)).sum();
        assert_eq!(total, 4);
        for _ in 0..5 {
            assert_eq!(w.notches(1, 120, SLIDER_NOTCH, t), 1);
        }
        assert_eq!(w.notches(1, -240, SLIDER_NOTCH, t), -2);
    }

    #[test]
    fn reversal_pause_and_new_target_drop_the_remainder() {
        let mut w = WheelAccumulator::default();
        let t = Instant::now();
        assert_eq!(w.notches(1, 100, WHEEL_NOTCH, t), 0);
        assert_eq!(w.notches(1, -100, WHEEL_NOTCH, t), 0);
        assert_eq!(w.notches(1, -20, WHEEL_NOTCH, t), -1);
        assert_eq!(w.notches(1, 100, WHEEL_NOTCH, t), 0);
        assert_eq!(
            w.notches(1, 100, WHEEL_NOTCH, t + Duration::from_secs(1)),
            0
        );
        assert_eq!(
            w.notches(2, 100, WHEEL_NOTCH, t + Duration::from_secs(1)),
            0
        );
    }

    #[test]
    fn pages_are_rate_limited() {
        let mut w = WheelAccumulator::default();
        let t = Instant::now();
        assert_eq!(w.page(1, -120, t), -1);
        assert_eq!(w.page(1, -600, t + Duration::from_millis(100)), 0);
        assert_eq!(w.page(1, -120, t + Duration::from_millis(300)), -1);
    }
}
