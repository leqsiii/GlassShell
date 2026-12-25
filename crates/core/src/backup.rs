//! Portable ZIP backup, inspection, category-selective restore, and retention management.

use crate::config::{AppConfig, LogLevel, CONFIG_SCHEMA_VERSION};
use crate::logging::log_msg;
use crate::meta::APP_VERSION;
use crate::paths::{self, ResolvedPaths};
use crate::spaces::SpacesStore;
use crate::startmenu_prefs::StartMenuPrefs;
use crate::topbar_modules::TopBarModulesConfig;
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

const MODULES_ENTRY: &str = "topbar_modules.json";
const SPACES_ENTRY: &str = "spaces.toml";
const STARTMENU_ENTRY: &str = "startmenu.json";

pub fn create_backup_zip(cfg: &AppConfig, dest: &Path, label: &str) -> Result<(), String> {
    create_backup_zip_for(cfg, dest, label, &paths::current_paths())
}

fn create_backup_zip_for(
    cfg: &AppConfig,
    dest: &Path,
    label: &str,
    p: &ResolvedPaths,
) -> Result<(), String> {
    let exe_dir = p.exe_dir.clone();
    let portable_cfg = cfg.normalize_paths_for_export(Some(&exe_dir));
    let settings_toml = toml::to_string_pretty(&portable_cfg).map_err(|e| e.to_string())?;
    let crc = crc32(settings_toml.as_bytes());
    let manifest = BackupManifest {
        app_version: APP_VERSION.to_string(),
        schema_version: CONFIG_SCHEMA_VERSION,
        created_unix_secs: now_unix_secs(),
        portable_mode: p.is_portable(),
        label: label.to_string(),
        settings_crc32: crc,
    };
    let manifest_toml = toml::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
    let modules = read_optional(&p.topbar_modules_path())?;
    let spaces = match read_optional(&p.spaces_path())? {
        Some(raw) => Some(raw),
        None => read_optional(&p.misplaced_spaces_path())?,
    };
    let startmenu = read_optional(&p.startmenu_path())?;
    let mut entries: Vec<(&str, &[u8])> = vec![
        ("manifest.toml", manifest_toml.as_bytes()),
        ("settings.toml", settings_toml.as_bytes()),
    ];
    if let Some(raw) = &modules {
        entries.push((MODULES_ENTRY, raw));
    }
    if let Some(raw) = &spaces {
        entries.push((SPACES_ENTRY, raw));
    }
    if let Some(raw) = &startmenu {
        entries.push((STARTMENU_ENTRY, raw));
    }
    write_zip_archive(dest, &entries)
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(raw) => Ok(Some(raw)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Failed to read {}: {e}", path.display())),
    }
}

/// Files kept outside `config.toml` that a restore of the chosen category replaces.
#[derive(Default)]
struct RestoredStores {
    modules: Option<TopBarModulesConfig>,
    spaces: Option<SpacesStore>,
    startmenu: Option<StartMenuPrefs>,
}

impl RestoredStores {
    /// Backups made before these files were included simply leave them unchanged.
    fn read(src: &Path, category: BackupCategory) -> Result<Self, String> {
        let is_toml = src
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("toml"));
        if is_toml {
            return Ok(Self::default());
        }
        let entries = read_zip_archive(src)?;
        let text = |name: &str| {
            entries
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, raw)| {
                    std::str::from_utf8(raw).map_err(|_| format!("Invalid UTF-8 in {name}"))
                })
                .transpose()
        };
        let mut out = Self::default();
        if matches!(
            category,
            BackupCategory::All | BackupCategory::DockAndTopBar
        ) {
            if let Some(raw) = text(MODULES_ENTRY)? {
                out.modules = Some(TopBarModulesConfig::parse_and_migrate(raw)?.0);
            }
            if let Some(raw) = text(STARTMENU_ENTRY)? {
                let mut prefs = StartMenuPrefs::parse_and_validate(raw)?;
                prefs.retain_apps(is_safe_restored_path);
                out.startmenu = Some(prefs);
            }
        }
        if matches!(
            category,
            BackupCategory::All | BackupCategory::PerformanceAndPowerTools
        ) {
            if let Some(raw) = text(SPACES_ENTRY)? {
                out.spaces = Some(SpacesStore::parse(raw)?);
            }
        }
        Ok(out)
    }

    fn save(&self, p: &ResolvedPaths) -> Result<(), String> {
        if let Some(modules) = &self.modules {
            modules.save_to_path_atomic(
                &p.topbar_modules_path(),
                Some(&p.topbar_modules_backup_path()),
            )?;
        }
        if let Some(spaces) = &self.spaces {
            spaces.save_to_path(&p.spaces_path())?;
        }
        if let Some(startmenu) = &self.startmenu {
            startmenu.save_to_path_atomic(&p.startmenu_path(), Some(&p.startmenu_backup_path()))?;
        }
        Ok(())
    }
}

pub fn inspect_backup(
    src: &Path,
    current_cfg: Option<&AppConfig>,
) -> Result<BackupPreview, String> {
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
                schema_version: mig
                    .as_ref()
                    .map(|m| m.from_version)
                    .unwrap_or(CONFIG_SCHEMA_VERSION),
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

    let manifest_str =
        std::str::from_utf8(manifest_bytes).map_err(|_| "Invalid UTF-8 in manifest.toml")?;
    let manifest: BackupManifest = toml::from_str(manifest_str).map_err(|e| e.to_string())?;

    if crc32(settings_bytes) != manifest.settings_crc32 {
        return Err("Backup settings CRC-32 integrity check failed".to_string());
    }
    let settings_str =
        std::str::from_utf8(settings_bytes).map_err(|_| "Invalid UTF-8 in settings.toml")?;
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
        if !cfg.backup.custom_backup_dir.trim().is_empty()
            && cfg.backup.custom_backup_dir.trim() != cur.backup.custom_backup_dir.trim()
        {
            conflicts.push("backup.custom_backup_dir (ignored)".to_string());
        }
    }

    Ok(BackupPreview {
        manifest,
        config: cfg,
        deprecated_keys: mig.map(|m| m.deprecated_keys).unwrap_or_default(),
        conflicts,
    })
}

fn is_safe_restored_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.chars().any(|c| c.is_control()) {
        return false;
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        return false;
    }
    if trimmed.split(['/', '\\']).any(|seg| seg == "..") {
        return false;
    }
    true
}

fn sanitize_restored_paths(cfg: &mut AppConfig) {
    cfg.dock
        .pinned_apps
        .retain(|p| p.is_separator() || is_safe_restored_path(&p.path));
    for p in &mut cfg.dock.pinned_apps {
        if !p.is_separator() {
            if let Some(ref ic) = p.icon_path {
                if !is_safe_restored_path(ic) {
                    p.icon_path = None;
                }
            }
            if let Some(ref aumid) = p.aumid {
                let trimmed = aumid.trim();
                if trimmed.is_empty()
                    || trimmed.len() > 260
                    || trimmed.chars().any(|c| c.is_control())
                {
                    p.aumid = None;
                }
            }
        }
    }
    cfg.general
        .launchpad_pinned_apps
        .retain(|p| is_safe_restored_path(p));
    cfg.general
        .start_pinned_apps
        .retain(|p| is_safe_restored_path(p));
    cfg.control_center.custom_apps.retain(|a| {
        is_safe_restored_path(&a.path)
            && !a.args.contains('\0')
            && !a.args.chars().any(|c| c.is_control())
    });
    for w in &mut cfg.widgets.items {
        if !w.photo_path.is_empty() && !is_safe_restored_path(&w.photo_path) {
            w.photo_path.clear();
        }
    }
    for s in [
        &mut cfg.wallpaper.active_wallpaper,
        &mut cfg.wallpaper.day_wallpaper,
        &mut cfg.wallpaper.night_wallpaper,
        &mut cfg.wallpaper.slideshow_folder,
        &mut cfg.wallpaper.previous_windows_wallpaper,
    ] {
        if !s.is_empty() && !is_safe_restored_path(s) {
            s.clear();
        }
    }
    cfg.wallpaper
        .slideshow_extra_folders
        .retain(|p| is_safe_restored_path(p));
    cfg.wallpaper
        .per_monitor_wallpapers
        .retain(|_, v| is_safe_restored_path(v));
}

pub fn merge_restored_config(
    current: &AppConfig,
    imported: &AppConfig,
    category: BackupCategory,
) -> AppConfig {
    let mut merged = current.clone();
    match category {
        BackupCategory::All => {
            merged = imported.clone();
            sanitize_restored_paths(&mut merged);
        }
        BackupCategory::Appearance => {
            merged.theme = imported.theme.clone();
            merged.animations = imported.animations.clone();
            merged.wallpaper = imported.wallpaper.clone();
            sanitize_restored_paths(&mut merged);
        }
        BackupCategory::DockAndTopBar => {
            merged.dock = imported.dock.clone();
            merged.topbar = imported.topbar.clone();
            merged.media = imported.media.clone();
            merged.control_center = imported.control_center.clone();
            merged.start_menu = imported.start_menu.clone();
            sanitize_restored_paths(&mut merged);
        }
        BackupCategory::PerformanceAndPowerTools => {
            merged.performance = imported.performance.clone();
            merged.powertools = imported.powertools.clone();
            merged.battery = imported.battery.clone();
        }
        BackupCategory::GeneralAndSystem => {
            merged.general = imported.general.clone();
            merged.notifications = imported.notifications.clone();
            merged.privacy = imported.privacy.clone();
            merged.updates = imported.updates.clone();
            merged.backup = imported.backup.clone();
            sanitize_restored_paths(&mut merged);
        }
    }
    // Never blindly apply custom_backup_dir from an imported external backup.
    merged.backup.custom_backup_dir = current.backup.custom_backup_dir.clone();
    merged.validate_and_clamp();
    merged
}

pub fn restore_backup(
    current: &AppConfig,
    src: &Path,
    category: BackupCategory,
) -> Result<(AppConfig, BackupPreview), String> {
    let preview = inspect_backup(src, Some(current))?;
    // Parse everything first, so a damaged archive changes nothing.
    let stores = RestoredStores::read(src, category)?;
    // Always preserve current configuration as an automatic safety backup before restoring
    if let Err(e) = create_auto_backup(current, "pre-restore") {
        log_msg(
            LogLevel::Warn,
            "backup",
            &format!("Safety backup before restore failed: {e}"),
        );
    }

    let merged = merge_restored_config(current, &preview.config, category);
    merged.save()?;
    stores.save(&paths::current_paths())?;
    Ok((merged, preview))
}

pub fn create_auto_backup(cfg: &AppConfig, label: &str) -> Result<PathBuf, String> {
    let dir = active_backups_dir(cfg);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let ts = now_unix_secs();
    let safe_label: String = label
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let safe_label = if safe_label.is_empty() {
        "auto".to_string()
    } else {
        safe_label
    };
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
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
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
    items.sort_by_key(|a| std::cmp::Reverse(a.created_unix_secs));
    items
}

/// Creation time in the name of a backup archive written by GlassShell, else `None`.
pub fn parse_glass_backup_ts(name: &str) -> Option<u64> {
    const PREFIX: &str = "GlassShell-v";
    if !name.starts_with(PREFIX) || name.len() <= PREFIX.len() + 4 {
        return None;
    }
    let bytes = name.as_bytes();
    if !bytes[bytes.len() - 4..].eq_ignore_ascii_case(b".zip") {
        return None;
    }
    // SAFETY: verified the final 4 bytes are ASCII `.zip`, so `len - 4` is a UTF-8 char boundary.
    let without_ext = &name[..name.len() - 4];
    let mid = &without_ext[PREFIX.len()..];
    let (before_ts, ts_str) = mid.rsplit_once('-')?;
    if ts_str.is_empty() || !ts_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let ts = ts_str.parse::<u64>().ok()?;
    let (ver_str, label_str) = before_ts.split_once('-')?;
    if ver_str.is_empty()
        || !ver_str.contains('.')
        || !ver_str.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    {
        return None;
    }
    if label_str.is_empty()
        || !label_str
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    {
        return None;
    }
    Some(ts)
}

pub fn prune_old_backups(dir: &Path, max_keep: usize) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<((u64, u64), PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let ft = e.file_type().ok()?;
            if !ft.is_file() || ft.is_symlink() {
                return None;
            }
            let p = e.path();
            let name = p.file_name()?.to_str()?;
            let name_ts = parse_glass_backup_ts(name)?;
            let mtime = fs::symlink_metadata(&p)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            Some(((name_ts, mtime), p))
        })
        .collect();
    files.sort_by_key(|item| std::cmp::Reverse(item.0));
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
        orig.theme.set_mode(crate::config::ThemeMode::Light, false);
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

    #[test]
    fn backup_carries_module_order_and_spaces() {
        let root = std::env::temp_dir().join(format!("glass_backup_extra_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let at = |name: &str| ResolvedPaths {
            data_dir: root.join(name),
            ..paths::current_paths()
        };
        let (from, to) = (at("from"), at("to"));

        let mut modules = TopBarModulesConfig::default_minimal();
        modules.move_module(0, 3);
        modules
            .save_to_path_atomic(&from.topbar_modules_path(), None)
            .unwrap();
        let mut spaces = SpacesStore::default();
        spaces.add_space("Work".into(), Vec::new());
        spaces.save_to_path(&from.spaces_path()).unwrap();
        let mut startmenu = StartMenuPrefs::default();
        startmenu.seed_pinned_paths(&["C:\\Apps\\a.exe".into()]);
        startmenu
            .save_to_path_atomic(&from.startmenu_path(), None)
            .unwrap();

        let zip = root.join("full.zip");
        create_backup_zip_for(&AppConfig::default(), &zip, "test", &from).unwrap();

        let appearance = RestoredStores::read(&zip, BackupCategory::Appearance).unwrap();
        assert!(appearance.modules.is_none() && appearance.spaces.is_none());
        assert!(appearance.startmenu.is_none());

        RestoredStores::read(&zip, BackupCategory::All)
            .unwrap()
            .save(&to)
            .unwrap();
        let (back, _) = TopBarModulesConfig::load_from_path(&to.topbar_modules_path()).unwrap();
        assert_eq!(back.to_json_pretty(), modules.to_json_pretty());
        let raw = fs::read_to_string(to.spaces_path()).unwrap();
        assert_eq!(SpacesStore::parse(&raw).unwrap().spaces[0].name, "Work");
        let restored = StartMenuPrefs::load_from_path(&to.startmenu_path()).unwrap();
        assert_eq!(restored, startmenu);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn prune_old_backups_preserves_foreign_files_and_only_prunes_glass_backups() {
        let dir = std::env::temp_dir().join(format!("glass_prune_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let b1 = dir.join("GlassShell-v1.0.0-auto-100.zip");
        let b2 = dir.join("GlassShell-v1.0.0-auto-200.zip");
        let b3 = dir.join("GlassShell-v1.0.0-auto-300.zip");
        let foreign_txt = dir.join("notes.txt");
        let foreign_zip = dir.join("important.zip");
        let partial_name_1 = dir.join("GlassShell.zip");
        let partial_name_2 = dir.join("GlassShell-v1.0.0.zip");

        for p in [
            &b1,
            &b2,
            &b3,
            &foreign_txt,
            &foreign_zip,
            &partial_name_1,
            &partial_name_2,
        ] {
            fs::write(p, b"data").unwrap();
        }

        prune_old_backups(&dir, 1);

        assert!(!b1.exists(), "oldest GlassShell backup should be pruned");
        assert!(
            !b2.exists(),
            "second oldest GlassShell backup should be pruned"
        );
        assert!(b3.exists(), "newest GlassShell backup must be kept");
        assert!(foreign_txt.exists(), "foreign txt file must not be deleted");
        assert!(foreign_zip.exists(), "foreign zip file must not be deleted");
        assert!(
            partial_name_1.exists(),
            "non-matching GlassShell.zip must not be deleted"
        );
        assert!(
            partial_name_2.exists(),
            "incomplete backup filename must not be deleted"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_backup_preserves_local_custom_backup_dir_and_filters_unsafe_paths() {
        let mut current = AppConfig::default();
        current.backup.custom_backup_dir = r"D:\MySafeBackups".to_string();

        let mut imported = AppConfig::default();
        imported.backup.custom_backup_dir = r"C:\Attacker\Dir".to_string();
        imported.dock.pinned_apps = vec![
            crate::config::PinnedApp {
                name: "Valid".to_string(),
                path: r"C:\Windows\explorer.exe".to_string(),
                args: String::new(),
                icon_path: Some(r"\\evil\share\icon.ico".to_string()),
                aumid: None,
            },
            crate::config::PinnedApp::separator(),
            crate::config::PinnedApp {
                name: "UncEvil".to_string(),
                path: r"\\evil\share\app.exe".to_string(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
            crate::config::PinnedApp {
                name: "TraversalEvil".to_string(),
                path: r"C:\a\..\..\evil.exe".to_string(),
                args: String::new(),
                icon_path: None,
                aumid: None,
            },
        ];
        imported.general.launchpad_pinned_apps = vec![
            r"C:\Windows\notepad.exe".to_string(),
            r"\\evil\share\bad.exe".to_string(),
            "bad\0path.exe".to_string(),
        ];

        let merged_all = merge_restored_config(&current, &imported, BackupCategory::All);
        assert_eq!(merged_all.backup.custom_backup_dir, r"D:\MySafeBackups");
        assert_eq!(merged_all.dock.pinned_apps.len(), 2);
        assert_eq!(merged_all.dock.pinned_apps[0].name, "Valid");
        assert_eq!(merged_all.dock.pinned_apps[0].icon_path, None);
        assert!(merged_all.dock.pinned_apps[1].is_separator());
        assert_eq!(
            merged_all.general.launchpad_pinned_apps,
            vec![r"C:\Windows\notepad.exe".to_string()]
        );

        let merged_sys =
            merge_restored_config(&current, &imported, BackupCategory::GeneralAndSystem);
        assert_eq!(merged_sys.backup.custom_backup_dir, r"D:\MySafeBackups");
        assert_eq!(
            merged_sys.general.launchpad_pinned_apps,
            vec![r"C:\Windows\notepad.exe".to_string()]
        );

        let mut imported_v101 = AppConfig::default();
        imported_v101.control_center.custom_apps = vec![
            crate::config::ControlCenterAppTile {
                name: "Safe".to_string(),
                path: r"C:\Windows\notepad.exe".to_string(),
                args: "--flag".to_string(),
            },
            crate::config::ControlCenterAppTile {
                name: "UncApp".to_string(),
                path: r"\\evil\share\tool.exe".to_string(),
                args: String::new(),
            },
            crate::config::ControlCenterAppTile {
                name: "CtrlArg".to_string(),
                path: r"C:\Windows\notepad.exe".to_string(),
                args: "a\nb".to_string(),
            },
        ];
        let mut w_safe = crate::widgets::WidgetInstance::new(
            1,
            crate::widgets::WidgetKind::Photos,
            crate::widgets::WidgetSize::Small,
            10.0,
            10.0,
        );
        w_safe.photo_path = r"C:\Users\Public\Pictures\ok.png".to_string();
        let mut w_evil = crate::widgets::WidgetInstance::new(
            2,
            crate::widgets::WidgetKind::Photos,
            crate::widgets::WidgetSize::Small,
            20.0,
            20.0,
        );
        w_evil.photo_path = r"\\attacker\share\ntlm.png".to_string();
        imported_v101.widgets.items = vec![w_safe, w_evil];
        let merged_v101 = merge_restored_config(&current, &imported_v101, BackupCategory::All);
        assert_eq!(merged_v101.control_center.custom_apps.len(), 1);
        assert_eq!(merged_v101.control_center.custom_apps[0].name, "Safe");
        assert_eq!(
            merged_v101.widgets.items[0].photo_path,
            r"C:\Users\Public\Pictures\ok.png"
        );
        assert!(merged_v101.widgets.items[1].photo_path.is_empty());

        // Non-ASCII filenames starting with "GlassShell-v" must never panic on UTF-8 boundary.
        assert_eq!(parse_glass_backup_ts("GlassShell-v1-резерв"), None);
        assert_eq!(parse_glass_backup_ts("GlassShell-v1.0.1-бекап.zip"), None);
        assert_eq!(
            parse_glass_backup_ts("GlassShell-v1.0.1-auto-1700000000.zip"),
            Some(1700000000)
        );
    }
}
