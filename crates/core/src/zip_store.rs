//! Pure-Rust PKZIP Store (method 0 + IEEE CRC-32) writer and reader
//! for portable settings backups and diagnostics bundles.

use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path};

pub const MAX_ZIP_ENTRIES: usize = 2_048;
pub const MAX_ZIP_ENTRY_BYTES: u64 = 128 * 1024 * 1024;
pub const MAX_ZIP_TOTAL_UNCOMPRESSED_BYTES: u64 = 256 * 1024 * 1024;
pub const MAX_ZIP_ENTRY_PATH_LEN: usize = 260;

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

pub fn is_windows_reserved_device_name(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or("");
    matches!(
        stem.to_ascii_uppercase().as_str(),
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

pub fn validate_archive_entry_path(
    name: &str,
    allow_dir_trailing_slash: bool,
) -> Result<(String, bool), String> {
    if name.is_empty()
        || name.len() > MAX_ZIP_ENTRY_PATH_LEN
        || name.contains('\0')
        || name.chars().any(|c| c.is_control())
        || name.contains(':')
    {
        return Err(format!("Unsafe archive entry path rejected: {name}"));
    }

    let normalized = name.replace('\\', "/");
    if normalized.starts_with('/') {
        return Err(format!("Unsafe archive entry path rejected: {name}"));
    }

    let (clean, is_dir) = if let Some(stripped) = normalized.strip_suffix('/') {
        if !allow_dir_trailing_slash || stripped.is_empty() || stripped.ends_with('/') {
            return Err(format!("Unsafe archive entry path rejected: {name}"));
        }
        (stripped.to_string(), true)
    } else {
        (normalized, false)
    };

    for seg in clean.split('/') {
        if seg.is_empty()
            || seg == "."
            || seg == ".."
            || seg.trim() != seg
            || seg.ends_with('.')
            || seg
                .chars()
                .any(|c| matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
            || is_windows_reserved_device_name(seg)
        {
            return Err(format!("Unsafe archive entry path rejected: {name}"));
        }
    }

    let mut has_normal = false;
    for comp in Path::new(&clean).components() {
        match comp {
            Component::Normal(_) => has_normal = true,
            _ => return Err(format!("Unsafe archive entry path rejected: {name}")),
        }
    }
    if !has_normal {
        return Err(format!("Unsafe archive entry path rejected: {name}"));
    }

    Ok((clean, is_dir))
}

fn validate_entry_name(name: &str) -> Result<String, String> {
    validate_archive_entry_path(name, false).map(|(p, _)| p)
}

pub fn write_zip_bytes(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut central = Vec::new();

    for (raw_name, data) in entries {
        let name = validate_entry_name(raw_name)?;
        let name_bytes = name.as_bytes();
        let crc = crc32(data);
        let size = u32::try_from(data.len()).map_err(|_| "Archive entry too large".to_string())?;
        let local_offset = u32::try_from(out.len()).map_err(|_| "Archive too large".to_string())?;
        let name_len =
            u16::try_from(name_bytes.len()).map_err(|_| "Filename too long".to_string())?;

        // Local file header
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        out.extend_from_slice(&0u16.to_le_bytes()); // compression = 0 (store)
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header
        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        central.extend_from_slice(&0u16.to_le_bytes()); // compression = 0
        central.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central.extend_from_slice(&0u16.to_le_bytes()); // mod date
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attr
        central.extend_from_slice(&0u32.to_le_bytes()); // external attr
        central.extend_from_slice(&local_offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = u32::try_from(out.len()).map_err(|_| "Archive too large".to_string())?;
    let cd_size = u32::try_from(central.len()).map_err(|_| "Central dir too large".to_string())?;
    let count = u16::try_from(entries.len()).map_err(|_| "Too many entries".to_string())?;
    out.extend_from_slice(&central);

    // End of central directory record
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk num
    out.extend_from_slice(&0u16.to_le_bytes()); // cd start disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len

    Ok(out)
}

pub fn write_zip_archive(dest: &Path, entries: &[(&str, &[u8])]) -> Result<(), String> {
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
    }
    let bytes = write_zip_bytes(entries)?;
    let tmp = dest.with_extension("zip.tmp");
    fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    fs::rename(&tmp, dest)
        .or_else(|_| {
            let _ = fs::remove_file(&tmp);
            fs::write(dest, &bytes)
        })
        .map_err(|e| e.to_string())
}

fn read_u16(b: &[u8], off: usize) -> Result<u16, String> {
    let s = b.get(off..off + 2).ok_or("Truncated ZIP header")?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32(b: &[u8], off: usize) -> Result<u32, String> {
    let s = b.get(off..off + 4).ok_or("Truncated ZIP header")?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn locate_eocd(bytes: &[u8]) -> Result<(usize, usize, usize, usize), String> {
    if bytes.len() < 22 {
        return Err("Invalid ZIP: file too small".to_string());
    }
    let mut eocd_pos = None;
    let min_pos = bytes.len().saturating_sub(65_557);
    for i in (min_pos..=bytes.len() - 22).rev() {
        if read_u32(bytes, i)? == 0x0605_4B50 {
            let comment_len = read_u16(bytes, i + 20)? as usize;
            if i + 22 + comment_len <= bytes.len() {
                eocd_pos = Some(i);
                break;
            }
        }
    }
    let eocd = eocd_pos.ok_or("Invalid ZIP: missing end of central directory")?;
    let disk_num = read_u16(bytes, eocd + 4)?;
    let cd_start_disk = read_u16(bytes, eocd + 6)?;
    let disk_entries = read_u16(bytes, eocd + 8)?;
    let total_entries = read_u16(bytes, eocd + 10)?;
    if disk_num != 0 || cd_start_disk != 0 || disk_entries != total_entries {
        return Err("Unsupported multi-disk ZIP archive".to_string());
    }
    let cd_size_u32 = read_u32(bytes, eocd + 12)?;
    let cd_offset_u32 = read_u32(bytes, eocd + 16)?;
    if total_entries == 0xFFFF || cd_size_u32 == 0xFFFF_FFFF || cd_offset_u32 == 0xFFFF_FFFF {
        return Err("Unsupported ZIP64 archive".to_string());
    }
    let cd_size = cd_size_u32 as usize;
    let cd_offset = cd_offset_u32 as usize;
    let cd_end = cd_offset
        .checked_add(cd_size)
        .ok_or("Corrupted ZIP central directory bounds")?;
    if cd_end > eocd {
        return Err("Corrupted ZIP central directory bounds".to_string());
    }
    Ok((eocd, total_entries as usize, cd_offset, cd_size))
}

fn check_non_overlapping_ranges(ranges: &mut [(usize, usize)]) -> Result<(), String> {
    ranges.sort_by_key(|r| (r.0, r.1));
    for pair in ranges.windows(2) {
        if pair[0].1 > pair[1].0 {
            return Err("Rejected ZIP archive with overlapping entry byte ranges".to_string());
        }
    }
    Ok(())
}

fn register_path_collision_check(
    clean_path: &str,
    is_dir: bool,
    seen_paths: &mut HashSet<String>,
    file_paths: &mut HashSet<String>,
    dir_prefixes: &mut HashSet<String>,
) -> Result<(), String> {
    let lower = clean_path.to_ascii_lowercase();
    if !seen_paths.insert(lower.clone()) {
        return Err(format!(
            "Duplicate archive entry path rejected: {clean_path}"
        ));
    }
    if is_dir {
        if file_paths.contains(&lower) {
            return Err(format!(
                "Archive path collides with existing file entry: {clean_path}"
            ));
        }
        dir_prefixes.insert(lower.clone());
    } else {
        if dir_prefixes.contains(&lower) {
            return Err(format!(
                "Archive file collides with existing directory entry: {clean_path}"
            ));
        }
        file_paths.insert(lower.clone());
    }

    let mut cur = lower.as_str();
    while let Some((parent, _)) = cur.rsplit_once('/') {
        if file_paths.contains(parent) {
            return Err(format!(
                "Archive entry parent collides with file entry: {clean_path}"
            ));
        }
        dir_prefixes.insert(parent.to_string());
        cur = parent;
    }
    Ok(())
}

/// Validates a ZIP archive (Store method 0 or Deflate method 8) before extraction by any extractor.
/// Rejects path traversal / Zip Slip, reserved Windows names, duplicates, symlinks, CD/LFH spoofing,
/// entry count/size bombs, and overlapping-offset ZIP bombs.
pub fn validate_zip_bytes_with_limits(
    bytes: &[u8],
    max_entries: usize,
    max_entry_bytes: u64,
    max_total_bytes: u64,
) -> Result<Vec<String>, String> {
    let (_eocd, count, cd_offset, cd_size) = locate_eocd(bytes)?;
    if count > max_entries {
        return Err(format!(
            "ZIP archive entry count {count} exceeds limit {max_entries}"
        ));
    }
    let cd_end = cd_offset + cd_size;

    let mut pos = cd_offset;
    let mut validated = Vec::with_capacity(count);
    let mut seen_paths = HashSet::with_capacity(count);
    let mut file_paths = HashSet::with_capacity(count);
    let mut dir_prefixes = HashSet::new();
    let mut occupied_ranges: Vec<(usize, usize)> = Vec::with_capacity(count);
    let mut total_uncomp: u64 = 0;

    for _ in 0..count {
        if pos + 46 > cd_end || read_u32(bytes, pos)? != 0x0201_4B50 {
            return Err("Corrupted ZIP central directory signature".to_string());
        }
        let gp_flags = read_u16(bytes, pos + 8)?;
        if (gp_flags & 0x0001) != 0 {
            return Err("Encrypted ZIP entries are not supported".to_string());
        }
        let method = read_u16(bytes, pos + 10)?;
        if method != 0 && method != 8 {
            return Err(format!("Unsupported ZIP compression method {method}"));
        }
        let comp_size_u32 = read_u32(bytes, pos + 20)?;
        let uncomp_size_u32 = read_u32(bytes, pos + 24)?;
        let local_off_u32 = read_u32(bytes, pos + 42)?;
        if comp_size_u32 == 0xFFFF_FFFF
            || uncomp_size_u32 == 0xFFFF_FFFF
            || local_off_u32 == 0xFFFF_FFFF
        {
            return Err("Unsupported ZIP64 entry size or offset".to_string());
        }
        let comp_size = comp_size_u32 as usize;
        let uncomp_size = uncomp_size_u32 as u64;
        if method == 0 && comp_size as u64 != uncomp_size {
            return Err("Corrupted ZIP Store entry size mismatch".to_string());
        }
        if uncomp_size > max_entry_bytes {
            return Err(format!(
                "ZIP entry uncompressed size {uncomp_size} exceeds limit {max_entry_bytes}"
            ));
        }
        total_uncomp = total_uncomp
            .checked_add(uncomp_size)
            .ok_or("ZIP total uncompressed size overflow")?;
        if total_uncomp > max_total_bytes {
            return Err(format!(
                "ZIP total uncompressed size {total_uncomp} exceeds limit {max_total_bytes}"
            ));
        }

        let name_len = read_u16(bytes, pos + 28)? as usize;
        let extra_len = read_u16(bytes, pos + 30)? as usize;
        let comment_len = read_u16(bytes, pos + 32)? as usize;
        let external_attr = read_u32(bytes, pos + 38)?;
        let unix_mode = (external_attr >> 16) as u16;
        if (unix_mode & 0o170000) == 0o120000 {
            return Err("Symlink entries in ZIP archives are forbidden".to_string());
        }

        let name_start = pos + 46;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or("ZIP central directory name overflow")?;
        if name_end > cd_end {
            return Err("Truncated ZIP name".to_string());
        }
        let cd_name_bytes = &bytes[name_start..name_end];
        let name_raw = std::str::from_utf8(cd_name_bytes)
            .map_err(|_| "Invalid UTF-8 filename in ZIP".to_string())?;
        let (clean_path, is_dir) = validate_archive_entry_path(name_raw, true)?;
        if is_dir && (uncomp_size != 0 || comp_size != 0) {
            return Err(format!(
                "Directory ZIP entry '{clean_path}' must have zero payload size"
            ));
        }
        register_path_collision_check(
            &clean_path,
            is_dir,
            &mut seen_paths,
            &mut file_paths,
            &mut dir_prefixes,
        )?;

        let local_off = local_off_u32 as usize;
        if local_off.checked_add(30).is_none_or(|end| end > cd_offset)
            || read_u32(bytes, local_off)? != 0x0403_4B50
        {
            return Err("Corrupted ZIP local file header".to_string());
        }
        let l_method = read_u16(bytes, local_off + 8)?;
        if l_method != method {
            return Err("ZIP local/central compression method mismatch".to_string());
        }
        let l_comp_size = read_u32(bytes, local_off + 18)?;
        let l_uncomp_size = read_u32(bytes, local_off + 22)?;
        if (gp_flags & 0x0008) == 0
            && (l_comp_size != comp_size_u32 || l_uncomp_size != uncomp_size_u32)
        {
            return Err("ZIP local/central entry size mismatch".to_string());
        }
        let l_name_len = read_u16(bytes, local_off + 26)? as usize;
        let l_extra_len = read_u16(bytes, local_off + 28)? as usize;
        let l_name_start = local_off + 30;
        let l_name_end = l_name_start
            .checked_add(l_name_len)
            .ok_or("ZIP local header name overflow")?;
        if l_name_end > cd_offset || &bytes[l_name_start..l_name_end] != cd_name_bytes {
            return Err("ZIP local/central filename mismatch".to_string());
        }
        let data_start = l_name_end
            .checked_add(l_extra_len)
            .ok_or("ZIP local header extra overflow")?;
        let data_end = data_start
            .checked_add(comp_size)
            .ok_or("ZIP entry size overflow")?;
        if data_end > cd_offset {
            return Err("Corrupted ZIP entry data bounds".to_string());
        }
        occupied_ranges.push((local_off, data_end));

        validated.push(clean_path);
        pos = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .ok_or("ZIP central directory entry overflow")?;
        if pos > cd_end {
            return Err("Corrupted ZIP central directory entry bounds".to_string());
        }
    }

    check_non_overlapping_ranges(&mut occupied_ranges)?;
    Ok(validated)
}

pub fn validate_zip_bytes_for_extraction(bytes: &[u8]) -> Result<Vec<String>, String> {
    validate_zip_bytes_with_limits(
        bytes,
        MAX_ZIP_ENTRIES,
        MAX_ZIP_ENTRY_BYTES,
        MAX_ZIP_TOTAL_UNCOMPRESSED_BYTES,
    )
}

pub fn validate_zip_archive_for_extraction(zip_path: &Path) -> Result<Vec<String>, String> {
    let meta = fs::metadata(zip_path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_ZIP_TOTAL_UNCOMPRESSED_BYTES {
        return Err(format!(
            "ZIP archive size {} exceeds maximum allowed limit {}",
            meta.len(),
            MAX_ZIP_TOTAL_UNCOMPRESSED_BYTES
        ));
    }
    let bytes = fs::read(zip_path).map_err(|e| e.to_string())?;
    validate_zip_bytes_for_extraction(&bytes)
}

pub fn read_zip_bytes_with_limits(
    bytes: &[u8],
    max_entries: usize,
    max_entry_bytes: u64,
    max_total_bytes: u64,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    let (_eocd, count, cd_offset, cd_size) = locate_eocd(bytes)?;
    if count > max_entries {
        return Err(format!(
            "ZIP archive entry count {count} exceeds limit {max_entries}"
        ));
    }
    let cd_end = cd_offset + cd_size;

    let mut pos = cd_offset;
    let mut result = Vec::with_capacity(count);
    let mut seen_paths = HashSet::with_capacity(count);
    let mut file_paths = HashSet::with_capacity(count);
    let mut dir_prefixes = HashSet::new();
    let mut occupied_ranges: Vec<(usize, usize)> = Vec::with_capacity(count);
    let mut total_uncomp: u64 = 0;

    for _ in 0..count {
        if pos + 46 > cd_end || read_u32(bytes, pos)? != 0x0201_4B50 {
            return Err("Corrupted ZIP central directory signature".to_string());
        }
        let gp_flags = read_u16(bytes, pos + 8)?;
        if (gp_flags & 0x0001) != 0 {
            return Err("Encrypted ZIP entries are not supported".to_string());
        }
        let method = read_u16(bytes, pos + 10)?;
        if method != 0 {
            return Err(format!(
                "Unsupported ZIP compression method {method} (only Store method 0 supported for internal backup ZIPs)"
            ));
        }
        let expected_crc = read_u32(bytes, pos + 16)?;
        let comp_size_u32 = read_u32(bytes, pos + 20)?;
        let uncomp_size_u32 = read_u32(bytes, pos + 24)?;
        let local_off_u32 = read_u32(bytes, pos + 42)?;
        if comp_size_u32 == 0xFFFF_FFFF
            || uncomp_size_u32 == 0xFFFF_FFFF
            || local_off_u32 == 0xFFFF_FFFF
        {
            return Err("Unsupported ZIP64 entry size or offset".to_string());
        }
        let comp_size = comp_size_u32 as usize;
        let uncomp_size = uncomp_size_u32 as usize;
        if comp_size != uncomp_size {
            return Err("Corrupted ZIP entry data bounds".to_string());
        }
        if (uncomp_size as u64) > max_entry_bytes {
            return Err(format!(
                "ZIP entry size {uncomp_size} exceeds limit {max_entry_bytes}"
            ));
        }
        total_uncomp = total_uncomp
            .checked_add(uncomp_size as u64)
            .ok_or("ZIP total uncompressed size overflow")?;
        if total_uncomp > max_total_bytes {
            return Err(format!(
                "ZIP total uncompressed size {total_uncomp} exceeds limit {max_total_bytes}"
            ));
        }

        let name_len = read_u16(bytes, pos + 28)? as usize;
        let extra_len = read_u16(bytes, pos + 30)? as usize;
        let comment_len = read_u16(bytes, pos + 32)? as usize;
        let external_attr = read_u32(bytes, pos + 38)?;
        let unix_mode = (external_attr >> 16) as u16;
        if (unix_mode & 0o170000) == 0o120000 {
            return Err("Symlink entries in ZIP archives are forbidden".to_string());
        }

        let name_start = pos + 46;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or("ZIP central directory name overflow")?;
        if name_end > cd_end {
            return Err("Truncated ZIP name".to_string());
        }
        let cd_name_bytes = &bytes[name_start..name_end];
        let name_raw = std::str::from_utf8(cd_name_bytes)
            .map_err(|_| "Invalid UTF-8 filename in ZIP".to_string())?;
        let name = validate_entry_name(name_raw)?;
        register_path_collision_check(
            &name,
            false,
            &mut seen_paths,
            &mut file_paths,
            &mut dir_prefixes,
        )?;

        let local_off = local_off_u32 as usize;
        if local_off.checked_add(30).is_none_or(|end| end > cd_offset)
            || read_u32(bytes, local_off)? != 0x0403_4B50
        {
            return Err("Corrupted ZIP local file header".to_string());
        }
        let l_method = read_u16(bytes, local_off + 8)?;
        if l_method != 0 {
            return Err("ZIP local/central compression method mismatch".to_string());
        }
        let l_name_len = read_u16(bytes, local_off + 26)? as usize;
        let l_extra_len = read_u16(bytes, local_off + 28)? as usize;
        let l_name_start = local_off + 30;
        let l_name_end = l_name_start
            .checked_add(l_name_len)
            .ok_or("ZIP local header name overflow")?;
        if l_name_end > cd_offset || &bytes[l_name_start..l_name_end] != cd_name_bytes {
            return Err("ZIP local/central filename mismatch".to_string());
        }
        let data_start = l_name_end
            .checked_add(l_extra_len)
            .ok_or("ZIP local header extra overflow")?;
        let data_end = data_start
            .checked_add(comp_size)
            .ok_or("ZIP entry size overflow")?;
        if data_end > cd_offset {
            return Err("Corrupted ZIP entry data bounds".to_string());
        }
        occupied_ranges.push((local_off, data_end));

        let payload = bytes[data_start..data_end].to_vec();
        if crc32(&payload) != expected_crc {
            return Err(format!("CRC-32 mismatch for archive entry '{name}'"));
        }
        result.push((name, payload));
        pos = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .ok_or("ZIP central directory entry overflow")?;
        if pos > cd_end {
            return Err("Corrupted ZIP central directory entry bounds".to_string());
        }
    }

    check_non_overlapping_ranges(&mut occupied_ranges)?;
    Ok(result)
}

pub fn read_zip_bytes(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    read_zip_bytes_with_limits(
        bytes,
        MAX_ZIP_ENTRIES,
        MAX_ZIP_ENTRY_BYTES,
        MAX_ZIP_TOTAL_UNCOMPRESSED_BYTES,
    )
}

pub fn read_zip_archive(src: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let meta = fs::metadata(src).map_err(|e| e.to_string())?;
    if meta.len() > MAX_ZIP_TOTAL_UNCOMPRESSED_BYTES {
        return Err(format!(
            "ZIP archive size {} exceeds maximum allowed limit {}",
            meta.len(),
            MAX_ZIP_TOTAL_UNCOMPRESSED_BYTES
        ));
    }
    let bytes = fs::read(src).map_err(|e| e.to_string())?;
    read_zip_bytes(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_standard_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn zip_roundtrip_and_path_traversal_rejection() {
        let zip = write_zip_bytes(&[
            ("manifest.toml", b"version = \"1.0.0\"\n"),
            ("nested/settings.toml", b"[general]\nlanguage = \"uk\"\n"),
        ])
        .unwrap();
        let entries = read_zip_bytes(&zip).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, "manifest.toml");
        assert_eq!(entries[1].0, "nested/settings.toml");

        assert!(write_zip_bytes(&[("../evil.txt", b"x")]).is_err());
        assert!(write_zip_bytes(&[("C:/evil.txt", b"x")]).is_err());
    }

    type RawZipEntry<'a> = (&'a str, &'a str, &'a [u8], u32, Option<u32>);

    fn build_raw_zip(entries: &[RawZipEntry<'_>]) -> Vec<u8> {
        // tuple: (local_name, cd_name, data, external_attr, local_off_override)
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (local_name, cd_name, data, external_attr, local_off_override) in entries {
            let crc = crc32(data);
            let size = data.len() as u32;
            let local_offset = if let Some(ov) = local_off_override {
                *ov
            } else {
                let off = out.len() as u32;
                let lname = local_name.as_bytes();
                out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
                out.extend_from_slice(&20u16.to_le_bytes());
                out.extend_from_slice(&0x0800u16.to_le_bytes());
                out.extend_from_slice(&0u16.to_le_bytes());
                out.extend_from_slice(&0u16.to_le_bytes());
                out.extend_from_slice(&0u16.to_le_bytes());
                out.extend_from_slice(&crc.to_le_bytes());
                out.extend_from_slice(&size.to_le_bytes());
                out.extend_from_slice(&size.to_le_bytes());
                out.extend_from_slice(&(lname.len() as u16).to_le_bytes());
                out.extend_from_slice(&0u16.to_le_bytes());
                out.extend_from_slice(lname);
                out.extend_from_slice(data);
                off
            };

            let cname = cd_name.as_bytes();
            central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
            central.extend_from_slice(&((3u16 << 8) | 20u16).to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0x0800u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&(cname.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&external_attr.to_le_bytes());
            central.extend_from_slice(&local_offset.to_le_bytes());
            central.extend_from_slice(cname);
        }

        let cd_offset = out.len() as u32;
        let cd_size = central.len() as u32;
        let count = entries.len() as u16;
        out.extend_from_slice(&central);

        out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&count.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn zip_validator_rejects_zip_slip_duplicates_reserved_names_and_symlinks() {
        let zip_slip = build_raw_zip(&[("../escape.txt", "../escape.txt", b"evil", 0, None)]);
        assert!(validate_zip_bytes_for_extraction(&zip_slip).is_err());

        let dup_case = build_raw_zip(&[
            ("App.exe", "App.exe", b"a", 0, None),
            ("app.exe", "app.exe", b"b", 0, None),
        ]);
        assert!(validate_zip_bytes_for_extraction(&dup_case).is_err());

        let reserved = build_raw_zip(&[("CON.txt", "CON.txt", b"x", 0, None)]);
        assert!(validate_zip_bytes_for_extraction(&reserved).is_err());

        let mismatch = build_raw_zip(&[("../evil.txt", "safe.txt", b"x", 0, None)]);
        assert!(validate_zip_bytes_for_extraction(&mismatch).is_err());

        let symlink_attr = (0o120777u32) << 16;
        let symlink_zip = build_raw_zip(&[("link", "link", b"target", symlink_attr, None)]);
        assert!(validate_zip_bytes_for_extraction(&symlink_zip).is_err());
    }

    #[test]
    fn zip_reader_and_validator_reject_zip_bomb_limits_and_overlapping_offsets() {
        let three_entries =
            write_zip_bytes(&[("a.txt", b"1234"), ("b.txt", b"5678"), ("c.txt", b"9012")]).unwrap();

        // Entry count cap
        assert!(validate_zip_bytes_with_limits(&three_entries, 2, 1024, 1024).is_err());
        assert!(read_zip_bytes_with_limits(&three_entries, 2, 1024, 1024).is_err());

        // Single-file size cap
        assert!(validate_zip_bytes_with_limits(&three_entries, 10, 3, 1024).is_err());
        assert!(read_zip_bytes_with_limits(&three_entries, 10, 3, 1024).is_err());

        // Total unpacked bytes cap
        assert!(validate_zip_bytes_with_limits(&three_entries, 10, 10, 10).is_err());
        assert!(read_zip_bytes_with_limits(&three_entries, 10, 10, 10).is_err());

        // Overlapping-offset ZIP bomb (two CD entries pointing to local_off = 0)
        let overlap_zip = build_raw_zip(&[
            ("a.txt", "a.txt", b"payload", 0, None),
            ("a.txt", "b.txt", b"payload", 0, Some(0)),
        ]);
        assert!(validate_zip_bytes_for_extraction(&overlap_zip).is_err());
        assert!(read_zip_bytes(&overlap_zip).is_err());
    }
}
