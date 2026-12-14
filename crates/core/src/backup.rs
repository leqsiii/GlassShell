//! Portable ZIP backup, inspection, category-selective restore, and retention management.

use crate::config::{AppConfig, CONFIG_SCHEMA_VERSION};
use crate::meta::APP_VERSION;
use crate::paths;
use crate::zip_store::{crc32, read_zip_archive, write_zip_archive};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackupCategory {
    All,
    Appearance,
    DockAndTopBar,
    PerformanceAndPowerTools,
    GeneralAndSystem,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifest {
    pub app_version: String,
    pub schema_version: u32,
    pub created_unix_secs: u64,
    pub portable_mode: bool,
    pub label: String,
    pub settings_crc32: u32,
}

#[derive(Debug, Clone)]
pub struct BackupPreview {
    pub manifest: BackupManifest,
    pub config: AppConfig,
    pub deprecated_keys: Vec<String>,
    pub conflicts: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct LocalBackupEntry {
    pub path: PathBuf,
    pub file_name: String,
    pub app_version: String,
    pub created_unix_secs: u64,
    pub size_bytes: u64,
    pub valid: bool,
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn active_backups_dir(cfg: &AppConfig) -> PathBuf {
    if !cfg.backup.custom_backup_dir.trim().is_empty() {
        PathBuf::from(cfg.backup.custom_backup_dir.trim())
    } else {
        paths::backups_dir()
    }
}

pub fn create_backup_zip(cfg: &AppConfig, dest: &Path, label: &str) -> Result<(), String> {
    let exe_dir = paths::current_paths().exe_dir;
    let portable_cfg = cfg.normalize_paths_for_export(Some(&exe_dir));
    let settings_toml = toml::to_string_pretty(&portable_cfg).map_err(|e| e.to_string())?;
    let crc = crc32(settings_toml.as_bytes());
    let manifest = BackupManifest {
        app_version: APP_VERSION.to_string(),
        schema_version: CONFIG_SCHEMA_VERSION,
        created_unix_secs: now_unix_secs(),
        portable_mode: paths::current_paths().is_portable(),
        label: label.to_string(),
        settings_crc32: crc,
    };
    let manifest_toml = toml::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    write_zip_archive(
        dest,
        &[
            ("manifest.toml", manifest_toml.as_bytes()),
            ("settings.toml", settings_toml.as_bytes()),
        ],
    )
}

pub fn inspect_backup(src: &Path, current_cfg: Option<&AppConfig>) -> Result<BackupPreview, String> {
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if ext == "toml" {
        let raw = fs::read_to_string(src).map_err(|e| e.to_string())?;
        let (cfg, mig) = AppConfig::parse_and_migrate(&raw, None)?;
        let mut conflicts = Vec::new();
        if let Some(cur) = current_cfg {
            if cur.theme.dark_mode != cfg.theme.dark_mode {
                conflicts.push("theme.dark_mode".to_string());
            }
            if cur.general.language != cfg.general.language {
                conflicts.push("general.language".to_string());
            }
            if cur.performance.profile != cfg.performance.profile {
                conflicts.push("performance.profile".to_string());
            }
        }
        return Ok(BackupPreview {
            manifest: BackupManifest {
                app_version: "legacy-toml".to_string(),
                schema_version: mig.as_ref().map(|m| m.from_version).unwrap_or(CONFIG_SCHEMA_VERSION),
                created_unix_secs: 0,
                portable_mode: false,
                label: "TOML Snapshot".to_string(),
                settings_crc32: crc32(raw.as_bytes()),
            },
            config: cfg,
            deprecated_keys: mig.map(|m| m.deprecated_keys).unwrap_or_default(),
            conflicts,
        });
    }

    let entries = read_zip_archive(src)?;
    let manifest_bytes = entries
        .iter()
        .find(|(n, _)| n == "manifest.toml")
        .map(|(_, b)| b.as_slice())
        .ok_or("Backup archive is missing manifest.toml")?;
    let settings_bytes = entries
        .iter()
        .find(|(n, _)| n == "settings.toml")
        .map(|(_, b)| b.as_slice())
        .ok_or("Backup archive is missing settings.toml")?;

    let manifest_str = std::str::from_utf8(manifest_bytes).map_err(|_| "Invalid UTF-8 in manifest.toml")?;
    let manifest: BackupManifest = toml::from_str(manifest_str).map_err(|e| e.to_string())?;

    if crc32(settings_bytes) != manifest.settings_crc32 {
        return Err("Backup settings CRC-32 integrity check failed".to_string());
    }
    let settings_str = std::str::from_utf8(settings_bytes).map_err(|_| "Invalid UTF-8 in settings.toml")?;
    let (cfg, mig) = AppConfig::parse_and_migrate(settings_str, None)?;

    let mut conflicts = Vec::new();
    if let Some(cur) = current_cfg {
        if cur.theme.dark_mode != cfg.theme.dark_mode {
            conflicts.push("theme.dark_mode".to_string());
        }
        if cur.general.language != cfg.general.language {
            conflicts.push("general.language".to_string());
        }
        if cur.performance.profile != cfg.performance.profile {
            conflicts.push("performance.profile".to_string());
        }
        if cur.dock.pinned_apps != cfg.dock.pinned_apps {
            conflicts.push("dock.pinned_apps".to_string());
        }
    }

    Ok(BackupPreview {
        manifest,
        config: cfg,
        deprecated_keys: mig.map(|m| m.deprecated_keys).unwrap_or_default(),
        conflicts,
    })
}

pub fn restore_backup(
    current: &AppConfig,
    src: &Path,
    category: BackupCategory,
) -> Result<(AppConfig, BackupPreview), String> {
    let preview = inspect_backup(src, Some(current))?;
    // Always preserve current configuration as an automatic safety backup before restoring
    let _ = create_auto_backup(current, "pre-restore");

    let mut merged = current.clone();
    match category {
        BackupCategory::All => {
            merged = preview.config.clone();
        }
        BackupCategory::Appearance => {
            merged.theme = preview.config.theme.clone();
            merged.animations = preview.config.animations.clone();
        }
        BackupCategory::DockAndTopBar => {
            merged.dock = preview.config.dock.clone();
            merged.topbar = preview.config.topbar.clone();
            merged.media = preview.config.media.clone();
        }
        BackupCategory::PerformanceAndPowerTools => {
            merged.performance = preview.config.performance.clone();
            merged.powertools = preview.config.powertools.clone();
            merged.battery = preview.config.battery.clone();
        }
        BackupCategory::GeneralAndSystem => {
            merged.general = preview.config.general.clone();
            merged.notifications = preview.config.notifications.clone();
            merged.privacy = preview.config.privacy.clone();
            merged.updates = preview.config.updates.clone();
            merged.backup = preview.config.backup.clone();
        }
    }
    merged.validate_and_clamp();
    merged.save()?;
    Ok((merged, preview))
}

pub fn create_auto_backup(cfg: &AppConfig, label: &str) -> Result<PathBuf, String> {
    let dir = active_backups_dir(cfg);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ts = now_unix_secs();
    let safe_label: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' })
        .collect();
    let file_name = format!("GlassShell-v{APP_VERSION}-{safe_label}-{ts}.zip");
    let dest = dir.join(file_name);
    create_backup_zip(cfg, &dest, label)?;
    prune_old_backups(&dir, cfg.backup.max_backups);
    Ok(dest)
}

pub fn list_local_backups(cfg: &AppConfig) -> Vec<LocalBackupEntry> {
    let dir = active_backups_dir(cfg);
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if ext != "zip" && ext != "toml" {
            continue;
        }
        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let file_name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("backup")
            .to_string();
        match inspect_backup(&p, None) {
            Ok(prev) => items.push(LocalBackupEntry {
                path: p,
                file_name,
                app_version: prev.manifest.app_version,
                created_unix_secs: prev.manifest.created_unix_secs,
                size_bytes,
                valid: true,
            }),
            Err(_) => items.push(LocalBackupEntry {
                path: p,
                file_name,
                app_version: "invalid".to_string(),
                created_unix_secs: 0,
                size_bytes,
                valid: false,
            }),
        }
    }
    items.sort_by(|a, b| b.created_unix_secs.cmp(&a.created_unix_secs));
    items
}

pub fn prune_old_backups(dir: &Path, max_keep: usize) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(u64, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.is_file() {
                let ts = e
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                Some((ts, p))
            } else {
                None
            }
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, p) in files.into_iter().skip(max_keep.max(1)) {
        let _ = fs::remove_file(p);
    }
}

/// Checks only explicitly known GlassShell backup locations (never scans user disks).
pub fn detect_first_run_backups(cfg: &AppConfig) -> Vec<LocalBackupEntry> {
    let mut found = list_local_backups(cfg);
    let legacy = paths::ResolvedPaths::legacy_appdata_dir().join("config.toml");
    if legacy.exists() {
        if let Ok(prev) = inspect_backup(&legacy, None) {
            found.push(LocalBackupEntry {
                path: legacy,
                file_name: "Legacy AppData config.toml".to_string(),
                app_version: prev.manifest.app_version,
                created_unix_secs: prev.manifest.created_unix_secs,
                size_bytes: 0,
                valid: true,
            });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_zip_export_inspect_and_selective_restore() {
        let dir = std::env::temp_dir().join(format!("glass_backup_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let mut orig = AppConfig::default();
        orig.theme.dark_mode = false;
        orig.dock.icon_size = 66.0;
        orig.general.language = "uk".to_string();

        let zip_path = dir.join("backup.zip");
        create_backup_zip(&orig, &zip_path, "test").unwrap();

        let preview = inspect_backup(&zip_path, Some(&AppConfig::default())).unwrap();
        assert_eq!(preview.manifest.app_version, APP_VERSION);
        assert_eq!(preview.config.dock.icon_size, 66.0);
        assert!(preview.conflicts.contains(&"theme.dark_mode".to_string()));

        // Restore appearance only into a default config
        let current = AppConfig::default();
        let (merged, _) = restore_backup(&current, &zip_path, BackupCategory::Appearance).unwrap();
        assert!(!merged.theme.dark_mode);
        assert_eq!(merged.dock.icon_size, AppConfig::default().dock.icon_size);

        let _ = fs::remove_dir_all(&dir);
    }
}
