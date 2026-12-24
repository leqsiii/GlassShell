//! Native Windows Wallpaper Studio engine (`IDesktopWallpaper` COM + `SystemParametersInfoW`
//! fallback), offline WIC pre-rendered effects (`Dim/Vignette` & `Focus Blur`), bounded 16:9
//! thumbnail/hero decoding, dominant-accent extraction, readability analysis, safe custom import,
//! and deterministic slideshow scheduling.
//!
//! Safety & hygiene guarantees:
//! - Zero external crates, zero DLL injection, zero admin rights, zero `HKLM` writes.
//! - Zero production `.unwrap()` / `.expect()`.
//! - Proper `ComApartmentGuard` and RAII `CoTaskMemStr` / `HKEY` cleanup on all paths.
//! - Original wallpaper files are never mutated; FX outputs live strictly in
//!   `Data/Cache/wallpaper_fx/` with bounded size/count caps and symlink-safe cleanup.

use crate::appbar::enumerate_monitors;
use crate::com_guard::ComApartmentGuard;
use crate::ocr::is_safe_local_preview_path;
use glass_core::paths;
use glass_core::{
    wcag_relative_luminance, AccentPalette, WallpaperConfig, WallpaperFit, WallpaperMode,
};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, RECT};
use windows::Win32::Graphics::Gdi::{SetSysColors, COLOR_DESKTOP};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR,
    GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand, WICRect,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, CLSCTX_INPROC_SERVER, STGM_CREATE, STGM_READ,
    STGM_WRITE,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_READ, KEY_WRITE, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Shell::{
    DesktopWallpaper, FileOpenDialog, IDesktopWallpaper, IFileOpenDialog, SHCreateStreamOnFileW,
    DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH,
    DWPOS_TILE, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
    SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETDESKWALLPAPER,
    SPI_SETDESKWALLPAPER,
};

pub const WALLPAPER_THUMB_W: u32 = 280;
pub const WALLPAPER_THUMB_H: u32 = 158;
pub const WALLPAPER_HERO_W: u32 = 560;
pub const WALLPAPER_HERO_H: u32 = 315;
pub const MAX_WALLPAPER_IMPORT_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_WALLPAPER_SOURCE_EDGE: u32 = 8192;
pub const MIN_WALLPAPER_SOURCE_EDGE: u32 = 16;
const MAX_FX_CACHE_FILES: usize = 16;
const MAX_FX_CACHE_BYTES: u64 = 48 * 1024 * 1024;
const MAX_THUMB_CACHE_FILES: usize = 96;
const MAX_FX_BLUR_LONG_EDGE: u32 = 2560;
const MAX_FX_DIM_LONG_EDGE: u32 = 3840;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallpaperSource {
    BundledPack,
    CustomImport,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallpaperCatalogItem {
    pub path: PathBuf,
    pub display_name: String,
    pub source: WallpaperSource,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallpaperMonitorInfo {
    pub device_id: String,
    /// Number of the monitor in `enumerate_monitors` order, the same as in the other settings.
    pub number: usize,
    pub is_primary: bool,
    pub width: i32,
    pub height: i32,
    pub current_wallpaper: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentWallpaperState {
    pub wallpaper_path: String,
    pub solid_color: [u8; 3],
    pub fit: WallpaperFit,
    pub per_monitor: Vec<(String, String)>,
}

impl Default for CurrentWallpaperState {
    fn default() -> Self {
        Self {
            wallpaper_path: String::new(),
            solid_color: [26, 26, 28],
            fit: WallpaperFit::Fill,
            per_monitor: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WallpaperReadability {
    HighContrast,
    BrightConsiderDim,
    DarkConsiderLight,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallpaperColorAnalysis {
    pub dominant_accent: [u8; 3],
    pub avg_luminance: f32,
    pub ui_luminance: f32,
}

impl Default for WallpaperColorAnalysis {
    fn default() -> Self {
        Self {
            dominant_accent: [5, 107, 242],
            avg_luminance: 0.25,
            ui_luminance: 0.25,
        }
    }
}

// ── RAII Guards ─────────────────────────────────────────────────────────────────────────────

struct CoTaskMemStr(PWSTR);

impl CoTaskMemStr {
    fn to_string_lossy(&self) -> String {
        if self.0.is_null() {
            return String::new();
        }
        // SAFETY: `self.0` was returned by a COM API as a NUL-terminated UTF-16 string allocated
        // with `CoTaskMemAlloc`, and remains valid until `Drop` calls `CoTaskMemFree`.
        unsafe { self.0.to_string().unwrap_or_default() }
    }
}

impl Drop for CoTaskMemStr {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Matches allocation from COM `CoTaskMemAlloc`.
            unsafe {
                CoTaskMemFree(Some(self.0.as_ptr() as *const _));
            }
            self.0 = PWSTR::null();
        }
    }
}

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Valid owned `HKEY` opened by `RegOpenKeyExW`.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
            self.0 = HKEY::default();
        }
    }
}

fn to_wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn read_hkcu_string(subkey: &str, value_name: &str) -> Option<String> {
    let sub_w = to_wide_z(subkey);
    let val_w = to_wide_z(value_name);
    let mut hkey = HKEY::default();
    // SAFETY: NUL-terminated UTF-16 registry subkey; guard closes handle on return.
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
    };
    if opened.is_err() || hkey.is_invalid() {
        return None;
    }
    let _guard = RegKeyGuard(hkey);
    let mut byte_len: u32 = 0;
    let mut kind = REG_VALUE_TYPE::default();
    let q1 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut byte_len),
        )
    };
    if q1.is_err() || byte_len == 0 || byte_len > 64 * 1024 {
        return None;
    }
    let mut buf = vec![0u16; (byte_len as usize).div_ceil(2) + 1];
    let mut actual_bytes = (buf.len() * 2) as u32;
    let q2 = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut actual_bytes),
        )
    };
    if q2.is_err() {
        return None;
    }
    let u16_len = (actual_bytes as usize / 2).min(buf.len());
    let end = buf[..u16_len]
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(u16_len);
    Some(String::from_utf16_lossy(&buf[..end]))
}

fn write_hkcu_string(subkey: &str, value_name: &str, data: &str) -> Result<(), String> {
    if crate::package::blocks_registry_write(value_name) {
        return Err(format!("The Store package cannot write {value_name}"));
    }
    let sub_w = to_wide_z(subkey);
    let val_w = to_wide_z(value_name);
    let data_w = to_wide_z(data);
    let mut hkey = HKEY::default();
    // SAFETY: Writes strictly to documented per-user `HKCU` keys (never `HKLM`).
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            0,
            KEY_WRITE,
            &mut hkey,
        )
    };
    if opened.is_err() || hkey.is_invalid() {
        return Err(format!("Failed to open HKCU\\{subkey}"));
    }
    let _guard = RegKeyGuard(hkey);
    let bytes_len = data_w
        .len()
        .checked_mul(std::mem::size_of::<u16>())
        .ok_or_else(|| "Registry string too large".to_string())?;
    let bytes = unsafe { std::slice::from_raw_parts(data_w.as_ptr() as *const u8, bytes_len) };
    unsafe {
        RegSetValueExW(hkey, PCWSTR(val_w.as_ptr()), 0, REG_SZ, Some(bytes))
            .ok()
            .map_err(|e| format!("RegSetValueExW({value_name}) failed: {e}"))?;
    }
    Ok(())
}

fn parse_rgb_triplet_str(raw: &str) -> Option<[u8; 3]> {
    let mut parts = raw.split_whitespace();
    let r = parts.next()?.parse::<u8>().ok()?;
    let g = parts.next()?.parse::<u8>().ok()?;
    let b = parts.next()?.parse::<u8>().ok()?;
    Some([r, g, b])
}

fn colorref_to_rgb(c: COLORREF) -> [u8; 3] {
    let v = c.0;
    [
        (v & 0xFF) as u8,
        ((v >> 8) & 0xFF) as u8,
        ((v >> 16) & 0xFF) as u8,
    ]
}

fn rgb_to_colorref(rgb: [u8; 3]) -> COLORREF {
    COLORREF((rgb[0] as u32) | ((rgb[1] as u32) << 8) | ((rgb[2] as u32) << 16))
}

// ── Position Mapping ────────────────────────────────────────────────────────────────────────

pub const fn fit_to_dwpos(fit: WallpaperFit) -> DESKTOP_WALLPAPER_POSITION {
    match fit {
        WallpaperFit::Fill => DWPOS_FILL,
        WallpaperFit::Fit => DWPOS_FIT,
        WallpaperFit::Stretch => DWPOS_STRETCH,
        WallpaperFit::Tile => DWPOS_TILE,
        WallpaperFit::Center => DWPOS_CENTER,
        WallpaperFit::Span => DWPOS_SPAN,
    }
}

pub const fn dwpos_to_fit(pos: DESKTOP_WALLPAPER_POSITION) -> WallpaperFit {
    if pos.0 == DWPOS_FIT.0 {
        WallpaperFit::Fit
    } else if pos.0 == DWPOS_STRETCH.0 {
        WallpaperFit::Stretch
    } else if pos.0 == DWPOS_TILE.0 {
        WallpaperFit::Tile
    } else if pos.0 == DWPOS_CENTER.0 {
        WallpaperFit::Center
    } else if pos.0 == DWPOS_SPAN.0 {
        WallpaperFit::Span
    } else {
        WallpaperFit::Fill
    }
}

fn create_desktop_wallpaper() -> Option<IDesktopWallpaper> {
    let _com = ComApartmentGuard::ensure_any().ok()?;
    // SAFETY: `DesktopWallpaper` is the documented Windows 8+ CLSID for `IDesktopWallpaper`.
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).ok() }
}

// ── Monitor Enumeration & Current Wallpaper Detection ───────────────────────────────────────

pub fn enumerate_wallpaper_monitors() -> Vec<WallpaperMonitorInfo> {
    let base_mons = enumerate_monitors();
    let _com = ComApartmentGuard::ensure_any().ok();
    let mut out = Vec::new();
    if let Some(dw) = create_desktop_wallpaper() {
        // SAFETY: Valid COM pointer returned by `CoCreateInstance`. All returned `PWSTR`s are
        // wrapped immediately in `CoTaskMemStr` so `CoTaskMemFree` always runs.
        unsafe {
            if let Ok(count) = dw.GetMonitorDevicePathCount() {
                for idx in 0..count {
                    let Ok(id_raw) = dw.GetMonitorDevicePathAt(idx) else {
                        continue;
                    };
                    let id_guard = CoTaskMemStr(id_raw);
                    let device_id = id_guard.to_string_lossy();
                    let rect: RECT = dw.GetMonitorRECT(id_raw).unwrap_or_default();
                    let width = (rect.right - rect.left).abs();
                    let height = (rect.bottom - rect.top).abs();
                    let base = base_mons.iter().position(|m| {
                        m.rect.left == rect.left
                            && m.rect.top == rect.top
                            && m.rect.right == rect.right
                            && m.rect.bottom == rect.bottom
                    });
                    let is_primary = base.map_or(idx == 0, |i| base_mons[i].is_primary);
                    let cur_wp = dw
                        .GetWallpaper(id_raw)
                        .ok()
                        .map(|p| CoTaskMemStr(p).to_string_lossy())
                        .unwrap_or_default();
                    out.push(WallpaperMonitorInfo {
                        device_id,
                        number: base.unwrap_or(idx as usize) + 1,
                        is_primary,
                        width,
                        height,
                        current_wallpaper: cur_wp,
                    });
                }
            }
        }
    }
    out.sort_by_key(|m| m.number);
    if out.is_empty() {
        for (idx, m) in base_mons.iter().enumerate() {
            out.push(WallpaperMonitorInfo {
                device_id: String::new(),
                number: idx + 1,
                is_primary: m.is_primary,
                width: (m.rect.right - m.rect.left).abs(),
                height: (m.rect.bottom - m.rect.top).abs(),
                current_wallpaper: String::new(),
            });
        }
    }
    out
}

pub fn get_current_windows_wallpaper() -> CurrentWallpaperState {
    let mut state = CurrentWallpaperState::default();
    let _com = ComApartmentGuard::ensure_any().ok();

    if let Some(dw) = create_desktop_wallpaper() {
        // SAFETY: Valid COM pointer; returned strings freed via `CoTaskMemStr`.
        unsafe {
            if let Ok(pos) = dw.GetPosition() {
                state.fit = dwpos_to_fit(pos);
            }
            if let Ok(col) = dw.GetBackgroundColor() {
                state.solid_color = colorref_to_rgb(col);
            }
            if let Ok(count) = dw.GetMonitorDevicePathCount() {
                for idx in 0..count {
                    if let Ok(id_raw) = dw.GetMonitorDevicePathAt(idx) {
                        let id_s = CoTaskMemStr(id_raw).to_string_lossy();
                        let id_w = to_wide_z(&id_s);
                        let wp_s = dw
                            .GetWallpaper(PCWSTR::from_raw(id_w.as_ptr()))
                            .ok()
                            .map(|p| CoTaskMemStr(p).to_string_lossy())
                            .unwrap_or_default();
                        if state.wallpaper_path.is_empty() && !wp_s.is_empty() {
                            state.wallpaper_path = wp_s.clone();
                        }
                        state.per_monitor.push((id_s, wp_s));
                    }
                }
            }
            if state.wallpaper_path.is_empty() {
                if let Ok(raw) = dw.GetWallpaper(PCWSTR::null()) {
                    state.wallpaper_path = CoTaskMemStr(raw).to_string_lossy();
                }
            }
            return state;
        }
    }

    // Fallback via documented SystemParametersInfoW + HKCU Desktop keys.
    let mut buf = vec![0u16; 1024];
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut _),
            Default::default(),
        )
    };
    if ok.is_ok() {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        state.wallpaper_path = String::from_utf16_lossy(&buf[..end]);
    }
    let style = read_hkcu_string(r"Control Panel\Desktop", "WallpaperStyle").unwrap_or_default();
    let tile = read_hkcu_string(r"Control Panel\Desktop", "TileWallpaper").unwrap_or_default();
    state.fit = WallpaperFit::from_registry_style_and_tile(&style, &tile);
    if let Some(bg) = read_hkcu_string(r"Control Panel\Colors", "Background") {
        if let Some(rgb) = parse_rgb_triplet_str(&bg) {
            state.solid_color = rgb;
        }
    }
    state
}

// ── Native Wallpaper Application ────────────────────────────────────────────────────────────

pub fn apply_wallpaper_picture(
    path: &Path,
    monitor_id: Option<&str>,
    fit: WallpaperFit,
) -> Result<(), String> {
    if !is_safe_local_preview_path(path) {
        return Err("Unsafe or non-local wallpaper path rejected".into());
    }
    let meta = fs::symlink_metadata(path).map_err(|e| format!("Cannot read wallpaper: {e}"))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("Wallpaper path must be a regular local file".into());
    }

    // The system call takes the fit from the registry, which the Store package cannot write.
    if monitor_id.is_none_or(str::is_empty) && !crate::package::is_packaged() {
        // The system call starts the fade about 300 ms sooner than `IDesktopWallpaper`.
        expect_wallpaper(path);
        match set_wallpaper_on_all_monitors(path, fit) {
            Ok(()) => return Ok(()),
            Err(e) => glass_core::logging::log_msg(
                glass_core::config::LogLevel::Warn,
                "wallpaper",
                &format!("{e}; trying IDesktopWallpaper"),
            ),
        }
    }

    let _com = ComApartmentGuard::ensure_any().ok();
    let path_h = HSTRING::from(path.as_os_str());
    let set = create_desktop_wallpaper()
        .ok_or_else(|| "IDesktopWallpaper is not available".to_string())
        .and_then(|dw| {
            let mon_w = monitor_id.filter(|s| !s.is_empty()).map(to_wide_z);
            let mon_ptr = match &mon_w {
                Some(w) => PCWSTR(w.as_ptr()),
                None => PCWSTR::null(),
            };
            // SAFETY: Valid COM pointer and NUL-terminated UTF-16 path buffers live for the call.
            unsafe {
                if let Err(e) = dw.SetPosition(fit_to_dwpos(fit)) {
                    glass_core::logging::log_msg(
                        glass_core::config::LogLevel::Warn,
                        "wallpaper",
                        &format!("SetPosition failed: {e}"),
                    );
                }
                dw.SetWallpaper(mon_ptr, &path_h)
            }
            .map_err(|e| format!("SetWallpaper failed: {e}"))
        });
    if set.is_err() {
        if let Ok(mut just_set) = JUST_SET.lock() {
            *just_set = None;
        }
    }
    set
}

/// Documented HKCU WallpaperStyle/TileWallpaper + SPI_SETDESKWALLPAPER.
fn set_wallpaper_on_all_monitors(path: &Path, fit: WallpaperFit) -> Result<(), String> {
    let (style, tile) = fit.registry_style_and_tile();
    write_hkcu_string(r"Control Panel\Desktop", "WallpaperStyle", style)?;
    write_hkcu_string(r"Control Panel\Desktop", "TileWallpaper", tile)?;
    let path_w = to_wide_z(&path.to_string_lossy());
    // SAFETY: `path_w` is NUL-terminated UTF-16 and lives across the synchronous call.
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(path_w.as_ptr() as *mut _),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .map_err(|e| format!("SPI_SETDESKWALLPAPER failed: {e}"))
    }
}

/// Call right before setting `path`, so the surfaces can already judge by it.
pub fn expect_wallpaper(path: &Path) {
    if let Ok(mut just_set) = JUST_SET.lock() {
        *just_set = Some((path.to_path_buf(), std::time::Instant::now()));
    }
}

pub fn apply_wallpaper_solid_color(rgb: [u8; 3]) -> Result<(), String> {
    let _com = ComApartmentGuard::ensure_any().ok();
    let cref = rgb_to_colorref(rgb);
    if let Some(dw) = create_desktop_wallpaper() {
        let empty = HSTRING::from("");
        // SAFETY: Setting empty wallpaper path switches Windows cleanly to Solid Color mode.
        let res = unsafe {
            let r1 = dw.SetBackgroundColor(cref);
            let r2 = dw.SetWallpaper(PCWSTR::null(), &empty);
            r1.and(r2)
        };
        if res.is_ok() {
            // `IDesktopWallpaper` has saved the color; the package has nowhere else to put it.
            if !crate::package::is_packaged() {
                let _ = write_hkcu_string(
                    r"Control Panel\Colors",
                    "Background",
                    &format!("{} {} {}", rgb[0], rgb[1], rgb[2]),
                );
            }
            return Ok(());
        }
    }

    write_hkcu_string(
        r"Control Panel\Colors",
        "Background",
        &format!("{} {} {}", rgb[0], rgb[1], rgb[2]),
    )?;
    let elem = COLOR_DESKTOP.0;
    let empty_w = [0u16; 1];
    // SAFETY: Single-element arrays live for the duration of `SetSysColors` and `SPI_SETDESKWALLPAPER`.
    unsafe {
        let _ = SetSysColors(1, &elem, &cref);
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(empty_w.as_ptr() as *mut _),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .map_err(|e| format!("Failed to clear wallpaper for solid color: {e}"))?;
    }
    Ok(())
}

pub fn restore_previous_wallpaper(cfg: &WallpaperConfig) -> Result<(), String> {
    let prev = cfg.previous_windows_wallpaper.trim();
    if !prev.is_empty() {
        let p = Path::new(prev);
        if is_safe_local_preview_path(p) && p.is_file() {
            return apply_wallpaper_picture(p, None, cfg.fit);
        }
    }
    if let Some(rgb) = cfg.previous_windows_solid_color {
        return apply_wallpaper_solid_color(rgb);
    }
    Err("No valid previous Windows wallpaper backup available".into())
}

// ── Hashing, Cache Pruning & Safe Directory Helpers ─────────────────────────────────────────

fn fnv1a_hash(bytes: &[u8], init: u64) -> u64 {
    let mut h = init;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

fn file_fingerprint(path: &Path, salt: &[u8]) -> String {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    h = fnv1a_hash(path.to_string_lossy().to_ascii_lowercase().as_bytes(), h);
    if let Ok(meta) = fs::symlink_metadata(path) {
        h = fnv1a_hash(&meta.len().to_le_bytes(), h);
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        h = fnv1a_hash(&mtime.to_le_bytes(), h);
    }
    h = fnv1a_hash(salt, h);
    format!("{h:016x}")
}

fn prune_cache_dir(dir: &Path, max_files: usize, max_bytes: u64) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
        items.push((p, meta.len(), mtime));
    }
    items.sort_by_key(|(_, _, t)| *t);
    let mut total_bytes: u64 = items.iter().map(|(_, len, _)| *len).sum();
    let mut remaining = items.len();
    for (p, len, _) in items {
        if remaining <= max_files && total_bytes <= max_bytes {
            break;
        }
        if fs::remove_file(&p).is_ok() {
            remaining = remaining.saturating_sub(1);
            total_bytes = total_bytes.saturating_sub(len);
        }
    }
}

fn remove_files_in_dir_no_follow(dir: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(dir) else {
        return 0;
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return 0;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return 0;
    };
    let mut freed = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(em) = fs::symlink_metadata(&p) else {
            continue;
        };
        if em.file_type().is_symlink() || !em.is_file() {
            continue;
        }
        if fs::remove_file(&p).is_ok() {
            freed = freed.saturating_add(em.len());
        }
    }
    freed
}

/// Clears derived wallpaper FX & thumbnail caches safely (never touches `Data/Wallpapers/Custom/`).
pub fn clear_wallpaper_caches() -> u64 {
    let p = paths::current_paths();
    let fx = remove_files_in_dir_no_follow(&p.wallpaper_fx_cache_dir());
    let th = remove_files_in_dir_no_follow(&p.wallpaper_thumbs_cache_dir());
    fx.saturating_add(th)
}

pub fn wallpaper_fx_cache_bytes() -> u64 {
    glass_core::footprint::dir_size_bytes(&paths::wallpaper_fx_cache_dir())
}

// ── WIC Decoding, Center-Crop & JPEG Encoding ───────────────────────────────────────────────

fn probe_image_dimensions_wic(path: &Path) -> Option<(u32, u32)> {
    if !is_safe_local_preview_path(path) || !path.is_file() {
        return None;
    }
    let _com = ComApartmentGuard::ensure_any().ok()?;
    let path_h = HSTRING::from(path.as_os_str());
    // SAFETY: Valid COM apartment and RAII WIC interfaces.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = SHCreateStreamOnFileW(&path_h, STGM_READ.0).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let mut w = 0u32;
        let mut h = 0u32;
        frame.GetSize(&mut w, &mut h).ok()?;
        if w < MIN_WALLPAPER_SOURCE_EDGE
            || h < MIN_WALLPAPER_SOURCE_EDGE
            || w > MAX_WALLPAPER_SOURCE_EDGE
            || h > MAX_WALLPAPER_SOURCE_EDGE
        {
            return None;
        }
        Some((w, h))
    }
}

fn decode_wic_center_crop_pbgra(path: &Path, dst_w: u32, dst_h: u32) -> Option<Vec<u8>> {
    if !is_safe_local_preview_path(path) || !path.is_file() || dst_w == 0 || dst_h == 0 {
        return None;
    }
    let _com = ComApartmentGuard::ensure_any().ok()?;
    let path_h = HSTRING::from(path.as_os_str());
    // SAFETY: Dimensions validated with checked arithmetic prior to allocation and `CopyPixels`.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = SHCreateStreamOnFileW(&path_h, STGM_READ.0).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let mut src_w = 0u32;
        let mut src_h = 0u32;
        frame.GetSize(&mut src_w, &mut src_h).ok()?;
        if src_w == 0
            || src_h == 0
            || src_w > MAX_WALLPAPER_SOURCE_EDGE
            || src_h > MAX_WALLPAPER_SOURCE_EDGE
        {
            return None;
        }
        let target_aspect = dst_w as f64 / dst_h as f64;
        let src_aspect = src_w as f64 / src_h as f64;
        let (crop_x, crop_y, crop_w, crop_h) = if src_aspect > target_aspect {
            let cw = ((src_h as f64 * target_aspect).round() as u32).clamp(1, src_w);
            ((src_w - cw) / 2, 0, cw, src_h)
        } else {
            let ch = ((src_w as f64 / target_aspect).round() as u32).clamp(1, src_h);
            (0, (src_h - ch) / 2, src_w, ch)
        };
        let clipper = factory.CreateBitmapClipper().ok()?;
        let crop_rect = WICRect {
            X: crop_x as i32,
            Y: crop_y as i32,
            Width: crop_w as i32,
            Height: crop_h as i32,
        };
        clipper.Initialize(&frame, &crop_rect).ok()?;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&clipper, dst_w, dst_h, WICBitmapInterpolationModeFant)
            .ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let stride = dst_w.checked_mul(4)?;
        let total = (stride as usize).checked_mul(dst_h as usize)?;
        let mut buf = vec![0u8; total];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut buf)
            .ok()?;
        Some(buf)
    }
}

fn decode_wic_fit_long_edge_pbgra(path: &Path, max_long_edge: u32) -> Option<(u32, u32, Vec<u8>)> {
    if !is_safe_local_preview_path(path) || !path.is_file() {
        return None;
    }
    let _com = ComApartmentGuard::ensure_any().ok()?;
    let path_h = HSTRING::from(path.as_os_str());
    // SAFETY: All WIC interfaces are owned RAII COM objects and buffer size is checked.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = SHCreateStreamOnFileW(&path_h, STGM_READ.0).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let mut src_w = 0u32;
        let mut src_h = 0u32;
        frame.GetSize(&mut src_w, &mut src_h).ok()?;
        if src_w == 0
            || src_h == 0
            || src_w > MAX_WALLPAPER_SOURCE_EDGE
            || src_h > MAX_WALLPAPER_SOURCE_EDGE
        {
            return None;
        }
        let max_e = max_long_edge.clamp(64, MAX_FX_DIM_LONG_EDGE);
        let (dst_w, dst_h) = if src_w.max(src_h) > max_e {
            let s = max_e as f64 / src_w.max(src_h) as f64;
            (
                (src_w as f64 * s).round().max(1.0) as u32,
                (src_h as f64 * s).round().max(1.0) as u32,
            )
        } else {
            (src_w, src_h)
        };
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, dst_w, dst_h, WICBitmapInterpolationModeFant)
            .ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let stride = dst_w.checked_mul(4)?;
        let total = (stride as usize).checked_mul(dst_h as usize)?;
        let mut buf = vec![0u8; total];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut buf)
            .ok()?;
        Some((dst_w, dst_h, buf))
    }
}

fn encode_pbgra_to_jpeg_atomic(
    dest: &Path,
    width: u32,
    height: u32,
    pbgra: &[u8],
) -> Result<(), String> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| "JPEG dimensions overflow".to_string())?;
    if pbgra.len() < expected || width == 0 || height == 0 {
        return Err("Invalid BGRA buffer for JPEG encode".into());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create cache dir: {e}"))?;
    }
    // Convert PBGRA -> 24bpp BGR for standard JPEG encoding.
    let stride_bgr = (width as usize)
        .checked_mul(3)
        .ok_or_else(|| "BGR stride overflow".to_string())?;
    let mut bgr = vec![
        0u8;
        stride_bgr
            .checked_mul(height as usize)
            .ok_or("BGR size overflow")?
    ];
    for i in 0..(width as usize * height as usize) {
        bgr[i * 3] = pbgra[i * 4];
        bgr[i * 3 + 1] = pbgra[i * 4 + 1];
        bgr[i * 3 + 2] = pbgra[i * 4 + 2];
    }

    let tmp_name = format!(
        ".{}.{}.tmp",
        dest.file_name().and_then(|s| s.to_str()).unwrap_or("wp"),
        std::process::id()
    );
    let tmp = dest.with_file_name(tmp_name);
    let _com = ComApartmentGuard::ensure_any()
        .map_err(|e| format!("COM init failed for JPEG encode: {e}"))?;
    let tmp_h = HSTRING::from(tmp.as_os_str());
    let write_res = (|| -> Result<(), String> {
        // SAFETY: Valid COM apartment and checked `bgr` slice length.
        unsafe {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("WIC factory failed: {e}"))?;
            let stream = SHCreateStreamOnFileW(&tmp_h, (STGM_CREATE | STGM_WRITE).0)
                .map_err(|e| format!("Stream open failed: {e}"))?;
            let encoder = factory
                .CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())
                .map_err(|e| format!("CreateEncoder failed: {e}"))?;
            encoder
                .Initialize(&stream, WICBitmapEncoderNoCache)
                .map_err(|e| format!("Encoder init failed: {e}"))?;
            let mut frame = None;
            encoder
                .CreateNewFrame(&mut frame, std::ptr::null_mut())
                .map_err(|e| format!("CreateNewFrame failed: {e}"))?;
            let frame = frame.ok_or_else(|| "WIC returned null frame".to_string())?;
            frame
                .Initialize(None)
                .map_err(|e| format!("Frame init failed: {e}"))?;
            frame
                .SetSize(width, height)
                .map_err(|e| format!("Frame SetSize failed: {e}"))?;
            let mut fmt = GUID_WICPixelFormat24bppBGR;
            frame
                .SetPixelFormat(&mut fmt)
                .map_err(|e| format!("Frame SetPixelFormat failed: {e}"))?;
            frame
                .WritePixels(height, stride_bgr as u32, &bgr)
                .map_err(|e| format!("WritePixels failed: {e}"))?;
            frame
                .Commit()
                .map_err(|e| format!("Frame Commit failed: {e}"))?;
            encoder
                .Commit()
                .map_err(|e| format!("Encoder Commit failed: {e}"))?;
        }
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    if fs::rename(&tmp, dest).is_err() {
        let _ = fs::remove_file(dest);
        fs::rename(&tmp, dest).map_err(|e| {
            let _ = fs::remove_file(&tmp);
            format!("Failed to commit JPEG cache file: {e}")
        })?;
    }
    Ok(())
}

// ── Offline FX: 3-Pass Separable Box Blur + Dim / Radial Vignette ───────────────────────────

fn box_blur_horiz(src: &[u8], dst: &mut [u8], w: usize, h: usize, radius: usize) {
    let denom = (radius * 2 + 1) as u32;
    for y in 0..h {
        let row = y * w * 4;
        let mut sb = 0u32;
        let mut sg = 0u32;
        let mut sr = 0u32;
        for dx in -(radius as isize)..=(radius as isize) {
            let cx = dx.clamp(0, w as isize - 1) as usize;
            let o = row + cx * 4;
            sb += src[o] as u32;
            sg += src[o + 1] as u32;
            sr += src[o + 2] as u32;
        }
        for x in 0..w {
            let o = row + x * 4;
            dst[o] = (sb / denom) as u8;
            dst[o + 1] = (sg / denom) as u8;
            dst[o + 2] = (sr / denom) as u8;
            dst[o + 3] = 255;

            let x_out = x.saturating_sub(radius);
            let x_in = (x + radius + 1).min(w - 1);
            let oo = row + x_out * 4;
            let oi = row + x_in * 4;
            sb = sb + src[oi] as u32 - src[oo] as u32;
            sg = sg + src[oi + 1] as u32 - src[oo + 1] as u32;
            sr = sr + src[oi + 2] as u32 - src[oo + 2] as u32;
        }
    }
}

fn box_blur_vert(src: &[u8], dst: &mut [u8], w: usize, h: usize, radius: usize) {
    let denom = (radius * 2 + 1) as u32;
    let stride = w * 4;
    for x in 0..w {
        let col = x * 4;
        let mut sb = 0u32;
        let mut sg = 0u32;
        let mut sr = 0u32;
        for dy in -(radius as isize)..=(radius as isize) {
            let cy = dy.clamp(0, h as isize - 1) as usize;
            let o = cy * stride + col;
            sb += src[o] as u32;
            sg += src[o + 1] as u32;
            sr += src[o + 2] as u32;
        }
        for y in 0..h {
            let o = y * stride + col;
            dst[o] = (sb / denom) as u8;
            dst[o + 1] = (sg / denom) as u8;
            dst[o + 2] = (sr / denom) as u8;
            dst[o + 3] = 255;

            let y_out = y.saturating_sub(radius);
            let y_in = (y + radius + 1).min(h - 1);
            let oo = y_out * stride + col;
            let oi = y_in * stride + col;
            sb = sb + src[oi] as u32 - src[oo] as u32;
            sg = sg + src[oi + 1] as u32 - src[oo + 1] as u32;
            sr = sr + src[oi + 2] as u32 - src[oo + 2] as u32;
        }
    }
}

/// Applies offline `blur_pct` (`0..=100`) and `dim_pct` (`0..=40`) + soft radial vignette in-place.
pub fn apply_wallpaper_fx_in_place(
    pbgra: &mut [u8],
    width: u32,
    height: u32,
    dim_pct: u8,
    blur_pct: u8,
    max_blur_radius: usize,
) {
    let w = width as usize;
    let h = height as usize;
    if w < 4 || h < 4 || pbgra.len() < w * h * 4 {
        return;
    }
    let b_pct = blur_pct.min(100);
    if b_pct > 0 && max_blur_radius > 0 {
        let radius = ((b_pct as f32 / 100.0) * max_blur_radius as f32)
            .round()
            .clamp(1.0, max_blur_radius as f32) as usize;
        let mut tmp = vec![0u8; w * h * 4];
        for _ in 0..3 {
            box_blur_horiz(pbgra, &mut tmp, w, h, radius);
            box_blur_vert(&tmp, pbgra, w, h, radius);
        }
    }

    let d_pct = dim_pct.min(40);
    if d_pct > 0 {
        let base_gain = 1.0 - (d_pct as f32 / 100.0);
        let vig_strength = 0.14 * (d_pct as f32 / 40.0);
        let inv_hw = 2.0 / (w as f32);
        let inv_hh = 2.0 / (h as f32);
        for y in 0..h {
            let ny = y as f32 * inv_hh - 1.0;
            let ny2 = ny * ny;
            let row = y * w * 4;
            for x in 0..w {
                let nx = x as f32 * inv_hw - 1.0;
                let r2 = (nx * nx + ny2).min(2.0) * 0.5;
                let g = (base_gain * (1.0 - vig_strength * r2)).clamp(0.0, 1.0);
                let o = row + x * 4;
                pbgra[o] = (pbgra[o] as f32 * g).round() as u8;
                pbgra[o + 1] = (pbgra[o + 1] as f32 * g).round() as u8;
                pbgra[o + 2] = (pbgra[o + 2] as f32 * g).round() as u8;
                pbgra[o + 3] = 255;
            }
        }
    }
}

/// Returns the original `src` untouched when `dim_pct == 0 && blur_pct == 0`.
/// Otherwise renders once into `Data/Cache/wallpaper_fx/<hash>.jpg` and returns the cached path.
pub fn prepare_wallpaper_for_apply(
    src: &Path,
    dim_pct: u8,
    blur_pct: u8,
) -> Result<PathBuf, String> {
    let dim = dim_pct.min(40);
    let blur = blur_pct.min(100);
    if dim == 0 && blur == 0 {
        return Ok(src.to_path_buf());
    }
    if !is_safe_local_preview_path(src) || !src.is_file() {
        return Err("Source wallpaper file not found".into());
    }
    let key = file_fingerprint(src, &[b'f', b'x', dim, blur]);
    let fx_dir = paths::wallpaper_fx_cache_dir();
    let dest = fx_dir.join(format!("{key}.jpg"));
    if dest.is_file() {
        return Ok(dest);
    }
    let max_edge = if blur > 0 {
        MAX_FX_BLUR_LONG_EDGE
    } else {
        MAX_FX_DIM_LONG_EDGE
    };
    let (w, h, mut pbgra) = decode_wic_fit_long_edge_pbgra(src, max_edge)
        .ok_or_else(|| "Failed to decode wallpaper image via WIC".to_string())?;
    let max_radius = ((w.max(h) as f32 / 1920.0) * 24.0).round().clamp(6.0, 28.0) as usize;
    apply_wallpaper_fx_in_place(&mut pbgra, w, h, dim, blur, max_radius);
    encode_pbgra_to_jpeg_atomic(&dest, w, h, &pbgra)?;
    prune_cache_dir(&fx_dir, MAX_FX_CACHE_FILES, MAX_FX_CACHE_BYTES);
    Ok(dest)
}

// ── Thumbnail & Hero Preview Decoders ───────────────────────────────────────────────────────

pub fn decode_wallpaper_thumbnail_bgra(path: &Path) -> Option<(u32, u32, Vec<u8>)> {
    let key = file_fingerprint(path, b"thumb_280x158");
    let thumb_dir = paths::wallpaper_thumbs_cache_dir();
    let cached = thumb_dir.join(format!("{key}.jpg"));
    if cached.is_file() {
        if let Some(buf) =
            decode_wic_center_crop_pbgra(&cached, WALLPAPER_THUMB_W, WALLPAPER_THUMB_H)
        {
            return Some((WALLPAPER_THUMB_W, WALLPAPER_THUMB_H, buf));
        }
    }
    let buf = decode_wic_center_crop_pbgra(path, WALLPAPER_THUMB_W, WALLPAPER_THUMB_H)?;
    let _ = encode_pbgra_to_jpeg_atomic(&cached, WALLPAPER_THUMB_W, WALLPAPER_THUMB_H, &buf);
    prune_cache_dir(&thumb_dir, MAX_THUMB_CACHE_FILES, 16 * 1024 * 1024);
    Some((WALLPAPER_THUMB_W, WALLPAPER_THUMB_H, buf))
}

/// The picture we have just set. Windows goes on naming the old file for about half a second.
static JUST_SET: std::sync::Mutex<Option<(PathBuf, std::time::Instant)>> =
    std::sync::Mutex::new(None);
/// After this long Windows is right even if it names another file.
const JUST_SET_TTL: std::time::Duration = std::time::Duration::from_secs(2);

/// The file on the desktop: ours while Windows has not caught up yet, otherwise what it names.
fn file_on_desktop(
    just_set: &mut Option<(PathBuf, std::time::Instant)>,
    named: &str,
    now: std::time::Instant,
) -> PathBuf {
    if let Some((path, since)) = just_set.as_ref() {
        let caught_up = path.to_string_lossy().eq_ignore_ascii_case(named);
        if !caught_up && now.duration_since(*since) < JUST_SET_TTL {
            return path.clone();
        }
        *just_set = None;
    }
    PathBuf::from(named)
}

/// Small BGRA picture of the desktop background: the current image, or one solid pixel.
/// Assumes "Fill" placement and the first monitor's picture.
pub fn desktop_background_thumbnail() -> Option<(u32, u32, Vec<u8>)> {
    let state = get_current_windows_wallpaper();
    let file = match JUST_SET.lock() {
        Ok(mut just_set) => file_on_desktop(
            &mut just_set,
            &state.wallpaper_path,
            std::time::Instant::now(),
        ),
        Err(_) => PathBuf::from(&state.wallpaper_path),
    };
    if file.as_os_str().is_empty() {
        let [r, g, b] = state.solid_color;
        return Some((1, 1, vec![b, g, r, 255]));
    }
    decode_wallpaper_thumbnail_bgra(&file)
}

pub fn decode_wallpaper_hero_preview_bgra(
    path: &Path,
    dim_pct: u8,
    blur_pct: u8,
) -> Option<(u32, u32, Vec<u8>, WallpaperColorAnalysis)> {
    let mut buf = decode_wic_center_crop_pbgra(path, WALLPAPER_HERO_W, WALLPAPER_HERO_H)?;
    let analysis = analyze_wallpaper_pixels(&buf, WALLPAPER_HERO_W, WALLPAPER_HERO_H);
    if dim_pct > 0 || blur_pct > 0 {
        apply_wallpaper_fx_in_place(
            &mut buf,
            WALLPAPER_HERO_W,
            WALLPAPER_HERO_H,
            dim_pct,
            blur_pct,
            12,
        );
    }
    Some((WALLPAPER_HERO_W, WALLPAPER_HERO_H, buf, analysis))
}

// ── Dominant Accent Extraction & Readability Pill Analysis ──────────────────────────────────

fn rgb8_to_hsl(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d <= 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() <= 1e-6 {
        ((g - b) / d).rem_euclid(6.0)
    } else if (max - g).abs() <= 1e-6 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    (h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

fn hsl_to_rgb8(h: f32, s: f32, l: f32) -> [u8; 3] {
    let h = h.rem_euclid(1.0);
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    if s <= 1e-6 {
        let v = (l * 255.0).round() as u8;
        return [v, v, v];
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let chan = |t_raw: f32| -> u8 {
        let t = t_raw.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    [chan(h + 1.0 / 3.0), chan(h), chan(h - 1.0 / 3.0)]
}

/// Pure quantized dominant-color clustering + WCAG 2.1 luminance readability analysis.
pub fn analyze_wallpaper_pixels(bgra: &[u8], width: u32, height: u32) -> WallpaperColorAnalysis {
    let w = width as usize;
    let h = height as usize;
    let Some(expected) = w.checked_mul(h).and_then(|n| n.checked_mul(4)) else {
        return WallpaperColorAnalysis::default();
    };
    if w == 0 || h == 0 || bgra.len() < expected {
        return WallpaperColorAnalysis::default();
    }

    struct Bin {
        key: u32,
        weight: f64,
        sum_r: f64,
        sum_g: f64,
        sum_b: f64,
    }
    let mut bins: Vec<Bin> = Vec::with_capacity(64);
    let step_x = (w / 96).max(1);
    let step_y = (h / 54).max(1);
    let mut lum_sum = 0.0f64;
    let mut lum_count = 0u64;
    let mut ui_lum_sum = 0.0f64;
    let mut ui_lum_count = 0u64;

    let mut y = 0usize;
    while y < h {
        let in_ui_band = y <= h / 4 || y >= (h * 3) / 4;
        let row = y * w * 4;
        let mut x = 0usize;
        while x < w {
            let o = row + x * 4;
            let b = bgra[o];
            let g = bgra[o + 1];
            let r = bgra[o + 2];
            let lum = wcag_relative_luminance([
                r as f32 / 255.0,
                g as f32 / 255.0,
                b as f32 / 255.0,
                1.0,
            ]) as f64;
            lum_sum += lum;
            lum_count += 1;
            if in_ui_band {
                ui_lum_sum += lum;
                ui_lum_count += 1;
            }

            let max_c = r.max(g).max(b) as f64;
            let min_c = r.min(g).min(b) as f64;
            let sat = if max_c > 1.0 {
                (max_c - min_c) / max_c
            } else {
                0.0
            };
            let val = max_c / 255.0;
            // Favor vibrant mid-tone pixels so black/white backgrounds don't mask prism accents.
            let mid_weight = 1.0 - (val - 0.55).abs().min(0.55);
            let px_weight = (0.15 + sat * 2.8) * (0.4 + mid_weight);
            // 5-bit/channel bin (8-value width).
            let key = (((r as u32) >> 3) << 10) | (((g as u32) >> 3) << 5) | ((b as u32) >> 3);
            if let Some(bin) = bins.iter_mut().find(|bk| bk.key == key) {
                bin.weight += px_weight;
                bin.sum_r += r as f64 * px_weight;
                bin.sum_g += g as f64 * px_weight;
                bin.sum_b += b as f64 * px_weight;
            } else if bins.len() < 128 {
                bins.push(Bin {
                    key,
                    weight: px_weight,
                    sum_r: r as f64 * px_weight,
                    sum_g: g as f64 * px_weight,
                    sum_b: b as f64 * px_weight,
                });
            }
            x += step_x;
        }
        y += step_y;
    }

    let avg_luminance = if lum_count > 0 {
        (lum_sum / lum_count as f64).clamp(0.0, 1.0) as f32
    } else {
        0.25
    };
    let ui_luminance = if ui_lum_count > 0 {
        (ui_lum_sum / ui_lum_count as f64).clamp(0.0, 1.0) as f32
    } else {
        avg_luminance
    };

    let seed = bins
        .iter()
        .max_by(|a, b| a.weight.total_cmp(&b.weight))
        .filter(|bk| bk.weight > 0.0)
        .map(|bk| {
            let r = (bk.sum_r / bk.weight).round().clamp(0.0, 255.0) as u8;
            let g = (bk.sum_g / bk.weight).round().clamp(0.0, 255.0) as u8;
            let b = (bk.sum_b / bk.weight).round().clamp(0.0, 255.0) as u8;
            let (hue, sat, lit) = rgb8_to_hsl([r, g, b]);
            // Harmonize into a crisp, WCAG-friendly UI accent seed.
            let target_s = if sat < 0.10 {
                0.08
            } else {
                sat.clamp(0.52, 0.88)
            };
            let target_l = lit.clamp(0.38, 0.56);
            let harmonized = hsl_to_rgb8(hue, target_s, target_l);
            // Sanity-derive via AccentPalette so contrast math shares the single design source.
            let _ = AccentPalette::from_seed(harmonized, true);
            harmonized
        })
        .unwrap_or([5, 107, 242]);

    WallpaperColorAnalysis {
        dominant_accent: seed,
        avg_luminance,
        ui_luminance,
    }
}

pub fn evaluate_readability(
    analysis: WallpaperColorAnalysis,
    dark_mode: bool,
    dim_pct: u8,
) -> WallpaperReadability {
    let gain = 1.0 - (dim_pct.min(40) as f32 / 100.0);
    // Approximate sRGB->linear dim effect on WCAG relative luminance (~gain^2.2).
    let eff_scale = gain.powf(2.2);
    let eff_lum =
        ((analysis.avg_luminance * 0.5 + analysis.ui_luminance * 0.5) * eff_scale).clamp(0.0, 1.0);
    if dark_mode && eff_lum > 0.52 {
        WallpaperReadability::BrightConsiderDim
    } else if !dark_mode && eff_lum < 0.14 {
        WallpaperReadability::DarkConsiderLight
    } else {
        WallpaperReadability::HighContrast
    }
}

pub fn extract_accent_from_wallpaper_file(
    path: &Path,
) -> Option<([u8; 3], WallpaperColorAnalysis)> {
    let (_, _, bgra) = decode_wallpaper_thumbnail_bgra(path)?;
    let analysis = analyze_wallpaper_pixels(&bgra, WALLPAPER_THUMB_W, WALLPAPER_THUMB_H);
    Some((analysis.dominant_accent, analysis))
}

// ── Magic Bytes, Filename Sanitization & Safe Custom Import ─────────────────────────────────

pub fn validate_wallpaper_magic_bytes(header: &[u8]) -> Option<&'static str> {
    if header.len() >= 3 && header[0] == 0xFF && header[1] == 0xD8 && header[2] == 0xFF {
        return Some("jpg");
    }
    if header.len() >= 8 && header[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some("png");
    }
    if header.len() >= 2 && header[0] == b'B' && header[1] == b'M' {
        return Some("bmp");
    }
    if header.len() >= 12 && &header[0..4] == b"RIFF" && &header[8..12] == b"WEBP" {
        return Some("webp");
    }
    None
}

fn is_windows_reserved_stem(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

pub fn sanitize_import_filename(raw_stem: &str, ext: &str) -> String {
    let safe_ext = match ext.to_ascii_lowercase().as_str() {
        "png" => "png",
        "bmp" => "bmp",
        "webp" => "webp",
        _ => "jpg",
    };
    let mut cleaned: String = raw_stem
        .replace("..", "")
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    cleaned = cleaned
        .trim_matches(|c| c == '.' || c == ' ' || c == '_')
        .to_string();
    if cleaned.len() > 64 {
        cleaned.truncate(64);
        cleaned = cleaned.trim_end().to_string();
    }
    if cleaned.is_empty() || is_windows_reserved_stem(&cleaned) {
        cleaned = "wallpaper".to_string();
    }
    format!("{cleaned}.{safe_ext}")
}

pub fn is_supported_wallpaper_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "webp" | "bmp"
            )
        })
}

pub fn import_custom_wallpaper(src: &Path) -> Result<PathBuf, String> {
    if !is_safe_local_preview_path(src) {
        return Err("Refusing non-local or device path".into());
    }
    let meta = fs::symlink_metadata(src).map_err(|e| format!("Cannot inspect file: {e}"))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("Refusing symlink or non-regular file".into());
    }
    if meta.len() < 16 || meta.len() > MAX_WALLPAPER_IMPORT_BYTES {
        return Err("Image size must be between 16 bytes and 32 MB".into());
    }

    let mut hdr = [0u8; 16];
    {
        let mut f = File::open(src).map_err(|e| format!("Cannot open image: {e}"))?;
        let n = f
            .read(&mut hdr)
            .map_err(|e| format!("Cannot read image header: {e}"))?;
        if n < 12 {
            return Err("File too short to be a valid image".into());
        }
    }
    let ext = validate_wallpaper_magic_bytes(&hdr).ok_or_else(|| {
        "Unsupported or corrupt image format (expected PNG, JPG, WebP, or BMP)".to_string()
    })?;
    let _dims = probe_image_dimensions_wic(src).ok_or_else(|| {
        "Image could not be decoded or dimensions are out of bounds (16..8192 px)".to_string()
    })?;

    let custom_dir = paths::custom_wallpapers_dir();
    fs::create_dir_all(&custom_dir)
        .map_err(|e| format!("Failed to create custom wallpapers directory: {e}"))?;

    let raw_stem = src
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("wallpaper");
    let base_name = sanitize_import_filename(raw_stem, ext);
    let mut dest = custom_dir.join(&base_name);
    if dest.exists() {
        let stem = Path::new(&base_name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("wallpaper");
        let mut suffix = 2u32;
        while dest.exists() && suffix < 1000 {
            dest = custom_dir.join(format!("{stem}-{suffix}.{ext}"));
            suffix += 1;
        }
    }

    let tmp_name = format!(".import.{}.{ext}.tmp", std::process::id());
    let tmp = custom_dir.join(tmp_name);
    fs::copy(src, &tmp).map_err(|e| format!("Failed to copy wallpaper: {e}"))?;
    fs::rename(&tmp, &dest).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed to finalize imported wallpaper: {e}")
    })?;
    Ok(dest)
}

pub fn remove_custom_wallpaper(path: &Path) -> Result<(), String> {
    let custom_dir = paths::custom_wallpapers_dir();
    let canon_dir = fs::canonicalize(&custom_dir)
        .map_err(|_| "Custom wallpapers folder does not exist".to_string())?;
    let meta = fs::symlink_metadata(path).map_err(|e| format!("File not accessible: {e}"))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("Refusing to remove symlink or non-file".into());
    }
    let canon_file = fs::canonicalize(path).map_err(|e| format!("Invalid path: {e}"))?;
    if !canon_file.starts_with(&canon_dir) || canon_file == canon_dir {
        return Err(
            "Only user-imported wallpapers inside Data/Wallpapers/Custom can be removed".into(),
        );
    }
    fs::remove_file(&canon_file).map_err(|e| format!("Failed to remove wallpaper: {e}"))
}

// ── Catalog & Slideshow ─────────────────────────────────────────────────────────────────────

fn pretty_wallpaper_name(path: &Path, source: WallpaperSource) -> String {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Wallpaper");
    if source == WallpaperSource::BundledPack {
        if let Some(num) = stem.strip_prefix("glassshell-") {
            return format!("Prism {num}");
        }
    }
    stem.replace(['-', '_'], " ")
}

fn scan_wallpaper_dir(dir: &Path, source: WallpaperSource, out: &mut Vec<WallpaperCatalogItem>) {
    let Ok(meta) = fs::symlink_metadata(dir) else {
        return;
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut paths_found: Vec<PathBuf> = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if !is_supported_wallpaper_path(&p) {
            continue;
        }
        let Ok(em) = fs::symlink_metadata(&p) else {
            continue;
        };
        if em.file_type().is_symlink() || !em.is_file() {
            continue;
        }
        paths_found.push(p);
    }
    paths_found.sort();
    for p in paths_found {
        let display_name = pretty_wallpaper_name(&p, source);
        out.push(WallpaperCatalogItem {
            path: p,
            display_name,
            source,
            width: 0,
            height: 0,
        });
    }
}

pub fn list_wallpaper_catalog() -> Vec<WallpaperCatalogItem> {
    let mut items = Vec::new();
    let p = paths::current_paths();
    scan_wallpaper_dir(
        &p.bundled_wallpapers_dir(),
        WallpaperSource::BundledPack,
        &mut items,
    );
    scan_wallpaper_dir(
        &p.custom_wallpapers_dir(),
        WallpaperSource::CustomImport,
        &mut items,
    );
    items
}

pub fn list_slideshow_candidates(cfg: &WallpaperConfig) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let p = paths::current_paths();
    let primary_dir = if cfg.slideshow_folder.trim().is_empty() {
        p.bundled_wallpapers_dir()
    } else {
        PathBuf::from(cfg.slideshow_folder.trim())
    };
    let mut temp = Vec::new();
    scan_wallpaper_dir(&primary_dir, WallpaperSource::BundledPack, &mut temp);
    for extra in &cfg.slideshow_extra_folders {
        let ed = Path::new(extra.trim());
        if !extra.trim().is_empty() {
            scan_wallpaper_dir(ed, WallpaperSource::CustomImport, &mut temp);
        }
    }
    for it in temp {
        if !out.contains(&it.path) {
            out.push(it.path);
        }
    }
    out
}

/// Pure deterministic slideshow scheduler & queue helper.
pub struct SlideshowScheduler;

impl SlideshowScheduler {
    /// Slideshow timer arms ONLY when `mode == Slideshow` AND (if `pause_on_battery` is ON)
    /// the device is NOT on battery power or battery saver.
    pub fn should_run_now(
        mode: WallpaperMode,
        pause_on_battery: bool,
        battery_status: Option<(u8, bool, bool)>,
    ) -> bool {
        if mode != WallpaperMode::Slideshow {
            return false;
        }
        if pause_on_battery {
            if let Some((_pct, is_charging, battery_saver)) = battery_status {
                if !is_charging || battery_saver {
                    return false;
                }
            }
        }
        true
    }

    pub fn interval_ms(interval_mins: u32) -> u32 {
        interval_mins.clamp(1, 1440).saturating_mul(60_000)
    }

    pub fn pick_next(
        candidates: &[PathBuf],
        current: &str,
        shuffle: bool,
        seed: u64,
    ) -> Option<PathBuf> {
        if candidates.is_empty() {
            return None;
        }
        if candidates.len() == 1 {
            return Some(candidates[0].clone());
        }
        let cur_idx = candidates
            .iter()
            .position(|p| p.to_string_lossy().eq_ignore_ascii_case(current));
        if shuffle {
            // Deterministic LCG step guaranteed to pick a different index when len >= 2.
            let mixed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let mut idx = (mixed as usize) % candidates.len();
            if Some(idx) == cur_idx {
                idx = (idx + 1) % candidates.len();
            }
            return Some(candidates[idx].clone());
        }
        let next_idx = match cur_idx {
            Some(i) => (i + 1) % candidates.len(),
            None => 0,
        };
        Some(candidates[next_idx].clone())
    }

    pub fn pick_prev(candidates: &[PathBuf], current: &str) -> Option<PathBuf> {
        if candidates.is_empty() {
            return None;
        }
        let cur_idx = candidates
            .iter()
            .position(|p| p.to_string_lossy().eq_ignore_ascii_case(current));
        let prev_idx = match cur_idx {
            Some(0) | None => candidates.len() - 1,
            Some(i) => i - 1,
        };
        Some(candidates[prev_idx].clone())
    }
}

// ── Native File & Folder Pickers ────────────────────────────────────────────────────────────

/// Opens a multi-select native Windows file picker for wallpaper images.
pub fn pick_wallpaper_images(owner: HWND, title: &str) -> Vec<PathBuf> {
    let mut buf = vec![0u16; 32 * 1024];
    let filter: Vec<u16> =
        "Wallpapers (*.jpg;*.jpeg;*.png;*.webp;*.bmp)\0*.jpg;*.jpeg;*.png;*.webp;*.bmp\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
    let title = to_wide_z(title);
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_EXPLORER
            | OFN_ALLOWMULTISELECT
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    // SAFETY: `buf`, `filter`, and `title` outlive `GetOpenFileNameW`.
    if !unsafe { GetOpenFileNameW(&mut ofn).as_bool() } {
        return Vec::new();
    }
    let first_end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let first = String::from_utf16_lossy(&buf[..first_end]);
    if first.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut idx = first_end + 1;
    if idx < buf.len() && buf[idx] == 0 {
        out.push(PathBuf::from(first));
    } else {
        let dir = PathBuf::from(first);
        while idx < buf.len() && buf[idx] != 0 {
            let end = buf[idx..]
                .iter()
                .position(|&c| c == 0)
                .map(|r| idx + r)
                .unwrap_or(buf.len());
            let name = String::from_utf16_lossy(&buf[idx..end]);
            if !name.is_empty() {
                out.push(dir.join(name));
            }
            idx = end + 1;
        }
    }
    out
}

/// Opens the native Windows folder picker (`IFileOpenDialog` + `FOS_PICKFOLDERS`).
pub fn pick_wallpaper_folder(owner: HWND, title: &str) -> Option<PathBuf> {
    let _com = ComApartmentGuard::ensure_any().ok()?;
    // SAFETY: Valid COM apartment; returned `PWSTR` freed via `CoTaskMemStr`.
    unsafe {
        let dlg: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().unwrap_or_default();
        let _ = dlg.SetOptions(
            opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR,
        );
        let title = HSTRING::from(title);
        let _ = dlg.SetTitle(&title);
        dlg.Show(owner).ok()?;
        let item = dlg.GetResult().ok()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = CoTaskMemStr(raw).to_string_lossy();
        if path_str.is_empty() {
            None
        } else {
            Some(PathBuf::from(path_str))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_new_wallpaper_counts_until_windows_catches_up() {
        let t0 = std::time::Instant::now();
        let ours = PathBuf::from(r"C:\w\new.png");
        let mut set = Some((ours.clone(), t0));
        assert_eq!(file_on_desktop(&mut set, r"C:\w\old.png", t0), ours);
        assert_eq!(
            file_on_desktop(&mut set, r"c:\W\NEW.png", t0),
            Path::new(r"c:\W\NEW.png")
        );
        assert!(set.is_none(), "from now on Windows is believed");
        let user_choice = Path::new(r"C:\w\other.png");
        assert_eq!(
            file_on_desktop(&mut set, r"C:\w\other.png", t0),
            user_choice
        );
        let mut stale = Some((ours, t0));
        assert_eq!(
            file_on_desktop(&mut stale, r"C:\w\other.png", t0 + JUST_SET_TTL),
            user_choice
        );
    }

    fn make_solid_bgra(w: u32, h: u32, r: u8, g: u8, b: u8) -> Vec<u8> {
        let mut out = vec![0u8; (w * h * 4) as usize];
        for px in out.as_chunks_mut::<4>().0 {
            px[0] = b;
            px[1] = g;
            px[2] = r;
            px[3] = 255;
        }
        out
    }

    #[test]
    fn dominant_accent_extraction_and_readability_pill_thresholds() {
        // Deep violet-blue wallpaper -> crisp saturated accent, high contrast in dark mode.
        let dark_blue = make_solid_bgra(128, 72, 32, 88, 210);
        let a_dark = analyze_wallpaper_pixels(&dark_blue, 128, 72);
        assert!(a_dark.dominant_accent[2] > a_dark.dominant_accent[0]);
        assert_eq!(
            evaluate_readability(a_dark, true, 0),
            WallpaperReadability::HighContrast
        );
        assert_eq!(
            evaluate_readability(a_dark, false, 0),
            WallpaperReadability::DarkConsiderLight
        );

        // Very bright snow wallpaper -> warns in Dark Mode at 0% Dim, improves at 40% Dim.
        let bright = make_solid_bgra(128, 72, 248, 248, 248);
        let a_bright = analyze_wallpaper_pixels(&bright, 128, 72);
        assert!(a_bright.avg_luminance > 0.9);
        assert_eq!(
            evaluate_readability(a_bright, true, 0),
            WallpaperReadability::BrightConsiderDim
        );
        assert_eq!(
            evaluate_readability(a_bright, true, 40),
            WallpaperReadability::HighContrast
        );
        assert_eq!(
            evaluate_readability(a_bright, false, 0),
            WallpaperReadability::HighContrast
        );
    }

    #[test]
    fn slideshow_scheduler_gates_battery_and_shuffles_deterministically() {
        assert!(!SlideshowScheduler::should_run_now(
            WallpaperMode::Picture,
            false,
            Some((100, true, false))
        ));
        assert!(!SlideshowScheduler::should_run_now(
            WallpaperMode::Slideshow,
            true,
            Some((65, false, false))
        ));
        assert!(!SlideshowScheduler::should_run_now(
            WallpaperMode::Slideshow,
            true,
            Some((50, true, true))
        ));
        assert!(SlideshowScheduler::should_run_now(
            WallpaperMode::Slideshow,
            true,
            Some((80, true, false))
        ));
        assert!(SlideshowScheduler::should_run_now(
            WallpaperMode::Slideshow,
            false,
            Some((40, false, true))
        ));
        assert!(SlideshowScheduler::should_run_now(
            WallpaperMode::Slideshow,
            true,
            None
        ));

        let list = vec![
            PathBuf::from(r"C:\wp\01.jpg"),
            PathBuf::from(r"C:\wp\02.jpg"),
            PathBuf::from(r"C:\wp\03.jpg"),
        ];
        assert_eq!(
            SlideshowScheduler::pick_next(&list, r"C:\wp\01.jpg", false, 0),
            Some(PathBuf::from(r"C:\wp\02.jpg"))
        );
        assert_eq!(
            SlideshowScheduler::pick_next(&list, r"C:\wp\03.jpg", false, 0),
            Some(PathBuf::from(r"C:\wp\01.jpg"))
        );
        assert_eq!(
            SlideshowScheduler::pick_prev(&list, r"C:\wp\01.jpg"),
            Some(PathBuf::from(r"C:\wp\03.jpg"))
        );
        for seed in 0..16u64 {
            let next = SlideshowScheduler::pick_next(&list, r"C:\wp\02.jpg", true, seed).unwrap();
            assert_ne!(next, PathBuf::from(r"C:\wp\02.jpg"));
        }
        assert_eq!(SlideshowScheduler::interval_ms(1), 60_000);
        assert_eq!(SlideshowScheduler::interval_ms(0), 60_000);
    }

    #[test]
    fn magic_bytes_and_filename_sanitization_reject_unsafe_inputs() {
        assert_eq!(
            validate_wallpaper_magic_bytes(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some("jpg")
        );
        assert_eq!(
            validate_wallpaper_magic_bytes(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]),
            Some("png")
        );
        assert_eq!(validate_wallpaper_magic_bytes(b"BM\x00\x00"), Some("bmp"));
        assert_eq!(
            validate_wallpaper_magic_bytes(b"RIFF\x12\x34\x56\x78WEBP"),
            Some("webp")
        );
        assert_eq!(validate_wallpaper_magic_bytes(b"MZ\x90\x00\x03\x00"), None);
        assert_eq!(validate_wallpaper_magic_bytes(b"not an image"), None);

        assert_eq!(sanitize_import_filename("CON", "png"), "wallpaper.png");
        assert_eq!(sanitize_import_filename("nul", "jpg"), "wallpaper.jpg");
        assert_eq!(
            sanitize_import_filename("../../evil:name", "webp"),
            "evilname.webp"
        );
        assert!(!sanitize_import_filename("a\\b/c..d", "jpg").contains(".."));
        assert!(!is_safe_local_preview_path(Path::new(
            r"\\server\share\wp.jpg"
        )));
    }

    #[test]
    fn wallpaper_fx_dim_and_blur_modify_pixels_without_panicking() {
        let mut buf = make_solid_bgra(32, 32, 200, 200, 200);
        // Put a bright pixel in the center to confirm blur spreads it.
        let c = (16 * 32 + 16) * 4;
        buf[c] = 20;
        buf[c + 1] = 20;
        buf[c + 2] = 255;
        apply_wallpaper_fx_in_place(&mut buf, 32, 32, 25, 60, 4);
        assert!(buf[c + 2] < 200);
        assert!(buf[0] < 160);
    }
}
