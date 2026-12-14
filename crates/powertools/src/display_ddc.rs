use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicI32, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::Instant;
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, SetMonitorBrightness, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BrightnessState {
    Probing,
    Supported(f32),
    Unsupported,
}

/// Cached brightness in permille (`0..=1000`), `-1` = unqueried, `-2` = unsupported.
static CACHED_BRIGHTNESS_PERMILLE: AtomicI32 = AtomicI32::new(-1);
/// Backend mode: 0 = unknown, 1 = DDC/CI (desktop monitor), 2 = WMI ACPI (laptop built-in panel).
static BRIGHTNESS_BACKEND: AtomicU8 = AtomicU8::new(0);
/// Monotonic timestamp (ms since first check, 1-based; 0 = never refreshed / invalidated).
static LAST_REFRESH_MS: AtomicU64 = AtomicU64::new(0);
static START_INSTANT: OnceLock<Instant> = OnceLock::new();
static DDC_TX: OnceLock<Mutex<Sender<DdcCmd>>> = OnceLock::new();

const REFRESH_INTERVAL_MS: u64 = 5000;

fn now_millis() -> u64 {
    START_INSTANT
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as u64
        + 1
}

enum DdcCmd {
    Refresh,
    SetLevel(f32),
}

fn with_primary_physical_monitor<T>(
    f: impl FnOnce(windows::Win32::Foundation::HANDLE) -> Option<T>,
) -> Option<T> {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        if hmon.is_invalid() {
            return None;
        }
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return None;
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors).is_err() {
            return None;
        }
        let res = f(monitors[0].hPhysicalMonitor);
        let _ = DestroyPhysicalMonitors(&monitors);
        res
    }
}

fn read_ddc_brightness() -> Option<f32> {
    with_primary_physical_monitor(|h| unsafe {
        let (mut min_v, mut cur_v, mut max_v) = (0u32, 0u32, 0u32);
        if GetMonitorBrightness(h, &mut min_v, &mut cur_v, &mut max_v) != 0 && max_v > min_v {
            let frac = (cur_v.saturating_sub(min_v)) as f32 / (max_v - min_v) as f32;
            Some(frac.clamp(0.0, 1.0))
        } else {
            None
        }
    })
}

fn write_ddc_brightness(level: f32) -> bool {
    let clamped = level.clamp(0.0, 1.0);
    with_primary_physical_monitor(|h| unsafe {
        let (mut min_v, mut cur_v, mut max_v) = (0u32, 0u32, 0u32);
        if GetMonitorBrightness(h, &mut min_v, &mut cur_v, &mut max_v) != 0 && max_v > min_v {
            let target = min_v + ((max_v - min_v) as f32 * clamped).round() as u32;
            Some(SetMonitorBrightness(h, target.clamp(min_v, max_v)) != 0)
        } else {
            None
        }
    })
    .unwrap_or(false)
}

fn powershell_exe() -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_string());
    format!(r"{root}\System32\WindowsPowerShell\v1.0\powershell.exe")
}

/// Laptop built-in panel fallback via Windows WMI (`WmiMonitorBrightness`).
fn read_wmi_brightness() -> Option<f32> {
    let out = Command::new(powershell_exe())
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "(Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness -ErrorAction SilentlyContinue | Select-Object -First 1).CurrentBrightness",
        ])
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .ok()?;
    let txt = String::from_utf8_lossy(&out.stdout);
    let pct: u32 = txt.trim().parse().ok()?;
    Some((pct.min(100) as f32) / 100.0)
}

fn write_wmi_brightness(level: f32) -> bool {
    let pct = (level.clamp(0.0, 1.0) * 100.0).round() as u32;
    let script = format!(
        "$m = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction SilentlyContinue | Select-Object -First 1; if ($m) {{ Invoke-CimMethod -InputObject $m -MethodName WmiSetBrightness -Arguments @{{ Timeout = [uint32]0; Brightness = [byte]{pct} }} | Out-Null }}"
    );
    Command::new(powershell_exe())
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn read_hw_brightness() -> Option<f32> {
    let backend = BRIGHTNESS_BACKEND.load(Ordering::Relaxed);
    if backend == 1 {
        return read_ddc_brightness();
    }
    if backend == 2 {
        return read_wmi_brightness();
    }
    if let Some(v) = read_ddc_brightness() {
        BRIGHTNESS_BACKEND.store(1, Ordering::Relaxed);
        return Some(v);
    }
    if let Some(v) = read_wmi_brightness() {
        BRIGHTNESS_BACKEND.store(2, Ordering::Relaxed);
        return Some(v);
    }
    None
}

fn write_hw_brightness(level: f32) -> bool {
    let backend = BRIGHTNESS_BACKEND.load(Ordering::Relaxed);
    match backend {
        1 => write_ddc_brightness(level),
        2 => write_wmi_brightness(level),
        _ => {
            if write_ddc_brightness(level) {
                BRIGHTNESS_BACKEND.store(1, Ordering::Relaxed);
                true
            } else if write_wmi_brightness(level) {
                BRIGHTNESS_BACKEND.store(2, Ordering::Relaxed);
                true
            } else {
                false
            }
        }
    }
}

fn ensure_ddc_worker() -> &'static Mutex<Sender<DdcCmd>> {
    DDC_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<DdcCmd>();
        let _ = thread::Builder::new()
            .name("glass-brightness-worker".into())
            .spawn(move || {
                while let Ok(mut cmd) = rx.recv() {
                    // Coalesce burst slider drags so only the latest brightness hits DDC/WMI!
                    while let Ok(newer) = rx.try_recv() {
                        cmd = newer;
                    }
                    match cmd {
                        DdcCmd::Refresh => {
                            let res = read_hw_brightness();
                            LAST_REFRESH_MS.store(now_millis(), Ordering::Relaxed);
                            match res {
                                Some(v) => CACHED_BRIGHTNESS_PERMILLE
                                    .store((v * 1000.0).round() as i32, Ordering::Relaxed),
                                None => CACHED_BRIGHTNESS_PERMILLE.store(-2, Ordering::Relaxed),
                            }
                        }
                        DdcCmd::SetLevel(v) => {
                            let _ = write_hw_brightness(v);
                        }
                    }
                }
            });
        Mutex::new(tx)
    })
}

fn maybe_enqueue_refresh() {
    let now = now_millis();
    let last = LAST_REFRESH_MS.load(Ordering::Relaxed);
    if (last == 0 || now.saturating_sub(last) >= REFRESH_INTERVAL_MS)
        && LAST_REFRESH_MS
            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    {
        if let Ok(tx) = ensure_ddc_worker().lock() {
            let _ = tx.send(DdcCmd::Refresh);
        }
    }
}

/// Clears the cached brightness probe state so the next read re-probes display hardware.
pub fn invalidate_brightness_cache() {
    CACHED_BRIGHTNESS_PERMILLE.store(-1, Ordering::Relaxed);
    BRIGHTNESS_BACKEND.store(0, Ordering::Relaxed);
    LAST_REFRESH_MS.store(0, Ordering::Relaxed);
}

/// Returns the current hardware brightness probe state without blocking the UI thread,
/// throttling background WMI/DDC refreshes to at most once every 5 seconds.
pub fn get_ddc_brightness_state() -> BrightnessState {
    let cached = CACHED_BRIGHTNESS_PERMILLE.load(Ordering::Relaxed);
    if cached >= 0 {
        maybe_enqueue_refresh();
        return BrightnessState::Supported((cached as f32 / 1000.0).clamp(0.0, 1.0));
    }
    if cached == -2 {
        return BrightnessState::Unsupported;
    }
    maybe_enqueue_refresh();
    BrightnessState::Probing
}

/// Returns cached hardware brightness (`0.0..=1.0`, DDC/CI or laptop WMI) **without blocking**
/// the UI thread, triggering an async background probe on first call.
pub fn get_ddc_brightness() -> Option<f32> {
    match get_ddc_brightness_state() {
        BrightnessState::Supported(v) => Some(v),
        BrightnessState::Probing | BrightnessState::Unsupported => None,
    }
}

/// Non-blocking brightness setter (DDC/CI for desktop monitors, WMI ACPI for laptops):
/// updates cache immediately for 144Hz/240Hz slider UI and coalesces hardware writes asynchronously.
pub fn set_ddc_brightness(level: f32) -> bool {
    let clamped = level.clamp(0.0, 1.0);
    CACHED_BRIGHTNESS_PERMILLE.store((clamped * 1000.0).round() as i32, Ordering::Relaxed);
    LAST_REFRESH_MS.store(now_millis(), Ordering::Relaxed);
    if let Ok(tx) = ensure_ddc_worker().lock() {
        tx.send(DdcCmd::SetLevel(clamped)).is_ok()
    } else {
        false
    }
}
