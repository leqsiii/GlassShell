//! On-demand WASAPI loopback 4-band audio-reactive spectrum analyzer for the Glass Island
//! equalizer. Runs strictly while `audio_viz_set_active(true)` (music playing + Glass Island
//! visible + not fullscreen) and sleeps on a `Condvar` at 0% CPU the moment it becomes inactive.

use crate::com_guard::ComApartmentGuard;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{GUID, PWSTR};
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    WAVEFORMATEX,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};

const SAMPLE_BUF_LEN: usize = 256;
const BAND_FREQS_HZ: [f32; 4] = [65.0, 185.0, 880.0, 3200.0];
const NOISE_GATE_RAW: f32 = 0.0015;
const AGC_FLOOR: f32 = 0.012;
const WAVE_FORMAT_PCM_TAG: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE_TAG: u16 = 0xFFFE;
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID =
    GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
const KSDATAFORMAT_SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);

static LEVELS: [AtomicU32; 4] = [
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
];
static BEAT_PULSE: AtomicU32 = AtomicU32::new(0);
static ACTIVE_SIGNAL: AtomicBool = AtomicBool::new(false);
static RUNNING_REAL_CAPTURE: AtomicBool = AtomicBool::new(false);

struct VizControl {
    active: bool,
    stop: bool,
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
    RUNNING_REAL_CAPTURE.store(false, Ordering::Release);
    for s in &LEVELS {
        store_f32(s, 0.0);
    }
    store_f32(&BEAT_PULSE, 0.0);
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
        RUNNING_REAL_CAPTURE.load(Ordering::Acquire),
    )
}

/// Returns instantaneous low-frequency kick/beat energy (`0.0..=1.0`).
pub fn audio_viz_beat_pulse() -> f32 {
    if !ACTIVE_SIGNAL.load(Ordering::Acquire) {
        return 0.0;
    }
    load_f32(&BEAT_PULSE)
}

/// Turns on-demand WASAPI loopback capture on or off. Lazily spawns (or respawns if exited)
/// the background thread only when actually requested.
pub fn audio_viz_set_active(active: bool) {
    let prev = ACTIVE_SIGNAL.swap(active, Ordering::AcqRel);
    if prev == active && !active {
        return;
    }
    if active {
        let (lock, cv) = ctrl();
        if let Ok(mut st) = lock.lock() {
            st.stop = false;
            st.active = true;
            cv.notify_all();
        }
        if let Ok(mut slot) = worker_slot().lock() {
            let need_spawn = match slot.as_ref() {
                None => true,
                Some(jh) => jh.is_finished(),
            };
            if need_spawn {
                if let Some(old) = slot.take() {
                    let _ = old.join();
                }
                *slot = std::thread::Builder::new()
                    .name("glass-audio-viz".into())
                    .spawn(viz_worker_main)
                    .ok();
            }
        }
    } else {
        reset_levels_zero();
        let (lock, cv) = ctrl();
        if let Ok(mut st) = lock.lock() {
            st.active = false;
            cv.notify_all();
        }
    }
}

/// Cleanly stops and joins the loopback worker before COM teardown.
pub fn audio_viz_shutdown() {
    ACTIVE_SIGNAL.store(false, Ordering::Release);
    reset_levels_zero();
    if let Some((lock, cv)) = CTRL.get() {
        if let Ok(mut st) = lock.lock() {
            st.active = false;
            st.stop = true;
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

/// Computes normalized 4-band Hann-windowed Goertzel magnitudes directly over the circular
/// `ring` buffer (zero heap/stack copy, bitmask wrap, precomputed 1 KB Hann table).
pub(crate) fn compute_4band_energy(
    ring: &[f32; SAMPLE_BUF_LEN],
    ring_pos: usize,
    sample_rate: f32,
) -> [f32; 4] {
    let n = SAMPLE_BUF_LEN as f32;
    let mask = SAMPLE_BUF_LEN - 1;
    let sr = sample_rate.max(8_000.0);
    let win = hann_window();
    let mut out = [0.0_f32; 4];
    for (bi, &freq) in BAND_FREQS_HZ.iter().enumerate() {
        let f = freq.min(sr * 0.45);
        let omega = std::f32::consts::TAU * f / sr;
        let coeff = 2.0 * omega.cos();
        let mut s1 = 0.0_f32;
        let mut s2 = 0.0_f32;
        for (i, &w) in win.iter().enumerate() {
            let s0 = ring[(ring_pos + i) & mask] * w + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
        let weight = match bi {
            0 => 1.0,
            1 => 1.35,
            2 => 2.25,
            _ => 3.4,
        };
        out[bi] = (power.sqrt() / (n * 0.25)) * weight;
    }
    out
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
        return;
    };
    let (lock, cv) = ctrl();
    let mut backoff_ms = 250u64;
    loop {
        match lock.lock() {
            Ok(mut st) => {
                while !st.active && !st.stop {
                    st = match cv.wait(st) {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                }
                if st.stop {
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

        struct StopClient<'a>(&'a IAudioClient);
        impl Drop for StopClient<'_> {
            fn drop(&mut self) {
                unsafe {
                    let _ = self.0.Stop();
                }
            }
        }
        let _stop_guard = StopClient(&audio_client);

        // Decimate down to ~12 kHz so a tiny 256-sample Goertzel window keeps ~47 Hz bin width
        // (matching 1024 @ 48 kHz) at ~12x lower CPU and 4x smaller memory footprint.
        let stride_frames = (sample_rate / 12_000).max(1) as usize;
        let effective_sr = sample_rate as f32 / stride_frames as f32;

        let mut ring = [0.0_f32; SAMPLE_BUF_LEN];
        let mut ring_pos = 0usize;
        let mut smoothed = [0.0_f32; 4];
        let mut agc_peak = 0.35_f32;
        let mut prev_bass = 0.0_f32;
        let mut pulse = 0.0_f32;
        let mut got_audio_once = false;
        let mut last_packet_at = Instant::now();
        let mut last_endpoint_check = Instant::now();

        while ACTIVE_SIGNAL.load(Ordering::Acquire) {
            let mut packet_len = capture.GetNextPacketSize()?;
            let mut any_packet = false;
            let mut any_non_silent = false;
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
                        if !got_audio_once {
                            got_audio_once = true;
                            RUNNING_REAL_CAPTURE.store(true, Ordering::Release);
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
                        RUNNING_REAL_CAPTURE.store(false, Ordering::Release);
                        return Ok(());
                    }
                }
            }

            if any_packet
                && any_non_silent
                && got_audio_once
                && ACTIVE_SIGNAL.load(Ordering::Acquire)
            {
                let raw = compute_4band_energy(&ring, ring_pos, effective_sr);
                let max_raw = raw.iter().copied().fold(0.0_f32, f32::max);
                if max_raw < NOISE_GATE_RAW {
                    agc_peak = (agc_peak * 0.90).max(AGC_FLOOR);
                    for i in 0..4 {
                        smoothed[i] *= 0.62;
                        if smoothed[i] < 0.012 {
                            smoothed[i] = 0.0;
                        }
                        store_f32(&LEVELS[i], smoothed[i]);
                    }
                    prev_bass = smoothed[0] * 0.65 + smoothed[1] * 0.35;
                    pulse = (pulse * 0.72).clamp(0.0, 1.0);
                    store_f32(&BEAT_PULSE, pulse);
                } else {
                    if max_raw > agc_peak {
                        agc_peak = max_raw;
                    } else {
                        agc_peak = (agc_peak * 0.90).max(AGC_FLOOR);
                    }
                    for i in 0..4 {
                        let norm = (raw[i] / agc_peak).clamp(0.0, 1.0).powf(0.62);
                        let next = if norm > smoothed[i] {
                            smoothed[i] + (norm - smoothed[i]) * 0.86
                        } else {
                            smoothed[i] * 0.62 + norm * 0.38
                        };
                        smoothed[i] = if next < 0.012 { 0.0 } else { next };
                        store_f32(&LEVELS[i], smoothed[i]);
                    }
                    let bass = smoothed[0] * 0.65 + smoothed[1] * 0.35;
                    let transient = (bass - prev_bass).max(0.0);
                    prev_bass = bass;
                    pulse = if transient > 0.055 {
                        (pulse.max(transient * 2.8)).clamp(0.0, 1.0)
                    } else {
                        (pulse * 0.72).clamp(0.0, 1.0)
                    };
                    store_f32(&BEAT_PULSE, pulse);
                }
            } else if ACTIVE_SIGNAL.load(Ordering::Acquire) {
                for i in 0..4 {
                    smoothed[i] *= 0.62;
                    if smoothed[i] < 0.012 {
                        smoothed[i] = 0.0;
                    }
                    store_f32(&LEVELS[i], smoothed[i]);
                }
                pulse *= 0.72;
                store_f32(&BEAT_PULSE, pulse);
            }

            if !wait_interruptible(Duration::from_millis(48)) {
                break;
            }
        }
        reset_levels_zero();
        Ok(())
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
        let e_sil = compute_4band_energy(&silence, 0, 12_000.0);
        assert!(e_sil.iter().all(|&v| v == 0.0));

        let kick = compute_4band_energy(&make_sine(65.0, 12_000.0), 0, 12_000.0);
        let bass = compute_4band_energy(&make_sine(185.0, 12_000.0), 0, 12_000.0);
        let mid = compute_4band_energy(&make_sine(880.0, 12_000.0), 0, 12_000.0);
        let high = compute_4band_energy(&make_sine(3_200.0, 12_000.0), 0, 12_000.0);

        assert!(kick[0] > kick[1] && kick[0] > kick[2] && kick[0] > kick[3]);
        assert!(bass[1] > bass[0] && bass[1] > bass[2] && bass[1] > bass[3]);
        assert!(mid[2] > mid[0] && mid[2] > mid[3]);
        assert!(high[3] > high[0] && high[3] > high[2]);
    }

    #[test]
    fn goertzel_responds_to_quiet_signal_and_rejects_silence() {
        let silence = [0.0_f32; SAMPLE_BUF_LEN];
        let e_sil = compute_4band_energy(&silence, 0, 12_000.0);
        let max_sil = e_sil.iter().copied().fold(0.0_f32, f32::max);
        assert!(max_sil < NOISE_GATE_RAW);

        let mut quiet = make_sine(185.0, 12_000.0);
        for s in &mut quiet {
            *s *= 0.03;
        }
        let e_quiet = compute_4band_energy(&quiet, 64, 12_000.0);
        assert!(
            e_quiet[1] > NOISE_GATE_RAW * 5.0,
            "expected quiet 185 Hz sine well above noise gate, got {:?}",
            e_quiet
        );
    }
}
