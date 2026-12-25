//! System Footprint Center & Installation Ownership Manifest.
//!
//! Tracks strictly verified GlassShell-owned directories, files, and optional Windows integrations.

use crate::meta::{APP_EXE_NAME, APP_NAME, APP_VERSION, PORTABLE_MARKER_FILE};
use crate::paths;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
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

/// Keys with the user's translation of every `FootprintEntry::purpose`. The entries keep English,
/// because it also goes to the exported manifest.
const PURPOSE_KEYS: &[&str] = &[
    "fp.p_exe",
    "fp.p_marker",
    "fp.p_config",
    "fp.p_backups",
    "fp.p_cache",
    "fp.p_logs",
    "fp.p_themes",
    "fp.p_profiles",
    "fp.p_updates",
    "fp.p_spaces",
    "fp.p_startmenu",
    "fp.p_battery_history",
    "fp.p_device_names",
    "fp.p_clock_state",
    "fp.p_clip",
    "fp.p_clips",
    "fp.p_wp_pack",
    "fp.p_wp_user",
    "fp.p_wp_fx",
    "fp.p_wp_thumbs",
    "fp.p_autostart",
    "fp.p_reg",
    "fp.p_menu",
    "fp.p_legacy",
];

/// Translation key for the purpose of an entry.
pub fn purpose_key(purpose: &str) -> Option<&'static str> {
    PURPOSE_KEYS
        .iter()
        .copied()
        .find(|key| crate::UiLang::En.t(key) == purpose)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallationManifest {
    pub app_name: String,
    pub app_version: String,
    pub storage_mode: String,
    pub updated_unix_secs: u64,
    pub entries: Vec<FootprintEntry>,
}

const MAX_DIR_WALK_DEPTH: usize = 64;

#[cfg(windows)]
fn is_reparse_directory_attrs(attrs: u32) -> bool {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0010;
    (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 && (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0
}

fn is_symlink_or_junction(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if is_reparse_directory_attrs(meta.file_attributes()) {
            return true;
        }
    }
    false
}

fn dir_size_bytes_inner(path: &Path, depth: usize) -> u64 {
    if depth > MAX_DIR_WALK_DEPTH {
        return 0;
    }
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if is_symlink_or_junction(&meta) {
        return 0;
    }
    if meta.is_file() {
        return meta.len();
    }
    if !meta.is_dir() {
        return 0;
    }
    let Ok(rd) = fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(em) = fs::symlink_metadata(&p) else {
            continue;
        };
        if is_symlink_or_junction(&em) {
            continue;
        }
        if em.is_file() {
            total = total.saturating_add(em.len());
        } else if em.is_dir() {
            total = total.saturating_add(dir_size_bytes_inner(&p, depth + 1));
        }
    }
    total
}

pub fn dir_size_bytes(path: &Path) -> u64 {
    dir_size_bytes_inner(path, 0)
}

pub fn collect_system_footprint(
    autostart_enabled: bool,
    exe_path_override: Option<&Path>,
) -> InstallationManifest {
    collect_system_footprint_with_registry(autostart_enabled, false, exe_path_override)
}

pub fn collect_system_footprint_with_registry(
    autostart_enabled: bool,
    app_reg_key_exists: bool,
    exe_path_override: Option<&Path>,
) -> InstallationManifest {
    collect_system_footprint_full(
        autostart_enabled,
        app_reg_key_exists,
        false,
        exe_path_override,
    )
}

pub fn collect_system_footprint_full(
    autostart_enabled: bool,
    app_reg_key_exists: bool,
    desktop_menu_enabled: bool,
    exe_path_override: Option<&Path>,
) -> InstallationManifest {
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
        purpose: "Main standalone portable executable (UI, Dock, TopBar, PowerTools, Updater)"
            .into(),
        required: true,
        optional: false,
        user_enabled: true,
        removable: false,
        ownership: OwnershipStatus::ConfirmedOwned,
        size_bytes: fs::symlink_metadata(&exe_path)
            .map(|m| m.len())
            .unwrap_or(0),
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
        size_bytes: fs::symlink_metadata(&marker).map(|m| m.len()).unwrap_or(0),
        exists: marker.exists(),
    });

    let dirs = [
        (
            "Data/Config",
            p.config_dir(),
            "Settings, installation manifest & update history",
            true,
            false,
        ),
        (
            "Data/Backups",
            p.backups_dir(),
            "Portable ZIP configuration backups",
            false,
            true,
        ),
        (
            "Data/Cache",
            p.cache_dir.clone(),
            "Cached icon metadata & transient files",
            false,
            true,
        ),
        (
            "Data/Logs",
            p.logs_dir(),
            "Rolling diagnostic log files (redacted)",
            false,
            true,
        ),
        (
            "Data/Themes",
            p.themes_dir(),
            "Custom user theme presets",
            false,
            true,
        ),
        (
            "Data/Profiles",
            p.profiles_dir(),
            "User profile presets",
            false,
            true,
        ),
        (
            "Updates",
            p.updates_dir.clone(),
            "Downloaded update ZIPs, staging & rollback backup",
            false,
            true,
        ),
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

    // Optional Spaces app-grid layouts file (created only when user saves a Space)
    let spaces_file = p.data_dir.join("spaces.toml");
    entries.push(FootprintEntry {
        name: "Data/spaces.toml (Spaces Grid)".to_string(),
        location: spaces_file.display().to_string(),
        kind: FootprintKind::ConfigFile,
        purpose: "User-saved app window grid layouts (Spaces)".to_string(),
        required: false,
        optional: true,
        user_enabled: spaces_file.exists(),
        removable: true,
        ownership: OwnershipStatus::ConfirmedOwned,
        size_bytes: if spaces_file.exists() {
            dir_size_bytes(&spaces_file)
        } else {
            0
        },
        exists: spaces_file.exists(),
    });

    // Optional Start Menu pages & tab groups file (created only when the user edits the Start Menu)
    let startmenu_file = p.startmenu_path();
    entries.push(FootprintEntry {
        name: "Data/Config/startmenu.json (Start Menu pages & tabs)".to_string(),
        location: startmenu_file.display().to_string(),
        kind: FootprintKind::ConfigFile,
        purpose: crate::UiLang::En.t("fp.p_startmenu").to_string(),
        required: false,
        optional: true,
        user_enabled: startmenu_file.exists(),
        removable: true,
        ownership: OwnershipStatus::ConfirmedOwned,
        size_bytes: if startmenu_file.exists() {
            dir_size_bytes(&startmenu_file)
        } else {
            0
        },
        exists: startmenu_file.exists(),
    });

    for (file, key) in [
        (
            crate::battery_history::BATTERY_HISTORY_FILE,
            "fp.p_battery_history",
        ),
        (crate::device_names::DEVICE_NAMES_FILE, "fp.p_device_names"),
    ] {
        let path = p.config_dir().join(file);
        let exists = path.exists();
        entries.push(FootprintEntry {
            name: format!("Data/Config/{file}"),
            location: path.display().to_string(),
            kind: FootprintKind::ConfigFile,
            purpose: crate::UiLang::En.t(key).to_string(),
            required: false,
            optional: true,
            user_enabled: exists,
            removable: true,
            ownership: OwnershipStatus::ConfirmedOwned,
            size_bytes: fs::symlink_metadata(&path).map(|m| m.len()).unwrap_or(0),
            exists,
        });
    }

    // Running timers and stopwatches, kept across a restart (`widgets::clock_store`)
    let clock_file = p.config_dir().join("clock_state.txt");
    let clock_meta = fs::symlink_metadata(&clock_file).ok();
    entries.push(FootprintEntry {
        name: "Data/Config/clock_state.txt".to_string(),
        location: clock_file.display().to_string(),
        kind: FootprintKind::ConfigFile,
        purpose: crate::UiLang::En.t("fp.p_clock_state").to_string(),
        required: false,
        optional: true,
        user_enabled: clock_meta.is_some(),
        removable: true,
        ownership: OwnershipStatus::ConfirmedOwned,
        size_bytes: clock_meta.as_ref().map_or(0, |m| m.len()),
        exists: clock_meta.is_some(),
    });

    // Optional DPAPI-encrypted Clipboard History store & thumbnails (created only when enabled by user)
    let clip_file = p.clipboard_data_path();
    entries.push(FootprintEntry {
        name: "Data/clipboard.dat (Clipboard History)".to_string(),
        location: clip_file.display().to_string(),
        kind: FootprintKind::ConfigFile,
        purpose:
            "Optional DPAPI-encrypted local clipboard history (excludes password-manager formats)"
                .to_string(),
        required: false,
        optional: true,
        user_enabled: clip_file.exists(),
        removable: true,
        ownership: OwnershipStatus::ConfirmedOwned,
        size_bytes: if clip_file.exists() {
            dir_size_bytes(&clip_file)
        } else {
            0
        },
        exists: clip_file.exists(),
    });

    let clips_dir = p.clipboard_images_dir();
    entries.push(FootprintEntry {
        name: "Data/clips (Clipboard Thumbnails)".to_string(),
        location: clips_dir.display().to_string(),
        kind: FootprintKind::Directory,
        purpose: "Optional DPAPI-encrypted clipboard image blobs (capped at 30 images / 8 MP)"
            .to_string(),
        required: false,
        optional: true,
        user_enabled: clips_dir.exists(),
        removable: true,
        ownership: OwnershipStatus::ConfirmedOwned,
        size_bytes: dir_size_bytes(&clips_dir),
        exists: clips_dir.exists(),
    });

    let bundled_wp_dir = p.bundled_wallpapers_dir();
    if bundled_wp_dir.exists() {
        entries.push(FootprintEntry {
            name: "Wallpapers (Bundled Pack)".to_string(),
            location: bundled_wp_dir.display().to_string(),
            kind: FootprintKind::Directory,
            purpose: "Curated bundled GlassShell wallpapers packaged beside glass_shell.exe"
                .to_string(),
            required: false,
            optional: true,
            user_enabled: true,
            removable: false,
            ownership: OwnershipStatus::ConfirmedOwned,
            size_bytes: dir_size_bytes(&bundled_wp_dir),
            exists: true,
        });
    }

    let wp_data_dir = p.wallpapers_data_dir();
    entries.push(FootprintEntry {
        name: "Data/Wallpapers".to_string(),
        location: wp_data_dir.display().to_string(),
        kind: FootprintKind::Directory,
        purpose: "User-imported custom wallpapers (preserved during cache cleanup)".to_string(),
        required: false,
        optional: true,
        user_enabled: wp_data_dir.exists(),
        removable: true,
        ownership: OwnershipStatus::ConfirmedOwned,
        size_bytes: dir_size_bytes(&wp_data_dir),
        exists: wp_data_dir.exists(),
    });

    let wp_fx_dir = p.wallpaper_fx_cache_dir();
    entries.push(FootprintEntry {
        name: "Data/Cache/wallpaper_fx".to_string(),
        location: wp_fx_dir.display().to_string(),
        kind: FootprintKind::Directory,
        purpose: "Pre-rendered wallpaper Dim/Vignette & Focus Blur cache (zero idle CPU/GPU)"
            .to_string(),
        required: false,
        optional: true,
        user_enabled: wp_fx_dir.exists(),
        removable: true,
        ownership: OwnershipStatus::ConfirmedOwned,
        size_bytes: dir_size_bytes(&wp_fx_dir),
        exists: wp_fx_dir.exists(),
    });

    let wp_thumbs_dir = p.wallpaper_thumbs_cache_dir();
    entries.push(FootprintEntry {
        name: "Data/Cache/wallpaper_thumbs".to_string(),
        location: wp_thumbs_dir.display().to_string(),
        kind: FootprintKind::Directory,
        purpose: "Cached 280x158 wallpaper gallery thumbnails".to_string(),
        required: false,
        optional: true,
        user_enabled: wp_thumbs_dir.exists(),
        removable: true,
        ownership: OwnershipStatus::ConfirmedOwned,
        size_bytes: dir_size_bytes(&wp_thumbs_dir),
        exists: wp_thumbs_dir.exists(),
    });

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
        user_enabled: app_reg_key_exists,
        removable: true,
        ownership: OwnershipStatus::ConfirmedOwned,
        size_bytes: 0,
        exists: app_reg_key_exists,
    });

    entries.push(FootprintEntry {
        name: "Desktop Context Menu (GlassShell Settings)".to_string(),
        location: r"HKCU\Software\Classes\DesktopBackground\Shell\GlassShellSettings".to_string(),
        kind: FootprintKind::RegistryKey,
        purpose: "Desktop menu shortcut to open GlassShell Settings (per-user HKCU, zero admin)"
            .to_string(),
        required: false,
        optional: true,
        user_enabled: desktop_menu_enabled,
        removable: true,
        ownership: OwnershipStatus::ConfirmedOwned,
        size_bytes: 0,
        exists: desktop_menu_enabled,
    });

    // Legacy AppData location detection (read-only check, case-insensitive on Windows)
    let legacy = paths::ResolvedPaths::legacy_appdata_dir();
    let same_dir = legacy
        .to_string_lossy()
        .eq_ignore_ascii_case(&p.data_dir.to_string_lossy());
    if legacy.exists() && !same_dir {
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
    if crate::config::AppConfig::is_uninstalling() {
        return Ok(dest);
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let text = toml::to_string_pretty(manifest).map_err(|e| e.to_string())?;
    let tmp = dest.with_extension("tmp");
    {
        let mut f = fs::File::create(&tmp).map_err(|e| e.to_string())?;
        f.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        let _ = f.sync_all();
    }
    if fs::rename(&tmp, &dest).is_err() {
        fs::write(&dest, text.as_bytes()).map_err(|e| e.to_string())?;
        let _ = fs::remove_file(&tmp);
    }
    Ok(dest)
}

pub fn export_manifest_to_path(manifest: &InstallationManifest, dest: &Path) -> Result<(), String> {
    let raw = toml::to_string_pretty(manifest).map_err(|e| e.to_string())?;
    let redacted = paths::redact_sensitive_text(&raw);
    fs::write(dest, redacted).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_footprint_purpose_has_a_translation() {
        let manifest = collect_system_footprint_full(true, true, true, None);
        for entry in &manifest.entries {
            let key = purpose_key(&entry.purpose);
            assert!(key.is_some(), "no translation key for {:?}", entry.purpose);
        }
        for key in PURPOSE_KEYS {
            assert_ne!(crate::UiLang::De.t(key), crate::UiLang::En.t(key), "{key}");
        }
    }

    #[test]
    fn footprint_manifest_tracks_portable_entries() {
        let manifest = collect_system_footprint(false, None);
        assert_eq!(manifest.app_name, "GlassShell");
        assert!(manifest.entries.iter().any(|e| e.name == "Data/Config"));
        assert!(manifest
            .entries
            .iter()
            .any(|e| e.kind == FootprintKind::RegistryValue && !e.required));
        let full = collect_system_footprint_full(false, false, true, None);
        let ctx_entry = full
            .entries
            .iter()
            .find(|e| e.name == "Desktop Context Menu (GlassShell Settings)")
            .expect("desktop context menu footprint entry must exist");
        assert!(ctx_entry.optional && ctx_entry.removable && ctx_entry.exists);

        for required_name in [
            "Data/Wallpapers",
            "Data/Cache/wallpaper_fx",
            "Data/Cache/wallpaper_thumbs",
        ] {
            let entry = full
                .entries
                .iter()
                .find(|e| e.name == required_name)
                .unwrap_or_else(|| panic!("missing footprint entry {required_name}"));
            assert!(entry.optional && entry.removable);
        }
    }

    #[cfg(windows)]
    #[test]
    fn dir_size_bytes_ignores_ntfs_junction_target() {
        assert!(is_reparse_directory_attrs(0x0400 | 0x0010));
        assert!(!is_reparse_directory_attrs(0x0010));
        assert!(!is_reparse_directory_attrs(0x0020));
        assert!(!is_reparse_directory_attrs(0x0400 | 0x0020));

        let root = std::env::temp_dir().join(format!("glass_dir_size_junc_{}", std::process::id()));
        let scanned = root.join("scanned");
        let external = root.join("external");
        let junction = scanned.join("link_to_external");
        let _ = fs::remove_dir(&junction);
        let _ = fs::remove_dir_all(&root);

        fs::create_dir_all(&scanned).unwrap();
        fs::create_dir_all(&external).unwrap();
        fs::write(scanned.join("local.bin"), vec![1u8; 10]).unwrap();
        fs::write(external.join("secret.bin"), vec![2u8; 1024]).unwrap();

        assert_eq!(dir_size_bytes(&scanned), 10);

        let link_created = std::process::Command::new(r"C:\Windows\System32\cmd.exe")
            .args([
                "/C",
                "mklink",
                "/J",
                &junction.to_string_lossy(),
                &external.to_string_lossy(),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
            || std::os::windows::fs::symlink_dir(&external, &junction).is_ok();

        if link_created {
            assert_eq!(dir_size_bytes(&scanned), 10);
            assert_eq!(dir_size_bytes(&junction), 0);
            let _ = fs::remove_dir(&junction);
        }

        // Also verify against a built-in Windows reparse directory if visible in this environment.
        let os_link = Path::new(r"C:\Users\All Users");
        if let Ok(m) = fs::symlink_metadata(os_link) {
            if is_symlink_or_junction(&m) {
                assert_eq!(dir_size_bytes(os_link), 0);
            }
        }

        let _ = fs::remove_dir_all(&root);
    }
}
