//! On-demand WASAPI loopback 8-band audio-reactive spectrum analyzer for the Audio Visualizer
//! (Active Player, Expanded Media Flyout, Glass Island Notch, Media Banner, and standalone TopBar
//! module). Runs strictly while at least one client bit is active and self-retires its worker
//! thread at 0% CPU and 0 extra RAM when disabled or idle.

use crate::com_guard::ComApartmentGuard;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{GUID, PWSTR};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    WAVEFORMATEX,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};
use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_NULL};

/// Client bit for TopBar (inline `MediaPlayer`, standalone `AudioEqualizer` module, TopBar Notch).
pub const VIZ_CLIENT_TOPBAR: u8 = 1 << 0;
/// Client bit for the expanded Now Playing (`FlyoutKind::Media`) popup.
pub const VIZ_CLIENT_FLYOUT: u8 = 1 << 1;
/// Client bit for the transient track-change `MediaBanner` toast.
pub const VIZ_CLIENT_BANNER: u8 = 1 << 2;
/// Client bit for desktop `WidgetKind::Media` (and active `Stack(Media)`) widgets.
pub const VIZ_CLIENT_WIDGET: u8 = 1 << 3;
/// Client bit for the Standalone Glass Island window (distinct from TopBar so leases never clobber).
pub const VIZ_CLIENT_ISLAND: u8 = 1 << 4;
/// Client bit for the opt-in beat-reactive Dock outer border (`dock.visualizer_beat_border`).
pub const VIZ_CLIENT_DOCK: u8 = 1 << 5;

const SAMPLE_BUF_LEN: usize = 512;
const SPECTRUM_BANDS: usize = 8;
/// Canonical synchronized bar count shared by all GlassShell audio visualizers.
pub const MASTER_VIZ_BARS: usize = 32;
/// Below one 15.6 ms scheduler quantum, so the worker analyses about 64 times a second.
const VIZ_TICK_INTERVAL: Duration = Duration::from_millis(12);
/// Every visualizer shares one snapshot that changes at most this often, on any display.
const VIZ_FRAME_US: u64 = 1_000_000 / 60;
/// A display frame this close before the slot takes it, so a 60 Hz display never skips one.
const VIZ_FRAME_SLACK_US: u64 = 900;
/// Drivers may deliver loopback packets in bursts: a shorter gap holds the last levels.
const PACKET_GAP_HOLD: Duration = Duration::from_millis(60);
const ANALYSIS_RATE_HZ: u32 = 24_000;
const SPECTRUM_FREQS_HZ: [f32; SPECTRUM_BANDS] =
    [55.0, 100.0, 180.0, 380.0, 900.0, 2200.0, 5000.0, 9000.0];
/// Each band listens at a few points, so a hi-hat or a voice between two bands is not missed.
const BAND_PROBES: [f32; 3] = [0.8, 1.0, 1.25];
const SPECTRUM_WEIGHTS: [f32; SPECTRUM_BANDS] = [1.0, 1.1, 1.3, 1.8, 2.4, 3.4, 5.0, 7.0];
const IDLE_WORKER_RETIRE_MS: u64 = 2_500;
const QUIET_AFTER: Duration = Duration::from_millis(1_200);
/// Slower polling while quiet; stays inside the 100 ms capture buffer.
const QUIET_TICK_INTERVAL: Duration = Duration::from_millis(80);
const NOISE_GATE_RAW: f32 = 0.0015;
const AGC_FLOOR: f32 = 0.012;
const WAVE_FORMAT_PCM_TAG: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE_TAG: u16 = 0xFFFE;
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID =
    GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
const KSDATAFORMAT_SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);

/// Single phase-locked snapshot consumed simultaneously by TopBar EQ, MediaBanner,
/// Media Flyout, Glass Island Notch, Standalone Island, and Desktop Media Widget.
#[derive(Debug, Clone, Copy)]
pub struct AudioVizFrame {
    pub bars: [f32; MASTER_VIZ_BARS],
    pub mini_bars: [f32; 4],
    pub beat_pulse: f32,
    pub peak_energy: f32,
    pub real_capture: bool,
    pub phase: f32,
}

impl Default for AudioVizFrame {
    fn default() -> Self {
        Self {
            bars: [0.0; MASTER_VIZ_BARS],
            mini_bars: [0.0; 4],
            beat_pulse: 0.0,
            peak_energy: 0.0,
            real_capture: false,
            phase: 0.0,
        }
    }
}

static LEVELS: [AtomicU32; 4] = [
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
];
static SPECTRUM: [AtomicU32; SPECTRUM_BANDS] = [
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
];
static MASTER_BARS: [AtomicU32; MASTER_VIZ_BARS] = [
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
];
static BEAT_PULSE: AtomicU32 = AtomicU32::new(0);
static VIZ_EPOCH: OnceLock<Instant> = OnceLock::new();

/// Shared monotonic phase clock (`5.2 rad/s` mod `TAU`) so every visualizer surface moves in lockstep.
pub fn global_viz_phase() -> f32 {
    let start = VIZ_EPOCH.get_or_init(Instant::now);
    (start.elapsed().as_secs_f32() * 5.2).rem_euclid(std::f32::consts::TAU)
}
static ACTIVE_CLIENTS: AtomicU8 = AtomicU8::new(0);
static ACTIVE_SIGNAL: AtomicBool = AtomicBool::new(false);
static GAME_SILENCE: AtomicBool = AtomicBool::new(false);
/// Loopback capture could not be opened: only then is the synthetic wave drawn.
static CAPTURE_FAILED: AtomicBool = AtomicBool::new(false);
/// Nothing audible (silence or endpoint mute) for `QUIET_AFTER`: visualizer loops may sleep.
static QUIET: AtomicBool = AtomicBool::new(false);
static UI_THREAD_ID: AtomicU32 = AtomicU32::new(0);

struct VizControl {
    active: bool,
    stop: bool,
    retire_now: bool,
    worker_running: bool,
}

static CTRL: OnceLock<(Mutex<VizControl>, Condvar)> = OnceLock::new();
static WORKER: OnceLock<Mutex<Option<JoinHandle<()>>>> = OnceLock::new();
static HANN_WINDOW: OnceLock<[f32; SAMPLE_BUF_LEN]> = OnceLock::new();

fn ctrl() -> &'static (Mutex<VizControl>, Condvar) {
    CTRL.get_or_init(|| {
        (
            Mutex::new(VizControl {
                active: false,
                stop: false,
                retire_now: false,
                worker_running: false,
            }),
            Condvar::new(),
        )
    })
}

fn worker_slot() -> &'static Mutex<Option<JoinHandle<()>>> {
    WORKER.get_or_init(|| Mutex::new(None))
}

fn hann_window() -> &'static [f32; SAMPLE_BUF_LEN] {
    HANN_WINDOW.get_or_init(|| {
        let mut table = [0.0_f32; SAMPLE_BUF_LEN];
        let denom = (SAMPLE_BUF_LEN - 1) as f32;
        for (i, w) in table.iter_mut().enumerate() {
            *w = 0.5 * (1.0 - (std::f32::consts::TAU * i as f32 / denom).cos());
        }
        table
    })
}

fn store_f32(slot: &AtomicU32, v: f32) {
    slot.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
}

fn load_f32(slot: &AtomicU32) -> f32 {
    let v = f32::from_bits(slot.load(Ordering::Relaxed));
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn reset_levels_zero() {
    for s in &LEVELS {
        store_f32(s, 0.0);
    }
    for s in &SPECTRUM {
        store_f32(s, 0.0);
    }
    for s in &MASTER_BARS {
        store_f32(s, 0.0);
    }
    store_f32(&BEAT_PULSE, 0.0);
}

fn pool_master_to_mini(bars: &[f32; MASTER_VIZ_BARS]) -> [f32; 4] {
    let mut mini = [0.0_f32; 4];
    for (qi, slot) in mini.iter_mut().enumerate() {
        let start = qi * (MASTER_VIZ_BARS / 4);
        let end = start + (MASTER_VIZ_BARS / 4);
        let peak = bars[start..end].iter().copied().fold(0.0_f32, f32::max);
        let avg: f32 = bars[start..end].iter().sum::<f32>() / (MASTER_VIZ_BARS / 4) as f32;
        *slot = (avg * 0.45 + peak * 0.55).clamp(0.0, 1.0);
    }
    mini
}

/// Linearly resamples a canonical 32-bar [`AudioVizFrame`] into `N` synchronized bars.
pub fn sample_viz_bars<const N: usize>(frame: &AudioVizFrame) -> [f32; N] {
    let mut out = [0.0_f32; N];
    if N == 0 {
        return out;
    }
    if N == 1 {
        out[0] = frame.bars[MASTER_VIZ_BARS / 2];
        return out;
    }
    let src_max = (MASTER_VIZ_BARS - 1) as f32;
    let dst_max = (N - 1) as f32;
    for (i, slot) in out.iter_mut().enumerate() {
        let pos = (i as f32 / dst_max) * src_max;
        let idx0 = (pos.floor() as usize).min(MASTER_VIZ_BARS - 1);
        let idx1 = (idx0 + 1).min(MASTER_VIZ_BARS - 1);
        let frac = pos - idx0 as f32;
        *slot = (frame.bars[idx0] * (1.0 - frac) + frame.bars[idx1] * frac).clamp(0.0, 1.0);
    }
    out
}

/// Frame-rate-independent visual smoother that joins the ~64 Hz WASAPI DSP worker
/// with the shared 60 fps visualizer snapshot.
#[derive(Debug, Clone)]
pub struct AudioVizVisualSmoother {
    bars: [f32; MASTER_VIZ_BARS],
    beat_pulse: f32,
    phase: f32,
    last_step_us: u64,
    next_slot_us: u64,
    last_active: bool,
}

impl Default for AudioVizVisualSmoother {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioVizVisualSmoother {
    pub const fn new() -> Self {
        Self {
            bars: [0.0; MASTER_VIZ_BARS],
            beat_pulse: 0.0,
            phase: 0.0,
            last_step_us: 0,
            next_slot_us: 0,
            last_active: false,
        }
    }

    pub fn step(
        &mut self,
        target_bars: &[f32; MASTER_VIZ_BARS],
        target_beat: f32,
        active: bool,
        dt_secs: f32,
    ) {
        if !active {
            if self.last_active || self.beat_pulse > 0.0 || self.bars.iter().any(|&v| v > 0.0) {
                self.bars = [0.0; MASTER_VIZ_BARS];
                self.beat_pulse = 0.0;
                self.last_active = false;
            }
            return;
        }
        self.last_active = true;
        let dt = dt_secs.clamp(0.0005, 0.05);
        let bar_atk = 1.0 - (-dt / 0.014).exp();
        let bar_dec = 1.0 - (-dt / 0.085).exp();
        for (cur, &tgt_raw) in self.bars.iter_mut().zip(target_bars.iter()) {
            let tgt = if tgt_raw.is_finite() {
                tgt_raw.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let k = if tgt > *cur { bar_atk } else { bar_dec };
            let next = *cur + (tgt - *cur) * k;
            *cur = if next < 0.004 {
                0.0
            } else {
                next.clamp(0.0, 1.0)
            };
        }
        let bt = if target_beat.is_finite() {
            target_beat.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let beat_k = if bt > self.beat_pulse {
            1.0 - (-dt / 0.014).exp()
        } else {
            1.0 - (-dt / 0.130).exp()
        };
        let next_beat = self.beat_pulse + (bt - self.beat_pulse) * beat_k;
        self.beat_pulse = if next_beat < 0.004 {
            0.0
        } else {
            next_beat.clamp(0.0, 1.0)
        };
    }

    pub fn bars(&self) -> [f32; MASTER_VIZ_BARS] {
        self.bars
    }

    pub fn beat_pulse(&self) -> f32 {
        self.beat_pulse
    }
}

thread_local! {
    static VISUAL_SMOOTHER: std::cell::RefCell<AudioVizVisualSmoother> =
        const { std::cell::RefCell::new(AudioVizVisualSmoother::new()) };
}

fn viz_now_us() -> u64 {
    VIZ_EPOCH.get_or_init(Instant::now).elapsed().as_micros() as u64
}

/// The next 60 fps slot after `slot_us`, keeping the average rate on any refresh rate.
/// `None` while the current slot still holds.
fn next_viz_slot(slot_us: u64, now_us: u64) -> Option<u64> {
    if now_us + VIZ_FRAME_SLACK_US < slot_us {
        return None;
    }
    let next = slot_us + VIZ_FRAME_US;
    // After a pause start over instead of catching up.
    Some(if next <= now_us {
        now_us + VIZ_FRAME_US
    } else {
        next
    })
}

/// Changes with every new snapshot. Several windows draw the same one, so whoever comes second in a
/// frame no longer sees it as due and compares this instead.
pub fn audio_viz_snapshot_id() -> u64 {
    VISUAL_SMOOTHER.with(|cell| cell.try_borrow().map_or(0, |sm| sm.last_step_us))
}

/// `true` when [`audio_viz_frame`] would return a new snapshot: a loop that only draws
/// visualizers can sleep until then.
pub fn audio_viz_frame_due() -> bool {
    VISUAL_SMOOTHER.with(|cell| {
        cell.try_borrow()
            .map(|sm| next_viz_slot(sm.next_slot_us, viz_now_us()).is_some())
            .unwrap_or(true)
    })
}

/// Advances the shared snapshot when its 60 fps slot is due. `raw` gets the current phase and
/// returns the bars and the beat to move towards.
fn smooth_visual_snapshot(
    active: bool,
    raw: impl FnOnce(f32) -> ([f32; MASTER_VIZ_BARS], f32),
) -> ([f32; MASTER_VIZ_BARS], f32, f32) {
    let now_us = viz_now_us();
    let phase = global_viz_phase();
    VISUAL_SMOOTHER.with(|cell| {
        let Ok(mut sm) = cell.try_borrow_mut() else {
            let (bars, beat) = raw(phase);
            return (bars, beat, phase);
        };
        if !active {
            sm.step(&[0.0; MASTER_VIZ_BARS], 0.0, false, 0.016);
            sm.last_step_us = now_us;
            sm.phase = phase;
        } else if let Some(next) = next_viz_slot(sm.next_slot_us, now_us) {
            let dt =
                (now_us.saturating_sub(sm.last_step_us) as f32 / 1_000_000.0).clamp(0.0005, 0.05);
            sm.next_slot_us = next;
            sm.last_step_us = now_us;
            sm.phase = phase;
            let (bars, beat) = raw(phase);
            sm.step(&bars, beat, true, dt);
        }
        (sm.bars, sm.beat_pulse, sm.phase)
    })
}

/// `true` while capture runs but has nothing to show. UI loops stop ticking the visualizer; the
/// capture thread posts `WM_NULL` to the UI thread as soon as sound returns.
pub fn audio_viz_is_quiet() -> bool {
    ACTIVE_SIGNAL.load(Ordering::Acquire) && QUIET.load(Ordering::Acquire)
}

/// Clears the quiet state and wakes the UI message loop (also inside modal popover loops).
fn leave_quiet() {
    if QUIET.swap(false, Ordering::AcqRel) {
        let tid = UI_THREAD_ID.load(Ordering::Acquire);
        if tid != 0 {
            // SAFETY: posts an empty thread message; a stale thread id only makes the call fail.
            // A lost wake is repaired by the next UI event, which re-reads the quiet flag.
            let _ = unsafe { PostThreadMessageW(tid, WM_NULL, WPARAM(0), LPARAM(0)) };
        }
    }
}

/// Returns the canonical, phase-locked [`AudioVizFrame`] shared by every GlassShell visualizer.
/// When live WASAPI loopback is unavailable while a client is active, generates a synchronized
/// musical fallback wave driven by [`global_viz_phase`].
/// The snapshot changes 60 times a second at most, so every surface shows the same picture.
pub fn audio_viz_frame() -> AudioVizFrame {
    if !ACTIVE_SIGNAL.load(Ordering::Acquire) {
        let (_, _, phase) = smooth_visual_snapshot(false, |_| ([0.0; MASTER_VIZ_BARS], 0.0));
        return AudioVizFrame {
            phase,
            ..AudioVizFrame::default()
        };
    }
    let real_capture = !CAPTURE_FAILED.load(Ordering::Acquire);
    let (bars, beat_pulse, phase) = smooth_visual_snapshot(true, |phase| {
        if real_capture {
            (
                std::array::from_fn(|i| load_f32(&MASTER_BARS[i])),
                load_f32(&BEAT_PULSE),
            )
        } else {
            (
                expand_spectrum_bars::<MASTER_VIZ_BARS>(&[0.0; 8], 0.0, phase, false),
                ((phase * 1.9).sin() * 0.5 + 0.5).powi(3) * 0.55,
            )
        }
    });
    AudioVizFrame {
        bars,
        mini_bars: pool_master_to_mini(&bars),
        beat_pulse,
        peak_energy: bars.iter().copied().fold(0.0_f32, f32::max),
        real_capture,
        phase,
    }
}

/// Returns latest smoothed 4-band energy `[sub_bass, bass, mid, treble]` in `0.0..=1.0`,
/// plus a flag indicating whether live WASAPI loopback capture is delivering real audio.
pub fn audio_viz_levels() -> ([f32; 4], bool) {
    if !ACTIVE_SIGNAL.load(Ordering::Acquire) {
        return ([0.0; 4], false);
    }
    (
        [
            load_f32(&LEVELS[0]),
            load_f32(&LEVELS[1]),
            load_f32(&LEVELS[2]),
            load_f32(&LEVELS[3]),
        ],
        !CAPTURE_FAILED.load(Ordering::Acquire),
    )
}

/// Returns latest smoothed 8-band spectrum (`55 Hz .. 9 kHz`), beat pulse (`0.0..=1.0`),
/// and whether live WASAPI loopback capture is delivering real audio.
pub fn audio_viz_spectrum() -> ([f32; 8], f32, bool) {
    if !ACTIVE_SIGNAL.load(Ordering::Acquire) {
        return ([0.0; 8], 0.0, false);
    }
    (
        [
            load_f32(&SPECTRUM[0]),
            load_f32(&SPECTRUM[1]),
            load_f32(&SPECTRUM[2]),
            load_f32(&SPECTRUM[3]),
            load_f32(&SPECTRUM[4]),
            load_f32(&SPECTRUM[5]),
            load_f32(&SPECTRUM[6]),
            load_f32(&SPECTRUM[7]),
        ],
        load_f32(&BEAT_PULSE),
        !CAPTURE_FAILED.load(Ordering::Acquire),
    )
}

/// Maps the 8-band spectrum (or an organic musical fallback wave if `real_capture` is false)
/// into `N` expressive soundwave bars (`0.0..=1.0`) with vocal/bass center presence and natural
/// outer high-frequency shimmer.
pub fn expand_spectrum_bars<const N: usize>(
    spec: &[f32; 8],
    beat_pulse: f32,
    phase: f32,
    real_capture: bool,
) -> [f32; N] {
    let mut out = [0.0_f32; N];
    if N == 0 {
        return out;
    }
    let denom = (N.saturating_sub(1)).max(1) as f32;
    if real_capture {
        for (i, slot) in out.iter_mut().enumerate() {
            let u = i as f32 / denom;
            // Center-focused acoustic wave mapping: outer wings reflect crisp upper-mids/air
            // (`bands 5..7`) while the core reflects punchy kick/bass/vocals (`bands 0..4`),
            // with slight stereo asymmetry so left and right halves feel alive rather than rigid.
            let dist = (u - 0.5).abs() * 2.0; // 0 at center, 1 at outer edges
            let stereo_skew = if u < 0.5 { -0.28 } else { 0.28 } * (1.0 - dist * 0.5);
            let band_pos = (dist * 6.8 + stereo_skew + 0.15).clamp(0.0, 7.0);
            let b0 = (band_pos.floor() as usize).min(7);
            let b1 = (b0 + 1).min(7);
            let frac = band_pos - b0 as f32;
            let raw_e = spec[b0] * (1.0 - frac) + spec[b1] * frac;
            let shimmer = 1.0 + 0.06 * (phase * 4.2 + i as f32 * 1.15).sin() * raw_e;
            let center_kick = beat_pulse * (1.0 - dist).powi(2) * 0.38;
            let envelope = 0.86 + 0.14 * (std::f32::consts::PI * u).sin();
            *slot = ((raw_e * shimmer + center_kick) * envelope).clamp(0.0, 1.0);
        }
    } else {
        for (i, slot) in out.iter_mut().enumerate() {
            let u = i as f32 / denom;
            let envelope = 0.35 + 0.65 * (std::f32::consts::PI * u).sin();
            let w1 = (phase * 4.6 + i as f32 * 0.68).sin() * 0.5 + 0.5;
            let w2 = (phase * 2.9 - i as f32 * 1.05).cos() * 0.5 + 0.5;
            *slot = ((0.18 + 0.56 * (w1 * 0.62 + w2 * 0.38)) * envelope).clamp(0.08, 0.92);
        }
    }
    out
}

/// Returns instantaneous smoothed low-frequency kick/beat energy (`0.0..=1.0`).
pub fn audio_viz_beat_pulse() -> f32 {
    if !ACTIVE_SIGNAL.load(Ordering::Acquire) {
        return 0.0;
    }
    audio_viz_frame().beat_pulse
}

fn apply_viz_active_state(active: bool, retire_immediately: bool) {
    let prev = ACTIVE_SIGNAL.swap(active, Ordering::AcqRel);
    if active {
        if !prev {
            QUIET.store(false, Ordering::Release);
        }
        let (lock, cv) = ctrl();
        let mut need_spawn = false;
        if let Ok(mut st) = lock.lock() {
            st.stop = false;
            st.retire_now = false;
            st.active = true;
            if !st.worker_running {
                st.worker_running = true;
                need_spawn = true;
            }
            cv.notify_all();
        }
        if need_spawn {
            if let Ok(mut slot) = worker_slot().lock() {
                if let Some(old) = slot.take() {
                    let _ = old.join();
                }
                match std::thread::Builder::new()
                    .name("glass-audio-viz".into())
                    .spawn(viz_worker_main)
                {
                    Ok(jh) => *slot = Some(jh),
                    Err(_) => {
                        if let Ok(mut st) = lock.lock() {
                            st.worker_running = false;
                        }
                    }
                }
            }
        }
    } else {
        if prev || retire_immediately {
            reset_levels_zero();
        }
        if let Some((lock, cv)) = CTRL.get() {
            if let Ok(mut st) = lock.lock() {
                st.active = false;
                if retire_immediately {
                    st.retire_now = true;
                }
                cv.notify_all();
            }
        }
    }
}

#[inline]
pub(crate) fn update_client_mask(prev_mask: u8, client_bit: u8, active: bool) -> u8 {
    if active {
        prev_mask | client_bit
    } else {
        prev_mask & !client_bit
    }
}

/// Updates an independent client bit (`VIZ_CLIENT_TOPBAR`, `VIZ_CLIENT_FLYOUT`,
/// `VIZ_CLIENT_BANNER`, `VIZ_CLIENT_WIDGET`, `VIZ_CLIENT_ISLAND`) so multiple UI surfaces never clobber one another's capture state.
pub fn audio_viz_set_client(client_bit: u8, active: bool) {
    // Every client lives on the single UI thread.
    // SAFETY: trivially safe query of the calling thread id.
    UI_THREAD_ID.store(unsafe { GetCurrentThreadId() }, Ordering::Release);
    let prev_mask = if active {
        ACTIVE_CLIENTS.fetch_or(client_bit, Ordering::AcqRel)
    } else {
        ACTIVE_CLIENTS.fetch_and(!client_bit, Ordering::AcqRel)
    };
    let next_mask = update_client_mask(prev_mask, client_bit, active);
    let silenced = GAME_SILENCE.load(Ordering::Acquire);
    apply_viz_active_state(next_mask != 0 && !silenced, false);
}

/// Suspends or resumes WASAPI audio-visualizer capture for per-monitor fullscreen Game Silence
/// (`0%` CPU/GPU while all visualizer monitors are silenced). Resumes immediately if clients are
/// still registered when Game Silence clears.
pub fn audio_viz_set_game_silence(silenced: bool) {
    let prev = GAME_SILENCE.swap(silenced, Ordering::AcqRel);
    if prev == silenced {
        return;
    }
    let has_clients = ACTIVE_CLIENTS.load(Ordering::Acquire) != 0;
    if silenced {
        apply_viz_active_state(false, true);
    } else if has_clients {
        apply_viz_active_state(true, false);
    }
}

/// Immediately retires the background worker thread if no client currently needs capture
/// (e.g. when the user disables Audio Visualizer in Settings so CPU & RAM drop to 0 instantly).
pub fn audio_viz_hibernate_if_unused() {
    if ACTIVE_CLIENTS.load(Ordering::Acquire) == 0 {
        apply_viz_active_state(false, true);
    }
}

/// Turns TopBar WASAPI loopback capture on or off.
pub fn audio_viz_set_active(active: bool) {
    audio_viz_set_client(VIZ_CLIENT_TOPBAR, active);
}

/// Cleanly stops and joins the loopback worker before COM teardown.
pub fn audio_viz_shutdown() {
    ACTIVE_CLIENTS.store(0, Ordering::Release);
    GAME_SILENCE.store(false, Ordering::Release);
    ACTIVE_SIGNAL.store(false, Ordering::Release);
    reset_levels_zero();
    if let Some((lock, cv)) = CTRL.get() {
        if let Ok(mut st) = lock.lock() {
            st.active = false;
            st.stop = true;
            st.retire_now = true;
            cv.notify_all();
        }
    }
    if let Some(m) = WORKER.get() {
        if let Ok(mut slot) = m.lock() {
            if let Some(jh) = slot.take() {
                let _ = jh.join();
            }
        }
    }
}

struct CoTaskMemGuard(*mut core::ffi::c_void);
impl Drop for CoTaskMemGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: pointer was allocated by COM (`GetMixFormat` / `GetId`) and owned by us.
            unsafe {
                CoTaskMemFree(Some(self.0));
            }
        }
    }
}

fn read_device_id(enumerator: &IMMDeviceEnumerator) -> Option<String> {
    unsafe {
        let dev = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let pwstr: PWSTR = dev.GetId().ok()?;
        let _guard = CoTaskMemGuard(pwstr.0 as *mut _);
        pwstr.to_string().ok()
    }
}

#[derive(Clone, Copy)]
enum SampleKind {
    F32,
    I16,
    I24,
    I32,
}

fn parse_mix_format(pwfx: *const WAVEFORMATEX) -> Option<(u32, usize, usize, SampleKind)> {
    if pwfx.is_null() {
        return None;
    }
    // SAFETY: `pwfx` is non-null and validated by `GetMixFormat`. Use `read_unaligned` because
    // Win32 headers declare packed `WAVEFORMATEX` layouts.
    unsafe {
        let base = std::ptr::read_unaligned(pwfx);
        let sr = base.nSamplesPerSec;
        let ch = base.nChannels as usize;
        let align = base.nBlockAlign as usize;
        let bps = base.wBitsPerSample;
        if !(8_000..=384_000).contains(&sr) || ch == 0 || ch > 32 || align == 0 {
            return None;
        }
        let kind = match base.wFormatTag {
            WAVE_FORMAT_IEEE_FLOAT_TAG if bps == 32 => SampleKind::F32,
            WAVE_FORMAT_PCM_TAG if bps == 16 => SampleKind::I16,
            WAVE_FORMAT_PCM_TAG if bps == 24 => SampleKind::I24,
            WAVE_FORMAT_PCM_TAG if bps == 32 => SampleKind::I32,
            WAVE_FORMAT_EXTENSIBLE_TAG if base.cbSize >= 22 => {
                let sub_ptr = (pwfx as *const u8).add(24) as *const GUID;
                let sub_guid = std::ptr::read_unaligned(sub_ptr);
                if sub_guid == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT && bps == 32 {
                    SampleKind::F32
                } else if sub_guid == KSDATAFORMAT_SUBTYPE_PCM {
                    match bps {
                        16 => SampleKind::I16,
                        24 => SampleKind::I24,
                        32 => SampleKind::I32,
                        _ => return None,
                    }
                } else {
                    return None;
                }
            }
            _ => return None,
        };
        if align < ch * (bps as usize / 8) {
            return None;
        }
        Some((sr, ch, align, kind))
    }
}

fn read_mono_sample(frame: &[u8], ch: usize, kind: SampleKind) -> f32 {
    let mut sum = 0.0_f32;
    let max_ch = ch.min(8);
    let step = match kind {
        SampleKind::F32 | SampleKind::I32 => 4,
        SampleKind::I24 => 3,
        SampleKind::I16 => 2,
    };
    let mut count = 0usize;
    for c in 0..max_ch {
        let off = c * step;
        if off + step > frame.len() {
            break;
        }
        let s = match kind {
            SampleKind::F32 => {
                f32::from_le_bytes([frame[off], frame[off + 1], frame[off + 2], frame[off + 3]])
            }
            SampleKind::I16 => i16::from_le_bytes([frame[off], frame[off + 1]]) as f32 / 32768.0,
            SampleKind::I24 => {
                let v = (frame[off] as i32)
                    | ((frame[off + 1] as i32) << 8)
                    | (((frame[off + 2] as i8) as i32) << 16);
                v as f32 / 8388608.0
            }
            SampleKind::I32 => {
                i32::from_le_bytes([frame[off], frame[off + 1], frame[off + 2], frame[off + 3]])
                    as f32
                    / 2147483648.0
            }
        };
        if s.is_finite() {
            sum += s;
            count += 1;
        }
    }
    if count > 0 {
        (sum / count as f32).clamp(-2.0, 2.0)
    } else {
        0.0
    }
}

type BandCoeffs = [[f32; BAND_PROBES.len()]; SPECTRUM_BANDS];

fn precompute_goertzel_coeffs(sample_rate: f32) -> BandCoeffs {
    let sr = sample_rate.max(8_000.0);
    SPECTRUM_FREQS_HZ.map(|freq| {
        BAND_PROBES.map(|probe| {
            let f = (freq * probe).min(sr * 0.47);
            2.0 * (std::f32::consts::TAU * f / sr).cos()
        })
    })
}

/// Computes normalized 8-band Hann-windowed Goertzel magnitudes directly over the circular
/// `ring` buffer (zero heap/stack copy, bitmask wrap, precomputed 1 KB Hann table & cos coeffs).
pub(crate) fn compute_8band_energy_with_coeffs(
    ring: &[f32; SAMPLE_BUF_LEN],
    ring_pos: usize,
    coeffs: &BandCoeffs,
) -> [f32; SPECTRUM_BANDS] {
    let inv_norm = 1.0 / (SAMPLE_BUF_LEN as f32 * 0.25);
    let mask = SAMPLE_BUF_LEN - 1;
    let win = hann_window();
    let mut out = [0.0_f32; SPECTRUM_BANDS];
    for (bi, probes) in coeffs.iter().enumerate() {
        let mut power = 0.0_f32;
        for &coeff in probes {
            let mut s1 = 0.0_f32;
            let mut s2 = 0.0_f32;
            for (i, &w) in win.iter().enumerate() {
                let s0 = ring[(ring_pos + i) & mask] * w + coeff * s1 - s2;
                s2 = s1;
                s1 = s0;
            }
            power = power.max(s1 * s1 + s2 * s2 - coeff * s1 * s2);
        }
        out[bi] = (power.sqrt() * inv_norm) * SPECTRUM_WEIGHTS[bi];
    }
    out
}

#[cfg(test)]
pub(crate) fn compute_8band_energy(
    ring: &[f32; SAMPLE_BUF_LEN],
    ring_pos: usize,
    sample_rate: f32,
) -> [f32; SPECTRUM_BANDS] {
    let coeffs = precompute_goertzel_coeffs(sample_rate);
    compute_8band_energy_with_coeffs(ring, ring_pos, &coeffs)
}

#[cfg(test)]
pub(crate) fn compute_4band_energy(
    ring: &[f32; SAMPLE_BUF_LEN],
    ring_pos: usize,
    sample_rate: f32,
) -> [f32; 4] {
    let b8 = compute_8band_energy(ring, ring_pos, sample_rate);
    [b8[0], b8[2], b8[4], b8[6]]
}

/// Interruptible wait that wakes immediately when `active` becomes `false` or `stop` becomes `true`.
fn wait_interruptible(dur: Duration) -> bool {
    let (lock, cv) = ctrl();
    let Ok(st) = lock.lock() else {
        return false;
    };
    if st.stop || !st.active {
        return false;
    }
    let Ok((st_after, _)) = cv.wait_timeout(st, dur) else {
        return false;
    };
    !st_after.stop && st_after.active
}

fn viz_worker_main() {
    // SAFETY: Lowers priority of this dedicated background DSP worker thread only so Windows
    // prefers efficiency cores and minimal power draw.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    let Ok(_com) = ComApartmentGuard::init_mta() else {
        let (lock, _) = ctrl();
        if let Ok(mut st) = lock.lock() {
            st.worker_running = false;
        }
        return;
    };
    let (lock, cv) = ctrl();
    let mut backoff_ms = 250u64;
    loop {
        match lock.lock() {
            Ok(mut st) => {
                while !st.active && !st.stop {
                    if st.retire_now {
                        st.retire_now = false;
                        st.worker_running = false;
                        return;
                    }
                    let (next_st, wait_res) =
                        match cv.wait_timeout(st, Duration::from_millis(IDLE_WORKER_RETIRE_MS)) {
                            Ok(pair) => pair,
                            Err(_) => return,
                        };
                    st = next_st;
                    if !st.active && (st.stop || st.retire_now || wait_res.timed_out()) {
                        st.retire_now = false;
                        st.worker_running = false;
                        return;
                    }
                }
                if st.stop {
                    st.worker_running = false;
                    return;
                }
            }
            Err(_) => return,
        }
        match run_capture_session() {
            Ok(()) => {
                backoff_ms = 250;
            }
            Err(_) => {
                reset_levels_zero();
                CAPTURE_FAILED.store(true, Ordering::Release);
                leave_quiet();
                if !wait_interruptible(Duration::from_millis(backoff_ms)) {
                    continue;
                }
                backoff_ms = (backoff_ms * 2).min(2_000);
            }
        }
    }
}

fn run_capture_session() -> windows::core::Result<()> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let active_id = device
            .GetId()
            .ok()
            .and_then(|pw| {
                let _g = CoTaskMemGuard(pw.0 as *mut _);
                pw.to_string().ok()
            })
            .unwrap_or_default();

        let audio_client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let pwfx = audio_client.GetMixFormat()?;
        let _fmt_guard = CoTaskMemGuard(pwfx as *mut _);
        let Some((sample_rate, channels, block_align, kind)) = parse_mix_format(pwfx) else {
            return Err(windows::core::Error::from(
                windows::Win32::Foundation::E_FAIL,
            ));
        };

        // Request a 100 ms shared-mode buffer so a 48 ms sleep never drops packets; fall back to 0
        // if a Bluetooth/HDMI driver rejects an explicit duration.
        if audio_client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                1_000_000,
                0,
                pwfx,
                None,
            )
            .is_err()
        {
            audio_client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK,
                0,
                0,
                pwfx,
                None,
            )?;
        }
        let capture: IAudioCaptureClient = audio_client.GetService()?;
        audio_client.Start()?;
        CAPTURE_FAILED.store(false, Ordering::Release);
        // Loopback still delivers samples while the endpoint is muted, so ask for the mute state.
        // Without the interface the visualizer keeps working and only ignores mute.
        let endpoint_volume: Option<IAudioEndpointVolume> = device.Activate(CLSCTX_ALL, None).ok();
        let mut last_audible = Instant::now();

        struct StopClient<'a>(&'a IAudioClient);
        impl Drop for StopClient<'_> {
            fn drop(&mut self) {
                unsafe {
                    let _ = self.0.Stop();
                }
            }
        }
        let _stop_guard = StopClient(&audio_client);

        // Decimate to ~24 kHz: a 512-sample window keeps ~47 Hz bins and still hears hi-hats.
        let stride_frames =
            ((sample_rate + ANALYSIS_RATE_HZ / 2) / ANALYSIS_RATE_HZ).max(1) as usize;
        let effective_sr = sample_rate as f32 / stride_frames as f32;
        let coeffs = precompute_goertzel_coeffs(effective_sr);

        let mut ring = [0.0_f32; SAMPLE_BUF_LEN];
        let mut ring_pos = 0usize;
        let mut leveler = BandLeveler::new();
        let mut beat_det = BeatOnsetDetector::new();
        let mut last_analysis = Instant::now();
        let mut last_packet_at = Instant::now();
        let mut last_endpoint_check = Instant::now();

        while ACTIVE_SIGNAL.load(Ordering::Acquire) {
            let mut packet_len = capture.GetNextPacketSize()?;
            let mut any_packet = false;
            let mut any_non_silent = false;
            let muted = endpoint_volume
                .as_ref()
                .and_then(|v| v.GetMute().ok())
                .is_some_and(|m| m.as_bool());
            while packet_len > 0 {
                let mut data_ptr: *mut u8 = std::ptr::null_mut();
                let mut frames_read = 0u32;
                let mut flags = 0u32;
                capture.GetBuffer(&mut data_ptr, &mut frames_read, &mut flags, None, None)?;
                let frames = frames_read as usize;
                let byte_len = frames.saturating_mul(block_align);
                let silent =
                    (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || data_ptr.is_null();
                if frames > 0 {
                    if silent {
                        let zeros = (frames / stride_frames).min(SAMPLE_BUF_LEN);
                        for _ in 0..zeros {
                            ring[ring_pos] = 0.0;
                            ring_pos = (ring_pos + 1) % SAMPLE_BUF_LEN;
                        }
                    } else {
                        // SAFETY: `GetBuffer` guarantees `data_ptr` is valid for
                        // `frames_read * block_align` bytes until `ReleaseBuffer(frames_read)`.
                        let slice = std::slice::from_raw_parts(data_ptr, byte_len);
                        // Skip directly to the tail of oversized packets so we never overwrite
                        // the ring buffer multiple times per packet.
                        let keep_raw = SAMPLE_BUF_LEN.saturating_mul(stride_frames);
                        let start_frame = frames.saturating_sub(keep_raw);
                        let mut fi = start_frame;
                        while fi < frames {
                            let start = fi * block_align;
                            let end = start + block_align;
                            if end > slice.len() {
                                break;
                            }
                            ring[ring_pos] = read_mono_sample(&slice[start..end], channels, kind);
                            ring_pos = (ring_pos + 1) % SAMPLE_BUF_LEN;
                            fi += stride_frames;
                        }
                        any_non_silent = true;
                        last_packet_at = Instant::now();
                    }
                    any_packet = true;
                }
                let _ = capture.ReleaseBuffer(frames_read);
                packet_len = capture.GetNextPacketSize()?;
            }

            if !any_packet
                && last_packet_at.elapsed() >= Duration::from_millis(1_200)
                && last_endpoint_check.elapsed() >= Duration::from_millis(1_200)
            {
                last_endpoint_check = Instant::now();
                // Seamlessly reconnect if the user switched default output (e.g. Speakers <-> Headphones).
                if let Some(cur_id) = read_device_id(&enumerator) {
                    if !active_id.is_empty() && cur_id != active_id {
                        return Ok(());
                    }
                }
            }

            let burst_gap = !any_packet && last_packet_at.elapsed() < PACKET_GAP_HOLD;
            if !burst_gap && ACTIVE_SIGNAL.load(Ordering::Acquire) {
                let mut raw = [0.0_f32; SPECTRUM_BANDS];
                if any_non_silent && !muted {
                    raw = compute_8band_energy_with_coeffs(&ring, ring_pos, &coeffs);
                    if raw.iter().any(|&v| v >= NOISE_GATE_RAW) {
                        last_audible = Instant::now();
                        leave_quiet();
                    } else {
                        raw = [0.0; SPECTRUM_BANDS];
                    }
                }
                let dt = last_analysis.elapsed().as_secs_f32().clamp(0.004, 0.1);
                last_analysis = Instant::now();
                let levels = leveler.step(&raw, dt);
                for (slot, &v) in SPECTRUM.iter().zip(levels.iter()) {
                    store_f32(slot, v);
                }
                let bass = levels[0] * 0.55 + levels[1] * 0.30 + levels[2] * 0.15;
                let pulse = beat_det.step(bass, dt);
                let bars = expand_spectrum_bars::<MASTER_VIZ_BARS>(
                    &levels,
                    pulse,
                    global_viz_phase(),
                    true,
                );
                for (slot, &v) in MASTER_BARS.iter().zip(bars.iter()) {
                    store_f32(slot, v);
                }
                for (slot, &v) in LEVELS.iter().zip(pool_master_to_mini(&bars).iter()) {
                    store_f32(slot, v);
                }
                store_f32(&BEAT_PULSE, pulse);
            }

            if last_audible.elapsed() >= QUIET_AFTER {
                QUIET.store(true, Ordering::Release);
            }
            let tick = if QUIET.load(Ordering::Acquire) {
                QUIET_TICK_INTERVAL
            } else {
                VIZ_TICK_INTERVAL
            };
            if !wait_interruptible(tick) {
                break;
            }
        }
        reset_levels_zero();
        Ok(())
    }
}

/// Turns raw band energy into lively `0.0..=1.0` levels.
///
/// Every band is measured against its own recent peak, so hi-hats and voices move as much as the
/// bass. A held tone rests in the middle of the range and only a rise above the band's average
/// reaches the top, which is what makes hits visible in dense, loud music.
#[derive(Debug, Clone, Copy)]
struct BandLeveler {
    global_peak: f32,
    peaks: [f32; SPECTRUM_BANDS],
    averages: [f32; SPECTRUM_BANDS],
    levels: [f32; SPECTRUM_BANDS],
}

impl BandLeveler {
    /// A band much quieter than the loudest one stays low instead of amplifying noise.
    const QUIET_BAND_SHARE: f32 = 0.22;
    const HELD_GAIN: f32 = 0.58;
    const HIT_GAIN: f32 = 1.35;

    const fn new() -> Self {
        Self {
            global_peak: AGC_FLOOR,
            peaks: [0.0; SPECTRUM_BANDS],
            averages: [0.0; SPECTRUM_BANDS],
            levels: [0.0; SPECTRUM_BANDS],
        }
    }

    fn step(&mut self, raw: &[f32; SPECTRUM_BANDS], dt: f32) -> [f32; SPECTRUM_BANDS] {
        let loudest = raw.iter().copied().fold(0.0_f32, f32::max);
        self.global_peak = (self.global_peak * (-dt / 2.5).exp())
            .max(loudest)
            .max(AGC_FLOOR);
        let peak_decay = (-dt / 3.0).exp();
        let average_k = 1.0 - (-dt / 0.45).exp();
        let attack = 1.0 - (-dt / 0.008).exp();
        let release = 1.0 - (-dt / 0.075).exp();
        for (i, &energy) in raw.iter().enumerate() {
            self.peaks[i] = (self.peaks[i] * peak_decay).max(energy);
            let reference = self.peaks[i].max(self.global_peak * Self::QUIET_BAND_SHARE);
            let share = (energy / reference).clamp(0.0, 1.0);
            let rise = (share - self.averages[i]).max(0.0);
            self.averages[i] += (share - self.averages[i]) * average_k;
            let target = (share * Self::HELD_GAIN + rise * Self::HIT_GAIN)
                .clamp(0.0, 1.0)
                .powf(0.85);
            let k = if target > self.levels[i] {
                attack
            } else {
                release
            };
            let next = self.levels[i] + (target - self.levels[i]) * k;
            self.levels[i] = if next < 0.012 { 0.0 } else { next };
        }
        self.levels
    }
}

/// Low-band onset/kick detector with rolling average (`tau = 0.38s`), crisp `18 ms` attack,
/// and smooth musical `190 ms` decay so beat rims punch on real kicks instead of glowing flatly.
#[derive(Debug, Clone, Copy)]
pub struct BeatOnsetDetector {
    rolling_avg: f32,
    prev_bass: f32,
    envelope: f32,
    initialized: bool,
}

impl Default for BeatOnsetDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl BeatOnsetDetector {
    pub const fn new() -> Self {
        Self {
            rolling_avg: 0.08,
            prev_bass: 0.0,
            envelope: 0.0,
            initialized: false,
        }
    }

    pub fn step(&mut self, bass: f32, dt_secs: f32) -> f32 {
        let b = if bass.is_finite() {
            bass.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if !self.initialized {
            self.initialized = true;
            self.prev_bass = b;
            self.rolling_avg = b.max(0.04);
            return 0.0;
        }
        let dt = dt_secs.clamp(0.001, 0.1);
        let avg_alpha = 1.0 - (-dt / 0.38).exp();
        let over_avg = (b - self.rolling_avg * 1.12).max(0.0);
        let delta = (b - self.prev_bass).max(0.0);
        self.prev_bass = b;
        self.rolling_avg = (self.rolling_avg + (b - self.rolling_avg) * avg_alpha).max(0.04);

        let onset_raw = (over_avg * 2.4 + delta * 3.6).clamp(0.0, 1.0);
        let target = if onset_raw > 0.14 {
            onset_raw.powf(0.82)
        } else {
            0.0
        };
        if target > self.envelope {
            let atk = 1.0 - (-dt / 0.018).exp();
            self.envelope += (target - self.envelope) * atk;
        } else {
            let dec = (-dt / 0.19).exp();
            self.envelope *= dec;
            if self.envelope < 0.008 {
                self.envelope = 0.0;
            }
        }
        self.envelope.clamp(0.0, 1.0)
    }

    pub fn envelope(&self) -> f32 {
        self.envelope
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_sine(freq: f32, sr: f32) -> [f32; SAMPLE_BUF_LEN] {
        let mut buf = [0.0_f32; SAMPLE_BUF_LEN];
        for (i, s) in buf.iter_mut().enumerate() {
            *s = (std::f32::consts::TAU * freq * i as f32 / sr).sin();
        }
        buf
    }

    #[test]
    fn goertzel_separates_silence_and_band_frequencies() {
        let silence = [0.0_f32; SAMPLE_BUF_LEN];
        let e_sil = compute_4band_energy(&silence, 0, 24_000.0);
        assert!(e_sil.iter().all(|&v| v == 0.0));

        let kick = compute_4band_energy(&make_sine(65.0, 24_000.0), 0, 24_000.0);
        let bass = compute_4band_energy(&make_sine(185.0, 24_000.0), 0, 24_000.0);
        let mid = compute_4band_energy(&make_sine(880.0, 24_000.0), 0, 24_000.0);
        let high = compute_4band_energy(&make_sine(5_000.0, 24_000.0), 0, 24_000.0);

        assert!(kick[0] > kick[1] && kick[0] > kick[2] && kick[0] > kick[3]);
        assert!(bass[1] > bass[0] && bass[1] > bass[2] && bass[1] > bass[3]);
        assert!(mid[2] > mid[0] && mid[2] > mid[3]);
        assert!(high[3] > high[0] && high[3] > high[2]);
    }

    #[test]
    fn goertzel_responds_to_quiet_signal_and_rejects_silence() {
        let silence = [0.0_f32; SAMPLE_BUF_LEN];
        let e_sil = compute_4band_energy(&silence, 0, 24_000.0);
        let max_sil = e_sil.iter().copied().fold(0.0_f32, f32::max);
        assert!(max_sil < NOISE_GATE_RAW);

        let mut quiet = make_sine(185.0, 24_000.0);
        for s in &mut quiet {
            *s *= 0.03;
        }
        let e_quiet = compute_4band_energy(&quiet, 64, 24_000.0);
        assert!(
            e_quiet[1] > NOISE_GATE_RAW * 5.0,
            "expected quiet 185 Hz sine well above noise gate, got {:?}",
            e_quiet
        );
    }

    #[test]
    fn eight_band_spectrum_and_expanded_bars_behave_smoothly() {
        let vocal = compute_8band_energy(&make_sine(2_200.0, 24_000.0), 0, 24_000.0);
        assert!(vocal[5] > vocal[0] && vocal[5] > vocal[2] && vocal[5] > vocal[7]);

        let air = compute_8band_energy(&make_sine(9_000.0, 24_000.0), 0, 24_000.0);
        assert!(air[7] > air[0] && air[7] > air[4]);

        let bars_live: [f32; 14] =
            expand_spectrum_bars(&[0.9, 0.7, 0.5, 0.6, 0.8, 0.4, 0.3, 0.2], 0.5, 1.2, true);
        assert!(bars_live
            .iter()
            .all(|v| v.is_finite() && (0.0..=1.0).contains(v)));
        // Center kick/bass bars should carry strong energy when low/mid bands + beat pulse are hot.
        assert!(bars_live[6] > bars_live[0] && bars_live[7] > bars_live[13]);

        let bars_fallback: [f32; 12] = expand_spectrum_bars(&[0.0; 8], 0.0, 0.75, false);
        assert!(bars_fallback
            .iter()
            .all(|v| v.is_finite() && (0.05..=1.0).contains(v)));
    }

    #[test]
    fn sample_viz_bars_resamples_and_pools_consistently() {
        let mut frame = AudioVizFrame::default();
        for (i, b) in frame.bars.iter_mut().enumerate() {
            *b = i as f32 / (MASTER_VIZ_BARS - 1) as f32;
        }
        let s28: [f32; 28] = sample_viz_bars(&frame);
        assert_eq!(s28[0], 0.0);
        assert!((s28[27] - 1.0).abs() < 1e-4);
        assert!(s28.windows(2).all(|w| w[1] >= w[0]));

        let mini = pool_master_to_mini(&frame.bars);
        assert!(mini[0] < mini[1] && mini[1] < mini[2] && mini[2] < mini[3]);
    }

    #[test]
    fn viz_client_island_bit_is_independent_from_topbar_and_other_clients() {
        let bits = [
            VIZ_CLIENT_TOPBAR,
            VIZ_CLIENT_FLYOUT,
            VIZ_CLIENT_BANNER,
            VIZ_CLIENT_WIDGET,
            VIZ_CLIENT_ISLAND,
        ];
        let mut combined = 0u8;
        for b in bits {
            assert_eq!(b.count_ones(), 1, "each client flag must be a distinct bit");
            assert_eq!(combined & b, 0, "duplicate visualizer client bit {b:#b}");
            combined |= b;
        }

        let mut mask = 0u8;
        mask = update_client_mask(mask, VIZ_CLIENT_TOPBAR, true);
        assert_eq!(mask, VIZ_CLIENT_TOPBAR);
        mask = update_client_mask(mask, VIZ_CLIENT_ISLAND, true);
        assert_eq!(mask, VIZ_CLIENT_TOPBAR | VIZ_CLIENT_ISLAND);
        // Closing TopBar must not revoke Standalone Island's active visualizer lease.
        mask = update_client_mask(mask, VIZ_CLIENT_TOPBAR, false);
        assert_ne!(mask, 0);
        assert_eq!(mask, VIZ_CLIENT_ISLAND);
        // Re-opening TopBar and closing Island keeps TopBar alive.
        mask = update_client_mask(mask, VIZ_CLIENT_TOPBAR, true);
        mask = update_client_mask(mask, VIZ_CLIENT_ISLAND, false);
        assert_eq!(mask, VIZ_CLIENT_TOPBAR);
        // Closing the final client drops mask to zero cleanly (worker retires at 0% CPU).
        mask = update_client_mask(mask, VIZ_CLIENT_TOPBAR, false);
        assert_eq!(mask, 0);
    }

    #[test]
    fn viz_client_flyout_lease_is_independent_and_retires_when_empty() {
        let mut mask = 0u8;
        mask = update_client_mask(mask, VIZ_CLIENT_FLYOUT, true);
        mask = update_client_mask(mask, VIZ_CLIENT_TOPBAR, true);
        mask = update_client_mask(mask, VIZ_CLIENT_ISLAND, true);
        assert_eq!(
            mask,
            VIZ_CLIENT_FLYOUT | VIZ_CLIENT_TOPBAR | VIZ_CLIENT_ISLAND
        );

        mask = update_client_mask(mask, VIZ_CLIENT_TOPBAR, false);
        mask = update_client_mask(mask, VIZ_CLIENT_ISLAND, false);
        assert_eq!(
            mask, VIZ_CLIENT_FLYOUT,
            "Media popover keeps its own capture lease"
        );

        mask = update_client_mask(mask, VIZ_CLIENT_FLYOUT, false);
        assert_eq!(
            mask, 0,
            "dropping last lease yields zero mask for worker retirement"
        );
    }

    #[test]
    fn hits_stand_out_over_held_tones_in_every_band() {
        let dt = 0.016;
        let mut lv = BandLeveler::new();
        // Loud bass, treble ten times quieter: both held for two seconds.
        let held = [1.0, 0.5, 0.4, 0.3, 0.2, 0.15, 0.1, 0.1];
        let mut rest = [0.0; SPECTRUM_BANDS];
        for _ in 0..125 {
            rest = lv.step(&held, dt);
        }
        assert!((0.4..0.8).contains(&rest[0]), "held bass {}", rest[0]);
        assert!(rest[7] > 0.2, "quiet treble stays visible: {}", rest[7]);
        // A hi-hat pattern swings the treble far more than its held level.
        let (mut low, mut high) = (1.0_f32, 0.0_f32);
        for tick in 0..120 {
            let mut raw = held;
            raw[7] = if tick % 12 < 2 { 0.4 } else { 0.02 };
            let v = lv.step(&raw, dt)[7];
            if tick > 40 {
                low = low.min(v);
                high = high.max(v);
            }
        }
        assert!(high > 0.85 && low < 0.25, "treble swing {low}..{high}");
        // Silence settles at exactly zero, so the loops can sleep.
        for _ in 0..80 {
            rest = lv.step(&[0.0; SPECTRUM_BANDS], dt);
        }
        assert_eq!(rest, [0.0; SPECTRUM_BANDS]);
    }

    #[test]
    fn snapshot_changes_sixty_times_a_second_on_any_display() {
        for hz in [60u64, 75, 120, 144, 165, 240, 360, 540, 720] {
            let mut slot = 0u64;
            let mut updates = 0u32;
            for frame in 0..hz * 2 {
                let now = 1_000_000 + frame * 1_000_000 / hz;
                if let Some(next) = next_viz_slot(slot, now) {
                    slot = next;
                    updates += 1;
                }
            }
            assert!((117..=122).contains(&updates), "{hz} Hz: {updates} in 2 s");
        }
    }

    #[test]
    fn beat_onset_detector_punches_on_kick_and_decays_musically() {
        let mut det = BeatOnsetDetector::new();
        // Steady quiet floor stays near zero.
        for _ in 0..20 {
            assert!(det.step(0.08, 0.016) < 0.12);
        }
        // Sudden bass kick triggers a sharp punch within ~2 frames (18 ms attack).
        let hit1 = det.step(0.85, 0.016);
        let hit2 = det.step(0.82, 0.016);
        assert!(
            hit2 > 0.55,
            "kick impulse should punch hard, got {hit2} (hit1={hit1})"
        );
        // Smooth musical decay (~190 ms tau): still visibly fading after 100 ms, near 0 after 1s.
        let mut v = hit2;
        for _ in 0..6 {
            v = det.step(0.08, 0.016);
        }
        assert!(
            v > 0.15 && v < hit2,
            "mid-decay should stay musical, got {v}"
        );
        for _ in 0..60 {
            v = det.step(0.08, 0.016);
        }
        assert!(v < 0.05, "long silence must decay cleanly to rest, got {v}");
    }

    #[test]
    fn visual_smoother_glides_towards_new_levels() {
        let mut sm = AudioVizVisualSmoother::new();
        let mut target = [0.0_f32; MASTER_VIZ_BARS];
        target[0] = 1.0;
        // At 240 Hz (dt ~ 4.17 ms), a single step should rise smoothly, not snap to 1.0
        sm.step(&target, 0.9, true, 1.0 / 240.0);
        let first_bar = sm.bars()[0];
        let first_beat = sm.beat_pulse();
        assert!(first_bar > 0.1 && first_bar < 0.5, "got {first_bar}");
        assert!(first_beat > 0.1 && first_beat < 0.6, "got {first_beat}");
        // Multiple sub-frames smoothly climb monotonically
        sm.step(&target, 0.9, true, 1.0 / 240.0);
        assert!(sm.bars()[0] > first_bar && sm.bars()[0] < 0.9);
        assert!(sm.beat_pulse() > first_beat && sm.beat_pulse() < 0.9);
        // Inactive immediately zeros cleanly
        sm.step(&[0.0; MASTER_VIZ_BARS], 0.0, false, 1.0 / 240.0);
        assert_eq!(sm.bars()[0], 0.0);
        assert_eq!(sm.beat_pulse(), 0.0);
    }
}
