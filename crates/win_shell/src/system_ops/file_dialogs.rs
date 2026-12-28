//! Open and save dialogs.

use super::*;

pub fn pick_export_zip_path(owner: HWND, default_name: &str, title: &str) -> Option<PathBuf> {
    unsafe {
        let mut buf = vec![0u16; 520];
        let def = to_wide(default_name);
        let copy_len = def.len().min(buf.len());
        buf[..copy_len].copy_from_slice(&def[..copy_len]);

        let filter: Vec<u16> = "GlassShell Backup Archive (*.zip)\0*.zip\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let def_ext = to_wide("zip");
        let title = to_wide(title);

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            lpstrDefExt: PCWSTR(def_ext.as_ptr()),
            Flags: OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetSaveFileNameW(&mut ofn).as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(PathBuf::from(String::from_utf16_lossy(&buf[..end])))
        } else {
            None
        }
    }
}

pub fn pick_import_backup_path(owner: HWND, title: &str) -> Option<PathBuf> {
    unsafe {
        let mut buf = vec![0u16; 520];
        let filter: Vec<u16> =
            "GlassShell Backup (*.zip;*.toml)\0*.zip;*.toml\0All Files (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = to_wide(title);

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetOpenFileNameW(&mut ofn).as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let path = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
            if Path::new(&path).exists() {
                return Some(path);
            }
        }
        None
    }
}

pub fn pick_export_config_path(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let mut buf = vec![0u16; 520];
        let default_name = to_wide("GlassShell-backup.toml");
        buf[..default_name.len()].copy_from_slice(&default_name);

        let filter: Vec<u16> = "GlassShell Config (*.toml)\0*.toml\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let def_ext = to_wide("toml");
        let title = to_wide("Export GlassShell Settings Backup");

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            lpstrDefExt: PCWSTR(def_ext.as_ptr()),
            Flags: OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetSaveFileNameW(&mut ofn).as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            Some(PathBuf::from(String::from_utf16_lossy(&buf[..end])))
        } else {
            None
        }
    }
}

pub fn pick_import_config_path(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let mut buf = vec![0u16; 520];
        let filter: Vec<u16> = "GlassShell Config (*.toml)\0*.toml\0All Files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
        let title = to_wide("Import GlassShell Settings Backup");

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetOpenFileNameW(&mut ofn).as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let path = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
            if Path::new(&path).exists() {
                return Some(path);
            }
        }
        None
    }
}

/// Opens the native Windows file picker for selecting an application executable or shortcut
/// (e.g. Spotify.exe, Discord.exe, Telegram.exe) to add to Control Center or Dock.
pub fn pick_executable_path(owner: HWND, title: &str) -> Option<PathBuf> {
    unsafe {
        let mut buf = vec![0u16; 1024];
        let filter: Vec<u16> =
            "Applications (*.exe;*.lnk;*.bat;*.cmd)\0*.exe;*.lnk;*.bat;*.cmd\0All Files (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = to_wide(title);

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetOpenFileNameW(&mut ofn).as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let path = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
            if Path::new(&path).exists() {
                return Some(path);
            }
        }
        None
    }
}

/// Opens the native Windows file picker for selecting a local photo (JPG/PNG/BMP/WebP/GIF)
/// for the desktop Photos widget.
pub fn pick_image_path(owner: HWND, title: &str) -> Option<PathBuf> {
    unsafe {
        let mut buf = vec![0u16; 1024];
        let filter: Vec<u16> =
            "Images (*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.gif)\0*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.gif\0All Files (*.*)\0*.*\0\0"
                .encode_utf16()
                .collect();
        let title = to_wide(title);

        let mut ofn = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: PCWSTR(filter.as_ptr()),
            lpstrFile: windows::core::PWSTR(buf.as_mut_ptr()),
            nMaxFile: buf.len() as u32,
            lpstrTitle: PCWSTR(title.as_ptr()),
            Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
            ..Default::default()
        };

        if GetOpenFileNameW(&mut ofn).as_bool() {
            let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let path = PathBuf::from(String::from_utf16_lossy(&buf[..end]));
            if Path::new(&path).exists() {
                return Some(path);
            }
        }
        None
    }
}
