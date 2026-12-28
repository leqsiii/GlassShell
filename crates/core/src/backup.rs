//! Portable ZIP backup, inspection, category-selective restore, and retention management.

use crate::atomic_file::{read_limited, read_settings_text, MAX_SETTINGS_FILE_BYTES};
use crate::config::{AppConfig, CONFIG_SCHEMA_VERSION};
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
    match read_limited(path, MAX_SETTINGS_FILE_BYTES) {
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

    /// Saves the files, then runs `commit`. If any step fails, every file gets its old content back.
    fn save_with(
        &self,
        p: &ResolvedPaths,
        commit: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        let targets = [
            (self.modules.is_some(), p.topbar_modules_path()),
            (self.spaces.is_some(), p.spaces_path()),
            (self.startmenu.is_some(), p.startmenu_path()),
        ];
        let mut before = Vec::new();
        for (_, path) in targets.into_iter().filter(|(replaced, _)| *replaced) {
            before.push((read_optional(&path)?, path));
        }
        let Err(mut error) = self.save(p).and_then(|()| commit()) else {
            return Ok(());
        };
        for (old, path) in before.iter().rev() {
            // A file that was not reached yet needs nothing, even when it is locked.
            if read_optional(path).is_ok_and(|now| now == *old) {
                continue;
            }
            let undone = match old {
                Some(raw) => crate::atomic_file::replace_file(path, raw),
                None => fs::remove_file(path),
            };
            if let Err(e) = undone {
                error.push_str(&format!("; not undone: {} ({e})", path.display()));
            }
        }
        Err(error)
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
        let raw = read_settings_text(src).map_err(|e| e.to_string())?;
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
    let manifest: BackupManifest =
        toml::from_str(manifest_str).map_err(|e| crate::config::toml_error(manifest_str, &e))?;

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
    // Only what comes in is checked. The rest of the settings is not touched.
    let mut imported = imported.clone();
    sanitize_restored_paths(&mut imported);
    match category {
        BackupCategory::All => merged = imported,
        BackupCategory::Appearance => {
            merged.theme = imported.theme;
            merged.animations = imported.animations;
            merged.wallpaper = imported.wallpaper;
        }
        BackupCategory::DockAndTopBar => {
            merged.dock = imported.dock;
            merged.topbar = imported.topbar;
            merged.media = imported.media;
            merged.control_center = imported.control_center;
            merged.start_menu = imported.start_menu;
        }
        BackupCategory::PerformanceAndPowerTools => {
            merged.performance = imported.performance;
            merged.powertools = imported.powertools;
            merged.battery = imported.battery;
        }
        BackupCategory::GeneralAndSystem => {
            merged.general = imported.general;
            merged.notifications = imported.notifications;
            merged.privacy = imported.privacy;
            merged.updates = imported.updates;
            merged.backup = imported.backup;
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
    let merged = merge_restored_config(current, &preview.config, category);
    with_safety_backup(current, src, || {
        // The settings go last: a failed write of them is not repeated later, and nothing follows it.
        stores.save_with(&paths::current_paths(), || merged.save_transaction())
    })?;
    Ok((merged, preview))
}

/// Runs `change` only with a copy to go back to. Old backups are removed after a success, and never
/// `src`: a failed restore has to be repeatable.
fn with_safety_backup(
    cfg: &AppConfig,
    src: &Path,
    change: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    let safety = write_new_backup(cfg, "pre-restore", now_unix_secs())
        .map_err(|e| format!("Safety backup before restore failed: {e}"))?;
    change()?;
    if let Some(dir) = safety.parent() {
        prune_backups_except(dir, cfg.backup.max_backups, Some(src));
    }
    Ok(())
}

pub fn create_auto_backup(cfg: &AppConfig, label: &str) -> Result<PathBuf, String> {
    let dest = write_new_backup(cfg, label, now_unix_secs())?;
    prune_old_backups(&active_backups_dir(cfg), cfg.backup.max_backups);
    Ok(dest)
}

/// Writes a backup under a name that no other file has.
fn write_new_backup(cfg: &AppConfig, label: &str, ts: u64) -> Result<PathBuf, String> {
    let dir = active_backups_dir(cfg);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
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
    let mut count = 1;
    let dest = loop {
        let suffix = if count == 1 {
            String::new()
        } else {
            format!("-{count}")
        };
        let dest = dir.join(format!(
            "GlassShell-v{APP_VERSION}-{safe_label}{suffix}-{ts}.zip"
        ));
        // An empty file takes the name first: another copy may be written in the same second.
        match fs::File::create_new(&dest) {
            Ok(_) => break dest,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => count += 1,
            Err(e) => return Err(format!("{}: {e}", dest.display())),
        }
    };
    if let Err(e) = create_backup_zip(cfg, &dest, label) {
        let _ = fs::remove_file(&dest);
        return Err(e);
    }
    Ok(dest)
}

/// Name of a backup archive that GlassShell wrote itself. The folder may hold files of others.
fn own_backup_name(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    parse_glass_backup_ts(name)?;
    let is_file = fs::symlink_metadata(path).is_ok_and(|m| m.is_file());
    is_file.then(|| name.to_owned())
}

/// Deletes one archive of the list. Anything else is refused.
pub fn delete_local_backup(cfg: &AppConfig, path: &Path) -> Result<(), String> {
    if path.parent() != Some(active_backups_dir(cfg).as_path()) || own_backup_name(path).is_none() {
        return Err(format!("Not a GlassShell backup: {}", path.display()));
    }
    fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn list_local_backups(cfg: &AppConfig) -> Vec<LocalBackupEntry> {
    let dir = active_backups_dir(cfg);
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        let Some(file_name) = own_backup_name(&p) else {
            continue;
        };
        let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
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
    prune_backups_except(dir, max_keep, None);
}

fn prune_backups_except(dir: &Path, max_keep: usize, keep: Option<&Path>) {
    let keep = keep.and_then(|p| p.canonicalize().ok());
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(u64, SystemTime, PathBuf)> = rd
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
                .unwrap_or(UNIX_EPOCH);
            Some((name_ts, mtime, p))
        })
        .collect();
    files.sort_by(|a, b| b.cmp(a));
    for (_, _, p) in files.into_iter().skip(max_keep.max(1)) {
        if keep.is_none() || p.canonicalize().ok() != keep {
            let _ = fs::remove_file(p);
        }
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

    #[test]
    fn a_failed_restore_keeps_the_chosen_backup_over_the_limit() {
        let root = std::env::temp_dir().join(format!("glass_restore_keep_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let count = || fs::read_dir(&root).unwrap().count();
        let mut cfg = AppConfig::default();
        cfg.backup.custom_backup_dir = root.display().to_string();
        for (limit, label) in [(1, "manual"), (3, "pre-restore")] {
            cfg.backup.max_backups = limit;
            let src = write_new_backup(&cfg, label, 1_700_000_000).unwrap();
            for i in 1..limit as u64 {
                write_new_backup(&cfg, "manual", 1_700_000_000 + i).unwrap();
            }
            let before = fs::read(&src).unwrap();
            for tries in 1..=2 {
                assert!(with_safety_backup(&cfg, &src, || Err("locked".into())).is_err());
                assert_eq!(fs::read(&src).unwrap(), before);
                assert_eq!(count(), limit + tries, "each try has its own safety copy");
            }
            with_safety_backup(&cfg, &src, || Ok(())).unwrap();
            assert!(src.exists());
            assert_eq!(count(), limit + 1, "the limit works again");
            fs::remove_dir_all(&root).unwrap();
        }
    }

    #[test]
    fn backups_of_one_second_do_not_replace_each_other() {
        let root = std::env::temp_dir().join(format!("glass_backup_same_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let made: Vec<_> = std::thread::scope(|s| {
            let jobs = ["en", "uk", "de", "fr"].map(|language| {
                let mut cfg = AppConfig::default();
                cfg.backup.custom_backup_dir = root.display().to_string();
                cfg.general.language = language.into();
                s.spawn(move || (write_new_backup(&cfg, "same", 1_700_000_000), language))
            });
            jobs.into_iter().map(|j| j.join().unwrap()).collect()
        });
        for (path, language) in made {
            let path = path.unwrap();
            assert!(own_backup_name(&path).is_some(), "{}", path.display());
            let found = inspect_backup(&path, None).unwrap().config;
            assert_eq!(found.general.language, language);
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_failed_restore_gives_every_file_its_old_content_back() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = std::env::temp_dir().join(format!("glass_restore_undo_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let p = ResolvedPaths {
            data_dir: root.clone(),
            ..paths::current_paths()
        };
        let targets = [p.topbar_modules_path(), p.spaces_path(), p.startmenu_path()];
        TopBarModulesConfig::default_minimal()
            .save_to_path_atomic(&targets[0], None)
            .unwrap();
        StartMenuPrefs::default()
            .save_to_path_atomic(&targets[2], None)
            .unwrap();
        // Spaces do not exist yet: undoing means removing them.
        let read_all = || targets.each_ref().map(|t| read_optional(t).unwrap());
        let before = read_all();

        let mut stores = RestoredStores::default();
        let mut modules = TopBarModulesConfig::default_minimal();
        modules.move_module(0, 3);
        stores.modules = Some(modules);
        let mut spaces = SpacesStore::default();
        spaces.add_space("Work".into(), Vec::new());
        stores.spaces = Some(spaces);
        let mut startmenu = StartMenuPrefs::default();
        startmenu.seed_pinned_paths(&["C:\\Apps\\a.exe".into()]);
        stores.startmenu = Some(startmenu);

        assert!(stores.save_with(&p, || Err("settings".into())).is_err());
        assert_eq!(read_all(), before);

        for locked in [&targets[0], &targets[2]] {
            let held = fs::File::options()
                .read(true)
                .share_mode(0x1 | 0x2)
                .open(locked)
                .unwrap();
            let result = stores.save_with(&p, || panic!("the settings must stay as they are"));
            assert!(!result.unwrap_err().contains("not undone"));
            drop(held);
            assert_eq!(read_all(), before);
        }

        stores.save_with(&p, || Ok(())).unwrap();
        assert!(read_all().iter().zip(&before).all(|(now, old)| now != old));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn restoring_one_category_leaves_the_others_alone() {
        let mut current = AppConfig::default();
        current.general.language = "en".into();
        current.general.launchpad_pinned_apps = vec![r"\\server\tools\own.exe".into()];
        let mut imported = AppConfig::default();
        imported.general.language = "uk".into();
        imported.dock.icon_size = 66.0;
        imported.performance.hardware_acceleration = !current.performance.hardware_acceleration;
        imported
            .theme
            .set_mode(crate::config::ThemeMode::Light, false);
        let text = |v: &AppConfig| toml::Value::try_from(v).unwrap();
        let (cur, imp) = (text(&current), text(&imported));
        for (category, sections) in [
            (
                BackupCategory::Appearance,
                &["theme", "animations", "wallpaper"][..],
            ),
            (
                BackupCategory::DockAndTopBar,
                &["dock", "topbar", "media", "control_center", "start_menu"],
            ),
            (
                BackupCategory::PerformanceAndPowerTools,
                &["performance", "powertools", "battery"],
            ),
        ] {
            let merged = text(&merge_restored_config(&current, &imported, category));
            for (key, value) in merged.as_table().unwrap() {
                let from = if sections.contains(&key.as_str()) {
                    &imp
                } else {
                    &cur
                };
                assert_eq!(Some(value), from.get(key), "{category:?}: {key}");
            }
        }
    }

    #[test]
    fn foreign_files_are_neither_listed_nor_deleted() {
        let dir = std::env::temp_dir().join(format!("glass_backup_list_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut cfg = AppConfig::default();
        cfg.backup.custom_backup_dir = dir.to_string_lossy().into_owned();
        let own = dir.join("GlassShell-v1.0.0-auto-100.zip");
        let foreign = [dir.join("unrelated.zip"), dir.join("unrelated.toml")];
        for f in foreign.iter().chain([&own]) {
            fs::write(f, b"data").unwrap();
        }
        let listed = list_local_backups(&cfg);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].path, own);
        for f in &foreign {
            assert!(delete_local_backup(&cfg, f).is_err());
            assert!(f.exists());
        }
        delete_local_backup(&cfg, &own).unwrap();
        assert!(!own.exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
