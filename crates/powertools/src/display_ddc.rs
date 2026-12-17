use glass_win_shell::pwsh_51_exe;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::Instant;
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR,
    GetPhysicalMonitorsFromHMONITOR, SetMonitorBrightness, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{BOOL, HANDLE, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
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
static DDC_WORKER: OnceLock<Arc<(Mutex<BrightnessSlot>, Condvar)>> = OnceLock::new();
static POWER_DISPLAY_DDC_ENABLED: AtomicBool = AtomicBool::new(true);

const REFRESH_INTERVAL_MS: u64 = 5000;

#[derive(Debug, Default)]
struct BrightnessSlot {
    pending_level: Option<f32>,
    refresh_requested: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum DdcCmd {
    Refresh,
    SetLevel(f32),
}

impl BrightnessSlot {
    fn enqueue_level(&mut self, level: f32) {
        if !level.is_finite() {
            return;
        }
        self.pending_level = Some(level.clamp(0.0, 1.0));
    }

    fn enqueue_refresh(&mut self) {
        self.refresh_requested = true;
    }

    fn has_work(&self) -> bool {
        self.pending_level.is_some() || self.refresh_requested
    }

    /// Always prioritizes a pending `SetLevel` over `Refresh` so slider writes are never dropped.
    fn take_next(&mut self) -> Option<DdcCmd> {
        if let Some(level) = self.pending_level.take() {
            return Some(DdcCmd::SetLevel(level));
        }
        if self.refresh_requested {
            self.refresh_requested = false;
            return Some(DdcCmd::Refresh);
        }
        None
    }
}

fn now_millis() -> u64 {
    START_INSTANT
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as u64
        + 1
}

unsafe extern "system" fn enum_monitors_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rc: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if lparam.0 != 0 && !hmon.is_invalid() {
            // SAFETY: `lparam` points to the stack-owned `Vec<HMONITOR>` in `enumerate_hmonitors`.
            let list = &mut *(lparam.0 as *mut Vec<HMONITOR>);
            list.push(hmon);
        }
        BOOL(1)
    }))
    .unwrap_or(BOOL(0))
}

fn enumerate_hmonitors() -> Vec<HMONITOR> {
    let mut list = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_monitors_proc),
            LPARAM(&mut list as *mut Vec<HMONITOR> as isize),
        );
    }
    list
}

fn for_each_physical_monitor(mut f: impl FnMut(HANDLE) -> bool) {
    for hmon in enumerate_hmonitors() {
        unsafe {
            let mut count = 0u32;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
                continue;
            }
            let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
            if GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors).is_err() {
                continue;
            }
            let mut stop = false;
            for pm in &monitors {
                if !f(pm.hPhysicalMonitor) {
                    stop = true;
                    break;
                }
            }
            let _ = DestroyPhysicalMonitors(&monitors);
            if stop {
                break;
            }
        }
    }
}

fn read_ddc_brightness() -> Option<f32> {
    let mut found = None;
    for_each_physical_monitor(|h| unsafe {
        let (mut min_v, mut cur_v, mut max_v) = (0u32, 0u32, 0u32);
        if GetMonitorBrightness(h, &mut min_v, &mut cur_v, &mut max_v) != 0 && max_v > min_v {
            let frac = (cur_v.saturating_sub(min_v)) as f32 / (max_v - min_v) as f32;
            found = Some(frac.clamp(0.0, 1.0));
            return false; // stop after first supported DDC/CI display
        }
        true
    });
    found
}

fn write_ddc_brightness(level: f32) -> bool {
    if !level.is_finite() {
        return false;
    }
    let clamped = level.clamp(0.0, 1.0);
    let mut any_ok = false;
    for_each_physical_monitor(|h| unsafe {
        let (mut min_v, mut cur_v, mut max_v) = (0u32, 0u32, 0u32);
        if GetMonitorBrightness(h, &mut min_v, &mut cur_v, &mut max_v) != 0 && max_v > min_v {
            let target = min_v + ((max_v - min_v) as f32 * clamped).round() as u32;
            if SetMonitorBrightness(h, target.clamp(min_v, max_v)) != 0 {
                any_ok = true;
            }
        }
        true // apply across all connected DDC/CI external monitors
    });
    any_ok
}

/// Laptop built-in panel fallback via Windows WMI (`WmiMonitorBrightness`).
fn read_wmi_brightness() -> Option<f32> {
    let out = Command::new(pwsh_51_exe())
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
    if !level.is_finite() {
        return false;
    }
    let pct = (level.clamp(0.0, 1.0) * 100.0).round() as u32;
    let script = format!(
        "$m = Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods -ErrorAction SilentlyContinue | Select-Object -First 1; if ($m) {{ Invoke-CimMethod -InputObject $m -MethodName WmiSetBrightness -Arguments @{{ Timeout = [uint32]0; Brightness = [byte]{pct} }} | Out-Null }}"
    );
    Command::new(pwsh_51_exe())
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn read_hw_brightness() -> Option<f32> {
    let allow_ddc = POWER_DISPLAY_DDC_ENABLED.load(Ordering::Relaxed);
    let backend = BRIGHTNESS_BACKEND.load(Ordering::Relaxed);
    if backend == 1 && allow_ddc {
        return read_ddc_brightness();
    }
    if backend == 2 {
        return read_wmi_brightness();
    }
    if allow_ddc {
        if let Some(v) = read_ddc_brightness() {
            BRIGHTNESS_BACKEND.store(1, Ordering::Relaxed);
            return Some(v);
        }
    }
    if let Some(v) = read_wmi_brightness() {
        BRIGHTNESS_BACKEND.store(2, Ordering::Relaxed);
        return Some(v);
    }
    None
}

fn write_hw_brightness(level: f32) -> bool {
    let allow_ddc = POWER_DISPLAY_DDC_ENABLED.load(Ordering::Relaxed);
    let backend = BRIGHTNESS_BACKEND.load(Ordering::Relaxed);
    match backend {
        1 if allow_ddc => write_ddc_brightness(level),
        2 => write_wmi_brightness(level),
        _ => {
            if allow_ddc && write_ddc_brightness(level) {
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

fn ensure_ddc_worker() -> &'static Arc<(Mutex<BrightnessSlot>, Condvar)> {
    DDC_WORKER.get_or_init(|| {
        let pair = Arc::new((Mutex::new(BrightnessSlot::default()), Condvar::new()));
        let worker_pair = Arc::clone(&pair);
        let _ = thread::Builder::new()
            .name("glass-brightness-worker".into())
            .spawn(move || loop {
                let cmd = {
                    let Ok(guard) = worker_pair.0.lock() else {
                        break;
                    };
                    let Ok(mut guard) = worker_pair.1.wait_while(guard, |slot| !slot.has_work())
                    else {
                        break;
                    };
                    guard.take_next()
                };
                match cmd {
                    Some(DdcCmd::Refresh) => {
                        let res = read_hw_brightness();
                        LAST_REFRESH_MS.store(now_millis(), Ordering::Relaxed);
                        match res {
                            Some(v) => CACHED_BRIGHTNESS_PERMILLE
                                .store((v * 1000.0).round() as i32, Ordering::Relaxed),
                            None => CACHED_BRIGHTNESS_PERMILLE.store(-2, Ordering::Relaxed),
                        }
                    }
                    Some(DdcCmd::SetLevel(v)) => {
                        let _ = write_hw_brightness(v);
                    }
                    None => {}
                }
            });
        pair
    })
}

/// Enables or disables external monitor DDC/CI probing (laptop WMI panel brightness stays available).
pub fn set_power_display_ddc_enabled(enabled: bool) {
    let prev = POWER_DISPLAY_DDC_ENABLED.swap(enabled, Ordering::Relaxed);
    if prev != enabled {
        invalidate_brightness_cache();
        if enabled {
            maybe_enqueue_refresh();
        }
    }
}

fn maybe_enqueue_refresh() {
    let now = now_millis();
    let last = LAST_REFRESH_MS.load(Ordering::Relaxed);
    if (last == 0 || now.saturating_sub(last) >= REFRESH_INTERVAL_MS)
        && LAST_REFRESH_MS
            .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
    {
        let pair = ensure_ddc_worker();
        if let Ok(mut slot) = pair.0.lock() {
            slot.enqueue_refresh();
            pair.1.notify_one();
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
    if !level.is_finite() {
        return false;
    }
    let clamped = level.clamp(0.0, 1.0);
    CACHED_BRIGHTNESS_PERMILLE.store((clamped * 1000.0).round() as i32, Ordering::Relaxed);
    LAST_REFRESH_MS.store(now_millis(), Ordering::Relaxed);
    let pair = ensure_ddc_worker();
    if let Ok(mut slot) = pair.0.lock() {
        slot.enqueue_level(clamped);
        pair.1.notify_one();
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brightness_slot_coalesces_levels_and_never_drops_level_on_refresh() {
        let mut slot = BrightnessSlot::default();
        assert!(!slot.has_work());

        slot.enqueue_level(0.2);
        slot.enqueue_level(0.5);
        slot.enqueue_level(0.85);
        slot.enqueue_refresh();
        assert!(slot.has_work());

        // Latest level MUST run first and MUST NOT be overwritten by refresh.
        assert_eq!(slot.take_next(), Some(DdcCmd::SetLevel(0.85)));
        assert_eq!(slot.take_next(), Some(DdcCmd::Refresh));
        assert_eq!(slot.take_next(), None);
    }
}
