//! Opt-in, zero-overhead-when-unset frame timing and percentile tracer (`GLASSSHELL_PERF_TRACE=1`).
//! Writes compact summary JSON to `GLASSSHELL_PERF_TRACE_OUT` (default: `_qa_artifacts/perf_trace.json`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const MAX_SAMPLES_PER_SURFACE: usize = 512;
const FLUSH_INTERVAL: Duration = Duration::from_millis(400);

static PERF_ENABLED: OnceLock<bool> = OnceLock::new();
static PERF_STATE: OnceLock<Mutex<PerfTraceState>> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameTraceStats {
    pub samples: usize,
    pub p50_ms: f32,
    pub p95_ms: f32,
    pub p99_ms: f32,
    pub work_p95_ms: f32,
    pub effective_fps: f32,
    pub hitch_count: usize,
}

#[derive(Default)]
struct SurfaceSamples {
    work_us: Vec<u64>,
    interval_us: Vec<u64>,
}

struct PerfTraceState {
    surfaces: HashMap<&'static str, SurfaceSamples>,
    last_flush: Instant,
    display_hz: f32,
    out_path: PathBuf,
}

/// Returns `true` strictly when `GLASSSHELL_PERF_TRACE=1` (or `true`) was set at process start.
#[inline]
pub fn perf_trace_enabled() -> bool {
    *PERF_ENABLED.get_or_init(|| {
        std::env::var("GLASSSHELL_PERF_TRACE")
            .map(|v| matches!(v.trim(), "1" | "true" | "TRUE" | "yes"))
            .unwrap_or(false)
    })
}

fn state() -> &'static Mutex<PerfTraceState> {
    PERF_STATE.get_or_init(|| {
        let out_path = std::env::var_os("GLASSSHELL_PERF_TRACE_OUT")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("_qa_artifacts/perf_trace.json"));
        let display_hz = query_display_hz();
        Mutex::new(PerfTraceState {
            surfaces: HashMap::new(),
            last_flush: Instant::now(),
            display_hz,
            out_path,
        })
    })
}

fn query_display_hz() -> f32 {
    let mut timing = windows::Win32::Graphics::Dwm::DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<windows::Win32::Graphics::Dwm::DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `HWND::default()` is required on Win8+ and `cbSize` matches the struct size.
    let ok = unsafe {
        windows::Win32::Graphics::Dwm::DwmGetCompositionTimingInfo(
            windows::Win32::Foundation::HWND::default(),
            &mut timing,
        )
        .is_ok()
    };
    if ok && timing.rateRefresh.uiNumerator > 0 && timing.rateRefresh.uiDenominator > 0 {
        let hz = timing.rateRefresh.uiNumerator as f32 / timing.rateRefresh.uiDenominator as f32;
        if hz.is_finite() && (24.0..=1000.0).contains(&hz) {
            return hz;
        }
    }
    60.0
}

/// Computes `p50 / p95 / p99`, `work_p95`, effective FPS, and hitch count (`interval > budget * 1.5`).
pub fn compute_frame_stats(
    work_us: &[u64],
    interval_us: &[u64],
    frame_budget_ms: f32,
) -> Option<FrameTraceStats> {
    if interval_us.is_empty() && work_us.is_empty() {
        return None;
    }
    let mut iv_sorted: Vec<u64> = interval_us.iter().copied().filter(|&v| v > 0).collect();
    if iv_sorted.is_empty() {
        iv_sorted = work_us.iter().copied().filter(|&v| v > 0).collect();
    }
    if iv_sorted.is_empty() {
        return None;
    }
    iv_sorted.sort_unstable();
    let mut wk_sorted: Vec<u64> = work_us.to_vec();
    wk_sorted.sort_unstable();

    let pct = |sorted: &[u64], p: f64| -> f32 {
        if sorted.is_empty() {
            return 0.0;
        }
        let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
        sorted[idx.min(sorted.len() - 1)] as f32 / 1_000.0
    };
    let p50_ms = pct(&iv_sorted, 0.50);
    let p95_ms = pct(&iv_sorted, 0.95);
    let p99_ms = pct(&iv_sorted, 0.99);
    let work_p95_ms = pct(&wk_sorted, 0.95);
    let avg_ms = (iv_sorted.iter().copied().sum::<u64>() as f64 / iv_sorted.len() as f64) / 1_000.0;
    let effective_fps = if avg_ms > 0.05 {
        (1_000.0 / avg_ms) as f32
    } else {
        0.0
    };
    let hitch_thresh_us = (frame_budget_ms.max(1.0) * 1.5 * 1_000.0) as u64;
    let hitch_count = iv_sorted.iter().filter(|&&v| v > hitch_thresh_us).count();

    Some(FrameTraceStats {
        samples: iv_sorted.len(),
        p50_ms,
        p95_ms,
        p99_ms,
        work_p95_ms,
        effective_fps,
        hitch_count,
    })
}

/// Records one active frame sample for `surface`. Strictly a no-op when tracing is disabled.
#[inline]
pub fn perf_trace_record_frame(surface: &'static str, work_us: u64, interval_us: u64) {
    if !perf_trace_enabled() {
        return;
    }
    let should_flush = {
        let Ok(mut st) = state().lock() else {
            return;
        };
        let entry = st.surfaces.entry(surface).or_default();
        if entry.work_us.len() >= MAX_SAMPLES_PER_SURFACE {
            entry.work_us.remove(0);
        }
        entry.work_us.push(work_us);
        if interval_us > 0 && interval_us <= 250_000 {
            if entry.interval_us.len() >= MAX_SAMPLES_PER_SURFACE {
                entry.interval_us.remove(0);
            }
            entry.interval_us.push(interval_us);
        }
        if st.last_flush.elapsed() >= FLUSH_INTERVAL {
            st.last_flush = Instant::now();
            true
        } else {
            false
        }
    };
    if should_flush {
        perf_trace_flush_now();
    }
}

/// Immediately flushes all collected frame metrics as compact JSON. No-op when tracing is disabled.
pub fn perf_trace_flush_now() {
    if !perf_trace_enabled() {
        return;
    }
    let (out_path, display_hz, json) = {
        let Ok(mut st) = state().lock() else {
            return;
        };
        st.last_flush = Instant::now();
        let hz = st.display_hz.max(24.0);
        let budget_ms = 1_000.0 / hz;
        let mut names: Vec<&'static str> = st.surfaces.keys().copied().collect();
        names.sort_unstable();
        let mut out = String::with_capacity(512);
        out.push_str(&format!(
            "{{\"display_hz\":{hz:.2},\"frame_budget_ms\":{budget_ms:.3},\"surfaces\":{{"
        ));
        let mut first = true;
        for name in names {
            let Some(s) = st.surfaces.get(name) else {
                continue;
            };
            let Some(stats) = compute_frame_stats(&s.work_us, &s.interval_us, budget_ms) else {
                continue;
            };
            if !first {
                out.push(',');
            }
            first = false;
            out.push_str(&format!(
                "\"{name}\":{{\"samples\":{},\"p50_ms\":{:.3},\"p95_ms\":{:.3},\"p99_ms\":{:.3},\"work_p95_ms\":{:.3},\"effective_fps\":{:.2},\"hitch_count\":{}}}",
                stats.samples,
                stats.p50_ms,
                stats.p95_ms,
                stats.p99_ms,
                stats.work_p95_ms,
                stats.effective_fps,
                stats.hitch_count,
            ));
        }
        out.push_str("}}\n");
        (st.out_path.clone(), hz, out)
    };
    let _ = display_hz;
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
        }
    }
    let tmp = out_path.with_extension("json.tmp");
    if std::fs::write(&tmp, json.as_bytes()).is_ok() {
        let _ = std::fs::rename(&tmp, &out_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_frame_stats_reports_percentiles_fps_and_hitches() {
        let intervals = vec![
            6_900u64, 7_000, 6_950, 7_010, 7_020, 6_980, 7_100, 6_990, 7_050, 14_500,
        ];
        let work = vec![
            900u64, 950, 1_000, 1_100, 1_050, 980, 1_200, 990, 1_010, 2_100,
        ];
        let stats = compute_frame_stats(&work, &intervals, 1_000.0 / 144.0).unwrap();
        assert_eq!(stats.samples, 10);
        assert!(stats.p50_ms >= 6.9 && stats.p50_ms <= 7.1);
        assert!(stats.p95_ms >= 14.0);
        assert!(stats.p99_ms >= stats.p95_ms);
        assert!(stats.work_p95_ms >= 2.0);
        assert!(stats.effective_fps > 100.0 && stats.effective_fps < 150.0);
        assert_eq!(stats.hitch_count, 1);
        assert!(compute_frame_stats(&[], &[], 6.94).is_none());
    }
}
