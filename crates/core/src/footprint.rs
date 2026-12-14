//! System Footprint Center & Installation Ownership Manifest.
//!
//! Tracks strictly verified GlassShell-owned directories, files, and optional Windows integrations.

use crate::meta::{APP_EXE_NAME, APP_NAME, APP_VERSION, PORTABLE_MARKER_FILE};
use crate::paths;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FootprintKind {
    Executable,
    Directory,
    ConfigFile,
    RegistryValue,
    RegistryKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OwnershipStatus {
    ConfirmedOwned,
    DetectedLegacy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FootprintEntry {
    pub name: String,
    pub location: String,
    pub kind: FootprintKind,
    pub purpose: String,
    pub required: bool,
    pub optional: bool,
    pub user_enabled: bool,
    pub removable: bool,
    pub ownership: OwnershipStatus,
    pub size_bytes: u64,
    pub exists: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallationManifest {
    pub app_name: String,
    pub app_version: String,
    pub storage_mode: String,
    pub updated_unix_secs: u64,
    pub entries: Vec<FootprintEntry>,
}

pub fn dir_size_bytes(path: &Path) -> u64 {
    if path.is_file() {
        return fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    }
    let Ok(rd) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_file() {
            total = total.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
        } else if p.is_dir() {
            total = total.saturating_add(dir_size_bytes(&p));
        }
    }
    total
}

pub fn collect_system_footprint(autostart_enabled: bool, exe_path_override: Option<&Path>) -> InstallationManifest {
    let p = paths::current_paths();
    let exe_path = exe_path_override
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
        .unwrap_or_else(|| p.exe_dir.join(APP_EXE_NAME));

    let mut entries = Vec::new();

    entries.push(FootprintEntry {
        name: APP_EXE_NAME.to_string(),
        location: exe_path.display().to_string(),
        kind: FootprintKind::Executable,
        purpose: "Main standalone portable executable (UI, Dock, TopBar, PowerTools, Updater)".into(),
        required: true,
        optional: false,
        user_enabled: true,
        removable: false,
        ownership: OwnershipStatus::ConfirmedOwned,
        size_bytes: fs::metadata(&exe_path).map(|m| m.len()).unwrap_or(0),
        exists: exe_path.exists(),
    });

    let marker = p.marker_file_path();
    entries.push(FootprintEntry {
        name: PORTABLE_MARKER_FILE.to_string(),
        location: marker.display().to_string(),
        kind: FootprintKind::ConfigFile,
        purpose: "Portable mode marker (keeps all user data inside Data/)".into(),
        required: false,
        optional: true,
        user_enabled: marker.exists(),
        removable: true,
        ownership: OwnershipStatus::ConfirmedOwned,
        size_bytes: fs::metadata(&marker).map(|m| m.len()).unwrap_or(0),
        exists: marker.exists(),
    });

    let dirs = [
        ("Data/Config", p.config_dir(), "Settings, installation manifest & update history", true, false),
        ("Data/Backups", p.backups_dir(), "Portable ZIP configuration backups", false, true),
        ("Data/Cache", p.cache_dir.clone(), "Cached icon metadata & transient files", false, true),
        ("Data/Logs", p.logs_dir(), "Rolling diagnostic log files (redacted)", false, true),
        ("Data/Themes", p.themes_dir(), "Custom user theme presets", false, true),
        ("Data/Profiles", p.profiles_dir(), "User profile presets", false, true),
        ("Updates", p.updates_dir.clone(), "Downloaded update ZIPs, staging & rollback backup", false, true),
    ];

    for (name, path, purpose, required, removable) in dirs {
        entries.push(FootprintEntry {
            name: name.to_string(),
            location: path.display().to_string(),
            kind: FootprintKind::Directory,
            purpose: purpose.to_string(),
            required,
            optional: !required,
            user_enabled: path.exists(),
            removable,
            ownership: OwnershipStatus::ConfirmedOwned,
            size_bytes: dir_size_bytes(&path),
            exists: path.exists(),
        });
    }

    // Verified Windows Registry integration (opt-in only)
    entries.push(FootprintEntry {
        name: "Windows Autostart (Run\\GlassShell)".to_string(),
        location: r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run\GlassShell".to_string(),
        kind: FootprintKind::RegistryValue,
        purpose: "Optional sign-in startup registration (created only when enabled by user)".into(),
        required: false,
        optional: true,
        user_enabled: autostart_enabled,
        removable: true,
        ownership: OwnershipStatus::ConfirmedOwned,
        size_bytes: 0,
        exists: autostart_enabled,
    });

    entries.push(FootprintEntry {
        name: "HKCU\\Software\\GlassShell".to_string(),
        location: r"HKCU\Software\GlassShell".to_string(),
        kind: FootprintKind::RegistryKey,
        purpose: "Optional app-owned Windows shell metadata key".to_string(),
        required: false,
        optional: true,
        user_enabled: false,
        removable: true,
        ownership: OwnershipStatus::ConfirmedOwned,
        size_bytes: 0,
        exists: false,
    });

    // Legacy AppData location detection (read-only check, never assumed owned blindly)
    let legacy = paths::ResolvedPaths::legacy_appdata_dir();
    if legacy.exists() && legacy != p.data_dir {
        entries.push(FootprintEntry {
            name: "Legacy %APPDATA%\\GlassShell".to_string(),
            location: legacy.display().to_string(),
            kind: FootprintKind::Directory,
            purpose: "Legacy configuration directory from pre-portable versions".to_string(),
            required: false,
            optional: true,
            user_enabled: true,
            removable: true,
            ownership: OwnershipStatus::DetectedLegacy,
            size_bytes: dir_size_bytes(&legacy),
            exists: true,
        });
    }

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    InstallationManifest {
        app_name: APP_NAME.to_string(),
        app_version: APP_VERSION.to_string(),
        storage_mode: p.mode_label().to_string(),
        updated_unix_secs: ts,
        entries,
    }
}

pub fn save_manifest(manifest: &InstallationManifest) -> Result<PathBuf, String> {
    let dest = paths::current_paths().manifest_path();
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = toml::to_string_pretty(manifest).map_err(|e| e.to_string())?;
    fs::write(&dest, text).map_err(|e| e.to_string())?;
    Ok(dest)
}

pub fn export_manifest_to_path(manifest: &InstallationManifest, dest: &Path) -> Result<(), String> {
    let text = toml::to_string_pretty(manifest).map_err(|e| e.to_string())?;
    fs::write(dest, text).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footprint_manifest_tracks_portable_entries() {
        let manifest = collect_system_footprint(false, None);
        assert_eq!(manifest.app_name, "GlassShell");
        assert!(manifest.entries.iter().any(|e| e.name == "Data/Config"));
        assert!(manifest.entries.iter().any(|e| e.kind == FootprintKind::RegistryValue && !e.required));
    }
}
