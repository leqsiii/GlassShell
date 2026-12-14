//! Pure-Rust PKZIP Store (method 0 + IEEE CRC-32) writer and reader
//! for portable settings backups and diagnostics bundles.

use std::fs;
use std::path::Path;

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

fn validate_entry_name(name: &str) -> Result<String, String> {
    let normalized = name.replace('\\', "/");
    if normalized.is_empty()
        || normalized.starts_with('/')
        || normalized.contains(':')
        || normalized.split('/').any(|seg| seg == ".." || seg == ".")
    {
        return Err(format!("Unsafe archive entry path rejected: {name}"));
    }
    Ok(normalized)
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
        let name_len = u16::try_from(name_bytes.len()).map_err(|_| "Filename too long".to_string())?;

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

pub fn read_zip_bytes(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut eocd_pos = None;
    let min_pos = bytes.len().saturating_sub(65_557);
    for i in (min_pos..=bytes.len().saturating_sub(22)).rev() {
        if read_u32(bytes, i)? == 0x0605_4B50 {
            eocd_pos = Some(i);
            break;
        }
    }
    let eocd = eocd_pos.ok_or("Invalid ZIP: missing end of central directory")?;
    let count = read_u16(bytes, eocd + 10)? as usize;
    let cd_size = read_u32(bytes, eocd + 12)? as usize;
    let cd_offset = read_u32(bytes, eocd + 16)? as usize;

    if cd_offset.saturating_add(cd_size) > bytes.len() {
        return Err("Corrupted ZIP central directory bounds".to_string());
    }

    let mut pos = cd_offset;
    let mut result = Vec::with_capacity(count);
    for _ in 0..count {
        if read_u32(bytes, pos)? != 0x0201_4B50 {
            return Err("Corrupted ZIP central directory signature".to_string());
        }
        let method = read_u16(bytes, pos + 10)?;
        if method != 0 {
            return Err(format!(
                "Unsupported ZIP compression method {method} (only Store method 0 supported for internal backup ZIPs)"
            ));
        }
        let expected_crc = read_u32(bytes, pos + 16)?;
        let comp_size = read_u32(bytes, pos + 20)? as usize;
        let uncomp_size = read_u32(bytes, pos + 24)? as usize;
        let name_len = read_u16(bytes, pos + 28)? as usize;
        let extra_len = read_u16(bytes, pos + 30)? as usize;
        let comment_len = read_u16(bytes, pos + 32)? as usize;
        let local_off = read_u32(bytes, pos + 42)? as usize;

        let name_start = pos + 46;
        let name_end = name_start + name_len;
        let name_raw = std::str::from_utf8(bytes.get(name_start..name_end).ok_or("Truncated ZIP name")?)
            .map_err(|_| "Invalid UTF-8 filename in ZIP".to_string())?;
        let name = validate_entry_name(name_raw)?;

        if read_u32(bytes, local_off)? != 0x0403_4B50 {
            return Err("Corrupted ZIP local file header".to_string());
        }
        let l_name_len = read_u16(bytes, local_off + 26)? as usize;
        let l_extra_len = read_u16(bytes, local_off + 28)? as usize;
        let data_start = local_off + 30 + l_name_len + l_extra_len;
        let data_end = data_start
            .checked_add(comp_size)
            .ok_or("ZIP entry size overflow")?;
        if comp_size != uncomp_size || data_end > bytes.len() {
            return Err("Corrupted ZIP entry data bounds".to_string());
        }
        let payload = bytes[data_start..data_end].to_vec();
        if crc32(&payload) != expected_crc {
            return Err(format!("CRC-32 mismatch for archive entry '{name}'"));
        }
        result.push((name, payload));
        pos = name_end + extra_len + comment_len;
    }

    Ok(result)
}

pub fn read_zip_archive(src: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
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
}
