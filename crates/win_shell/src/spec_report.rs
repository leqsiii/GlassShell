//! The detailed hardware & OS report behind "Copy Specs".
//!
//! The About window itself stays short; everything else goes here. Gathered on
//! click, never at window open. No serial numbers, user names or MAC addresses:
//! the report ends up in public bug reports.

use std::fmt::Write as _;

use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIDevice, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplaySettingsW, GetMonitorInfoW, DEVMODEW, ENUM_CURRENT_SETTINGS, HMONITOR, MONITORINFO,
    MONITORINFOEXW,
};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows::Win32::System::Registry::HKEY_LOCAL_MACHINE;
use windows::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, GetSystemFirmwareTable, GetTickCount64, GlobalMemoryStatusEx,
    RelationCache, RelationProcessorCore, FIRMWARE_TABLE_PROVIDER, LOGICAL_PROCESSOR_RELATIONSHIP,
    MEMORYSTATUSEX, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};

use crate::appbar::enumerate_monitors;
use crate::system_ops::{
    get_battery_status_full, get_system_specs, read_reg_dword, read_reg_string,
};

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
const DRIVE_FIXED: u32 = 3;

/// One populated SMBIOS Type 17 slot.
#[derive(Debug, Default, PartialEq, Eq)]
struct MemoryModule {
    slot: String,
    manufacturer: String,
    part_number: String,
    size_mb: u64,
    rated_mts: u16,
    configured_mts: u16,
}

fn parse_memory_modules(raw: &[u8]) -> Vec<MemoryModule> {
    let mut modules = Vec::new();
    if raw.len() < 8 {
        return modules;
    }
    let table_len = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
    let data = &raw[8..raw.len().min(table_len.saturating_add(8))];
    let mut i = 0usize;

    while i + 4 <= data.len() {
        let kind = data[i];
        let len = data[i + 1] as usize;
        if len < 4 || i + len > data.len() {
            break;
        }
        let record = &data[i..i + len];

        // The string table after the record ends with a double NUL.
        let mut end = i + len;
        while end + 1 < data.len() && !(data[end] == 0 && data[end + 1] == 0) {
            end += 1;
        }
        let strings: Vec<&[u8]> = data[i + len..end].split(|&b| b == 0).collect();
        let text = |offset: usize| -> String {
            record
                .get(offset)
                .and_then(|&n| (n as usize).checked_sub(1))
                .and_then(|n| strings.get(n))
                .map(|s| String::from_utf8_lossy(s).trim().to_string())
                .unwrap_or_default()
        };
        let word = |offset: usize| -> u16 {
            match record.get(offset..offset + 2) {
                Some(b) => u16::from_le_bytes([b[0], b[1]]),
                None => 0,
            }
        };

        if kind == 17 && len >= 0x17 {
            let size = word(0x0C);
            let size_mb = match size {
                0 | 0xFFFF => 0,
                0x7FFF if len >= 0x20 => u64::from(word(0x1C)) | (u64::from(word(0x1E)) << 16),
                s if s & 0x8000 != 0 => u64::from(s & 0x7FFF) / 1024,
                s => u64::from(s),
            };
            if size_mb > 0 {
                let speed = |v: u16| if v == 0xFFFF { 0 } else { v };
                modules.push(MemoryModule {
                    slot: text(0x10),
                    manufacturer: text(0x17),
                    part_number: text(0x1A),
                    size_mb,
                    rated_mts: speed(word(0x15)),
                    configured_mts: speed(word(0x20)),
                });
            }
        }
        if kind == 127 {
            break;
        }
        i = end + 2;
    }
    modules
}

fn memory_modules() -> Vec<MemoryModule> {
    const RSMB: FIRMWARE_TABLE_PROVIDER = FIRMWARE_TABLE_PROVIDER(u32::from_be_bytes(*b"RSMB"));
    // SAFETY: the second call gets a buffer of the size the first one asked for.
    unsafe {
        let size = GetSystemFirmwareTable(RSMB, 0, None);
        if size <= 8 || size >= 256 * 1024 {
            return Vec::new();
        }
        let mut buf = vec![0u8; size as usize];
        let got = GetSystemFirmwareTable(RSMB, 0, Some(&mut buf)) as usize;
        parse_memory_modules(&buf[..got.min(buf.len())])
    }
}

/// Calls `visit` for every processor-information record of one relation.
fn for_each_cpu_record(
    relation: LOGICAL_PROCESSOR_RELATIONSHIP,
    mut visit: impl FnMut(&SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX),
) {
    let mut len = 0u32;
    // SAFETY: a null buffer only asks for the length; this "fails" by design.
    let _ = unsafe { GetLogicalProcessorInformationEx(relation, None, &mut len) };
    if len == 0 {
        return;
    }
    // u64 storage keeps the records aligned.
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    let ptr = buf.as_mut_ptr() as *mut SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX;
    // SAFETY: `buf` holds at least `len` bytes.
    if unsafe { GetLogicalProcessorInformationEx(relation, Some(ptr), &mut len) }.is_err() {
        return;
    }
    let base = buf.as_ptr() as *const u8;
    let mut offset = 0usize;
    while offset + 8 <= len as usize {
        // A record can be shorter than the struct with its union, so it is copied out: a
        // reference to the whole struct could reach past the end of the buffer.
        let mut record = SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX::default();
        // SAFETY: the API wrote a packed list of records, each `Size` bytes long; `Size` is
        // the second field, inside the 8 bytes checked above, and the copy stays inside
        // both the buffer and the local struct.
        unsafe {
            let size = std::ptr::read_unaligned(base.add(offset + 4) as *const u32) as usize;
            std::ptr::copy_nonoverlapping(
                base.add(offset),
                std::ptr::addr_of_mut!(record) as *mut u8,
                size.min(len as usize - offset)
                    .min(std::mem::size_of_val(&record)),
            );
        }
        if record.Size == 0 {
            break;
        }
        visit(&record);
        offset += record.Size as usize;
    }
}

fn cpu_section(out: &mut String, name: &str) {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(0);
    let mut classes: Vec<u8> = Vec::new();
    for_each_cpu_record(RelationProcessorCore, |r| {
        // SAFETY: the relation says which union member is filled.
        classes.push(unsafe { r.Anonymous.Processor.EfficiencyClass });
    });
    let mut cache_bytes = [0u64; 4];
    for_each_cpu_record(RelationCache, |r| {
        // SAFETY: as above.
        let cache = unsafe { r.Anonymous.Cache };
        if let Some(total) = cache_bytes.get_mut(cache.Level as usize) {
            *total += u64::from(cache.CacheSize);
        }
    });
    let key = w!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
    let mhz = read_reg_dword(HKEY_LOCAL_MACHINE, key, w!("~MHz")).unwrap_or(0);

    let _ = writeln!(out, "\n[Processor]\n{name}");
    let top = classes.iter().copied().max().unwrap_or(0);
    let fast = classes.iter().filter(|&&c| c == top).count();
    let split = if fast < classes.len() {
        format!(" ({} P + {} E)", fast, classes.len() - fast)
    } else {
        String::new()
    };
    let _ = writeln!(out, "Cores: {}{split}, threads: {threads}", classes.len());
    if mhz > 0 {
        let _ = writeln!(out, "Base clock: {:.2} GHz", f64::from(mhz) / 1000.0);
    }
    for (level, &bytes) in cache_bytes.iter().enumerate().skip(1) {
        if bytes > 0 {
            let _ = writeln!(out, "L{level} cache: {:.1} MB", bytes as f64 / 1_048_576.0);
        }
    }
    if let Some(vendor) = read_reg_string(HKEY_LOCAL_MACHINE, key, w!("VendorIdentifier")) {
        let id = read_reg_string(HKEY_LOCAL_MACHINE, key, w!("Identifier")).unwrap_or_default();
        let _ = writeln!(out, "{vendor}, {id}");
    }
}

fn graphics_section(out: &mut String) {
    let _ = writeln!(out, "\n[Graphics]");
    // SAFETY: plain DXGI enumeration; the interfaces release themselves.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            let _ = writeln!(out, "Unavailable");
            return;
        };
        let mut seen: Vec<(u32, i32)> = Vec::new();
        let mut index = 0u32;
        while let Ok(adapter) = factory.EnumAdapters1(index) {
            index += 1;
            let Ok(desc) = adapter.GetDesc1() else {
                continue;
            };
            let luid = (desc.AdapterLuid.LowPart, desc.AdapterLuid.HighPart);
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || seen.contains(&luid) {
                continue;
            }
            seen.push(luid);
            let _ = writeln!(out, "{}", wide_text(&desc.Description));
            let _ = writeln!(
                out,
                "  Dedicated memory: {}, shared memory: {}",
                size_text(desc.DedicatedVideoMemory as u64),
                size_text(desc.SharedSystemMemory as u64)
            );
            if let Ok(v) = adapter.CheckInterfaceSupport(&IDXGIDevice::IID) {
                let _ = writeln!(
                    out,
                    "  Driver: {}.{}.{}.{}",
                    (v >> 48) & 0xFFFF,
                    (v >> 32) & 0xFFFF,
                    (v >> 16) & 0xFFFF,
                    v & 0xFFFF
                );
            }
            let _ = writeln!(
                out,
                "  Vendor/device ID: {:04X}:{:04X}",
                desc.VendorId, desc.DeviceId
            );
        }
    }
}

fn memory_section(out: &mut String, summary: &str) {
    let _ = writeln!(out, "\n[Memory]\n{summary}");
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `dwLength` is set.
    if unsafe { GlobalMemoryStatusEx(&mut status) }.is_ok() {
        let _ = writeln!(
            out,
            "Available: {} of {} ({}% in use)",
            size_text(status.ullAvailPhys),
            size_text(status.ullTotalPhys),
            status.dwMemoryLoad
        );
        let _ = writeln!(out, "Commit limit: {}", size_text(status.ullTotalPageFile));
    }
    for m in memory_modules() {
        let mut parts = vec![size_text(m.size_mb * 1_048_576)];
        if m.configured_mts > 0 {
            parts.push(format!("{} MT/s", m.configured_mts));
        }
        if m.rated_mts > 0 && m.rated_mts != m.configured_mts {
            parts.push(format!("rated {} MT/s", m.rated_mts));
        }
        for text in [m.manufacturer, m.part_number] {
            if !text.is_empty() {
                parts.push(text);
            }
        }
        let _ = writeln!(out, "{}: {}", m.slot, parts.join(", "));
    }
}

fn display_section(out: &mut String) {
    let _ = writeln!(out, "\n[Displays]");
    for (i, monitor) in enumerate_monitors().iter().enumerate() {
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        let mut mode = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        // SAFETY: the sizes are set and `szDevice` is NUL-terminated by Windows.
        let has_mode = unsafe {
            GetMonitorInfoW(
                HMONITOR(monitor.hmonitor as *mut core::ffi::c_void),
                &mut info as *mut MONITORINFOEXW as *mut MONITORINFO,
            )
            .as_bool()
                && EnumDisplaySettingsW(
                    PCWSTR(info.szDevice.as_ptr()),
                    ENUM_CURRENT_SETTINGS,
                    &mut mode,
                )
                .as_bool()
        };
        let scale = (monitor.dpi as f32 / 96.0 * 100.0).round() as u32;
        let primary = if monitor.is_primary { ", primary" } else { "" };
        let detail = if has_mode {
            format!(
                "{} × {} @ {} Hz, {} bit",
                mode.dmPelsWidth, mode.dmPelsHeight, mode.dmDisplayFrequency, mode.dmBitsPerPel
            )
        } else {
            format!("{} × {}", monitor.width(), monitor.height())
        };
        let _ = writeln!(out, "{}: {detail}, scale {scale}%{primary}", i + 1);
    }
}

fn storage_section(out: &mut String) {
    let _ = writeln!(out, "\n[Storage]");
    // SAFETY: no arguments.
    let mask = unsafe { GetLogicalDrives() };
    for bit in 0..26u8 {
        if mask & (1 << bit) == 0 {
            continue;
        }
        let letter = char::from(b'A' + bit);
        let root: Vec<u16> = format!("{letter}:\\\0").encode_utf16().collect();
        let path = PCWSTR(root.as_ptr());
        let (mut total, mut free) = (0u64, 0u64);
        let mut fs_name = [0u16; 32];
        // SAFETY: `root` is NUL-terminated and outlives the calls. Only fixed
        // drives are queried, so a dead network share cannot stall the click.
        unsafe {
            if GetDriveTypeW(path) != DRIVE_FIXED
                || GetDiskFreeSpaceExW(path, None, Some(&mut total), Some(&mut free)).is_err()
            {
                continue;
            }
            if GetVolumeInformationW(path, None, None, None, None, Some(&mut fs_name)).is_err() {
                fs_name[0] = 0;
            }
        }
        let _ = writeln!(
            out,
            "{letter}: {} free of {} {}",
            size_text(free),
            size_text(total),
            wide_text(&fs_name)
        );
    }
}

fn wide_text(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

fn size_text(bytes: u64) -> String {
    let gib = bytes as f64 / GIB;
    if gib >= 1.0 {
        format!("{gib:.1} GB")
    } else {
        format!("{} MB", bytes / 1_048_576)
    }
}

/// The full plain-text report copied by "Copy Specs".
pub fn get_detailed_spec_report() -> String {
    let specs = get_system_specs();
    let bios = w!(r"HARDWARE\DESCRIPTION\System\BIOS");
    let nt = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let reg = |key: PCWSTR, value: PCWSTR| {
        read_reg_string(HKEY_LOCAL_MACHINE, key, value).unwrap_or_default()
    };

    let mut out = format!("GlassShell {} system report\n", env!("CARGO_PKG_VERSION"));

    let _ = writeln!(out, "\n[Computer]\nName: {}", specs.computer_name);
    let _ = writeln!(
        out,
        "Model: {} {}",
        reg(bios, w!("SystemManufacturer")),
        specs.model_line
    );
    let _ = writeln!(
        out,
        "Motherboard: {} {}",
        reg(bios, w!("BaseBoardManufacturer")),
        reg(bios, w!("BaseBoardProduct"))
    );
    let _ = writeln!(
        out,
        "BIOS: {} {} ({})",
        reg(bios, w!("BIOSVendor")),
        reg(bios, w!("BIOSVersion")),
        reg(bios, w!("BIOSReleaseDate"))
    );

    cpu_section(&mut out, &specs.processor);
    graphics_section(&mut out);
    memory_section(&mut out, &specs.memory);
    display_section(&mut out);
    storage_section(&mut out);

    let _ = writeln!(out, "\n[System]\nOS: {} {}", specs.os_name, specs.os_build);
    let _ = writeln!(
        out,
        "Edition: {}, {}",
        reg(nt, w!("EditionID")),
        std::env::consts::ARCH
    );
    // SAFETY: no arguments.
    let minutes = unsafe { GetTickCount64() } / 60_000;
    let _ = writeln!(
        out,
        "Uptime: {} d {} h {} min",
        minutes / 1440,
        minutes / 60 % 24,
        minutes % 60
    );
    match get_battery_status_full() {
        Some((pct, charging, saver)) => {
            let _ = writeln!(
                out,
                "Battery: {pct}%{}{}",
                if charging { ", on AC power" } else { "" },
                if saver { ", battery saver" } else { "" }
            );
        }
        None => {
            let _ = writeln!(out, "Battery: none");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_modules_skip_empty_slots_and_read_strings() {
        let mut populated = vec![0u8; 0x22];
        populated[0] = 17;
        populated[1] = 0x22;
        populated[0x0C..0x0E].copy_from_slice(&8192u16.to_le_bytes());
        populated[0x10] = 1;
        populated[0x15..0x17].copy_from_slice(&5600u16.to_le_bytes());
        populated[0x17] = 2;
        populated[0x1A] = 3;
        populated[0x20..0x22].copy_from_slice(&4800u16.to_le_bytes());
        populated.extend_from_slice(b"DIMM A\0Acme\0PN-1 \0\0");

        let mut empty = vec![0u8; 0x22];
        empty[0] = 17;
        empty[1] = 0x22;
        empty.extend_from_slice(&[0, 0]);

        let table: Vec<u8> = [populated, empty].concat();
        let mut raw = vec![0u8; 4];
        raw.extend_from_slice(&(table.len() as u32).to_le_bytes());
        raw.extend_from_slice(&table);

        assert_eq!(
            parse_memory_modules(&raw),
            vec![MemoryModule {
                slot: "DIMM A".into(),
                manufacturer: "Acme".into(),
                part_number: "PN-1".into(),
                size_mb: 8192,
                rated_mts: 5600,
                configured_mts: 4800,
            }]
        );
    }
}
