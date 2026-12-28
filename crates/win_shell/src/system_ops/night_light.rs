//! Night Light: the CloudStore blobs and the live gamma ramp.

use super::*;

pub(super) const NIGHT_LIGHT_STATE_SUBKEY: PCWSTR = w!(
    r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate"
);

pub(super) const NIGHT_LIGHT_SETTINGS_SUBKEY: PCWSTR = w!(
    r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.settings\windows.data.bluelightreduction.settings"
);

pub const NIGHT_LIGHT_MIN_KELVIN: u32 = 1200;

pub const NIGHT_LIGHT_MAX_KELVIN: u32 = 6500;

pub const NIGHT_LIGHT_DEFAULT_KELVIN: u32 = 3400;

/// Maps Night Light UI strength (`0.0` cool daylight .. `1.0` warmest) to Kelvin (`6500..=1200`).
pub fn night_light_strength_to_kelvin(strength: f32) -> u32 {
    let s = strength.clamp(0.0, 1.0);
    let span = (NIGHT_LIGHT_MAX_KELVIN - NIGHT_LIGHT_MIN_KELVIN) as f32;
    (NIGHT_LIGHT_MAX_KELVIN as f32 - s * span)
        .round()
        .clamp(NIGHT_LIGHT_MIN_KELVIN as f32, NIGHT_LIGHT_MAX_KELVIN as f32) as u32
}

/// Maps Kelvin (`1200..=6500`) to Night Light UI strength (`1.0` warmest .. `0.0` coolest).
pub fn night_light_kelvin_to_strength(kelvin: u32) -> f32 {
    let k = kelvin.clamp(NIGHT_LIGHT_MIN_KELVIN, NIGHT_LIGHT_MAX_KELVIN);
    let span = (NIGHT_LIGHT_MAX_KELVIN - NIGHT_LIGHT_MIN_KELVIN) as f32;
    ((NIGHT_LIGHT_MAX_KELVIN - k) as f32 / span).clamp(0.0, 1.0)
}

/// Locates `(len_idx, payload_start)` for the inner Bond `43 42 01 00` struct inside a CloudStore blob.
pub(super) fn find_cloudstore_inner_bond(data: &[u8]) -> Option<(usize, usize)> {
    // Prefer exact `[0x2A, 0x2B, 0x0E, <len>, 0x43, 0x42, 0x01, 0x00]` sequence
    if data.len() >= 23 {
        for i in 10..=data.len().saturating_sub(8) {
            if data[i] == 0x2A
                && data[i + 1] == 0x2B
                && data[i + 2] == 0x0E
                && data[i + 4] == 0x43
                && data[i + 5] == 0x42
                && data[i + 6] == 0x01
                && data[i + 7] == 0x00
            {
                return Some((i + 3, i + 8));
            }
        }
        // Fallback: second occurrence of `43 42 01 00` (after byte 12)
        for i in 12..=data.len().saturating_sub(4) {
            if data[i] == 0x43 && data[i + 1] == 0x42 && data[i + 2] == 0x01 && data[i + 3] == 0x00
            {
                return Some((i.saturating_sub(1), i + 4));
            }
        }
    }
    None
}

pub(super) static NIGHT_LIGHT_LOCK: Mutex<()> = Mutex::new(());

pub(super) fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(1_700_000_000)
}

pub(super) fn default_night_light_state_blob() -> Vec<u8> {
    let mut blob = vec![
        0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0x80, 0x80, 0x80, 0x80, 0x06,
        0x2A, 0x2B, 0x0E, 0x13, 0x43, 0x42, 0x01, 0x00, 0xD0, 0x0A, 0x02, 0xC6, 0x14, 0xB8, 0x9C,
        0xD2, 0xDF, 0xD2, 0x8E, 0xFB, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    bump_cloudstore_timestamp(&mut blob);
    blob
}

pub(super) fn default_night_light_settings_blob(kelvin: u32) -> Vec<u8> {
    let k = kelvin.clamp(NIGHT_LIGHT_MIN_KELVIN, NIGHT_LIGHT_MAX_KELVIN);
    let b0 = (((k & 0x3F) << 1) | 0x80) as u8;
    let b1 = ((k >> 6) & 0xFF) as u8;
    let mut blob = vec![
        0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0x80, 0x80, 0x80, 0x80, 0x06,
        0x2A, 0x2B, 0x0E, 0x1B, 0x43, 0x42, 0x01, 0x00, 0xCA, 0x14, 0x0E, 0x15, 0x00, 0xCA, 0x1E,
        0x0E, 0x07, 0x00, 0xCF, 0x28, b0, b1, 0xCA, 0x32, 0x00, 0xCA, 0x3C, 0x00, 0x00, 0x00,
    ];
    bump_cloudstore_timestamp(&mut blob);
    blob
}

pub(super) fn bump_cloudstore_timestamp(out: &mut [u8]) {
    // CloudStore outer header carries a 5-byte LEB128 Unix timestamp at bytes [10..15]
    // (bytes 10..13 have continuation bit 0x80 set; byte 14 has bit 0x80 clear).
    // Properly decode -> strictly increment (at least now_unix_secs) -> re-encode in-place
    // so bit 7 continuation flags are NEVER corrupted (which would cause Windows to reject the blob).
    if out.len() >= 15 && out[8] == 0x2A && out[9] == 0x06 {
        let mut span = 0usize;
        let mut cur_val: u64 = 0;
        let mut valid_varint = false;
        for i in 0..5 {
            let b = out[10 + i];
            cur_val |= ((b & 0x7F) as u64) << (i * 7);
            span = i + 1;
            if (b & 0x80) == 0 {
                valid_varint = true;
                break;
            }
        }
        if valid_varint && span >= 1 {
            let max_for_span = (1u64 << (span * 7)).saturating_sub(1);
            let now_ts = now_unix_secs().min(max_for_span);
            let mut next_val = cur_val.saturating_add(1).max(now_ts);
            if next_val > max_for_span {
                next_val = cur_val.saturating_add(1).min(max_for_span);
            }
            for i in 0..span {
                let mut byte = ((next_val >> (i * 7)) & 0x7F) as u8;
                if i + 1 < span {
                    byte |= 0x80;
                }
                out[10 + i] = byte;
            }
            return;
        }
    }

    // Fallback for minimal synthetic test blobs without CloudStore `2A 06` header
    for idx in 10..15 {
        if let Some(b) = out.get_mut(idx) {
            if *b != 0xFF {
                *b = b.wrapping_add(1);
                break;
            } else {
                *b = 0;
            }
        }
    }
}

/// Strictly increments the inner Bond `C6 14 <LEB128>` transition timestamp in-place
/// (preserving varint byte span so inner Bond length never shifts).
pub(super) fn bump_inner_transition_timestamp(out: &mut [u8], search_from: usize) {
    if out.len() < search_from + 4 {
        return;
    }
    for i in search_from..out.len().saturating_sub(3) {
        if out[i] == 0xC6 && out[i + 1] == 0x14 {
            let start = i + 2;
            let mut span = 0usize;
            let mut val: u64 = 0;
            let mut valid = false;
            for k in 0..9 {
                if start + k >= out.len() {
                    break;
                }
                let b = out[start + k];
                val |= ((b & 0x7F) as u64) << (k * 7);
                span = k + 1;
                if (b & 0x80) == 0 {
                    valid = true;
                    break;
                }
            }
            if valid && span >= 1 {
                let max_for_span = if span >= 9 {
                    u64::MAX >> 1
                } else {
                    (1u64 << (span * 7)).saturating_sub(1)
                };
                let next_val = val.saturating_add(1).min(max_for_span);
                for k in 0..span {
                    let mut byte = ((next_val >> (k * 7)) & 0x7F) as u8;
                    if k + 1 < span {
                        byte |= 0x80;
                    }
                    out[start + k] = byte;
                }
            }
            break;
        }
    }
}

pub fn parse_night_light_enabled(data: &[u8]) -> Option<bool> {
    if let Some((_, payload_start)) = find_cloudstore_inner_bond(data) {
        if payload_start + 2 <= data.len() {
            return Some(data[payload_start] == 0x10 && data[payload_start + 1] == 0x00);
        }
        return Some(false);
    }
    // Backwards-compatible fallback for minimal/synthetic blobs without Bond header
    if data.len() > 24 && data[18] == 0x15 {
        Some(true)
    } else if data.len() > 18 && data[18] == 0x13 {
        Some(false)
    } else {
        None
    }
}

pub fn set_night_light_blob(data: &[u8], desired_on: bool) -> Option<(Vec<u8>, bool)> {
    let currently_on = parse_night_light_enabled(data)?;
    if currently_on == desired_on {
        return Some((data.to_vec(), desired_on));
    }
    if let Some((len_idx, payload_start)) = find_cloudstore_inner_bond(data) {
        let mut out = if currently_on {
            if payload_start + 2 > data.len() {
                return None;
            }
            let mut v = Vec::with_capacity(data.len() - 2);
            v.extend_from_slice(&data[..payload_start]);
            v.extend_from_slice(&data[payload_start + 2..]);
            if let Some(lb) = v.get_mut(len_idx) {
                *lb = lb.saturating_sub(2);
            }
            v
        } else {
            let mut v = Vec::with_capacity(data.len() + 2);
            v.extend_from_slice(&data[..payload_start]);
            v.extend_from_slice(&[0x10, 0x00]);
            v.extend_from_slice(&data[payload_start..]);
            if let Some(lb) = v.get_mut(len_idx) {
                *lb = lb.saturating_add(2);
            }
            v
        };
        bump_cloudstore_timestamp(&mut out);
        bump_inner_transition_timestamp(&mut out, payload_start);
        return Some((out, desired_on));
    }

    // Legacy offset-18/23 path (unit tests & older synthetic blobs)
    let mut out = if currently_on {
        if data.len() < 25 {
            return None;
        }
        let mut v = Vec::with_capacity(data.len() - 2);
        v.extend_from_slice(&data[..23]);
        v.extend_from_slice(&data[25..]);
        v[18] = 0x13;
        v
    } else {
        if data.len() < 23 {
            return None;
        }
        let mut v = Vec::with_capacity(data.len() + 2);
        v.extend_from_slice(&data[..23]);
        v.extend_from_slice(&[0x10, 0x00]);
        v.extend_from_slice(&data[23..]);
        v[18] = 0x15;
        v
    };
    bump_cloudstore_timestamp(&mut out);
    Some((out, desired_on))
}

pub fn toggle_night_light_blob(data: &[u8]) -> Option<(Vec<u8>, bool)> {
    let currently_on = parse_night_light_enabled(data)?;
    set_night_light_blob(data, !currently_on)
}

/// Parses Kelvin temperature (`1200..=6500`) from a `bluelightreduction.settings` CloudStore blob.
pub fn parse_night_light_kelvin_blob(data: &[u8]) -> Option<u32> {
    if data.len() < 4 {
        return None;
    }
    for i in 0..=data.len().saturating_sub(4) {
        if data[i] == 0xCF && data[i + 1] == 0x28 {
            let b0 = data[i + 2];
            let b1 = data[i + 3];
            let kelvin = (((b0 & 0x7F) >> 1) as u32) | ((b1 as u32) << 6);
            if (800..=7000).contains(&kelvin) {
                return Some(kelvin.clamp(NIGHT_LIGHT_MIN_KELVIN, NIGHT_LIGHT_MAX_KELVIN));
            }
        }
    }
    None
}

/// Patches Kelvin temperature (`1200..=6500`) inside a `bluelightreduction.settings` CloudStore blob.
pub fn patch_night_light_kelvin_blob(data: &[u8], kelvin: u32) -> Option<Vec<u8>> {
    let k = kelvin.clamp(NIGHT_LIGHT_MIN_KELVIN, NIGHT_LIGHT_MAX_KELVIN);
    let b0 = (((k & 0x3F) << 1) | 0x80) as u8;
    let b1 = ((k >> 6) & 0xFF) as u8;

    let mut out = data.to_vec();
    // 1. Update existing `0xCF, 0x28, b0, b1` in place without shifting any other Bond fields
    for i in 0..=out.len().saturating_sub(4) {
        if out[i] == 0xCF && out[i + 1] == 0x28 {
            out[i + 2] = b0;
            out[i + 3] = b1;
            bump_cloudstore_timestamp(&mut out);
            return Some(out);
        }
    }
    // 2. If `0xCF, 0x28` is not yet present, insert right before trailing Bond terminators
    if let Some((len_idx, _)) = find_cloudstore_inner_bond(&out) {
        let mut insert_pos = out.len();
        while insert_pos > len_idx + 5 && out[insert_pos - 1] == 0x00 {
            insert_pos -= 1;
            if out.len() - insert_pos >= 2 {
                break;
            }
        }
        let mut v = Vec::with_capacity(out.len() + 4);
        v.extend_from_slice(&out[..insert_pos]);
        v.extend_from_slice(&[0xCF, 0x28, b0, b1]);
        v.extend_from_slice(&out[insert_pos..]);
        if let Some(lb) = v.get_mut(len_idx) {
            *lb = lb.saturating_add(4);
        }
        bump_cloudstore_timestamp(&mut v);
        return Some(v);
    }
    None
}

pub(super) fn read_cloudstore_data(subkey: PCWSTR) -> Option<Vec<u8>> {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey, 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut byte_len = 0u32;
        if RegQueryValueExW(hkey, w!("Data"), None, None, None, Some(&mut byte_len)).is_err()
            || byte_len == 0
            || byte_len > 4096
        {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u8; byte_len as usize];
        let ok = RegQueryValueExW(
            hkey,
            w!("Data"),
            None,
            None,
            Some(buf.as_mut_ptr()),
            Some(&mut byte_len),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok {
            buf.truncate(byte_len as usize);
            Some(buf)
        } else {
            None
        }
    }
}

pub(super) fn write_cloudstore_data(subkey: PCWSTR, data: &[u8]) -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        let mut disp = Default::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            Some(&mut disp),
        )
        .is_err()
        {
            return false;
        }
        let wrote = RegSetValueExW(hkey, w!("Data"), 0, REG_BINARY, Some(data)).is_ok();
        if wrote {
            let _ = RegFlushKey(hkey);
        }
        let _ = RegCloseKey(hkey);
        wrote
    }
}

/// Returns `true` if Windows Night Light is available (all Windows 10 1809+ and Windows 11 builds).
pub fn is_night_light_supported() -> bool {
    get_windows_build_number() >= MIN_SUPPORTED_WINDOWS_BUILD
}

/// Reads Windows Night Light state from CloudStore registry (`Some(true/false)`, or `None` if unavailable).
pub fn is_night_light_enabled() -> Option<bool> {
    let _guard = NIGHT_LIGHT_LOCK.lock().ok();
    let buf = read_cloudstore_data(NIGHT_LIGHT_STATE_SUBKEY)?;
    parse_night_light_enabled(&buf)
}

pub(super) fn set_night_light_enabled_locked(desired_on: bool) -> Option<bool> {
    if desired_on && read_cloudstore_data(NIGHT_LIGHT_SETTINGS_SUBKEY).is_none() {
        let default_settings = default_night_light_settings_blob(NIGHT_LIGHT_DEFAULT_KELVIN);
        let _ = write_cloudstore_data(NIGHT_LIGHT_SETTINGS_SUBKEY, &default_settings);
    }
    let buf = read_cloudstore_data(NIGHT_LIGHT_STATE_SUBKEY)
        .unwrap_or_else(default_night_light_state_blob);
    let (updated, next_state) = set_night_light_blob(&buf, desired_on)?;
    if write_cloudstore_data(NIGHT_LIGHT_STATE_SUBKEY, &updated) {
        Some(next_state)
    } else {
        None
    }
}

/// Sets Windows Night Light ON/OFF directly in CloudStore registry. Returns `Some(new_state)` on success.
pub fn set_night_light_enabled(desired_on: bool) -> Option<bool> {
    if crate::package::blocks_registry_write("Night light") {
        return None;
    }
    let res = {
        let _guard = NIGHT_LIGHT_LOCK.lock().ok();
        set_night_light_enabled_locked(desired_on)
    }?;
    if res {
        let (_, k) = get_night_light_strength();
        let _ = apply_live_night_light_warmth(true, k);
    } else {
        restore_all_display_gamma_ramps();
    }
    Some(res)
}

/// Toggles Windows Night Light directly in CloudStore registry. Returns `Some(new_state)` on success.
pub fn toggle_night_light() -> Option<bool> {
    if crate::package::blocks_registry_write("Night light") {
        return None;
    }
    let next_state = {
        let _guard = NIGHT_LIGHT_LOCK.lock().ok();
        let buf = read_cloudstore_data(NIGHT_LIGHT_STATE_SUBKEY)
            .unwrap_or_else(default_night_light_state_blob);
        let (updated, next_state) = toggle_night_light_blob(&buf)?;
        if write_cloudstore_data(NIGHT_LIGHT_STATE_SUBKEY, &updated) {
            Some(next_state)
        } else {
            None
        }
    }?;
    let (_, kelvin) = get_night_light_strength();
    let _ = apply_live_night_light_warmth(next_state, kelvin);
    Some(next_state)
}

/// Reads Windows Night Light strength (`0.0`..=`1.0`) and Kelvin temperature (`1200..=6500`).
pub fn get_night_light_strength() -> (f32, u32) {
    let _guard = NIGHT_LIGHT_LOCK.lock().ok();
    let kelvin = read_cloudstore_data(NIGHT_LIGHT_SETTINGS_SUBKEY)
        .and_then(|buf| parse_night_light_kelvin_blob(&buf))
        .unwrap_or(NIGHT_LIGHT_DEFAULT_KELVIN);
    (night_light_kelvin_to_strength(kelvin), kelvin)
}

/// Updates Windows Night Light strength (`0.0`..=`1.0`) directly in CloudStore `settings`.
pub fn set_night_light_strength(strength: f32) -> bool {
    set_night_light_strength_live(strength, false)
}

pub(super) static LAST_CLOUDSTORE_NL_FLUSH: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// Updates Windows Night Light strength (`0.0`..=`1.0`) atomically in CloudStore `settings`,
/// optionally enabling Night Light immediately and applying a live reversible gamma-ramp warmth
/// so color temperature changes appear instantaneously even when Windows CloudStore lags.
pub fn set_night_light_strength_live(strength: f32, ensure_enabled: bool) -> bool {
    if crate::package::blocks_registry_write("Night light strength") {
        return false;
    }
    let kelvin = night_light_strength_to_kelvin(strength);
    let _ = apply_live_night_light_warmth(ensure_enabled || kelvin < 6450, kelvin);
    // Debounce CloudStore registry writes (~45 ms) while gamma ramp stays instantaneous.
    let skip_reg = if !ensure_enabled {
        if let Ok(mut last) = LAST_CLOUDSTORE_NL_FLUSH.lock() {
            let now = std::time::Instant::now();
            if last
                .map(|t| now.duration_since(t) < std::time::Duration::from_millis(45))
                .unwrap_or(false)
            {
                true
            } else {
                *last = Some(now);
                false
            }
        } else {
            false
        }
    } else {
        if let Ok(mut last) = LAST_CLOUDSTORE_NL_FLUSH.lock() {
            *last = Some(std::time::Instant::now());
        }
        false
    };
    if skip_reg {
        return true;
    }
    let _guard = NIGHT_LIGHT_LOCK.lock().ok();
    let updated = match read_cloudstore_data(NIGHT_LIGHT_SETTINGS_SUBKEY) {
        Some(buf) => match patch_night_light_kelvin_blob(&buf, kelvin) {
            Some(v) => v,
            None => default_night_light_settings_blob(kelvin),
        },
        None => default_night_light_settings_blob(kelvin),
    };
    let wrote_settings = write_cloudstore_data(NIGHT_LIGHT_SETTINGS_SUBKEY, &updated);
    if ensure_enabled {
        let cur_on = read_cloudstore_data(NIGHT_LIGHT_STATE_SUBKEY)
            .and_then(|b| parse_night_light_enabled(&b))
            .unwrap_or(false);
        if !cur_on {
            let _ = set_night_light_enabled_locked(true);
        }
    }
    wrote_settings
}

pub(super) type GammaRamp = [[u16; 256]; 3];

/// Values in one gamma ramp: red, green and blue, 256 each.
pub(crate) const GAMMA_RAMP_LEN: usize = 3 * 256;

pub(super) type GetDeviceGammaRampFn =
    unsafe extern "system" fn(windows::Win32::Graphics::Gdi::HDC, *mut GammaRamp) -> i32;
type SetDeviceGammaRampFn =
    unsafe extern "system" fn(windows::Win32::Graphics::Gdi::HDC, *const GammaRamp) -> i32;

pub(super) struct GammaApi {
    get: GetDeviceGammaRampFn,
    set: SetDeviceGammaRampFn,
}

pub(super) static GAMMA_API: OnceLock<Option<GammaApi>> = OnceLock::new();

pub(super) static GAMMA_STATE: Mutex<GammaManager> = Mutex::new(GammaManager {
    originals: Vec::new(),
    active: false,
});

pub(super) struct GammaManager {
    pub(super) originals: Vec<(String, GammaRamp)>,
    pub(super) active: bool,
}

pub(super) struct OwnedDisplayDc(windows::Win32::Graphics::Gdi::HDC);

impl Drop for OwnedDisplayDc {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` was created via `CreateDCW` and is owned exclusively by this guard.
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::DeleteDC(self.0);
            }
        }
    }
}

pub(super) fn load_gamma_api() -> Option<&'static GammaApi> {
    GAMMA_API
        .get_or_init(|| unsafe {
            let hmod = GetModuleHandleW(w!("gdi32.dll")).ok().or_else(|| {
                LoadLibraryExW(w!("gdi32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()
            })?;
            let get_p = GetProcAddress(hmod, s!("GetDeviceGammaRamp"))?;
            let set_p = GetProcAddress(hmod, s!("SetDeviceGammaRamp"))?;
            // SAFETY: Verified gdi32.dll exports with matching stdcall ABI signatures.
            Some(GammaApi {
                get: std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    GetDeviceGammaRampFn,
                >(get_p),
                set: std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    SetDeviceGammaRampFn,
                >(set_p),
            })
        })
        .as_ref()
}

pub(super) fn identity_gamma_ramp() -> GammaRamp {
    let mut ramp = [[0u16; 256]; 3];
    for i in 0..256 {
        let v = (i as u32 * 257) as u16;
        ramp[0][i] = v;
        ramp[1][i] = v;
        ramp[2][i] = v;
    }
    ramp
}

/// Converts a color temperature (`1200..=6500` K) to normalized `(r, g, b)` gains.
/// Returns exact `(1.0, 1.0, 1.0)` at `6500K`.
pub fn kelvin_to_rgb_gain(kelvin: u32) -> (f32, f32, f32) {
    let k = kelvin.clamp(NIGHT_LIGHT_MIN_KELVIN, NIGHT_LIGHT_MAX_KELVIN) as f32;
    if k >= 6499.0 {
        return (1.0, 1.0, 1.0);
    }
    let t = (k / 100.0).clamp(10.0, 66.0);
    let r = 1.0_f32;
    let g = ((99.470_8 * t.ln() - 161.119_57) / 255.0).clamp(0.28, 1.0);
    let b = if t <= 19.0 {
        0.0
    } else {
        ((138.517_73 * (t - 10.0).ln() - 305.044_8) / 255.0).clamp(0.0, 1.0)
    };
    // Subtle blend toward linear 6500K endpoint so 6400K->6500K has zero visual step.
    let edge = ((6500.0 - k) / 400.0).clamp(0.0, 1.0);
    (r, 1.0 + (g - 1.0) * edge, 1.0 + (b - 1.0) * edge)
}

/// Applies `(r, g, b)` gains to a base 256-entry gamma ramp while guaranteeing monotonicity.
pub fn compose_gamma_ramp(base: &GammaRamp, gains: (f32, f32, f32)) -> GammaRamp {
    let gs = [
        gains.0.clamp(0.0, 1.0),
        gains.1.clamp(0.0, 1.0),
        gains.2.clamp(0.0, 1.0),
    ];
    let mut out = [[0u16; 256]; 3];
    for ch in 0..3 {
        let mut prev = 0u16;
        for i in 0..256 {
            let scaled = (base[ch][i] as f32 * gs[ch]).round().clamp(0.0, 65535.0) as u16;
            let mono = scaled.max(prev);
            out[ch][i] = mono;
            prev = mono;
        }
    }
    out
}

pub(super) unsafe extern "system" fn collect_gamma_monitor_names_proc(
    hmon: windows::Win32::Graphics::Gdi::HMONITOR,
    _hdc: windows::Win32::Graphics::Gdi::HDC,
    _rc: *mut windows::Win32::Foundation::RECT,
    lparam: LPARAM,
) -> windows::Win32::Foundation::BOOL {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if lparam.0 != 0 && !hmon.is_invalid() {
            let mut info = windows::Win32::Graphics::Gdi::MONITORINFOEXW::default();
            info.monitorInfo.cbSize =
                std::mem::size_of::<windows::Win32::Graphics::Gdi::MONITORINFOEXW>() as u32;
            if windows::Win32::Graphics::Gdi::GetMonitorInfoW(
                hmon,
                &mut info as *mut _ as *mut windows::Win32::Graphics::Gdi::MONITORINFO,
            )
            .as_bool()
            {
                let end = info
                    .szDevice
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.szDevice.len());
                let name = String::from_utf16_lossy(&info.szDevice[..end]);
                if !name.is_empty() {
                    // SAFETY: `lparam` points to stack-owned `Vec<String>` in `active_display_device_names`.
                    let names = &mut *(lparam.0 as *mut Vec<String>);
                    if !names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                        names.push(name);
                    }
                }
            }
        }
        windows::Win32::Foundation::BOOL(1)
    }))
    .unwrap_or(windows::Win32::Foundation::BOOL(0))
}

pub(super) fn active_display_device_names() -> Vec<String> {
    let mut names = Vec::new();
    unsafe {
        let _ = windows::Win32::Graphics::Gdi::EnumDisplayMonitors(
            windows::Win32::Graphics::Gdi::HDC::default(),
            None,
            Some(collect_gamma_monitor_names_proc),
            LPARAM(&mut names as *mut Vec<String> as isize),
        );
    }
    names
}

pub(super) fn open_display_dc(device_name: &str) -> Option<OwnedDisplayDc> {
    let wide: Vec<u16> = OsStr::new(device_name)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is null-terminated and lives across `CreateDCW`.
    let hdc = unsafe {
        windows::Win32::Graphics::Gdi::CreateDCW(w!("DISPLAY"), PCWSTR(wide.as_ptr()), None, None)
    };
    if hdc.is_invalid() {
        None
    } else {
        Some(OwnedDisplayDc(hdc))
    }
}

/// Applies real-time reversible display gamma warmth across all active monitors.
/// Restores original display gamma ramps when `enable == false` or `kelvin >= 6450`.
pub fn apply_live_night_light_warmth(enable: bool, kelvin: u32) -> bool {
    if !enable || kelvin >= 6450 {
        restore_all_display_gamma_ramps();
        return true;
    }
    let Some(api) = load_gamma_api() else {
        return false;
    };
    let gains = kelvin_to_rgb_gain(kelvin);
    let devices = active_display_device_names();
    if devices.is_empty() {
        return false;
    }
    let Ok(mut mgr) = GAMMA_STATE.lock() else {
        return false;
    };
    let mut any_ok = false;
    let known = mgr.originals.len();
    for dev in devices {
        let Some(dc) = open_display_dc(&dev) else {
            continue;
        };
        let base = if let Some((_, saved)) = mgr
            .originals
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(&dev))
        {
            *saved
        } else {
            let mut captured = identity_gamma_ramp();
            // SAFETY: Valid display DC and properly aligned stack `GammaRamp`.
            let got = unsafe { (api.get)(dc.0, &mut captured) };
            let saved = if got != 0 {
                captured
            } else {
                identity_gamma_ramp()
            };
            mgr.originals.push((dev.clone(), saved));
            saved
        };
        let target = compose_gamma_ramp(&base, gains);
        // SAFETY: Valid display DC and properly aligned stack `GammaRamp`.
        if unsafe { (api.set)(dc.0, &target) } != 0 {
            any_ok = true;
            mgr.active = true;
        }
    }
    let to_save = (mgr.originals.len() != known).then(|| {
        mgr.originals
            .iter()
            .map(|(dev, ramp)| (dev.clone(), ramp.concat()))
            .collect::<Vec<_>>()
    });
    drop(mgr);
    if let Some(ramps) = to_save {
        crate::watchdog::update_recovery_gamma_ramps(ramps);
    }
    any_ok
}

/// Writes ramps saved in a recovery file. Used after a crash, when `GAMMA_STATE` is empty.
pub(crate) fn write_display_gamma_ramps(ramps: &[(String, Vec<u16>)]) {
    if ramps.is_empty() {
        return;
    }
    let Some(api) = load_gamma_api() else {
        glass_core::logging::log_msg(
            glass_core::LogLevel::Warn,
            "night_light",
            "Gamma API is missing",
        );
        return;
    };
    for (dev, values) in ramps {
        if values.len() != GAMMA_RAMP_LEN {
            continue;
        }
        let mut ramp = identity_gamma_ramp();
        for (i, value) in values.iter().enumerate() {
            ramp[i / 256][i % 256] = *value;
        }
        // SAFETY: Valid display DC and properly aligned stack `GammaRamp`.
        let ok = open_display_dc(dev).is_some_and(|dc| unsafe { (api.set)(dc.0, &ramp) } != 0);
        if !ok {
            glass_core::logging::log_msg(
                glass_core::LogLevel::Warn,
                "night_light",
                &format!("Gamma of {dev} was not restored"),
            );
        }
    }
}

/// Restores all saved original display gamma ramps immediately (safe for panic/exit/emergency hooks).
pub fn restore_all_display_gamma_ramps() {
    let saved = {
        // Also runs in the panic hook, where this thread may already hold the lock.
        let mut mgr = match GAMMA_STATE.try_lock() {
            Ok(mgr) => mgr,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return,
        };
        if !mgr.active && mgr.originals.is_empty() {
            return;
        }
        mgr.active = false;
        std::mem::take(&mut mgr.originals)
    };
    let Some(api) = load_gamma_api() else {
        return;
    };
    for (dev, ramp) in saved {
        if let Some(dc) = open_display_dc(&dev) {
            // SAFETY: Valid display DC and properly aligned stack `GammaRamp`.
            unsafe {
                let _ = (api.set)(dc.0, &ramp);
            }
        }
    }
    crate::watchdog::update_recovery_gamma_ramps(Vec::new());
}
