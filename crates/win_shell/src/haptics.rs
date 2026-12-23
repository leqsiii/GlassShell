//! Precision Touchpad and Windows haptic feedback via `Windows::Devices::Haptics::SimpleHapticsController`.
//!
//! - Uses one lazy MTA background thread with a bounded `sync_channel(4)` (`try_send`) and a
//!   `25 ms` rate limit so UI threads never block and rapid dragging never floods the touchpad.
//! - Uses `.get()` on WinRT `IAsyncOperation<T>` (`windows = "0.58"`) with `ComApartmentGuard`
//!   and `ensure_process_mta_alive()`.
//! - If no haptic hardware is present (or initialization fails), the worker sets `NO_HARDWARE`
//!   and exits immediately so zero idle threads or polling remain active.

use crate::com_guard::{ensure_process_mta_alive, ComApartmentGuard};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::Devices::Haptics::{
    KnownSimpleHapticsControllerWaveforms, SimpleHapticsController,
    SimpleHapticsControllerFeedback, VibrationDevice,
};

/// Minimum time between consecutive haptic pulses (`25 ms`).
pub const MIN_HAPTIC_INTERVAL: Duration = Duration::from_millis(25);

/// Tactile feedback cues aligned with Apple HIG causality & restraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HapticCue {
    /// Binary switch or quick tile toggle (e.g. Control Center).
    Toggle,
    /// Crossing a tactile slider detent (`0%`, `50%`, `100%`).
    SliderDetent,
    /// Window Snap Zones commit or Dock pin/unpin commit.
    Snap,
    /// Confirmation / positive completion feedback.
    Success,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WaveformKind {
    Click,
    Press,
    Success,
}

pub(crate) fn cue_profile(cue: HapticCue) -> (&'static [WaveformKind], f64) {
    match cue {
        HapticCue::Toggle => (&[WaveformKind::Click], 0.45),
        HapticCue::SliderDetent => (&[WaveformKind::Click], 0.35),
        HapticCue::Snap => (&[WaveformKind::Press, WaveformKind::Click], 0.55),
        HapticCue::Success => (&[WaveformKind::Success, WaveformKind::Click], 0.60),
    }
}

/// Pure rate-limiter check enforcing at least `25 ms` between pulses.
#[inline]
pub fn should_fire_haptic(last: Option<Instant>, now: Instant) -> bool {
    match last {
        Some(prev) => now.saturating_duration_since(prev) >= MIN_HAPTIC_INTERVAL,
        None => true,
    }
}

/// Pure slider detent detector returning `true` only when a continuous normalized value
/// (`0.0..=1.0`) crosses or lands on the `0%`, `50%`, or `100%` detents.
#[inline]
pub fn crossed_slider_detent(prev: f32, next: f32) -> bool {
    if !prev.is_finite() || !next.is_finite() || (prev - next).abs() < 1e-4 {
        return false;
    }
    let p = prev.clamp(0.0, 1.0);
    let n = next.clamp(0.0, 1.0);
    let hit_zero = p > 0.01 && n <= 0.01;
    let hit_full = p < 0.99 && n >= 0.99;
    let crossed_mid = (p < 0.5 && n >= 0.5) || (p > 0.5 && n <= 0.5);
    hit_zero || hit_full || crossed_mid
}

static HAPTICS_ENABLED: AtomicBool = AtomicBool::new(true);
static NO_HAPTIC_HARDWARE: AtomicBool = AtomicBool::new(false);
static HAS_HAPTIC_TOUCHPAD: OnceLock<bool> = OnceLock::new();
static LAST_FIRED: Mutex<Option<Instant>> = Mutex::new(None);
static SENDER: OnceLock<Mutex<Option<SyncSender<HapticCue>>>> = OnceLock::new();

/// Returns `true` if a Windows Precision Haptic Touchpad / `SimpleHapticsController` is present.
/// Cached after the first probe so Settings UI queries incur zero repeated WinRT overhead.
pub fn has_haptic_touchpad() -> bool {
    if cfg!(test) {
        return false;
    }
    *HAS_HAPTIC_TOUCHPAD.get_or_init(|| {
        if NO_HAPTIC_HARDWARE.load(Ordering::Acquire) {
            return false;
        }
        let detected = catch_unwind(AssertUnwindSafe(|| {
            let _ = ensure_process_mta_alive();
            let Ok(_com) = ComApartmentGuard::init_mta() else {
                return false;
            };
            let found = probe_controller().is_some();
            drop(_com);
            found
        }))
        .unwrap_or(false);
        if !detected {
            NO_HAPTIC_HARDWARE.store(true, Ordering::Release);
        }
        detected
    })
}

/// Updates the process-wide haptics preference (caller combines user toggle & OS Reduced Motion).
pub fn set_haptics_enabled(enabled: bool) {
    HAPTICS_ENABLED.store(enabled, Ordering::Release);
}

pub fn is_haptics_enabled() -> bool {
    HAPTICS_ENABLED.load(Ordering::Acquire)
}

/// Triggers a subtle non-blocking haptic cue when enabled and haptic hardware is available.
/// Silent no-op in unit tests and on non-haptic hardware.
pub fn trigger_haptic(cue: HapticCue) {
    if cfg!(test)
        || !HAPTICS_ENABLED.load(Ordering::Acquire)
        || NO_HAPTIC_HARDWARE.load(Ordering::Acquire)
    {
        return;
    }
    let now = Instant::now();
    {
        let Ok(mut last) = LAST_FIRED.lock() else {
            return;
        };
        if !should_fire_haptic(*last, now) {
            return;
        }
        *last = Some(now);
    }

    let cell = SENDER.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<HapticCue>(4);
        let spawned = std::thread::Builder::new()
            .name("glass-haptics".into())
            .spawn(move || haptics_worker(rx))
            .is_ok();
        Mutex::new(if spawned { Some(tx) } else { None })
    });
    if let Ok(guard) = cell.lock() {
        if let Some(ref tx) = *guard {
            let _ = tx.try_send(cue);
        }
    }
}

fn resolve_waveform_id(kind: WaveformKind) -> Option<u16> {
    match kind {
        WaveformKind::Click => KnownSimpleHapticsControllerWaveforms::Click().ok(),
        WaveformKind::Press => KnownSimpleHapticsControllerWaveforms::Press().ok(),
        WaveformKind::Success => KnownSimpleHapticsControllerWaveforms::Success().ok(),
    }
}

fn probe_controller() -> Option<SimpleHapticsController> {
    // `windows = "0.58"` uses `.get()` on `IAsyncOperation<T>` (blocking on our MTA worker).
    if let Ok(op) = VibrationDevice::GetDefaultAsync() {
        if let Ok(dev) = op.get() {
            if let Ok(ctrl) = dev.SimpleHapticsController() {
                return Some(ctrl);
            }
        }
    }
    if let Ok(op) = VibrationDevice::FindAllAsync() {
        if let Ok(list) = op.get() {
            for dev in list {
                if let Ok(ctrl) = dev.SimpleHapticsController() {
                    return Some(ctrl);
                }
            }
        }
    }
    None
}

fn pick_feedback(
    supported: &[SimpleHapticsControllerFeedback],
    cue: HapticCue,
) -> Option<&SimpleHapticsControllerFeedback> {
    if supported.is_empty() {
        return None;
    }
    let (order, _) = cue_profile(cue);
    for &kind in order {
        let Some(wanted) = resolve_waveform_id(kind) else {
            continue;
        };
        if let Some(fb) = supported.iter().find(|f| f.Waveform().ok() == Some(wanted)) {
            return Some(fb);
        }
    }
    supported.first()
}

fn clear_sender_slot() {
    if let Some(cell) = SENDER.get() {
        if let Ok(mut guard) = cell.lock() {
            *guard = None;
        }
    }
}

fn haptics_worker(rx: Receiver<HapticCue>) {
    let _ = catch_unwind(AssertUnwindSafe(move || {
        let _ = ensure_process_mta_alive();
        let Ok(_com) = ComApartmentGuard::init_mta() else {
            NO_HAPTIC_HARDWARE.store(true, Ordering::Release);
            clear_sender_slot();
            return;
        };
        let Some(controller) = probe_controller() else {
            // No haptic device present: exit cleanly so zero idle threads remain.
            NO_HAPTIC_HARDWARE.store(true, Ordering::Release);
            clear_sender_slot();
            drop(_com);
            return;
        };
        let supported: Vec<SimpleHapticsControllerFeedback> = controller
            .SupportedFeedback()
            .ok()
            .map(|view| view.into_iter().collect())
            .unwrap_or_default();
        if supported.is_empty() {
            NO_HAPTIC_HARDWARE.store(true, Ordering::Release);
            clear_sender_slot();
            drop(_com);
            return;
        }

        while let Ok(cue) = rx.recv() {
            if !HAPTICS_ENABLED.load(Ordering::Acquire) {
                continue;
            }
            let Some(fb) = pick_feedback(&supported, cue) else {
                continue;
            };
            let (_, intensity) = cue_profile(cue);
            if controller
                .SendHapticFeedbackWithIntensity(fb, intensity)
                .is_err()
            {
                let _ = controller.SendHapticFeedback(fb);
            }
        }
        drop(supported);
        drop(controller);
        drop(_com);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_limiter_enforces_25ms_window() {
        let t0 = Instant::now();
        assert!(should_fire_haptic(None, t0));
        assert!(!should_fire_haptic(
            Some(t0),
            t0 + Duration::from_millis(10)
        ));
        assert!(!should_fire_haptic(
            Some(t0),
            t0 + Duration::from_millis(24)
        ));
        assert!(should_fire_haptic(Some(t0), t0 + Duration::from_millis(25)));
        assert!(should_fire_haptic(Some(t0), t0 + Duration::from_millis(80)));
    }

    #[test]
    fn slider_detent_fires_only_at_0_50_and_100_percent_crossings() {
        assert!(crossed_slider_detent(0.05, 0.0));
        assert!(!crossed_slider_detent(0.0, 0.0));
        assert!(crossed_slider_detent(0.48, 0.51));
        assert!(crossed_slider_detent(0.52, 0.49));
        assert!(!crossed_slider_detent(0.30, 0.35));
        assert!(crossed_slider_detent(0.95, 1.0));
        assert!(!crossed_slider_detent(1.0, 1.0));
        assert!(!crossed_slider_detent(f32::NAN, 0.5));
    }

    #[test]
    fn cue_profiles_are_non_empty_and_bounded() {
        for cue in [
            HapticCue::Toggle,
            HapticCue::SliderDetent,
            HapticCue::Snap,
            HapticCue::Success,
        ] {
            let (waves, intensity) = cue_profile(cue);
            assert!(!waves.is_empty());
            assert!((0.1..=1.0).contains(&intensity));
        }
        trigger_haptic(HapticCue::Toggle);
    }
}
