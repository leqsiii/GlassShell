//! On-demand WASAPI loopback 4-band audio-reactive spectrum analyzer for the Glass Island
//! equalizer. Runs strictly while `audio_viz_set_active(true)` (music playing + Glass Island
//! visible + not fullscreen) and sleeps on a `Condvar` at 0% CPU the moment it becomes inactive.

use crate::com_guard::ComApartmentGuard;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::core::GUID;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    WAVEFORMATEX,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};

const SAMPLE_BUF_LEN: usize = 512;
const BAND_FREQS_HZ: [f32; 4] = [68.0, 175.0, 850.0, 3400.0];
const WAVE_FORMAT_PCM_TAG: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT_TAG: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE_TAG: u16 = 0xFFFE;
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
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

/// Returns latest smoothed 4-band energy `[sub_bass, bass, mid, treble]` in `0.0..=1.0`,
/// plus a flag indicating whether live WASAPI loopback capture is delivering real audio.
pub fn audio_viz_levels() -> ([f32; 4], bool) {
    (
        [
            load_f32(&LEVELS[0]),
            load_f32(&LEVELS[1]),
            load_f32(&LEVELS[2]),
            load_f32(&LEVELS[3]),
        ],
        RUNNING_REAL_CAPTURE.load(Ordering::Relaxed),
    )
}

/// Returns instantaneous low-frequency kick/beat energy (`0.0..=1.0`).
pub fn audio_viz_beat_pulse() -> f32 {
    load_f32(&BEAT_PULSE)
}

/// Turns on-demand WASAPI loopback capture on or off. Lazily spawns the background thread
/// only the first time it is actually requested.
pub fn audio_viz_set_active(active: bool) {
    let prev = ACTIVE_SIGNAL.swap(active, Ordering::Relaxed);
    if prev == active {
        return;
    }
    if active {
        if let Ok(mut slot) = worker_slot().lock() {
            if slot.is_none() {
                let spawned = std::thread::Builder::new()
                    .name("glass-audio-viz".into())
                    .spawn(viz_worker_main)
                    .ok();
                *slot = spawned;
            }
        }
    } else {
        RUNNING_REAL_CAPTURE.store(false, Ordering::Relaxed);
        for s in &LEVELS {
            store_f32(s, 0.0);
        }
        store_f32(&BEAT_PULSE, 0.0);
    }
    let (lock, cv) = ctrl();
    if let Ok(mut st) = lock.lock() {
        st.active = active;
        cv.notify_all();
    }
}

/// Cleanly stops and joins the loopback worker before COM teardown.
pub fn audio_viz_shutdown() {
    ACTIVE_SIGNAL.store(false, Ordering::Relaxed);
    RUNNING_REAL_CAPTURE.store(false, Ordering::Relaxed);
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
            // SAFETY: pointer was returned by WASAPI `GetMixFormat` and owned exclusively by us.
            unsafe {
                CoTaskMemFree(Some(self.0));
            }
        }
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
        if sr < 8_000 || sr > 384_000 || ch == 0 || ch > 32 || align == 0 {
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
            SampleKind::F32 => f32::from_le_bytes([
                frame[off],
                frame[off + 1],
                frame[off + 2],
                frame[off + 3],
            ]),
            SampleKind::I16 => {
                i16::from_le_bytes([frame[off], frame[off + 1]]) as f32 / 32768.0
            }
            SampleKind::I24 => {
                let v = (frame[off] as i32)
                    | ((frame[off + 1] as i32) << 8)
                    | (((frame[off + 2] as i8) as i32) << 16);
                v as f32 / 8388608.0
            }
            SampleKind::I32 => {
                i32::from_le_bytes([
                    frame[off],
                    frame[off + 1],
                    frame[off + 2],
                    frame[off + 3],
                ]) as f32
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

/// Computes normalized 4-band Hann-windowed Goertzel magnitudes for `[68, 175, 850, 3400]` Hz.
pub(crate) fn compute_4band_energy(samples: &[f32; SAMPLE_BUF_LEN], sample_rate: f32) -> [f32; 4] {
    let n = SAMPLE_BUF_LEN as f32;
    let sr = sample_rate.max(8_000.0);
    let mut out = [0.0_f32; 4];
    for (bi, &freq) in BAND_FREQS_HZ.iter().enumerate() {
        // Clamp target frequency safely below Nyquist.
        let f = freq.min(sr * 0.45);
        let omega = std::f32::consts::TAU * f / sr;
        let coeff = 2.0 * omega.cos();
        let mut s1 = 0.0_f32;
        let mut s2 = 0.0_f32;
        for (i, &x) in samples.iter().enumerate() {
            let win = 0.5 * (1.0 - (std::f32::consts::TAU * i as f32 / (n - 1.0)).cos());
            let s0 = x * win + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let power = (s1 * s1 + s2 * s2 - coeff * s1 * s2).max(0.0);
        // Scale to a perceptual dB-like curve weighted gently across bands (treble carries less raw power).
        let weight = match bi {
            0 => 1.0,
            1 => 1.25,
            2 => 2.1,
            _ => 3.2,
        };
        out[bi] = (power.sqrt() / (n * 0.25)) * weight;
    }
    out
}

fn viz_worker_main() {
    let _com = ComApartmentGuard::init_mta();
    let (lock, cv) = ctrl();
    loop {
        let should_run = match lock.lock() {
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
                true
            }
            Err(_) => return,
        };
        if !should_run {
            break;
        }
        // Run capture until deactivated or stopped; on transient audio-device change retry politely.
        if run_capture_session().is_err() {
            RUNNING_REAL_CAPTURE.store(false, Ordering::Relaxed);
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

fn run_capture_session() -> windows::core::Result<()> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let audio_client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let pwfx = audio_client.GetMixFormat()?;
        let _fmt_guard = CoTaskMemGuard(pwfx as *mut _);
        let Some((sample_rate, channels, block_align, kind)) = parse_mix_format(pwfx) else {
            return Err(windows::core::Error::from(windows::Win32::Foundation::E_FAIL));
        };

        // 40ms shared loopback buffer — tiny footprint, crisp <15ms beat response.
        let buffer_dur_100ns: i64 = 400_000;
        audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            buffer_dur_100ns,
            0,
            pwfx,
            None,
        )?;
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

        let mut ring = [0.0_f32; SAMPLE_BUF_LEN];
        let mut ring_pos = 0usize;
        let mut smoothed = [0.0_f32; 4];
        let mut agc_peak = 0.35_f32;
        let mut prev_bass = 0.0_f32;
        let mut pulse = 0.0_f32;
        let mut got_audio_once = false;

        RUNNING_REAL_CAPTURE.store(true, Ordering::Relaxed);
        while ACTIVE_SIGNAL.load(Ordering::Relaxed) {
            if let Some((lock, _)) = CTRL.get() {
                if let Ok(st) = lock.try_lock() {
                    if st.stop || !st.active {
                        break;
                    }
                }
            }
            let mut packet_len = capture.GetNextPacketSize()?;
            let mut any_packet = false;
            while packet_len > 0 {
                let mut data_ptr: *mut u8 = std::ptr::null_mut();
                let mut frames_read = 0u32;
                let mut flags = 0u32;
                capture.GetBuffer(&mut data_ptr, &mut frames_read, &mut flags, None, None)?;
                let byte_len = (frames_read as usize).saturating_mul(block_align);
                let silent = (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || data_ptr.is_null();
                if silent {
                    for _ in 0..frames_read.min(SAMPLE_BUF_LEN as u32) {
                        ring[ring_pos] = 0.0;
                        ring_pos = (ring_pos + 1) % SAMPLE_BUF_LEN;
                    }
                } else {
                    // SAFETY: `GetBuffer` guarantees `data_ptr` is valid for `frames_read * block_align`
                    // bytes until `ReleaseBuffer(frames_read)` below.
                    let slice = std::slice::from_raw_parts(data_ptr, byte_len);
                    for fi in 0..(frames_read as usize) {
                        let start = fi * block_align;
                        let end = start + block_align;
                        if end > slice.len() {
                            break;
                        }
                        ring[ring_pos] = read_mono_sample(&slice[start..end], channels, kind);
                        ring_pos = (ring_pos + 1) % SAMPLE_BUF_LEN;
                    }
                    got_audio_once = true;
                }
                let _ = capture.ReleaseBuffer(frames_read);
                any_packet = true;
                packet_len = capture.GetNextPacketSize()?;
            }

            if any_packet && got_audio_once {
                let mut ordered = [0.0_f32; SAMPLE_BUF_LEN];
                let first = SAMPLE_BUF_LEN - ring_pos;
                ordered[..first].copy_from_slice(&ring[ring_pos..]);
                ordered[first..].copy_from_slice(&ring[..ring_pos]);

                let raw = compute_4band_energy(&ordered, sample_rate as f32);
                let max_raw = raw.iter().copied().fold(0.0_f32, f32::max);
                // Adaptive peak follower: fast rise on loud hits, gentle decay so quiet tracks still dance.
                if max_raw > agc_peak {
                    agc_peak = max_raw;
                } else {
                    agc_peak = (agc_peak * 0.992).max(0.14);
                }
                for i in 0..4 {
                    let norm = (raw[i] / agc_peak).clamp(0.0, 1.0).powf(0.82);
                    // Snappy attack, silky exponential release matching music dynamics.
                    let next = if norm > smoothed[i] {
                        smoothed[i] + (norm - smoothed[i]) * 0.72
                    } else {
                        smoothed[i] * 0.76 + norm * 0.24
                    };
                    smoothed[i] = if next < 0.015 { 0.0 } else { next };
                    store_f32(&LEVELS[i], smoothed[i]);
                }
                // Beat pulse highlights sudden low-end kick transients.
                let bass = smoothed[0] * 0.65 + smoothed[1] * 0.35;
                let transient = (bass - prev_bass).max(0.0);
                prev_bass = bass;
                pulse = if transient > 0.08 {
                    (pulse.max(transient * 2.4)).clamp(0.0, 1.0)
                } else {
                    (pulse * 0.80).clamp(0.0, 1.0)
                };
                store_f32(&BEAT_PULSE, pulse);
            } else {
                for i in 0..4 {
                    smoothed[i] *= 0.80;
                    if smoothed[i] < 0.01 {
                        smoothed[i] = 0.0;
                    }
                    store_f32(&LEVELS[i], smoothed[i]);
                }
                pulse *= 0.82;
                store_f32(&BEAT_PULSE, pulse);
            }

            std::thread::sleep(Duration::from_millis(12));
        }
        RUNNING_REAL_CAPTURE.store(false, Ordering::Relaxed);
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
        let e_sil = compute_4band_energy(&silence, 48_000.0);
        assert!(e_sil.iter().all(|&v| v == 0.0));

        let kick = compute_4band_energy(&make_sine(70.0, 48_000.0), 48_000.0);
        let mid = compute_4band_energy(&make_sine(850.0, 48_000.0), 48_000.0);
        let high = compute_4band_energy(&make_sine(3_400.0, 48_000.0), 48_000.0);

        assert!(kick[0] > kick[2] && kick[0] > kick[3]);
        assert!(mid[2] > mid[0] && mid[2] > mid[3]);
        assert!(high[3] > high[0] && high[3] > high[2]);
    }
}
