use crate::wmi_brightness::{read_wmi_brightness, write_wmi_brightness};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::Instant;
use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes,
    GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
    QueryDisplayConfig, SetMonitorBrightness, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, PHYSICAL_MONITOR,
    QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{BOOL, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, LPARAM, RECT};
use windows::Win32::Foundation::{HWND, WPARAM};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BrightnessState {
    Probing,
    Supported(f32),
    Unsupported,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DisplayBrightnessInfo {
    pub hmon: isize,
    pub device_name: String,
    pub friendly_name: String,
    pub is_internal: bool,
    pub is_primary: bool,
    /// `0.0..=1.0` current brightness fraction.
    pub brightness: f32,
    /// `1` = DDC/CI physical monitor, `2` = WMI ACPI internal panel.
    pub backend: u8,
}

/// Cached primary brightness in permille (`0..=1000`), `-1` = unqueried, `-2` = unsupported.
static CACHED_BRIGHTNESS_PERMILLE: AtomicI32 = AtomicI32::new(-1);
/// Backend mode: 0 = unknown, 1 = DDC/CI (desktop monitor), 2 = WMI ACPI (laptop built-in panel).
static BRIGHTNESS_BACKEND: AtomicU8 = AtomicU8::new(0);
/// Monotonic timestamp (ms since first check, 1-based; 0 = never refreshed / invalidated).
static LAST_REFRESH_MS: AtomicU64 = AtomicU64::new(0);
static START_INSTANT: OnceLock<Instant> = OnceLock::new();
static DDC_WORKER: OnceLock<Arc<(Mutex<BrightnessSlot>, Condvar)>> = OnceLock::new();
/// Multi-display cache updated strictly by `glass-brightness-worker`.
static CACHED_DISPLAYS: Mutex<Vec<DisplayBrightnessInfo>> = Mutex::new(Vec::new());
/// Optional listener HWND/message notified when a brightness probe completes.
static LISTENER_HWND: AtomicI32 = AtomicI32::new(0);
static LISTENER_HWND_HI: AtomicU64 = AtomicU64::new(0);
static LISTENER_MSG: AtomicU32 = AtomicU32::new(0);
static POWER_DISPLAY_DDC_HINT: AtomicBool = AtomicBool::new(true);

const REFRESH_INTERVAL_MS: u64 = 5000;

#[derive(Debug, Default)]
struct BrightnessSlot {
    /// Legacy broadcast level (applies to primary / all monitors).
    pending_level: Option<f32>,
    /// Per-monitor coalesced writes `(hmon, level)`.
    pending_targets: Vec<(isize, f32)>,
    refresh_requested: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum DdcCmd {
    Refresh,
    SetLevel(f32),
    SetTarget(isize, f32),
}

impl BrightnessSlot {
    fn enqueue_level(&mut self, level: f32) {
        if !level.is_finite() {
            return;
        }
        self.pending_targets.clear();
        self.pending_level = Some(level.clamp(0.0, 1.0));
    }

    fn enqueue_target(&mut self, hmon: isize, level: f32) {
        if !level.is_finite() {
            return;
        }
        let clamped = level.clamp(0.0, 1.0);
        if let Some(slot) = self.pending_targets.iter_mut().find(|(h, _)| *h == hmon) {
            slot.1 = clamped;
        } else {
            self.pending_targets.push((hmon, clamped));
        }
    }

    fn enqueue_refresh(&mut self) {
        self.refresh_requested = true;
    }

    fn has_work(&self) -> bool {
        self.pending_level.is_some() || !self.pending_targets.is_empty() || self.refresh_requested
    }

    /// Prioritizes pending writes over `Refresh` so slider drags never stutter or drop.
    fn take_next(&mut self) -> Option<DdcCmd> {
        if let Some(level) = self.pending_level.take() {
            return Some(DdcCmd::SetLevel(level));
        }
        if !self.pending_targets.is_empty() {
            let (h, v) = self.pending_targets.remove(0);
            return Some(DdcCmd::SetTarget(h, v));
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

/// Registers a UI window to receive `msg` when background brightness probing finishes.
pub fn register_brightness_probe_listener(hwnd: isize, msg: u32) {
    let bits = hwnd as u64;
    LISTENER_HWND_HI.store(bits, Ordering::Release);
    LISTENER_HWND.store(if hwnd == 0 { 0 } else { 1 }, Ordering::Release);
    LISTENER_MSG.store(msg, Ordering::Release);
}

fn notify_probe_listener() {
    if LISTENER_HWND.load(Ordering::Acquire) == 0 {
        return;
    }
    let raw = LISTENER_HWND_HI.load(Ordering::Acquire) as usize;
    let msg = LISTENER_MSG.load(Ordering::Acquire);
    if raw == 0 || msg == 0 {
        return;
    }
    unsafe {
        let h = HWND(raw as *mut _);
        if IsWindow(h).as_bool() {
            let _ = PostMessageW(h, msg, WPARAM(0), LPARAM(0));
        }
    }
}

#[derive(Debug, Clone)]
struct MonitorMeta {
    hmon: HMONITOR,
    device_name: String,
    friendly_name: String,
    is_internal: bool,
    is_primary: bool,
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

fn cstr_utf16_trimmed(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

/// Resolves `\\.\DISPLAYx` -> `(friendly EDID name, is_internal)` via DisplayConfig APIs.
fn query_edid_display_names() -> Vec<(String, String, bool)> {
    let mut out = Vec::new();
    unsafe {
        let mut paths_len = 0u32;
        let mut modes_len = 0u32;
        for _ in 0..3 {
            if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths_len, &mut modes_len)
                != ERROR_SUCCESS
            {
                return out;
            }
            let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); paths_len as usize];
            let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); modes_len as usize];
            let rc = QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut paths_len,
                paths.as_mut_ptr(),
                &mut modes_len,
                modes.as_mut_ptr(),
                None,
            );
            if rc == ERROR_INSUFFICIENT_BUFFER {
                continue;
            }
            if rc != ERROR_SUCCESS {
                return out;
            }
            paths.truncate(paths_len as usize);
            for p in &paths {
                let mut src = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                    header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                        size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                        adapterId: p.sourceInfo.adapterId,
                        id: p.sourceInfo.id,
                    },
                    ..Default::default()
                };
                if DisplayConfigGetDeviceInfo(&mut src.header) != ERROR_SUCCESS.0 as i32 {
                    continue;
                }
                let gdi_name = cstr_utf16_trimmed(&src.viewGdiDeviceName);
                let mut tgt = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                    header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                        size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                        adapterId: p.targetInfo.adapterId,
                        id: p.targetInfo.id,
                    },
                    ..Default::default()
                };
                let ok_tgt = DisplayConfigGetDeviceInfo(&mut tgt.header) == ERROR_SUCCESS.0 as i32;
                let friendly = if ok_tgt {
                    cstr_utf16_trimmed(&tgt.monitorFriendlyDeviceName)
                } else {
                    String::new()
                };
                let is_internal = p.targetInfo.outputTechnology
                    == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
                    || (ok_tgt && tgt.outputTechnology == DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL);
                if !gdi_name.is_empty() {
                    out.push((gdi_name, friendly, is_internal));
                }
            }
            break;
        }
    }
    out
}

fn enumerate_monitor_meta() -> Vec<MonitorMeta> {
    let edid = query_edid_display_names();
    let mut out = Vec::new();
    for (idx, hmon) in enumerate_hmonitors().into_iter().enumerate() {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        let ok =
            unsafe { GetMonitorInfoW(hmon, &mut info as *mut _ as *mut MONITORINFO).as_bool() };
        if !ok {
            continue;
        }
        let dev = cstr_utf16_trimmed(&info.szDevice);
        let is_primary = (info.monitorInfo.dwFlags & 1) != 0;
        let (friendly_edid, is_internal) = edid
            .iter()
            .find(|(d, _, _)| d.eq_ignore_ascii_case(&dev))
            .map(|(_, f, internal)| (f.clone(), *internal))
            .unwrap_or((String::new(), false));
        let friendly_name = if !friendly_edid.is_empty() {
            friendly_edid
        } else if is_internal {
            "Built-in Display".to_string()
        } else {
            format!("Display {}", idx + 1)
        };
        out.push(MonitorMeta {
            hmon,
            device_name: dev,
            friendly_name,
            is_internal,
            is_primary,
        });
    }
    out.sort_by_key(|m| (!m.is_primary, !m.is_internal));
    out
}

fn read_ddc_for_hmon(hmon: HMONITOR) -> Option<(f32, String)> {
    unsafe {
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return None;
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors).is_err() {
            return None;
        }
        let mut res = None;
        for pm in &monitors {
            let (mut min_v, mut cur_v, mut max_v) = (0u32, 0u32, 0u32);
            if GetMonitorBrightness(pm.hPhysicalMonitor, &mut min_v, &mut cur_v, &mut max_v) != 0
                && max_v > min_v
            {
                let frac = (cur_v.saturating_sub(min_v)) as f32 / (max_v - min_v) as f32;
                let desc_buf = pm.szPhysicalMonitorDescription;
                let desc = cstr_utf16_trimmed(&desc_buf);
                res = Some((frac.clamp(0.0, 1.0), desc));
                break;
            }
        }
        let _ = DestroyPhysicalMonitors(&monitors);
        res
    }
}

fn write_ddc_for_hmon(hmon: HMONITOR, level: f32) -> bool {
    if !level.is_finite() {
        return false;
    }
    let clamped = level.clamp(0.0, 1.0);
    unsafe {
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return false;
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors).is_err() {
            return false;
        }
        let mut ok = false;
        for pm in &monitors {
            let (mut min_v, mut cur_v, mut max_v) = (0u32, 0u32, 0u32);
            if GetMonitorBrightness(pm.hPhysicalMonitor, &mut min_v, &mut cur_v, &mut max_v) != 0
                && max_v > min_v
            {
                let target = min_v + ((max_v - min_v) as f32 * clamped).round() as u32;
                if SetMonitorBrightness(pm.hPhysicalMonitor, target.clamp(min_v, max_v)) != 0 {
                    ok = true;
                }
            }
        }
        let _ = DestroyPhysicalMonitors(&monitors);
        ok
    }
}

fn probe_all_displays() -> Vec<DisplayBrightnessInfo> {
    let metas = enumerate_monitor_meta();
    let mut results = Vec::new();
    let mut wmi_checked = false;
    let mut wmi_val: Option<f32> = None;

    for m in metas {
        if let Some((val, desc)) = read_ddc_for_hmon(m.hmon) {
            let name = if !m.friendly_name.is_empty() && m.friendly_name != "Generic PnP Monitor" {
                m.friendly_name
            } else if !desc.is_empty() && desc != "Generic PnP Monitor" {
                desc
            } else {
                m.friendly_name
            };
            results.push(DisplayBrightnessInfo {
                hmon: m.hmon.0 as isize,
                device_name: m.device_name,
                friendly_name: name,
                is_internal: m.is_internal,
                is_primary: m.is_primary,
                brightness: val,
                backend: 1,
            });
            continue;
        }
        if m.is_internal || results.is_empty() {
            if !wmi_checked {
                wmi_val = read_wmi_brightness();
                wmi_checked = true;
            }
            if let Some(val) = wmi_val {
                results.push(DisplayBrightnessInfo {
                    hmon: m.hmon.0 as isize,
                    device_name: m.device_name,
                    friendly_name: m.friendly_name,
                    is_internal: true,
                    is_primary: m.is_primary,
                    brightness: val,
                    backend: 2,
                });
                // WMI brightness addresses the single internal laptop panel.
                wmi_val = None;
            }
        }
    }
    results
}

fn write_target_display(hmon_raw: isize, level: f32) -> bool {
    let backend = CACHED_DISPLAYS
        .lock()
        .ok()
        .and_then(|list| list.iter().find(|d| d.hmon == hmon_raw).map(|d| d.backend))
        .unwrap_or(0);
    let hmon = HMONITOR(hmon_raw as *mut _);
    match backend {
        1 => write_ddc_for_hmon(hmon, level),
        2 => write_wmi_brightness(level),
        _ => write_ddc_for_hmon(hmon, level) || write_wmi_brightness(level),
    }
}

fn write_all_displays(level: f32) -> bool {
    let list: Vec<(isize, u8)> = CACHED_DISPLAYS
        .lock()
        .ok()
        .map(|v| v.iter().map(|d| (d.hmon, d.backend)).collect())
        .unwrap_or_default();
    if list.is_empty() {
        let mut any = false;
        for h in enumerate_hmonitors() {
            if write_ddc_for_hmon(h, level) {
                any = true;
            }
        }
        if !any {
            any = write_wmi_brightness(level);
        }
        return any;
    }
    let mut any = false;
    let mut wmi_done = false;
    for (h, backend) in list {
        if backend == 2 {
            if !wmi_done && write_wmi_brightness(level) {
                any = true;
                wmi_done = true;
            }
        } else if write_ddc_for_hmon(HMONITOR(h as *mut _), level) {
            any = true;
        }
    }
    any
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
                        let infos = probe_all_displays();
                        LAST_REFRESH_MS.store(now_millis(), Ordering::Relaxed);
                        if let Some(first) = infos.first() {
                            BRIGHTNESS_BACKEND.store(first.backend, Ordering::Relaxed);
                            CACHED_BRIGHTNESS_PERMILLE.store(
                                (first.brightness * 1000.0).round() as i32,
                                Ordering::Relaxed,
                            );
                        } else {
                            BRIGHTNESS_BACKEND.store(0, Ordering::Relaxed);
                            CACHED_BRIGHTNESS_PERMILLE.store(-2, Ordering::Relaxed);
                        }
                        if let Ok(mut g) = CACHED_DISPLAYS.lock() {
                            *g = infos;
                        }
                        notify_probe_listener();
                    }
                    Some(DdcCmd::SetLevel(v)) => {
                        let _ = write_all_displays(v);
                    }
                    Some(DdcCmd::SetTarget(h, v)) => {
                        let _ = write_target_display(h, v);
                    }
                    None => {}
                }
            });
        pair
    })
}

/// Retains compatibility with PowerTools config toggle without ever disabling native
/// multi-display DDC/CI + laptop panel brightness in Control Center / Display flyout.
pub fn set_power_display_ddc_enabled(enabled: bool) {
    POWER_DISPLAY_DDC_HINT.store(enabled, Ordering::Relaxed);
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
    if let Ok(mut g) = CACHED_DISPLAYS.lock() {
        g.clear();
    }
}

/// Returns the non-blocking cached list of per-monitor brightness infos (triggering an async
/// background probe if empty or stale).
pub fn list_display_brightness_infos() -> Vec<DisplayBrightnessInfo> {
    maybe_enqueue_refresh();
    CACHED_DISPLAYS
        .lock()
        .ok()
        .map(|g| g.clone())
        .unwrap_or_default()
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

/// Sets brightness for a specific `HMONITOR` (or all monitors when `link_all == true`).
/// Updates cache immediately for smooth sliders and coalesces slow I2C/WMI writes off-thread.
pub fn set_display_brightness_for_monitor(hmon: isize, level: f32, link_all: bool) -> bool {
    if !level.is_finite() {
        return false;
    }
    let clamped = level.clamp(0.0, 1.0);
    glass_win_shell::note_local_brightness_change((clamped * 100.0).round() as u8);
    if link_all {
        if let Ok(mut g) = CACHED_DISPLAYS.lock() {
            for d in g.iter_mut() {
                d.brightness = clamped;
            }
        }
        return set_ddc_brightness(clamped);
    }
    if let Ok(mut g) = CACHED_DISPLAYS.lock() {
        if let Some(d) = g.iter_mut().find(|d| d.hmon == hmon) {
            d.brightness = clamped;
        }
        if g.first().map(|d| d.hmon) == Some(hmon) {
            CACHED_BRIGHTNESS_PERMILLE.store((clamped * 1000.0).round() as i32, Ordering::Relaxed);
        }
    }
    LAST_REFRESH_MS.store(now_millis(), Ordering::Relaxed);
    let pair = ensure_ddc_worker();
    if let Ok(mut slot) = pair.0.lock() {
        slot.enqueue_target(hmon, clamped);
        pair.1.notify_one();
        true
    } else {
        false
    }
}

/// Non-blocking brightness setter (DDC/CI for desktop monitors, WMI ACPI for laptops):
/// updates cache immediately for smooth slider UI and coalesces hardware writes asynchronously.
pub fn set_ddc_brightness(level: f32) -> bool {
    if !level.is_finite() {
        return false;
    }
    let clamped = level.clamp(0.0, 1.0);
    glass_win_shell::note_local_brightness_change((clamped * 100.0).round() as u8);
    CACHED_BRIGHTNESS_PERMILLE.store((clamped * 1000.0).round() as i32, Ordering::Relaxed);
    if let Ok(mut g) = CACHED_DISPLAYS.lock() {
        for d in g.iter_mut() {
            d.brightness = clamped;
        }
    }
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

    #[test]
    fn brightness_slot_coalesces_per_monitor_targets_independently() {
        let mut slot = BrightnessSlot::default();
        slot.enqueue_target(101, 0.25);
        slot.enqueue_target(202, 0.60);
        slot.enqueue_target(101, 0.80);
        slot.enqueue_refresh();

        assert_eq!(slot.take_next(), Some(DdcCmd::SetTarget(101, 0.80)));
        assert_eq!(slot.take_next(), Some(DdcCmd::SetTarget(202, 0.60)));
        assert_eq!(slot.take_next(), Some(DdcCmd::Refresh));
        assert_eq!(slot.take_next(), None);
    }
}
