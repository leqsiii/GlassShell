//! Power plans, battery hardware data and sleep timers.

use super::*;

/// Single Windows power plan entry returned by `powercfg /list`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerPlanEntry {
    pub guid: String,
    pub name: String,
    pub is_active: bool,
}

/// Parses `powercfg /list` output across English/Russian/Ukrainian/all Windows locales.
pub fn parse_powercfg_list(output: &str) -> Vec<PowerPlanEntry> {
    let mut plans = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        let is_active = trimmed.ends_with('*');
        let Some(colon) = trimmed.find(':') else {
            continue;
        };
        let after = trimmed[colon + 1..].trim();
        let Some(lparen) = after.find('(') else {
            continue;
        };
        let guid = after[..lparen].trim();
        if guid.len() < 32 || !guid.contains('-') {
            continue;
        }
        let rest = &after[lparen + 1..];
        let Some(rparen) = rest.rfind(')') else {
            continue;
        };
        let name = rest[..rparen].trim();
        if !name.is_empty() {
            plans.push(PowerPlanEntry {
                guid: guid.to_string(),
                name: name.to_string(),
                is_active,
            });
        }
    }
    plans
}

/// Formats a Win32 `GUID` as canonical lowercase `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`.
pub fn format_guid_lower(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7],
    )
}

/// Parses a `GUID` from canonical hyphenated hex string (with or without `{}`).
pub fn parse_guid_str(s: &str) -> Option<GUID> {
    let clean = s.trim().trim_start_matches('{').trim_end_matches('}');
    let mut parts = clean.split('-');
    let p1 = parts.next()?;
    let p2 = parts.next()?;
    let p3 = parts.next()?;
    let p4 = parts.next()?;
    let p5 = parts.next()?;
    if parts.next().is_some()
        || p1.len() != 8
        || p2.len() != 4
        || p3.len() != 4
        || p4.len() != 4
        || p5.len() != 12
    {
        return None;
    }
    let data1 = u32::from_str_radix(p1, 16).ok()?;
    let data2 = u16::from_str_radix(p2, 16).ok()?;
    let data3 = u16::from_str_radix(p3, 16).ok()?;
    let tail = format!("{p4}{p5}");
    let mut data4 = [0u8; 8];
    for (i, slot) in data4.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&tail[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(GUID::from_values(data1, data2, data3, data4))
}

pub(super) unsafe fn native_active_power_scheme() -> Option<GUID> {
    let mut active_ptr: *mut GUID = std::ptr::null_mut();
    let err = PowerGetActiveScheme(HKEY::default(), &mut active_ptr);
    if err != ERROR_SUCCESS || active_ptr.is_null() {
        return None;
    }
    let guid = *active_ptr;
    let _ = LocalFree(HLOCAL(active_ptr as *mut _));
    Some(guid)
}

pub(super) unsafe fn native_read_scheme_name(scheme: &GUID) -> String {
    let mut size: u32 = 0;
    let err = PowerReadFriendlyName(HKEY::default(), Some(scheme), None, None, None, &mut size);
    if (err == ERROR_SUCCESS || err == ERROR_MORE_DATA) && size >= 2 {
        let mut buf = vec![0u8; size as usize];
        if PowerReadFriendlyName(
            HKEY::default(),
            Some(scheme),
            None,
            None,
            Some(buf.as_mut_ptr()),
            &mut size,
        ) == ERROR_SUCCESS
        {
            let usable = (size as usize).min(buf.len());
            let utf16: Vec<u16> = buf[..usable]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&ch| ch != 0)
                .collect();
            let decoded = String::from_utf16_lossy(&utf16).trim().to_string();
            if !decoded.is_empty() {
                return decoded;
            }
        }
    }
    format_guid_lower(scheme)
}

/// Lists all registered Windows power plans using native `powrprof.dll` (`PowerEnumerate`).
pub fn list_power_plans() -> Vec<PowerPlanEntry> {
    let mut plans = Vec::new();
    unsafe {
        let active_guid = native_active_power_scheme();
        for index in 0..64u32 {
            let mut guid = GUID::zeroed();
            let mut size = std::mem::size_of::<GUID>() as u32;
            let err = PowerEnumerate(
                HKEY::default(),
                None,
                None,
                ACCESS_SCHEME,
                index,
                Some(&mut guid as *mut GUID as *mut u8),
                &mut size,
            );
            if err == ERROR_NO_MORE_ITEMS {
                break;
            }
            if err != ERROR_SUCCESS {
                continue;
            }
            let name = native_read_scheme_name(&guid);
            let is_active = active_guid.map(|a| a == guid).unwrap_or(false);
            plans.push(PowerPlanEntry {
                guid: format_guid_lower(&guid),
                name,
                is_active,
            });
        }
    }
    if !plans.is_empty() {
        return plans;
    }

    let Ok(out) = Command::new(sys32_exe("powercfg.exe"))
        .args(["/list"])
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
    else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&out.stdout);
    parse_powercfg_list(&text)
}

/// Activates a specific Windows power plan by GUID using native `PowerSetActiveScheme`.
pub fn set_active_power_plan(guid: &str) -> bool {
    if guid.is_empty() {
        return false;
    }
    if let Some(parsed) = parse_guid_str(guid) {
        if unsafe { PowerSetActiveScheme(HKEY::default(), Some(&parsed)) } == ERROR_SUCCESS {
            return true;
        }
    }
    Command::new(sys32_exe("powercfg.exe"))
        .args(["/setactive", guid])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BatteryHardwareInfo {
    pub health_pct: Option<u8>,
    pub design_capacity_mwh: Option<u32>,
    pub full_capacity_mwh: Option<u32>,
    pub cycle_count: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum BatteryHwProbeState {
    Unprobed,
    Probing,
    Ready(BatteryHardwareInfo),
}

pub(super) static BATTERY_HW_STATE: OnceLock<(Mutex<BatteryHwProbeState>, std::sync::Condvar)> =
    OnceLock::new();

fn battery_hw_store() -> &'static (Mutex<BatteryHwProbeState>, std::sync::Condvar) {
    BATTERY_HW_STATE.get_or_init(|| {
        (
            Mutex::new(BatteryHwProbeState::Unprobed),
            std::sync::Condvar::new(),
        )
    })
}

pub(super) fn query_battery_hardware_info_wmi_sync() -> BatteryHardwareInfo {
    let script = "$f=(Get-CimInstance -Namespace root\\wmi -ClassName BatteryFullChargedCapacity -EA SilentlyContinue | Measure-Object -Property FullChargedCapacity -Sum).Sum; \
                  $d=(Get-CimInstance -Namespace root\\wmi -ClassName BatteryStaticData -EA SilentlyContinue | Measure-Object -Property DesignedCapacity -Sum).Sum; \
                  $c=(Get-CimInstance -Namespace root\\wmi -ClassName BatteryCycleCount -EA SilentlyContinue | Measure-Object -Property CycleCount -Maximum).Maximum; \
                  Write-Output (\"$([int]$f)|$([int]$d)|$([int]$c)\")";
    let mut info = BatteryHardwareInfo::default();
    if let Ok(out) = Command::new(pwsh_51_exe())
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
    {
        let s = String::from_utf8_lossy(&out.stdout);
        let parts: Vec<&str> = s.trim().split('|').collect();
        if parts.len() >= 2 {
            let full = parts[0].trim().parse::<u32>().ok().filter(|&v| v > 0);
            let design = parts[1].trim().parse::<u32>().ok().filter(|&v| v > 0);
            let cycles = parts
                .get(2)
                .and_then(|p| p.trim().parse::<u32>().ok())
                .filter(|&v| v > 0);
            info.full_capacity_mwh = full;
            info.design_capacity_mwh = design;
            info.cycle_count = cycles;
            if let (Some(f), Some(d)) = (full, design) {
                let pct = ((f as f64 * 100.0) / (d as f64)).round().clamp(1.0, 100.0) as u8;
                info.health_pct = Some(pct);
            }
        }
    }
    info
}

pub(super) fn start_battery_hw_probe_if_needed() {
    let store = battery_hw_store();
    let should_spawn = {
        let Ok(mut g) = store.0.lock() else {
            return;
        };
        if matches!(*g, BatteryHwProbeState::Unprobed) {
            *g = BatteryHwProbeState::Probing;
            true
        } else {
            false
        }
    };
    if should_spawn {
        let _ = std::thread::Builder::new()
            .name("glass-battery-wmi".into())
            .spawn(|| {
                let info = query_battery_hardware_info_wmi_sync();
                let store = battery_hw_store();
                if let Ok(mut g) = store.0.lock() {
                    *g = BatteryHwProbeState::Ready(info);
                    store.1.notify_all();
                }
            });
    }
}

/// Non-blocking battery hardware health reader (never runs `powershell.exe` on the caller/UI thread).
/// Triggers a single background WMI probe on first call and returns cached data once ready.
pub fn get_battery_hardware_info() -> BatteryHardwareInfo {
    let store = battery_hw_store();
    if let Ok(g) = store.0.lock() {
        if let BatteryHwProbeState::Ready(cached) = *g {
            return cached;
        }
    }
    start_battery_hw_probe_if_needed();
    BatteryHardwareInfo::default()
}

/// Background-thread variant that awaits the single-flight WMI battery probe without spawning
/// duplicate `powershell.exe` processes. Never call from the UI thread.
pub fn get_battery_hardware_info_blocking() -> BatteryHardwareInfo {
    start_battery_hw_probe_if_needed();
    let store = battery_hw_store();
    let Ok(guard) = store.0.lock() else {
        return BatteryHardwareInfo::default();
    };
    let Ok(guard) = store
        .1
        .wait_while(guard, |st| !matches!(*st, BatteryHwProbeState::Ready(_)))
    else {
        return BatteryHardwareInfo::default();
    };
    match *guard {
        BatteryHwProbeState::Ready(info) => info,
        _ => BatteryHardwareInfo::default(),
    }
}

/// Non-blocking battery wear health % (`FullChargedCapacity / DesignedCapacity * 100`).
pub fn get_battery_health_percent() -> Option<u8> {
    get_battery_hardware_info().health_pct
}

/// Background-thread battery wear health % awaiting the single-flight WMI probe.
pub fn get_battery_health_percent_blocking() -> Option<u8> {
    get_battery_hardware_info_blocking().health_pct
}

/// Pure battery presence check from Win32 `SYSTEM_POWER_STATUS` fields:
/// checks bitmask `(battery_flag & 128) == 0` (bit 7 = "No system battery"),
/// rejects `255` ("Unknown status"), and requires `life_percent <= 100`.
#[inline]
pub fn is_battery_present(battery_flag: u8, life_percent: u8) -> bool {
    battery_flag != 255 && (battery_flag & 128) == 0 && life_percent <= 100
}

/// Returns `Some((percent, is_charging))` if the system has a battery, or `None` on desktop PCs without battery.
pub fn get_battery_info() -> Option<(u8, bool)> {
    get_battery_status_full().map(|(pct, charging, _)| (pct, charging))
}

/// Returns `Some((percent, is_charging, battery_saver))` using zero-cost Win32 `GetSystemPowerStatus`.
pub fn get_battery_status_full() -> Option<(u8, bool, bool)> {
    unsafe {
        let mut status = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut status).is_ok()
            && is_battery_present(status.BatteryFlag, status.BatteryLifePercent)
        {
            let charging = status.ACLineStatus == 1 || (status.BatteryFlag & 8) != 0;
            let saver = (status.SystemStatusFlag & 1) != 0;
            return Some((status.BatteryLifePercent, charging, saver));
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerMode {
    PowerSaver,
    Balanced,
    HighPerformance,
}

#[derive(Debug, Clone)]
pub struct BatteryDetails {
    pub present: bool,
    pub percent: u8,
    pub is_charging: bool,
    pub ac_online: bool,
    pub battery_saver: bool,
    pub remaining_secs: Option<u32>,
    pub time_to_full_secs: Option<u32>,
    pub power_rate_mw: Option<i32>,
    pub remaining_capacity_mwh: Option<u32>,
    pub max_capacity_mwh: Option<u32>,
    pub power_mode: PowerMode,
    pub screen_timeout_dc_min: u32,
    pub sleep_timeout_dc_min: u32,
    pub battery_saver_threshold: u8,
}

/// Actionable Windows-style energy recommendation that can be applied in one click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryRecommendation {
    EnableEnergySaver,
    UseBalancedPowerMode,
    ShortenScreenTimeout,
    ShortenSleepTimeout,
    SetEnergySaverThreshold,
    LowerBrightness,
    EnableDarkMode,
}

/// Evaluates real Windows power/display settings and returns actionable energy-saving recommendations.
pub fn evaluate_battery_recommendations(
    details: &BatteryDetails,
    energy_saver: bool,
    brightness: Option<f32>,
    windows_dark_mode: bool,
) -> Vec<BatteryRecommendation> {
    let mut recs = Vec::new();
    if details.present && !details.ac_online && !energy_saver {
        recs.push(BatteryRecommendation::EnableEnergySaver);
    }
    if details.power_mode == PowerMode::HighPerformance {
        recs.push(BatteryRecommendation::UseBalancedPowerMode);
    }
    if details.present && (details.screen_timeout_dc_min == 0 || details.screen_timeout_dc_min > 5)
    {
        recs.push(BatteryRecommendation::ShortenScreenTimeout);
    }
    if details.present && (details.sleep_timeout_dc_min == 0 || details.sleep_timeout_dc_min > 10) {
        recs.push(BatteryRecommendation::ShortenSleepTimeout);
    }
    if details.present && details.battery_saver_threshold < 20 {
        recs.push(BatteryRecommendation::SetEnergySaverThreshold);
    }
    if brightness.map(|b| b > 0.75).unwrap_or(false) {
        recs.push(BatteryRecommendation::LowerBrightness);
    }
    if !windows_dark_mode {
        recs.push(BatteryRecommendation::EnableDarkMode);
    }
    recs
}

/// Applies a single native Windows energy recommendation immediately.
pub fn apply_battery_recommendation(rec: BatteryRecommendation) -> bool {
    match rec {
        BatteryRecommendation::EnableEnergySaver => toggle_energy_saver(true),
        BatteryRecommendation::UseBalancedPowerMode => set_power_mode(PowerMode::Balanced),
        BatteryRecommendation::ShortenScreenTimeout => set_screen_timeout_dc_minutes(3),
        BatteryRecommendation::ShortenSleepTimeout => set_sleep_timeout_dc_minutes(5),
        BatteryRecommendation::SetEnergySaverThreshold => set_battery_saver_threshold(20),
        BatteryRecommendation::EnableDarkMode => set_windows_dark_theme_enabled(true),
        BatteryRecommendation::LowerBrightness => false,
    }
}

pub(super) const OVERLAY_BETTER_BATTERY: GUID =
    GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);

pub(super) const OVERLAY_BALANCED: GUID = GUID::from_u128(0x00000000_0000_0000_0000_000000000000);

pub(super) const OVERLAY_MAX_PERF: GUID = GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238);

pub(super) const GUID_SCHEME_POWER_SAVER: GUID =
    GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);

pub(super) const GUID_SCHEME_BALANCED: GUID =
    GUID::from_u128(0x381b4222_f694_41f0_9685_ff5bb260df2e);

pub(super) const GUID_SCHEME_HIGH_PERF: GUID =
    GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);

pub(super) const GUID_SUB_VIDEO: GUID = GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99);

pub(super) const GUID_VIDEOIDLE: GUID = GUID::from_u128(0x3c0bc021_c8a8_4e07_a973_6b14cbcb2b7e);

pub(super) const GUID_SUB_SLEEP: GUID = GUID::from_u128(0x238c9fa8_0aad_41ed_83f4_97be242c8f20);

pub(super) const GUID_STANDBYIDLE: GUID = GUID::from_u128(0x29f6c1db_86da_48c5_9fdb_f2b67b1f44da);

pub(super) const GUID_SUB_ENERGYSAVER: GUID =
    GUID::from_u128(0xde830923_a562_41af_a086_e3a2c6bad2da);

pub(super) const GUID_ESBATTTHRESHOLD: GUID =
    GUID::from_u128(0xe69653ca_cf7f_4f05_aa73_cb833fa90ad4);

pub(super) const GUID_ESPOLICY: GUID = GUID::from_u128(0x5c5bb349_ad29_4ee2_9d0b_2b25270f7a81);

pub(super) const SCHEME_POWER_SAVER: &str = "a1841308-3541-4fab-bc81-f71556f20b4a";

pub(super) const SCHEME_BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";

pub(super) const SCHEME_HIGH_PERF: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";

pub fn parse_powercfg_dc_hex(output: &str) -> Option<u32> {
    let mut last_hex = None;
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some((_, rhs)) = trimmed.rsplit_once(':') {
            let token = rhs.trim();
            if let Some(hex) = token
                .strip_prefix("0x")
                .or_else(|| token.strip_prefix("0X"))
            {
                if let Ok(val) = u32::from_str_radix(hex.trim(), 16) {
                    last_hex = Some(val);
                }
            }
        }
    }
    last_hex
}

pub(super) fn query_native_dc_value(subgroup: &GUID, setting: &GUID) -> Option<u32> {
    unsafe {
        let active = native_active_power_scheme()?;
        let mut val: u32 = 0;
        let rc = PowerReadDCValueIndex(
            HKEY::default(),
            Some(&active),
            Some(subgroup),
            Some(setting),
            &mut val,
        );
        if rc == ERROR_SUCCESS.0 {
            Some(val)
        } else {
            None
        }
    }
}

pub(super) fn query_native_ac_value(subgroup: &GUID, setting: &GUID) -> Option<u32> {
    unsafe {
        let active = native_active_power_scheme()?;
        let mut val: u32 = 0;
        let rc = PowerReadACValueIndex(
            HKEY::default(),
            Some(&active),
            Some(subgroup),
            Some(setting),
            &mut val,
        );
        if rc == ERROR_SUCCESS {
            Some(val)
        } else {
            None
        }
    }
}

pub(super) fn write_native_dc_value(subgroup: &GUID, setting: &GUID, val: u32) -> bool {
    unsafe {
        let Some(active) = native_active_power_scheme() else {
            return false;
        };
        let rc =
            PowerWriteDCValueIndex(HKEY::default(), &active, Some(subgroup), Some(setting), val);
        if rc != ERROR_SUCCESS.0 {
            return false;
        }
        PowerSetActiveScheme(HKEY::default(), Some(&active)) == ERROR_SUCCESS
    }
}

pub(super) fn write_native_ac_value(subgroup: &GUID, setting: &GUID, val: u32) -> bool {
    unsafe {
        let Some(active) = native_active_power_scheme() else {
            return false;
        };
        let rc =
            PowerWriteACValueIndex(HKEY::default(), &active, Some(subgroup), Some(setting), val);
        if rc != ERROR_SUCCESS {
            return false;
        }
        PowerSetActiveScheme(HKEY::default(), Some(&active)) == ERROR_SUCCESS
    }
}

pub(super) static SAVED_ES_THRESHOLD: AtomicU8 = AtomicU8::new(20);

pub(super) static SAVED_ES_AC_POLICY: AtomicU8 = AtomicU8::new(0);

/// Result of attempting to toggle Windows Energy Saver (handling AC-only desktops honestly).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnergySaverToggleOutcome {
    Enabled,
    Disabled,
    AcOnlyUnsupported,
    Failed,
}

pub(super) fn powercfg_set_ac_setting(subgroup: &str, setting: &str, val: &str) -> bool {
    let ok = Command::new(sys32_exe("powercfg.exe"))
        .args(["/setacvalueindex", "SCHEME_CURRENT", subgroup, setting, val])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        let _ = Command::new(sys32_exe("powercfg.exe"))
            .args(["/setactive", "SCHEME_CURRENT"])
            .creation_flags(CREATE_NO_WINDOW.0)
            .status();
    }
    ok
}

pub(super) fn powercfg_set_dc_setting(subgroup: &str, setting: &str, val: &str) -> bool {
    let ok = Command::new(sys32_exe("powercfg.exe"))
        .args(["/setdcvalueindex", "SCHEME_CURRENT", subgroup, setting, val])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        let _ = Command::new(sys32_exe("powercfg.exe"))
            .args(["/setactive", "SCHEME_CURRENT"])
            .creation_flags(CREATE_NO_WINDOW.0)
            .status();
    }
    ok
}

/// Immediately enables or disables Windows Energy Saver (DC/AC threshold, policy, overlay, EcoQoS)
/// and returns an honest outcome reflecting whether the host OS honored the transition.
pub fn toggle_energy_saver_detailed(enable: bool) -> EnergySaverToggleOutcome {
    let mut status = SYSTEM_POWER_STATUS::default();
    let st_ok = unsafe { GetSystemPowerStatus(&mut status).is_ok() };
    let has_battery = st_ok && is_battery_present(status.BatteryFlag, status.BatteryLifePercent);
    let ac_online = st_ok && status.ACLineStatus == 1;

    let threshold: u8 = if enable {
        if let Some(cur) = query_native_dc_value(&GUID_SUB_ENERGYSAVER, &GUID_ESBATTTHRESHOLD) {
            if cur < 100 {
                SAVED_ES_THRESHOLD.store(cur as u8, Ordering::Relaxed);
            }
        }
        if let Some(pol) = query_native_ac_value(&GUID_SUB_ENERGYSAVER, &GUID_ESPOLICY) {
            SAVED_ES_AC_POLICY.store((pol.min(1)) as u8, Ordering::Relaxed);
        }
        100
    } else {
        SAVED_ES_THRESHOLD.load(Ordering::Relaxed).min(99)
    };
    let policy_ac: u32 = if enable {
        1
    } else {
        SAVED_ES_AC_POLICY.load(Ordering::Relaxed).min(1) as u32
    };
    let policy_dc: u32 = if enable { 1 } else { 0 };
    let thr_str = threshold.to_string();
    let pol_ac_str = policy_ac.to_string();
    let pol_dc_str = policy_dc.to_string();

    let ok_dc = set_battery_saver_threshold(threshold);
    let ok_ac = write_native_ac_value(
        &GUID_SUB_ENERGYSAVER,
        &GUID_ESBATTTHRESHOLD,
        threshold as u32,
    ) || powercfg_set_ac_setting("SUB_ENERGYSAVER", "ESBATTTHRESHOLD", &thr_str);
    let ok_pol_ac = write_native_ac_value(&GUID_SUB_ENERGYSAVER, &GUID_ESPOLICY, policy_ac)
        || powercfg_set_ac_setting("SUB_ENERGYSAVER", "ESPOLICY", &pol_ac_str);
    let ok_pol_dc = write_native_dc_value(&GUID_SUB_ENERGYSAVER, &GUID_ESPOLICY, policy_dc)
        || powercfg_set_dc_setting("SUB_ENERGYSAVER", "ESPOLICY", &pol_dc_str);

    // Attempt Win10/11 overlay scheme cleanly (never mutating or breaking OEM power plans).
    let overlay_guid = if enable {
        OVERLAY_BETTER_BATTERY
    } else {
        OVERLAY_BALANCED
    };
    let ok_overlay = unsafe {
        if let Ok(lib) = LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) {
            type SetOverlayFn = unsafe extern "system" fn(*const GUID) -> u32;
            let ok = if let Some(proc) = GetProcAddress(lib, s!("PowerSetActiveOverlayScheme")) {
                let func: SetOverlayFn = std::mem::transmute(proc);
                func(&overlay_guid) == 0
            } else {
                false
            };
            let _ = FreeLibrary(lib);
            ok
        } else {
            false
        }
    };
    let _ = set_process_eco_qos(enable);
    suppress_self_triggered_power_toasts(4_500);

    let effective_now = is_energy_saver_effective();
    let any_wrote = ok_dc || ok_ac || ok_pol_ac || ok_pol_dc || ok_overlay;
    if !has_battery && ac_online && effective_now != enable {
        return EnergySaverToggleOutcome::AcOnlyUnsupported;
    }
    if any_wrote || effective_now == enable {
        if enable {
            EnergySaverToggleOutcome::Enabled
        } else {
            EnergySaverToggleOutcome::Disabled
        }
    } else {
        EnergySaverToggleOutcome::Failed
    }
}

/// Immediately enables or disables Windows Energy Saver (both battery threshold & power mode).
pub fn toggle_energy_saver(enable: bool) -> bool {
    matches!(
        toggle_energy_saver_detailed(enable),
        EnergySaverToggleOutcome::Enabled | EnergySaverToggleOutcome::Disabled
    )
}

/// Returns `true` if Windows Energy Saver is active via system status, active power mode, or active source settings.
pub fn is_energy_saver_effective() -> bool {
    let mut ac_online = false;
    unsafe {
        let mut status = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut status).is_ok() {
            if (status.SystemStatusFlag & 1) != 0 {
                return true;
            }
            ac_online = status.ACLineStatus == 1;
        }
    }
    if get_active_power_mode() == PowerMode::PowerSaver {
        return true;
    }
    if ac_online {
        let thr = query_native_ac_value(&GUID_SUB_ENERGYSAVER, &GUID_ESBATTTHRESHOLD);
        let pol = query_native_ac_value(&GUID_SUB_ENERGYSAVER, &GUID_ESPOLICY);
        thr == Some(100) && pol == Some(1)
    } else {
        query_native_dc_value(&GUID_SUB_ENERGYSAVER, &GUID_ESBATTTHRESHOLD) == Some(100)
    }
}

/// Windows `GUID_POWER_SAVING_STATUS` (`{E00958C0-C213-4ACE-AC77-FECCED2EEEA5}`).
pub const GUID_POWER_SAVING_STATUS: GUID = GUID::from_u128(0xE00958C0_C213_4ACE_AC77_FECCED2EEEA5);

/// Windows `GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS` (`{02731015-4510-4526-99E6-E5A17EBD1AEA}`).
/// Delivers zero-polling internal panel brightness percentages (`0..=100`) on `WM_POWERBROADCAST`.
pub const GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS: GUID =
    GUID::from_u128(0x02731015_4510_4526_99E6_E5A17EBD1AEA);

/// Display power state delivered by `GUID_CONSOLE_DISPLAY_STATE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayPowerState {
    Off,
    On,
    Dimmed,
}

/// Power source state delivered by `GUID_ACDC_POWER_SOURCE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerSourceState {
    Ac,
    Battery,
    ShortTerm,
}

/// Session lock state delivered by `WM_WTSSESSION_CHANGE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionLockEvent {
    Locked,
    Unlocked,
}

/// RAII registration for Windows `PBT_POWERSETTINGCHANGE` notifications on an `HWND`.
/// Delivers zero-polling `WM_POWERBROADCAST` events for Energy Saver, display power, or AC/DC changes.
pub struct PowerSettingNotifyGuard(HPOWERNOTIFY);

impl PowerSettingNotifyGuard {
    pub fn register_guid(hwnd: HWND, guid: &'static GUID) -> Option<Self> {
        if hwnd.0.is_null() {
            return None;
        }
        // SAFETY: `hwnd` is a valid top-level window handle, `guid` is `'static`, and the
        // returned `HPOWERNOTIFY` handle is freed once via `UnregisterPowerSettingNotification` in `Drop`.
        unsafe {
            let handle = RegisterPowerSettingNotification(
                HANDLE(hwnd.0),
                guid,
                windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_WINDOW_HANDLE,
            )
            .ok()?;
            if handle.is_invalid() || handle.0 == 0 {
                None
            } else {
                Some(Self(handle))
            }
        }
    }

    pub fn register_energy_saver(hwnd: HWND) -> Option<Self> {
        Self::register_guid(hwnd, &GUID_POWER_SAVING_STATUS)
    }

    pub fn register_display_state(hwnd: HWND) -> Option<Self> {
        Self::register_guid(hwnd, &GUID_CONSOLE_DISPLAY_STATE)
    }

    pub fn register_acdc_power_source(hwnd: HWND) -> Option<Self> {
        Self::register_guid(hwnd, &GUID_ACDC_POWER_SOURCE)
    }

    pub fn register_monitor_brightness(hwnd: HWND) -> Option<Self> {
        Self::register_guid(hwnd, &GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS)
    }
}

impl Drop for PowerSettingNotifyGuard {
    fn drop(&mut self) {
        if self.0.is_invalid() || self.0 .0 == 0 {
            return;
        }
        // SAFETY: `self.0` was returned by `RegisterPowerSettingNotification` and is freed once.
        unsafe {
            let _ = UnregisterPowerSettingNotification(self.0);
        }
        self.0 = HPOWERNOTIFY(0);
    }
}

/// RAII registration for `WTSRegisterSessionNotification` (`WM_WTSSESSION_CHANGE` Lock/Unlock events).
pub struct SessionNotifyGuard(HWND);

impl SessionNotifyGuard {
    pub fn register(hwnd: HWND) -> Option<Self> {
        if hwnd.0.is_null() {
            return None;
        }
        // SAFETY: `hwnd` is a valid window owned by the calling session; `Drop` unregisters it.
        unsafe {
            WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION).ok()?;
        }
        Some(Self(hwnd))
    }
}

impl Drop for SessionNotifyGuard {
    fn drop(&mut self) {
        if self.0 .0.is_null() {
            return;
        }
        // SAFETY: `self.0` was registered with `WTSRegisterSessionNotification` and is released once.
        unsafe {
            let _ = WTSUnRegisterSessionNotification(self.0);
        }
        self.0 = HWND::default();
    }
}

/// Parses `wparam` from `WM_WTSSESSION_CHANGE` into a lock/unlock transition.
pub fn parse_wts_session_change(wparam: usize) -> Option<SessionLockEvent> {
    match wparam as u32 {
        windows::Win32::UI::WindowsAndMessaging::WTS_SESSION_LOCK => Some(SessionLockEvent::Locked),
        windows::Win32::UI::WindowsAndMessaging::WTS_SESSION_UNLOCK => {
            Some(SessionLockEvent::Unlocked)
        }
        _ => None,
    }
}

pub(super) fn parse_power_broadcast_value(
    wparam: usize,
    lparam: isize,
    expected_guid: &GUID,
) -> Option<u32> {
    const PBT_POWERSETTINGCHANGE: usize = 0x8013;
    if wparam != PBT_POWERSETTINGCHANGE || lparam == 0 {
        return None;
    }
    #[repr(C)]
    struct PowerBroadcastSettingHead {
        power_setting: GUID,
        data_length: u32,
        data: [u8; 4],
    }
    // SAFETY: Windows passes a pointer to `POWERBROADCAST_SETTING` in `lparam` for
    // `PBT_POWERSETTINGCHANGE`; we read header fields unaligned and verify `data_length`.
    unsafe {
        let ptr = lparam as *const PowerBroadcastSettingHead;
        let guid = std::ptr::read_unaligned(std::ptr::addr_of!((*ptr).power_setting));
        if guid != *expected_guid {
            return None;
        }
        let len = std::ptr::read_unaligned(std::ptr::addr_of!((*ptr).data_length));
        if len >= 4 {
            let bytes = std::ptr::read_unaligned(std::ptr::addr_of!((*ptr).data));
            Some(u32::from_ne_bytes(bytes))
        } else if len >= 1 {
            let b = std::ptr::read_unaligned(std::ptr::addr_of!((*ptr).data) as *const u8);
            Some(b as u32)
        } else {
            None
        }
    }
}

/// Parses a `WM_POWERBROADCAST` message. When `wparam == PBT_POWERSETTINGCHANGE` for
/// `GUID_POWER_SAVING_STATUS`, returns `Some(enabled)` from the event payload without extra OS calls.
pub fn parse_energy_saver_broadcast(wparam: usize, lparam: isize) -> Option<bool> {
    parse_power_broadcast_value(wparam, lparam, &GUID_POWER_SAVING_STATUS).map(|v| v != 0)
}

/// Parses a `WM_POWERBROADCAST` message for `GUID_CONSOLE_DISPLAY_STATE`.
pub fn parse_display_state_broadcast(wparam: usize, lparam: isize) -> Option<DisplayPowerState> {
    match parse_power_broadcast_value(wparam, lparam, &GUID_CONSOLE_DISPLAY_STATE)? {
        0 => Some(DisplayPowerState::Off),
        1 => Some(DisplayPowerState::On),
        2 => Some(DisplayPowerState::Dimmed),
        _ => None,
    }
}

/// Parses a `WM_POWERBROADCAST` message for `GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS` (`0..=100`).
pub fn parse_monitor_brightness_broadcast(wparam: usize, lparam: isize) -> Option<u8> {
    let raw = parse_power_broadcast_value(wparam, lparam, &GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS)?;
    Some(raw.min(100) as u8)
}

/// Parses a `WM_POWERBROADCAST` message for `GUID_ACDC_POWER_SOURCE`.
pub fn parse_acdc_power_source_broadcast(wparam: usize, lparam: isize) -> Option<PowerSourceState> {
    match parse_power_broadcast_value(wparam, lparam, &GUID_ACDC_POWER_SOURCE)? {
        0 => Some(PowerSourceState::Ac),
        1 => Some(PowerSourceState::Battery),
        2 => Some(PowerSourceState::ShortTerm),
        _ => None,
    }
}

/// Determines whether Windows EcoQoS (`PROCESS_POWER_THROTTLING_EXECUTION_SPEED`) should be active.
/// Always enabled when locked, display off, battery saver is active, or idle; disabled during
/// active animations on AC / normal battery so 60–360 Hz frames never drop.
pub const fn should_enable_eco_qos(
    session_locked: bool,
    display_off: bool,
    on_battery: bool,
    battery_saver: bool,
    is_animating: bool,
) -> bool {
    if session_locked || display_off || battery_saver {
        return true;
    }
    if is_animating {
        let _ = on_battery;
        return false;
    }
    true
}

/// Enables or disables Windows EcoQoS (`PROCESS_POWER_THROTTLING_EXECUTION_SPEED`) for the
/// current process. Returns `false` cleanly on OS builds that do not support the flag.
pub fn set_process_eco_qos(enabled: bool) -> bool {
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if enabled {
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
    };
    // SAFETY: `GetCurrentProcess()` returns the current process pseudo-handle and `state` is a
    // valid initialized `PROCESS_POWER_THROTTLING_STATE` passed with its exact byte size.
    unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            &state as *const PROCESS_POWER_THROTTLING_STATE as *const core::ffi::c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
        .is_ok()
    }
}

pub fn get_active_power_mode() -> PowerMode {
    unsafe {
        if let Ok(lib) = LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) {
            type GetOverlayFn = unsafe extern "system" fn(*mut GUID) -> u32;
            let res = if let Some(proc) = GetProcAddress(lib, s!("PowerGetActualOverlayScheme")) {
                let func: GetOverlayFn = std::mem::transmute(proc);
                let mut guid = GUID::zeroed();
                if func(&mut guid) == 0 {
                    if guid == OVERLAY_BETTER_BATTERY {
                        Some(PowerMode::PowerSaver)
                    } else if guid == OVERLAY_MAX_PERF {
                        Some(PowerMode::HighPerformance)
                    } else if guid == OVERLAY_BALANCED {
                        Some(PowerMode::Balanced)
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            let _ = FreeLibrary(lib);
            if let Some(mode) = res {
                return mode;
            }
        }

        if let Some(active) = native_active_power_scheme() {
            if active == GUID_SCHEME_POWER_SAVER {
                return PowerMode::PowerSaver;
            }
            if active == GUID_SCHEME_HIGH_PERF {
                return PowerMode::HighPerformance;
            }
            if active == GUID_SCHEME_BALANCED {
                return PowerMode::Balanced;
            }
        }
    }
    PowerMode::Balanced
}

pub fn set_power_mode(mode: PowerMode) -> bool {
    let overlay_guid = match mode {
        PowerMode::PowerSaver => OVERLAY_BETTER_BATTERY,
        PowerMode::Balanced => OVERLAY_BALANCED,
        PowerMode::HighPerformance => OVERLAY_MAX_PERF,
    };

    let overlay_ok = unsafe {
        if let Ok(lib) = LoadLibraryExW(w!("powrprof.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) {
            type SetOverlayFn = unsafe extern "system" fn(*const GUID) -> u32;
            let ok = if let Some(proc) = GetProcAddress(lib, s!("PowerSetActiveOverlayScheme")) {
                let func: SetOverlayFn = std::mem::transmute(proc);
                func(&overlay_guid) == 0
            } else {
                false
            };
            let _ = FreeLibrary(lib);
            ok
        } else {
            false
        }
    };

    if overlay_ok {
        return true;
    }

    let target_guid = match mode {
        PowerMode::PowerSaver => GUID_SCHEME_POWER_SAVER,
        PowerMode::Balanced => GUID_SCHEME_BALANCED,
        PowerMode::HighPerformance => GUID_SCHEME_HIGH_PERF,
    };
    if unsafe { PowerSetActiveScheme(HKEY::default(), Some(&target_guid)) } == ERROR_SUCCESS {
        return true;
    }

    let scheme = match mode {
        PowerMode::PowerSaver => SCHEME_POWER_SAVER,
        PowerMode::Balanced => SCHEME_BALANCED,
        PowerMode::HighPerformance => SCHEME_HIGH_PERF,
    };
    Command::new(sys32_exe("powercfg.exe"))
        .args(["/setactive", scheme])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn set_screen_timeout_dc_minutes(minutes: u32) -> bool {
    let secs = minutes.min(180).saturating_mul(60);
    if write_native_dc_value(&GUID_SUB_VIDEO, &GUID_VIDEOIDLE, secs) {
        return true;
    }
    let val = minutes.min(180).to_string();
    Command::new(sys32_exe("powercfg.exe"))
        .args(["/change", "monitor-timeout-dc", &val])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn set_sleep_timeout_dc_minutes(minutes: u32) -> bool {
    let secs = minutes.min(240).saturating_mul(60);
    if write_native_dc_value(&GUID_SUB_SLEEP, &GUID_STANDBYIDLE, secs) {
        return true;
    }
    let val = minutes.min(240).to_string();
    Command::new(sys32_exe("powercfg.exe"))
        .args(["/change", "standby-timeout-dc", &val])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn set_battery_saver_threshold(percent: u8) -> bool {
    let clamped = percent.min(100) as u32;
    if write_native_dc_value(&GUID_SUB_ENERGYSAVER, &GUID_ESBATTTHRESHOLD, clamped) {
        return true;
    }
    let val = percent.min(100).to_string();
    let ok = Command::new(sys32_exe("powercfg.exe"))
        .args([
            "/setdcvalueindex",
            "SCHEME_CURRENT",
            "SUB_ENERGYSAVER",
            "ESBATTTHRESHOLD",
            &val,
        ])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        let _ = Command::new(sys32_exe("powercfg.exe"))
            .args(["/setactive", "SCHEME_CURRENT"])
            .creation_flags(CREATE_NO_WINDOW.0)
            .status();
    }
    ok
}

pub fn get_battery_details() -> BatteryDetails {
    let mut status = SYSTEM_POWER_STATUS::default();
    let ok = unsafe { GetSystemPowerStatus(&mut status).is_ok() };
    let present = ok && is_battery_present(status.BatteryFlag, status.BatteryLifePercent);
    let percent = if present {
        status.BatteryLifePercent
    } else {
        100
    };
    let ac_online = ok && status.ACLineStatus == 1;
    let is_charging = ok && (status.ACLineStatus == 1 || (status.BatteryFlag & 8) != 0);
    let battery_saver = ok && (status.SystemStatusFlag & 1) != 0;
    let mut remaining_secs = if ok && !ac_online && status.BatteryLifeTime != u32::MAX {
        Some(status.BatteryLifeTime)
    } else {
        None
    };

    // Native <0.1ms battery telemetry via CallNtPowerInformation(SystemBatteryState)
    let mut power_rate_mw: Option<i32> = None;
    let mut remaining_capacity_mwh: Option<u32> = None;
    let mut max_capacity_mwh: Option<u32> = None;
    let mut time_to_full_secs: Option<u32> = None;
    if present {
        let mut sbs = SYSTEM_BATTERY_STATE::default();
        let nt_ok = unsafe {
            CallNtPowerInformation(
                SystemBatteryState,
                None,
                0,
                Some(&mut sbs as *mut SYSTEM_BATTERY_STATE as *mut core::ffi::c_void),
                std::mem::size_of::<SYSTEM_BATTERY_STATE>() as u32,
            ) == NTSTATUS(0)
        };
        if nt_ok && bool::from(sbs.BatteryPresent) {
            if sbs.MaxCapacity > 0 && sbs.MaxCapacity != u32::MAX {
                max_capacity_mwh = Some(sbs.MaxCapacity);
            }
            if sbs.RemainingCapacity > 0 && sbs.RemainingCapacity != u32::MAX {
                remaining_capacity_mwh = Some(sbs.RemainingCapacity);
            }
            // Rate is a signed i32 in mW; 0x80000000 (i32::MIN) means unknown
            let rate_signed = sbs.Rate as i32;
            if rate_signed != i32::MIN && rate_signed != 0 && rate_signed.abs() < 400_000 {
                power_rate_mw = Some(rate_signed);
            }
            if !ac_online
                && remaining_secs.is_none()
                && sbs.EstimatedTime > 0
                && sbs.EstimatedTime < 200_000
            {
                remaining_secs = Some(sbs.EstimatedTime);
            }
            if is_charging {
                if let (Some(max_c), Some(rem_c), Some(rate)) =
                    (max_capacity_mwh, remaining_capacity_mwh, power_rate_mw)
                {
                    if rate > 500 && max_c > rem_c {
                        let secs = (((max_c - rem_c) as f64 / rate as f64) * 3600.0).round() as u32;
                        if (60..86_400).contains(&secs) {
                            time_to_full_secs = Some(secs);
                        }
                    }
                }
            }
        }
    }

    let screen_timeout_dc_min = query_native_dc_value(&GUID_SUB_VIDEO, &GUID_VIDEOIDLE)
        .map(|s| s / 60)
        .unwrap_or(5);
    let sleep_timeout_dc_min = query_native_dc_value(&GUID_SUB_SLEEP, &GUID_STANDBYIDLE)
        .map(|s| s / 60)
        .unwrap_or(15);
    let battery_saver_threshold =
        query_native_dc_value(&GUID_SUB_ENERGYSAVER, &GUID_ESBATTTHRESHOLD)
            .map(|v| v.min(100) as u8)
            .unwrap_or(20);

    BatteryDetails {
        present,
        percent,
        is_charging,
        ac_online,
        battery_saver,
        remaining_secs,
        time_to_full_secs,
        power_rate_mw,
        remaining_capacity_mwh,
        max_capacity_mwh,
        power_mode: get_active_power_mode(),
        screen_timeout_dc_min,
        sleep_timeout_dc_min,
        battery_saver_threshold,
    }
}

pub(super) static KEEP_AWAKE_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Returns `true` while GlassShell's Keep Awake execution state is active.
pub fn is_awake_enabled() -> bool {
    KEEP_AWAKE_ACTIVE.load(Ordering::Relaxed)
}

/// Prevents system sleep and display turn-off with 0% CPU via `SetThreadExecutionState`.
pub fn set_awake_enabled(enabled: bool) {
    KEEP_AWAKE_ACTIVE.store(enabled, Ordering::Relaxed);
    unsafe {
        if enabled {
            SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
        } else {
            SetThreadExecutionState(ES_CONTINUOUS);
        }
    }
}

pub fn open_battery_settings() {
    shell_exec("open", "ms-settings:powersleep", "");
}

pub fn open_control_panel_power_options() {
    shell_exec("open", &sys32_exe("control.exe"), "powercfg.cpl");
}

pub fn open_battery_saver_settings() {
    shell_exec("open", "ms-settings:batterysaver", "");
}

pub fn generate_and_open_battery_report() -> Option<PathBuf> {
    let dir = AppConfig::local_data_dir();
    let _ = fs::create_dir_all(&dir);
    let out_path = dir.join("battery-report.html");
    let out_str = out_path.to_string_lossy().to_string();
    let ok = Command::new(sys32_exe("powercfg.exe"))
        .args(["/batteryreport", "/output", &out_str])
        .creation_flags(CREATE_NO_WINDOW.0)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok && out_path.exists() {
        shell_exec("open", &out_str, "");
        Some(out_path)
    } else {
        None
    }
}
