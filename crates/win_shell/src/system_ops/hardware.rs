//! Hardware and theme facts read from Windows.

use super::*;

#[derive(Debug, Clone)]
pub struct HardwareProfile {
    pub logical_cores: usize,
    pub total_ram_mb: u64,
    pub avail_ram_mb: u64,
    pub gpu_name: String,
    pub gpu_vram_mb: u64,
    pub is_software_warp_only: bool,
    pub os_reduced_motion: bool,
    pub os_dark_theme: bool,
}

pub fn is_os_reduced_motion_enabled() -> bool {
    unsafe {
        let mut anim_enabled: windows::Win32::Foundation::BOOL =
            windows::Win32::Foundation::BOOL(1);
        if SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut anim_enabled as *mut _ as *mut core::ffi::c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
        {
            return !anim_enabled.as_bool();
        }
    }
    false
}

pub fn is_windows_dark_theme_enabled() -> bool {
    let sub = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    read_reg_dword(HKEY_CURRENT_USER, sub, w!("AppsUseLightTheme"))
        .map(|v| v == 0)
        .unwrap_or(true)
}

/// Returns `false` when Windows Settings -> Accessibility/Personalization disables transparency
/// (`EnableTransparency == 0`). Defaults to `true` when the key is absent.
pub fn is_windows_transparency_enabled() -> bool {
    let sub = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    read_reg_dword(HKEY_CURRENT_USER, sub, w!("EnableTransparency"))
        .map(|v| v != 0)
        .unwrap_or(true)
}

/// Windows Settings -> Accessibility -> Text size: `1.0` (also when it was never set) to `2.25`.
pub fn windows_text_scale() -> f32 {
    let sub = w!(r"Software\Microsoft\Accessibility");
    read_reg_dword(HKEY_CURRENT_USER, sub, w!("TextScaleFactor"))
        .map_or(1.0, |pct| pct.clamp(100, 225) as f32 / 100.0)
}

/// Normalized (`0.0..=1.0`) RGBA snapshot of classic Win32 `GetSysColor` roles used when
/// Windows High Contrast mode is active.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SystemHighContrastColors {
    pub window_bg: [f32; 4],
    pub window_text: [f32; 4],
    pub highlight_bg: [f32; 4],
    pub highlight_text: [f32; 4],
    pub btn_face: [f32; 4],
    pub btn_text: [f32; 4],
    pub gray_text: [f32; 4],
    pub hotlight: [f32; 4],
}

pub(super) fn colorref_to_rgba(c: u32) -> [f32; 4] {
    [
        (c & 0xFF) as f32 / 255.0,
        ((c >> 8) & 0xFF) as f32 / 255.0,
        ((c >> 16) & 0xFF) as f32 / 255.0,
        1.0,
    ]
}

/// Reads the live OS High Contrast palette via `GetSysColor`.
pub fn get_system_high_contrast_colors() -> SystemHighContrastColors {
    let sys = |idx: SYS_COLOR_INDEX| -> [f32; 4] {
        // SAFETY: `GetSysColor` is a pure read-only USER32 query taking a `SYS_COLOR_INDEX` enum.
        colorref_to_rgba(unsafe { GetSysColor(idx) })
    };
    SystemHighContrastColors {
        window_bg: sys(COLOR_WINDOW),
        window_text: sys(COLOR_WINDOWTEXT),
        highlight_bg: sys(COLOR_HIGHLIGHT),
        highlight_text: sys(COLOR_HIGHLIGHTTEXT),
        btn_face: sys(COLOR_BTNFACE),
        btn_text: sys(COLOR_BTNTEXT),
        gray_text: sys(COLOR_GRAYTEXT),
        hotlight: sys(COLOR_HOTLIGHT),
    }
}

/// Switches Windows Apps & System theme (Dark / Light) natively and broadcasts `ImmersiveColorSet`.
pub fn set_windows_dark_theme_enabled(dark: bool) -> bool {
    if crate::package::blocks_registry_write("Windows dark theme") {
        return false;
    }
    let sub = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let val: u32 = if dark { 0 } else { 1 };
    let bytes = val.to_le_bytes();
    unsafe {
        let mut hkey = HKEY::default();
        let mut disp = Default::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub,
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
        let ok1 = RegSetValueExW(hkey, w!("AppsUseLightTheme"), 0, REG_DWORD, Some(&bytes)).is_ok();
        let ok2 =
            RegSetValueExW(hkey, w!("SystemUsesLightTheme"), 0, REG_DWORD, Some(&bytes)).is_ok();
        let _ = RegCloseKey(hkey);
        if ok1 || ok2 {
            let area = w!("ImmersiveColorSet");
            let _ = SendNotifyMessageW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(area.as_ptr() as isize),
            );
            true
        } else {
            false
        }
    }
}

pub fn detect_hardware_capabilities() -> HardwareProfile {
    let logical_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2);
    // SAFETY: Queries installed physical RAM (via SMBIOS) with fallback to OS-usable RAM
    // from `GlobalMemoryStatusEx` when firmware tables omit or disallow physical totals.
    let (total_ram_mb, avail_ram_mb) = unsafe {
        let mut phys_kb = 0u64;
        let phys_mb = if GetPhysicallyInstalledSystemMemory(&mut phys_kb).is_ok() && phys_kb > 0 {
            phys_kb / 1024
        } else {
            0
        };
        let mut ms = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        let (usable_mb, avail_mb) = if GlobalMemoryStatusEx(&mut ms).is_ok() {
            (
                ms.ullTotalPhys / (1024 * 1024),
                ms.ullAvailPhys / (1024 * 1024),
            )
        } else {
            (0, 0)
        };
        (if phys_mb > 0 { phys_mb } else { usable_mb }, avail_mb)
    };

    let mut gpu_name = String::from("Microsoft Basic Render / WARP");
    let mut gpu_vram_mb = 0u64;
    let mut is_software_warp_only = true;
    unsafe {
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            let mut idx = 0u32;
            while let Ok(adapter) = factory.EnumAdapters1(idx) {
                idx += 1;
                if let Ok(desc) = adapter.GetDesc1() {
                    if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                        continue;
                    }
                    let end = desc
                        .Description
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(desc.Description.len());
                    let name = String::from_utf16_lossy(&desc.Description[..end])
                        .trim()
                        .to_string();
                    if !name.is_empty() {
                        gpu_name = name;
                        gpu_vram_mb = (desc.DedicatedVideoMemory as u64) / (1024 * 1024);
                        is_software_warp_only = false;
                        break;
                    }
                }
            }
        }
    }

    HardwareProfile {
        logical_cores,
        total_ram_mb,
        avail_ram_mb,
        gpu_name,
        gpu_vram_mb,
        is_software_warp_only,
        os_reduced_motion: is_os_reduced_motion_enabled(),
        os_dark_theme: is_windows_dark_theme_enabled(),
    }
}

/// Returns `true` if the optional `HKCU\Software\GlassShell` registry key currently exists.
pub fn has_app_registry_key() -> bool {
    // SAFETY: Read-only registry existence probe with immediate `RegCloseKey` cleanup.
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, APP_REG_SUBKEY, 0, KEY_READ, &mut hkey).is_ok() {
            let _ = RegCloseKey(hkey);
            true
        } else {
            false
        }
    }
}

/// Probes real hardware capabilities in <5 ms (zero PowerShell, zero Location prompt)
/// to build a safe, device-tailored first-run preset.
pub fn detect_device_preset_input() -> glass_core::DevicePresetInput {
    let hw = detect_hardware_capabilities();
    let has_battery = unsafe {
        let mut sps = SYSTEM_POWER_STATUS::default();
        GetSystemPowerStatus(&mut sps).is_ok()
            && sps.BatteryFlag != 255
            && (sps.BatteryFlag & 128) == 0
    };
    let net = crate::get_network_summary_no_location();
    let has_wifi = net.has_wifi_adapter;
    let has_ethernet = net.ethernet_connected;
    let has_bluetooth = crate::query_bluetooth_radio_state().0;
    let keyboard_layout_count = crate::list_installed_keyboard_layouts(0).len().max(1);
    let monitor_count = crate::enumerate_monitors().len().max(1);
    glass_core::DevicePresetInput {
        has_battery,
        has_wifi,
        has_ethernet,
        has_bluetooth,
        keyboard_layout_count,
        monitor_count,
        logical_cores: hw.logical_cores,
        total_ram_mb: hw.total_ram_mb,
        is_software_warp_only: hw.is_software_warp_only,
        os_dark_theme: hw.os_dark_theme,
        os_reduced_motion: hw.os_reduced_motion,
        gpu_name: hw.gpu_name,
    }
}

/// Minimum supported Windows build (Windows 10 version 1809, October 2018 Update).
/// Required for DirectComposition flip-model alpha, WinRT GSMTC media sessions, and Per-Monitor DPI v2.
pub const MIN_SUPPORTED_WINDOWS_BUILD: u32 = 17763;

#[repr(C)]
pub(super) struct RtlOsVersionInfoW {
    pub(super) dw_os_version_info_size: u32,
    pub(super) dw_major_version: u32,
    pub(super) dw_minor_version: u32,
    pub(super) dw_build_number: u32,
    pub(super) dw_platform_id: u32,
    pub(super) sz_csd_version: [u16; 128],
}

pub(super) type RtlGetVersionFn = unsafe extern "system" fn(*mut RtlOsVersionInfoW) -> i32;

pub(super) static CACHED_OS_BUILD: OnceLock<u32> = OnceLock::new();

pub(super) fn read_os_build_via_rtl_get_version() -> Option<u32> {
    // SAFETY: `ntdll.dll` is always mapped in every Windows process; `RtlGetVersion` writes into
    // our initialized `RtlOsVersionInfoW` struct of exact matching `dw_os_version_info_size`.
    unsafe {
        let ntdll = GetModuleHandleW(w!("ntdll.dll")).ok()?;
        let proc = GetProcAddress(ntdll, s!("RtlGetVersion"))?;
        let rtl_get_version: RtlGetVersionFn = std::mem::transmute(proc);
        let mut info = RtlOsVersionInfoW {
            dw_os_version_info_size: std::mem::size_of::<RtlOsVersionInfoW>() as u32,
            dw_major_version: 0,
            dw_minor_version: 0,
            dw_build_number: 0,
            dw_platform_id: 0,
            sz_csd_version: [0u16; 128],
        };
        if rtl_get_version(&mut info) == 0 && info.dw_build_number > 0 {
            Some(info.dw_build_number)
        } else {
            None
        }
    }
}

/// Reads the real OS build number via `ntdll!RtlGetVersion` (cached, unaffected by manifest
/// compatibility shims), matching `glass_gfx::windows_build_number()`. Falls back to
/// `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\CurrentBuildNumber` only if `RtlGetVersion` fails.
pub fn get_windows_build_number() -> u32 {
    *CACHED_OS_BUILD.get_or_init(|| {
        if let Some(build) = read_os_build_via_rtl_get_version() {
            return build;
        }
        unsafe {
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"),
                0,
                KEY_READ,
                &mut hkey,
            )
            .is_err()
            {
                return 0;
            }
            let mut buf = [0u16; 64];
            let mut byte_len = (buf.len() * 2) as u32;
            let ok = RegQueryValueExW(
                hkey,
                w!("CurrentBuildNumber"),
                None,
                None,
                Some(buf.as_mut_ptr() as *mut u8),
                Some(&mut byte_len),
            )
            .is_ok();
            let _ = RegCloseKey(hkey);
            if ok && byte_len >= 2 {
                let chars = (byte_len as usize / 2).min(buf.len());
                let s = String::from_utf16_lossy(&buf[..chars]);
                return s.trim_matches('\0').trim().parse::<u32>().unwrap_or(0);
            }
        }
        0
    })
}

/// System hardware & OS specifications for the macOS-style "About This PC" window.
#[derive(Debug, Clone)]
pub struct SystemSpecs {
    pub computer_name: String,
    pub model_line: String,
    pub is_laptop: bool,
    pub processor: String,
    pub processor_detail: String,
    pub graphics: Vec<String>,
    pub memory: String,
    pub display: String,
    pub os_name: String,
    pub os_build: String,
}

pub(crate) fn read_reg_string(root: HKEY, subkey: PCWSTR, value: PCWSTR) -> Option<String> {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(root, subkey, 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut byte_len = 0u32;
        if RegQueryValueExW(hkey, value, None, None, None, Some(&mut byte_len)).is_err()
            || byte_len == 0
            || byte_len > 4096
        {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u16; (byte_len as usize / 2) + 1];
        let ok = RegQueryValueExW(
            hkey,
            value,
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut byte_len),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if !ok {
            return None;
        }
        let chars = (byte_len as usize / 2).min(buf.len());
        let s = String::from_utf16_lossy(&buf[..chars])
            .trim_matches('\0')
            .trim()
            .to_string();
        (!s.is_empty()).then_some(s)
    }
}

pub(crate) fn read_reg_dword(root: HKEY, subkey: PCWSTR, value: PCWSTR) -> Option<u32> {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(root, subkey, 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut val = 0u32;
        let mut sz = std::mem::size_of::<u32>() as u32;
        let ok = RegQueryValueExW(
            hkey,
            value,
            None,
            None,
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        ok.then_some(val)
    }
}

pub(super) fn format_vram(bytes: usize) -> String {
    let mb = (bytes as f64) / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        let gb = mb / 1024.0;
        if (gb - gb.round()).abs() < 0.15 {
            format!("{} GB", gb.round() as u64)
        } else {
            format!("{:.1} GB", gb)
        }
    } else {
        format!("{} MB", mb.round().max(1.0) as u64)
    }
}

/// Parses SMBIOS raw `RSMB` table for Type 17 Memory Device `(speed_mhz, ddr_type)`.
pub fn parse_smbios_memory_speed_and_type(raw: &[u8]) -> (Option<u32>, Option<&'static str>) {
    if raw.len() < 8 {
        return (None, None);
    }
    let table_len = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
    let data = &raw[8..raw.len().min(8 + table_len)];
    let mut i = 0usize;
    let mut best_speed: Option<u32> = None;
    let mut best_type: Option<&'static str> = None;

    while i + 4 <= data.len() {
        let rec_type = data[i];
        let rec_len = data[i + 1] as usize;
        if rec_len < 4 || i + rec_len > data.len() {
            break;
        }
        if rec_type == 17 && rec_len >= 0x17 {
            let size_word = u16::from_le_bytes([data[i + 0x0C], data[i + 0x0D]]);
            if size_word != 0 {
                let mem_type = data[i + 0x12];
                let ddr_name = match mem_type {
                    0x12 => Some("DDR"),
                    0x13 => Some("DDR2"),
                    0x18 => Some("DDR3"),
                    0x1A => Some("DDR4"),
                    0x1B => Some("LPDDR"),
                    0x1C => Some("LPDDR2"),
                    0x1D => Some("LPDDR3"),
                    0x1E => Some("LPDDR4"),
                    0x22 => Some("DDR5"),
                    0x23 => Some("LPDDR5"),
                    _ => None,
                };
                if best_type.is_none() {
                    best_type = ddr_name;
                }
                let conf_speed = if rec_len >= 0x22 {
                    u16::from_le_bytes([data[i + 0x20], data[i + 0x21]]) as u32
                } else {
                    0
                };
                let std_speed = u16::from_le_bytes([data[i + 0x15], data[i + 0x16]]) as u32;
                let speed = if conf_speed > 0 && conf_speed != 0xFFFF {
                    conf_speed
                } else if std_speed > 0 && std_speed != 0xFFFF {
                    std_speed
                } else {
                    0
                };
                if speed > 0 {
                    best_speed = Some(best_speed.map(|prev| prev.max(speed)).unwrap_or(speed));
                }
            }
        }
        // Advance past formatted struct + double-null-terminated string table
        let mut next = i + rec_len;
        while next + 1 < data.len() {
            if data[next] == 0 && data[next + 1] == 0 {
                next += 2;
                break;
            }
            next += 1;
        }
        if next <= i {
            break;
        }
        i = next;
        if rec_type == 127 {
            break;
        }
    }
    (best_speed, best_type)
}

/// Collects real hardware & OS specifications for the "About This PC" dialog (<1ms, zero PowerShell).
pub fn get_system_specs() -> SystemSpecs {
    let computer_name = unsafe {
        let mut buf = [0u16; 128];
        let mut len = buf.len() as u32;
        if GetComputerNameExW(
            ComputerNameDnsHostname,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok()
            && len > 0
        {
            String::from_utf16_lossy(&buf[..len as usize])
                .trim()
                .to_string()
        } else {
            std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows PC".into())
        }
    };

    let bios_key = w!(r"HARDWARE\DESCRIPTION\System\BIOS");
    let product =
        read_reg_string(HKEY_LOCAL_MACHINE, bios_key, w!("SystemProductName")).filter(|s| {
            !s.eq_ignore_ascii_case("System Product Name")
                && !s.eq_ignore_ascii_case("To Be Filled By O.E.M.")
        });
    let mfg = read_reg_string(HKEY_LOCAL_MACHINE, bios_key, w!("SystemManufacturer")).filter(|s| {
        !s.eq_ignore_ascii_case("System manufacturer")
            && !s.eq_ignore_ascii_case("To Be Filled By O.E.M.")
    });
    let model_line = product
        .or(mfg)
        .unwrap_or_else(|| "Windows Workstation".into());

    let is_laptop = get_battery_status_full().is_some()
        || computer_name.to_ascii_uppercase().contains("LAPTOP");

    let cpu_key = w!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
    let raw_cpu_name = read_reg_string(HKEY_LOCAL_MACHINE, cpu_key, w!("ProcessorNameString"))
        .unwrap_or_else(|| "x86_64 Processor".into());
    // Strip repetitive trademark noise for clean readable display while keeping exact model
    let clean_cpu = raw_cpu_name
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace("(tm)", "")
        .replace("CPU ", "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let processor = if clean_cpu.is_empty() {
        raw_cpu_name
    } else {
        clean_cpu
    };
    let cpu_mhz = read_reg_dword(HKEY_LOCAL_MACHINE, cpu_key, w!("~MHz")).unwrap_or(0);
    let logical_threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(0);
    let mut cpu_detail_parts: Vec<String> = Vec::new();
    if logical_threads > 0 {
        cpu_detail_parts.push(format!("{logical_threads} threads"));
    }
    if cpu_mhz > 0 {
        cpu_detail_parts.push(format!("{:.2} GHz", cpu_mhz as f64 / 1000.0));
    }
    let processor_detail = cpu_detail_parts.join(" · ");

    // Graphics via DXGI (skipping software renderers & duplicates; sort discrete GPU first)
    let mut gpu_entries: Vec<(usize, String)> = Vec::new();
    let mut seen_luid: Vec<(u32, i32)> = Vec::new();
    unsafe {
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            let mut idx = 0u32;
            while let Ok(adapter) = factory.EnumAdapters1(idx) {
                idx += 1;
                if let Ok(desc) = adapter.GetDesc1() {
                    if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                        continue;
                    }
                    let luid = (desc.AdapterLuid.LowPart, desc.AdapterLuid.HighPart);
                    if seen_luid.contains(&luid) {
                        continue;
                    }
                    seen_luid.push(luid);
                    let end = desc
                        .Description
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(desc.Description.len());
                    let raw_name = String::from_utf16_lossy(&desc.Description[..end])
                        .trim()
                        .to_string();
                    let name = raw_name
                        .replace("(R)", "")
                        .replace("(TM)", "")
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    if !name.is_empty() {
                        let ded = desc.DedicatedVideoMemory;
                        let formatted = if ded >= 512 * 1024 * 1024 {
                            format!("{name} · {} VRAM", format_vram(ded))
                        } else if ded > 0 {
                            format!("{name} · Integrated")
                        } else {
                            name
                        };
                        gpu_entries.push((ded, formatted));
                    }
                }
            }
        }
    }
    // Present highest-VRAM discrete GPU first so the main graphics card is immediately visible
    gpu_entries.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut graphics: Vec<String> = gpu_entries.into_iter().map(|(_, s)| s).collect();
    if graphics.is_empty() {
        graphics.push("Standard Display Adapter".into());
    }

    // Memory size + SMBIOS speed/type
    let total_gb = unsafe {
        let mut ms = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut ms).is_ok() {
            (ms.ullTotalPhys as f64) / (1024.0 * 1024.0 * 1024.0)
        } else {
            0.0
        }
    };
    let (ram_speed, ram_type) = unsafe {
        const RSMB: FIRMWARE_TABLE_PROVIDER = FIRMWARE_TABLE_PROVIDER(u32::from_be_bytes(*b"RSMB"));
        let sz = GetSystemFirmwareTable(RSMB, 0, None);
        if sz > 8 && sz < 256 * 1024 {
            let mut buf = vec![0u8; sz as usize];
            let got = GetSystemFirmwareTable(RSMB, 0, Some(&mut buf));
            if got > 8 {
                parse_smbios_memory_speed_and_type(&buf[..got as usize])
            } else {
                (None, None)
            }
        } else {
            (None, None)
        }
    };
    let size_label = if total_gb > 0.0 {
        // Show standard nominal module size cleanly alongside usable if hardware-reserved reduces it
        let nominal = [
            4.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 64.0, 96.0, 128.0, 192.0, 256.0,
        ]
        .into_iter()
        .find(|&n| total_gb <= n && (n - total_gb) <= n * 0.12);
        if let Some(nom) = nominal {
            if (nom - total_gb).abs() < 0.25 {
                format!("{} GB", nom as u64)
            } else {
                format!("{} GB ({:.1} GB usable)", nom as u64, total_gb)
            }
        } else {
            format!("{:.1} GB", total_gb)
        }
    } else {
        "Unknown".into()
    };
    let mut mem_parts = vec![size_label];
    match (ram_speed, ram_type) {
        (Some(sp), Some(ty)) => mem_parts.push(format!("{sp} MHz {ty}")),
        (Some(sp), None) => mem_parts.push(format!("{sp} MHz")),
        (None, Some(ty)) => mem_parts.push(ty.to_string()),
        (None, None) => {}
    }
    let memory = mem_parts.join(" · ");

    // Primary display resolution
    let disp = get_current_display_info();
    let display = if disp.width > 0 && disp.height > 0 {
        format!("{} × {}", disp.width, disp.height)
    } else {
        String::new()
    };

    let nt_key = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let raw_prod = read_reg_string(HKEY_LOCAL_MACHINE, nt_key, w!("ProductName"))
        .unwrap_or_else(|| "Windows".into());
    let disp_ver = read_reg_string(HKEY_LOCAL_MACHINE, nt_key, w!("DisplayVersion"));
    let build_num = get_windows_build_number();
    let base_os = if build_num >= 22000 && raw_prod.starts_with("Windows 10") {
        raw_prod.replacen("Windows 10", "Windows 11", 1)
    } else {
        raw_prod
    };
    let os_name = match disp_ver {
        Some(v) if !v.is_empty() && !base_os.contains(&v) => format!("{base_os} ({v})"),
        _ => base_os,
    };
    let ubr = read_reg_dword(HKEY_LOCAL_MACHINE, nt_key, w!("UBR"));
    let os_build = match (build_num, ubr) {
        (b, Some(u)) if b > 0 => format!("Build {b}.{u}"),
        (b, None) if b > 0 => format!("Build {b}"),
        _ => String::new(),
    };

    SystemSpecs {
        computer_name,
        model_line,
        is_laptop,
        processor,
        processor_detail,
        graphics,
        memory,
        display,
        os_name,
        os_build,
    }
}
