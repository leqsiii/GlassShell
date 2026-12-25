//! Portable-first path resolution, directory scaffolding, and machine-independent path tokens.

use crate::meta::{APP_NAME, PORTABLE_MARKER_FILE};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageMode {
    Portable {
        root: PathBuf,
    },
    CustomDataDir {
        root: PathBuf,
    },
    AppDataFallback {
        roaming: PathBuf,
        local: PathBuf,
    },
    /// Microsoft Store package: the install folder is read-only, Windows owns the data folder.
    StorePackage {
        root: PathBuf,
    },
}

#[derive(Debug, Clone)]
pub struct ResolvedPaths {
    pub mode: StorageMode,
    pub exe_dir: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub updates_dir: PathBuf,
    pub portable_dir_readonly: bool,
    pub marker_present: bool,
}

impl ResolvedPaths {
    pub fn is_portable(&self) -> bool {
        matches!(self.mode, StorageMode::Portable { .. })
    }

    /// Command-line flags that make another GlassShell process use this same data folder.
    pub fn storage_args(&self) -> Vec<String> {
        let legacy_cfg = || Self::legacy_appdata_dir().join("config.toml").exists();
        match &self.mode {
            StorageMode::CustomDataDir { root } => {
                // The new process may start in another working directory.
                let abs = std::path::absolute(root).unwrap_or_else(|_| root.clone());
                vec!["--data-dir".into(), abs.to_string_lossy().into_owned()]
            }
            // Only `--portable` keeps a legacy AppData config from taking over.
            StorageMode::Portable { .. } if !self.marker_present && legacy_cfg() => {
                vec!["--portable".into()]
            }
            _ => Vec::new(),
        }
    }

    /// Translation key of the storage mode, for text the user sees.
    pub fn mode_label_key(&self) -> &'static str {
        match &self.mode {
            StorageMode::Portable { .. } => "set.mode_portable",
            StorageMode::CustomDataDir { .. } => "set.mode_custom",
            StorageMode::AppDataFallback { .. } => "set.mode_appdata",
            StorageMode::StorePackage { .. } => "set.mode_store",
        }
    }

    pub fn mode_label(&self) -> &'static str {
        match &self.mode {
            StorageMode::Portable { .. } => "Portable",
            StorageMode::CustomDataDir { .. } => "Custom Data Directory",
            StorageMode::AppDataFallback { .. } => "AppData Fallback",
            StorageMode::StorePackage { .. } => "Microsoft Store",
        }
    }

    pub fn config_dir(&self) -> PathBuf {
        self.data_dir.join("Config")
    }

    pub fn themes_dir(&self) -> PathBuf {
        self.data_dir.join("Themes")
    }

    pub fn profiles_dir(&self) -> PathBuf {
        self.data_dir.join("Profiles")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.data_dir.join("Logs")
    }

    pub fn backups_dir(&self) -> PathBuf {
        self.data_dir.join("Backups")
    }

    pub fn resources_dir(&self) -> PathBuf {
        self.exe_dir.join("Resources")
    }

    pub fn plugins_dir(&self) -> PathBuf {
        self.exe_dir.join("Plugins")
    }

    pub fn config_path(&self) -> PathBuf {
        self.config_dir().join("config.toml")
    }

    pub fn spaces_path(&self) -> PathBuf {
        self.data_dir.join("spaces.toml")
    }

    /// Where earlier migrations put `spaces.toml`; read only when `spaces_path` is missing.
    pub fn misplaced_spaces_path(&self) -> PathBuf {
        self.config_dir().join("spaces.toml")
    }

    pub fn topbar_modules_path(&self) -> PathBuf {
        self.config_dir().join("topbar_modules.json")
    }

    pub fn topbar_modules_backup_path(&self) -> PathBuf {
        self.config_dir().join("topbar_modules.bak.json")
    }

    pub fn startmenu_path(&self) -> PathBuf {
        self.config_dir().join("startmenu.json")
    }

    pub fn startmenu_backup_path(&self) -> PathBuf {
        self.config_dir().join("startmenu.bak.json")
    }

    pub fn backup_config_path(&self) -> PathBuf {
        self.config_dir().join("config.bak.toml")
    }

    pub fn manifest_path(&self) -> PathBuf {
        self.config_dir().join("manifest.toml")
    }

    pub fn update_history_path(&self) -> PathBuf {
        self.config_dir().join("update_history.toml")
    }

    pub fn log_file_path(&self) -> PathBuf {
        self.logs_dir().join("glass_shell.log")
    }

    pub fn clipboard_data_path(&self) -> PathBuf {
        self.data_dir.join("clipboard.dat")
    }

    pub fn clipboard_images_dir(&self) -> PathBuf {
        self.data_dir.join("clips")
    }

    pub fn bundled_wallpapers_dir(&self) -> PathBuf {
        let beside_exe = self.exe_dir.join("Wallpapers");
        if beside_exe.is_dir() {
            return beside_exe;
        }
        // When running directly from Cargo's `target/<profile>` directory during development,
        // locate the repo's `assets/wallpapers` folder relative to the executable without
        // embedding any hardcoded personal path.
        if let Some(parent) = self.exe_dir.parent() {
            if parent
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("target"))
            {
                if let Some(repo_root) = parent.parent() {
                    let dev_dir = repo_root.join("assets").join("wallpapers");
                    if dev_dir.is_dir() {
                        return dev_dir;
                    }
                }
            }
        }
        beside_exe
    }

    pub fn wallpapers_data_dir(&self) -> PathBuf {
        self.data_dir.join("Wallpapers")
    }

    pub fn custom_wallpapers_dir(&self) -> PathBuf {
        self.wallpapers_data_dir().join("Custom")
    }

    pub fn wallpaper_thumbs_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("wallpaper_thumbs")
    }

    pub fn wallpaper_fx_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("wallpaper_fx")
    }

    pub fn marker_file_path(&self) -> PathBuf {
        self.exe_dir.join(PORTABLE_MARKER_FILE)
    }

    pub fn legacy_appdata_dir() -> PathBuf {
        std::env::var("APPDATA")
            .map(|v| PathBuf::from(v).join(APP_NAME))
            .unwrap_or_else(|_| PathBuf::from(".").join(APP_NAME))
    }

    pub fn legacy_localdata_dir() -> PathBuf {
        std::env::var("LOCALAPPDATA")
            .map(|v| PathBuf::from(v).join(APP_NAME))
            .unwrap_or_else(|_| PathBuf::from(".").join(APP_NAME))
    }
}

#[derive(Debug, Clone, Default)]
pub struct PathInitOptions {
    pub force_portable: bool,
    pub custom_data_dir: Option<PathBuf>,
    pub allow_appdata_fallback: bool,
    /// Data folder of the Store package when this process runs in one.
    pub store_data_dir: Option<PathBuf>,
}

static PATH_STATE: OnceLock<RwLock<ResolvedPaths>> = OnceLock::new();

fn state_lock() -> &'static RwLock<ResolvedPaths> {
    PATH_STATE.get_or_init(|| {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        RwLock::new(resolve_paths_for_exe_dir(
            &exe_dir,
            &PathInitOptions::default(),
        ))
    })
}

pub fn init_paths(opts: PathInitOptions) -> ResolvedPaths {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let resolved = resolve_paths_for_exe_dir(&exe_dir, &opts);
    let mut guard = state_lock().write().unwrap_or_else(|e| e.into_inner());
    *guard = resolved.clone();
    resolved
}

pub fn set_resolved_paths_for_test(resolved: ResolvedPaths) {
    let mut guard = state_lock().write().unwrap_or_else(|e| e.into_inner());
    *guard = resolved;
}

pub fn current_paths() -> ResolvedPaths {
    state_lock()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub fn is_dir_writable(dir: &Path) -> bool {
    if !dir.exists() && fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".glass_write_test_{}", std::process::id()));
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

pub fn resolve_paths_for_exe_dir(exe_dir: &Path, opts: &PathInitOptions) -> ResolvedPaths {
    let marker_present = exe_dir.join(PORTABLE_MARKER_FILE).exists();
    let legacy_roaming = ResolvedPaths::legacy_appdata_dir();
    let legacy_local = ResolvedPaths::legacy_localdata_dir();
    let exe_writable = is_dir_writable(exe_dir);

    if let Some(custom) = &opts.custom_data_dir {
        if is_dir_writable(custom) {
            let updates_dir = if exe_writable {
                exe_dir.join("Updates")
            } else {
                custom.join("Updates")
            };
            return ResolvedPaths {
                mode: StorageMode::CustomDataDir {
                    root: custom.clone(),
                },
                exe_dir: exe_dir.to_path_buf(),
                data_dir: custom.clone(),
                cache_dir: custom.join("Cache"),
                updates_dir,
                portable_dir_readonly: !exe_writable,
                marker_present,
            };
        }
    }

    // Never beside the exe and never the AppData of an older copy: the first is read-only and the
    // second stays behind when Windows removes the package.
    if let Some(root) = &opts.store_data_dir {
        return ResolvedPaths {
            mode: StorageMode::StorePackage { root: root.clone() },
            exe_dir: exe_dir.to_path_buf(),
            data_dir: root.clone(),
            cache_dir: root.join("Cache"),
            updates_dir: root.join("Updates"),
            // Expected here, so Settings has nothing to warn about.
            portable_dir_readonly: false,
            marker_present: false,
        };
    }

    let legacy_cfg_exists = legacy_roaming.join("config.toml").exists();

    if opts.force_portable || marker_present || (exe_writable && !legacy_cfg_exists) {
        if exe_writable {
            let data = exe_dir.join("Data");
            return ResolvedPaths {
                mode: StorageMode::Portable { root: data.clone() },
                exe_dir: exe_dir.to_path_buf(),
                cache_dir: data.join("Cache"),
                data_dir: data,
                updates_dir: exe_dir.join("Updates"),
                portable_dir_readonly: false,
                marker_present,
            };
        }
        // Portable was requested/defaulted, but exe_dir is read-only and no writable --data-dir was given.
        // Fall back to AppData while flagging `portable_dir_readonly: true` so Settings UI displays a notice
        // instead of crashing or losing changes.
        return ResolvedPaths {
            mode: StorageMode::AppDataFallback {
                roaming: legacy_roaming.clone(),
                local: legacy_local.clone(),
            },
            exe_dir: exe_dir.to_path_buf(),
            data_dir: legacy_roaming,
            cache_dir: legacy_local.join("Cache"),
            updates_dir: legacy_local.join("Updates"),
            portable_dir_readonly: true,
            marker_present,
        };
    }

    // Legacy AppData installation without portable.mode marker
    if legacy_cfg_exists && !opts.force_portable {
        return ResolvedPaths {
            mode: StorageMode::AppDataFallback {
                roaming: legacy_roaming.clone(),
                local: legacy_local.clone(),
            },
            exe_dir: exe_dir.to_path_buf(),
            data_dir: legacy_roaming,
            cache_dir: legacy_local.join("Cache"),
            updates_dir: legacy_local.join("Updates"),
            portable_dir_readonly: !exe_writable,
            marker_present,
        };
    }

    let data = exe_dir.join("Data");
    ResolvedPaths {
        mode: StorageMode::Portable { root: data.clone() },
        exe_dir: exe_dir.to_path_buf(),
        cache_dir: data.join("Cache"),
        data_dir: data,
        updates_dir: exe_dir.join("Updates"),
        portable_dir_readonly: !exe_writable,
        marker_present,
    }
}

pub fn ensure_portable_dirs() -> Result<ResolvedPaths, String> {
    let p = current_paths();
    let dirs = [
        p.data_dir.clone(),
        p.config_dir(),
        p.themes_dir(),
        p.profiles_dir(),
        p.cache_dir.clone(),
        p.logs_dir(),
        p.backups_dir(),
        p.updates_dir.clone(),
    ];
    for d in dirs {
        fs::create_dir_all(&d).map_err(|e| format!("Failed to create {}: {e}", d.display()))?;
    }
    Ok(p)
}

pub fn data_dir() -> PathBuf {
    current_paths().data_dir
}

pub fn config_dir() -> PathBuf {
    current_paths().config_dir()
}

pub fn themes_dir() -> PathBuf {
    current_paths().themes_dir()
}

pub fn profiles_dir() -> PathBuf {
    current_paths().profiles_dir()
}

pub fn cache_dir() -> PathBuf {
    current_paths().cache_dir
}

pub fn logs_dir() -> PathBuf {
    current_paths().logs_dir()
}

pub fn backups_dir() -> PathBuf {
    current_paths().backups_dir()
}

pub fn updates_dir() -> PathBuf {
    current_paths().updates_dir
}

pub fn bundled_wallpapers_dir() -> PathBuf {
    current_paths().bundled_wallpapers_dir()
}

pub fn wallpapers_data_dir() -> PathBuf {
    current_paths().wallpapers_data_dir()
}

pub fn custom_wallpapers_dir() -> PathBuf {
    current_paths().custom_wallpapers_dir()
}

pub fn wallpaper_thumbs_cache_dir() -> PathBuf {
    current_paths().wallpaper_thumbs_cache_dir()
}

pub fn wallpaper_fx_cache_dir() -> PathBuf {
    current_paths().wallpaper_fx_cache_dir()
}

pub fn config_path() -> PathBuf {
    let p = current_paths();
    let new_path = p.config_path();
    // Migrate legacy root Data/config.toml or AppData/config.toml only when Config/config.toml doesn't exist yet
    if !new_path.exists() {
        let flat_data_cfg = p.data_dir.join("config.toml");
        if flat_data_cfg.exists() {
            let _ = fs::create_dir_all(p.config_dir());
            if fs::copy(&flat_data_cfg, &new_path).is_ok() {
                return new_path;
            }
            return flat_data_cfg;
        }
    }
    new_path
}

pub fn backup_path() -> PathBuf {
    current_paths().backup_config_path()
}

/// Replaces machine-specific prefixes with portable environment tokens so exported
/// configurations transfer cleanly across usernames, drive letters, and computers.
pub fn normalize_portable_path(raw: &str, exe_dir: Option<&Path>) -> String {
    if raw.is_empty() || raw.starts_with("sys:") || raw.starts_with("__") {
        return raw.to_string();
    }
    let normalized = raw.replace('/', "\\");
    let lower = normalized.to_ascii_lowercase();

    let mut replacements: Vec<(String, &'static str)> = Vec::new();
    if let Some(ed) = exe_dir {
        let s = ed.to_string_lossy().trim_end_matches('\\').to_string();
        if !s.is_empty() {
            replacements.push((s, "%GLASSSHELL_DIR%"));
        }
    }
    for (env_key, token) in [
        ("LOCALAPPDATA", "%LOCALAPPDATA%"),
        ("APPDATA", "%APPDATA%"),
        ("USERPROFILE", "%USERPROFILE%"),
        ("ProgramFiles(x86)", "%ProgramFiles(x86)%"),
        ("ProgramFiles", "%ProgramFiles%"),
        ("SystemRoot", "%SystemRoot%"),
    ] {
        if let Ok(val) = std::env::var(env_key) {
            let trimmed = val.trim_end_matches('\\').to_string();
            if !trimmed.is_empty() {
                replacements.push((trimmed, token));
            }
        }
    }
    // Longest prefix first to match %APPDATA% before %USERPROFILE%
    replacements.sort_by_key(|a| std::cmp::Reverse(a.0.len()));

    for (prefix, token) in replacements {
        let pl = prefix.to_ascii_lowercase();
        if lower == pl {
            return token.to_string();
        }
        if lower.starts_with(&format!("{pl}\\")) {
            let suffix = &normalized[prefix.len()..];
            return format!("{token}{suffix}");
        }
    }
    raw.to_string()
}

/// Expands portable path tokens (`%GLASSSHELL_DIR%`, `%SystemRoot%`, `%ProgramFiles%`, etc.)
/// back into concrete paths for the current machine.
pub fn expand_portable_path(raw: &str, exe_dir: Option<&Path>) -> String {
    if raw.is_empty() || !raw.contains('%') {
        return raw.to_string();
    }
    let mut out = raw.to_string();
    if let Some(ed) = exe_dir {
        let s = ed.to_string_lossy().trim_end_matches('\\').to_string();
        out = replace_case_insensitive(&out, "%GLASSSHELL_DIR%", &s);
    }
    for env_key in [
        "LOCALAPPDATA",
        "APPDATA",
        "USERPROFILE",
        "ProgramFiles(x86)",
        "ProgramFiles",
        "SystemRoot",
    ] {
        if let Ok(val) = std::env::var(env_key) {
            let token = format!("%{env_key}%");
            out = replace_case_insensitive(&out, &token, val.trim_end_matches('\\'));
        }
    }
    out
}

fn replace_case_insensitive(haystack: &str, needle: &str, replacement: &str) -> String {
    if needle.is_empty() {
        return haystack.to_string();
    }
    let hl = haystack.to_ascii_lowercase();
    let nl = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(haystack.len());
    let mut pos = 0;
    while let Some(rel) = hl[pos..].find(&nl) {
        let idx = pos + rel;
        out.push_str(&haystack[pos..idx]);
        out.push_str(replacement);
        pos = idx + needle.len();
    }
    out.push_str(&haystack[pos..]);
    out
}

/// Where the name starts if `X:<sep>Users<sep>` begins at `i`; a separator may repeat.
fn user_name_start(bytes: &[u8], i: usize) -> Option<usize> {
    let separators = |from: usize| {
        bytes.get(from..).map_or(0, |rest| {
            rest.iter()
                .take_while(|&&b| b == b'\\' || b == b'/')
                .count()
        })
    };
    if !bytes.get(i)?.is_ascii_alphabetic() || bytes.get(i + 1) != Some(&b':') {
        return None;
    }
    let users = i + 2 + separators(i + 2);
    let after = users + 5;
    let name = after + separators(after);
    (users > i + 2 && name > after && bytes.get(users..after)?.eq_ignore_ascii_case(b"users"))
        .then_some(name)
}

/// Redacts personal Windows user directory paths and potential token strings from diagnostic logs.
pub fn redact_sensitive_text(input: &str) -> String {
    let mut out = input.to_string();
    if let Ok(user) = std::env::var("USERNAME") {
        if !user.is_empty() && user.len() >= 2 {
            out =
                replace_case_insensitive(&out, &format!("\\Users\\{user}\\"), "\\Users\\<USER>\\");
            out = replace_case_insensitive(&out, &format!("/Users/{user}/"), "/Users/<USER>/");
        }
    }
    // Redact any `C:\Users\<anything>` patterns, also with `/` or the doubled `\\` of TOML.
    let mut result = String::with_capacity(out.len());
    let bytes = out.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if let Some(name_start) = user_name_start(bytes, i) {
            // The name also ends at a quote, a line break or the end of the text.
            let rel_end = out[name_start..]
                .find(['\\', '/', '"', '\r', '\n'])
                .unwrap_or(out.len() - name_start);
            if rel_end > 0 {
                result.push_str(&out[i..name_start]);
                result.push_str("<USER>");
                i = name_start + rel_end;
                continue;
            }
        }
        let ch = out[i..].chars().next().unwrap();
        result.push(ch);
        i += ch.len_utf8();
    }
    // Redact common bearer / GitHub token prefixes if ever logged
    for prefix in ["ghp_", "github_pat_", "gho_", "Bearer "] {
        let mut search_from = 0usize;
        while let Some(rel) = result[search_from..].find(prefix) {
            let pos = search_from + rel;
            let start = pos + prefix.len();
            let end = result[start..]
                .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',')
                .map(|r| start + r)
                .unwrap_or(result.len());
            if end > start && &result[start..end] != "<REDACTED>" {
                result.replace_range(start..end, "<REDACTED>");
                search_from = start + "<REDACTED>".len();
            } else {
                search_from = start;
            }
        }
    }
    result
}

/// Summary returned after migrating and cleaning up a legacy `%APPDATA%\GlassShell` folder.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LegacyMigrationReport {
    pub copied_files: usize,
    pub skipped_existing: usize,
    /// Legacy files that differ from an existing portable file, kept under
    /// `Backups/legacy-appdata` instead of being discarded.
    pub kept_conflicts: usize,
    pub imported_config: bool,
    pub verified_bytes: u64,
    pub removed_legacy_dir: bool,
}

fn dir_regular_bytes_no_follow(dir: &Path, depth: usize) -> (usize, u64) {
    if depth > 12 {
        return (0, 0);
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut files = 0usize;
    let mut bytes = 0u64;
    for entry in rd.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_file() {
            files += 1;
            bytes = bytes.saturating_add(meta.len());
        } else if meta.is_dir() {
            let (cf, cb) = dir_regular_bytes_no_follow(&path, depth + 1);
            files += cf;
            bytes = bytes.saturating_add(cb);
        }
    }
    (files, bytes)
}

fn canonical_or_normalized(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Checks whether a given legacy directory is a real, non-symlink folder distinct from
/// `portable_data_dir` containing at least one regular file to migrate.
pub fn has_migratable_legacy_dir(
    legacy_dir: &Path,
    portable_data_dir: &Path,
) -> Option<(PathBuf, u64)> {
    let meta = fs::symlink_metadata(legacy_dir).ok()?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return None;
    }
    let leg_canon = canonical_or_normalized(legacy_dir);
    let port_canon = canonical_or_normalized(portable_data_dir);
    if leg_canon == port_canon {
        return None;
    }
    let (file_count, total_bytes) = dir_regular_bytes_no_follow(legacy_dir, 0);
    if file_count == 0 {
        return None;
    }
    Some((legacy_dir.to_path_buf(), total_bytes))
}

/// Checks whether `%APPDATA%\GlassShell` exists alongside a portable `Data/` folder
/// and contains files eligible for one-time migration & cleanup.
pub fn has_migratable_legacy_appdata(portable_data_dir: &Path) -> Option<(PathBuf, u64)> {
    let legacy = ResolvedPaths::legacy_appdata_dir();
    has_migratable_legacy_dir(&legacy, portable_data_dir)
}

fn copy_file_atomic_if_missing(src: &Path, dst: &Path) -> Result<Option<u64>, String> {
    if dst.exists() {
        return Ok(None);
    }
    let meta =
        fs::symlink_metadata(src).map_err(|e| format!("Failed to stat {}: {e}", src.display()))?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Ok(None);
    }
    let expected_len = meta.len();
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    }
    let tmp_name = format!(
        ".{}.migrate.{}.tmp",
        dst.file_name().and_then(|s| s.to_str()).unwrap_or("file"),
        std::process::id()
    );
    let tmp = dst.with_file_name(tmp_name);
    fs::copy(src, &tmp)
        .map_err(|e| format!("Failed to copy {} -> {}: {e}", src.display(), tmp.display()))?;
    let tmp_len = fs::metadata(&tmp)
        .map_err(|e| format!("Failed to verify {}: {e}", tmp.display()))?
        .len();
    if tmp_len != expected_len {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "Size mismatch copying {}: expected {expected_len}, got {tmp_len}",
            src.display()
        ));
    }
    fs::rename(&tmp, dst).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Failed to commit {}: {e}", dst.display())
    })?;
    let dst_len = fs::metadata(dst)
        .map_err(|e| format!("Failed to verify committed {}: {e}", dst.display()))?
        .len();
    if dst_len != expected_len {
        return Err(format!(
            "Post-rename size mismatch for {}: expected {expected_len}, got {dst_len}",
            dst.display()
        ));
    }
    Ok(Some(expected_len))
}

const LEGACY_CONFLICTS_DIR: &str = "legacy-appdata";

/// Relative paths of every regular file under `root`. Links are not followed. Any folder that
/// cannot be read is an error: the caller deletes the tree and must know all of its contents.
fn collect_files_no_follow(root: &Path) -> Result<Vec<PathBuf>, String> {
    fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> Result<(), String> {
        if depth > 12 {
            return Err("Legacy directory nesting exceeded safety limit".into());
        }
        let fail = |e: std::io::Error| format!("Failed to read {}: {e}", dir.display());
        for entry in fs::read_dir(dir).map_err(fail)? {
            let path = entry.map_err(fail)?.path();
            let meta = fs::symlink_metadata(&path)
                .map_err(|e| format!("Failed to stat {}: {e}", path.display()))?;
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                walk(root, &path, depth + 1, out)?;
            } else if let Ok(rel) = path.strip_prefix(root) {
                out.push(rel.to_path_buf());
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(root, root, 0, &mut out)?;
    out.sort();
    Ok(out)
}

/// Where a legacy file belongs in the portable `Data` folder. `None`: it can be regenerated.
fn migration_target(rel: &Path) -> Option<PathBuf> {
    let key = rel
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    match key.as_str() {
        "config.toml" => return Some(Path::new("Config").join("config.toml")),
        "topbar_modules.json" => return Some(Path::new("Config").join("topbar_modules.json")),
        "config/spaces.toml" => return Some(PathBuf::from("spaces.toml")),
        _ => {}
    }
    match key.split_once('/') {
        Some(("cache" | "logs" | "updates", _)) => None,
        _ => Some(rel.to_path_buf()),
    }
}

fn same_file_content(a: &Path, b: &Path) -> Result<bool, String> {
    let len = |p: &Path| {
        fs::metadata(p)
            .map(|m| m.len())
            .map_err(|e| format!("Failed to stat {}: {e}", p.display()))
    };
    if len(a)? != len(b)? {
        return Ok(false);
    }
    let read = |p: &Path| fs::read(p).map_err(|e| format!("Failed to read {}: {e}", p.display()));
    Ok(read(a)? == read(b)?)
}

/// Keeps a legacy file whose portable counterpart has other content.
fn keep_conflicting_file(src: &Path, rel: &Path, data_dir: &Path) -> Result<(), String> {
    let base = data_dir.join("Backups");
    for n in 1..100 {
        let dir = if n == 1 {
            base.join(LEGACY_CONFLICTS_DIR)
        } else {
            base.join(format!("{LEGACY_CONFLICTS_DIR}-{n}"))
        };
        let dst = dir.join(rel);
        if copy_file_atomic_if_missing(src, &dst)?.is_some() || same_file_content(src, &dst)? {
            return Ok(());
        }
    }
    Err(format!("No free place to keep {}", src.display()))
}

/// Replaces the `from` folder prefix of an absolute path with `to` (ASCII case-insensitive).
pub fn rebase_path_prefix(raw: &str, from: &Path, to: &Path) -> Option<String> {
    let normalized = raw.replace('/', "\\");
    let from = from.to_string_lossy().replace('/', "\\");
    let from = from.trim_end_matches('\\');
    let head = normalized.get(..from.len())?;
    let rest = &normalized[from.len()..];
    if from.is_empty() || !head.eq_ignore_ascii_case(from) {
        return None;
    }
    if !rest.is_empty() && !rest.starts_with('\\') {
        return None;
    }
    let to = to.to_string_lossy();
    Some(format!("{}{rest}", to.trim_end_matches('\\')))
}

fn remove_dir_no_follow(dir: &Path, depth: usize) -> Result<(), String> {
    if depth > 12 {
        return Err("Legacy directory nesting exceeded safety limit".into());
    }
    let rd = fs::read_dir(dir).map_err(|e| format!("Failed to read {}: {e}", dir.display()))?;
    for entry in rd.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            // Unlink symlink/junction without descending into its target.
            if fs::remove_file(&path).is_err() {
                let _ = fs::remove_dir(&path);
            }
        } else if meta.is_dir() {
            remove_dir_no_follow(&path, depth + 1)?;
        } else {
            fs::remove_file(&path)
                .map_err(|e| format!("Failed to remove {}: {e}", path.display()))?;
        }
    }
    fs::remove_dir(dir).map_err(|e| format!("Failed to remove {}: {e}", dir.display()))
}

/// Copies every user file from `legacy_dir` (`%APPDATA%\GlassShell`) into `portable_data_dir`,
/// then removes `legacy_dir` without following symlinks or NTFS junctions. Only `Cache`, `Logs`
/// and `Updates` are dropped. A file that differs from an existing portable one is kept under
/// `Backups/legacy-appdata`. Any read or copy error aborts before anything is removed.
/// Callers must then point saved paths at the new folder (`AppConfig::rebase_paths`).
pub fn migrate_and_cleanup_legacy_appdata(
    legacy_dir: &Path,
    portable_data_dir: &Path,
) -> Result<LegacyMigrationReport, String> {
    let meta =
        fs::symlink_metadata(legacy_dir).map_err(|e| format!("Legacy folder inaccessible: {e}"))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err("Refusing to migrate symlink or non-directory legacy path".into());
    }
    let is_glass_name = legacy_dir
        .file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case(APP_NAME))
        .unwrap_or(false);
    if !is_glass_name {
        return Err("Refusing to clean up a directory not named GlassShell".into());
    }
    if canonical_or_normalized(legacy_dir) == canonical_or_normalized(portable_data_dir) {
        return Err("Legacy directory matches active portable Data directory".into());
    }

    let mut report = LegacyMigrationReport::default();
    let files = collect_files_no_follow(legacy_dir)?;
    let mut planned: Vec<(&PathBuf, PathBuf)> = files
        .iter()
        .filter_map(|rel| migration_target(rel).map(|dst| (rel, dst)))
        .collect();
    // A file already in its current location is newer than an old copy that maps onto it.
    planned.sort_by_key(|(rel, dst)| *rel != dst);

    for (rel, rel_dst) in planned {
        let sp = legacy_dir.join(rel);
        let dp = portable_data_dir.join(&rel_dst);
        match copy_file_atomic_if_missing(&sp, &dp)? {
            Some(len) => {
                report.copied_files += 1;
                report.verified_bytes = report.verified_bytes.saturating_add(len);
                if rel_dst == Path::new("Config").join("config.toml") {
                    report.imported_config = true;
                }
            }
            None => {
                report.skipped_existing += 1;
                if !same_file_content(&sp, &dp)? {
                    keep_conflicting_file(&sp, rel, portable_data_dir)?;
                    report.kept_conflicts += 1;
                }
            }
        }
    }

    if collect_files_no_follow(legacy_dir)? != files {
        return Err("Legacy folder changed during migration; nothing was removed".into());
    }
    remove_dir_no_follow(legacy_dir, 0)?;
    report.removed_legacy_dir = !legacy_dir.exists();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_portable_mode_with_marker_and_writable_dir() {
        let dir = std::env::temp_dir().join(format!("glass_path_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(PORTABLE_MARKER_FILE), "portable=1\n").unwrap();

        let res = resolve_paths_for_exe_dir(
            &dir,
            &PathInitOptions {
                force_portable: false,
                custom_data_dir: None,
                allow_appdata_fallback: false,
                store_data_dir: None,
            },
        );
        assert!(res.is_portable());
        assert!(res.marker_present);
        assert!(!res.portable_dir_readonly);
        assert_eq!(res.data_dir, dir.join("Data"));
        assert_eq!(
            res.config_path(),
            dir.join("Data").join("Config").join("config.toml")
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn normalizes_and_expands_portable_paths_roundtrip() {
        let exe_dir = PathBuf::from(r"D:\PortableApps\GlassShell");
        let norm_self = normalize_portable_path(
            r"D:\PortableApps\GlassShell\Data\Themes\dark.toml",
            Some(&exe_dir),
        );
        assert_eq!(norm_self, r"%GLASSSHELL_DIR%\Data\Themes\dark.toml");
        assert_eq!(
            expand_portable_path(&norm_self, Some(&exe_dir)),
            r"D:\PortableApps\GlassShell\Data\Themes\dark.toml"
        );

        let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let explorer = format!(r"{sys_root}\explorer.exe");
        let norm_sys = normalize_portable_path(&explorer, Some(&exe_dir));
        assert_eq!(norm_sys, r"%SystemRoot%\explorer.exe");
        assert_eq!(expand_portable_path(&norm_sys, Some(&exe_dir)), explorer);
    }

    #[test]
    fn redacts_personal_paths_and_tokens() {
        let raw =
            r"Error opening C:\Users\Olena\Documents\secret.txt with token ghp_1234567890abcdef";
        let red = redact_sensitive_text(raw);
        assert!(!red.contains("Olena"));
        assert!(!red.contains("1234567890abcdef"));
        assert!(red.contains(r"C:\Users\<USER>\Documents"));
        assert!(red.contains("ghp_<REDACTED>"));
        for raw in [
            r"cannot write to C:\Users\Olena",
            "folder \"C:\\Users\\Olena\" is locked",
            "C:\\Users\\Olena\nnext line C:\\Windows",
        ] {
            let red = redact_sensitive_text(raw);
            assert!(!red.contains("Olena"), "{red}");
        }
        assert!(redact_sensitive_text("C:\\Users\\Olena\nnext").ends_with("\nnext"));

        // What `toml::to_string_pretty` can write for a path, and forward slashes.
        #[derive(serde::Serialize)]
        struct Saved {
            path: &'static str,
        }
        let toml = toml::to_string_pretty(&Saved {
            path: "C:\\Users\\Olena\\it's.png",
        })
        .unwrap();
        for text in [
            toml.as_str(),
            r#"path = "C:\\Users\\Olena\\a.png""#,
            "C:/Users/Olena/a.png",
        ] {
            let red = redact_sensitive_text(text);
            assert!(!red.contains("Olena") && red.contains("<USER>"), "{red}");
        }
    }

    #[test]
    fn a_store_package_keeps_its_data_in_the_package_folder() {
        let tmp = std::env::temp_dir().join(format!("glass_store_{}", std::process::id()));
        fs::create_dir_all(&tmp).unwrap();
        // The marker of the portable ZIP must not win inside a package.
        fs::write(tmp.join(PORTABLE_MARKER_FILE), "portable=1\n").unwrap();
        let root = tmp.join("LocalState");
        let store = |custom: Option<PathBuf>| {
            resolve_paths_for_exe_dir(
                &tmp,
                &PathInitOptions {
                    custom_data_dir: custom,
                    store_data_dir: Some(root.clone()),
                    ..Default::default()
                },
            )
        };
        let res = store(None);
        assert_eq!(res.mode, StorageMode::StorePackage { root: root.clone() });
        assert_eq!(res.data_dir, root);
        assert!(res.cache_dir.starts_with(&root) && res.updates_dir.starts_with(&root));
        assert!(!res.is_portable() && !res.portable_dir_readonly);
        assert!(res.storage_args().is_empty());

        // `--data-dir` still wins: test runs use it.
        let custom = tmp.join("custom");
        assert_eq!(store(Some(custom.clone())).data_dir, custom);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn custom_data_dir_overrides_portable_and_handles_readonly_exe_dir() {
        let pid = std::process::id();
        let exe_file_as_dir = std::env::temp_dir().join(format!("glass_ro_file_{pid}"));
        let custom = std::env::temp_dir().join(format!("glass_custom_data_{pid}"));
        let _ = fs::remove_file(&exe_file_as_dir);
        let _ = fs::remove_dir_all(&custom);
        // A regular file path cannot accept child files, simulating an unwritable exe_dir cleanly.
        fs::write(&exe_file_as_dir, b"not_a_writable_dir").unwrap();

        let fallback = resolve_paths_for_exe_dir(
            &exe_file_as_dir,
            &PathInitOptions {
                force_portable: true,
                custom_data_dir: None,
                allow_appdata_fallback: true,
                store_data_dir: None,
            },
        );
        assert!(fallback.portable_dir_readonly);
        assert!(matches!(fallback.mode, StorageMode::AppDataFallback { .. }));

        let custom_res = resolve_paths_for_exe_dir(
            &exe_file_as_dir,
            &PathInitOptions {
                force_portable: true,
                custom_data_dir: Some(custom.clone()),
                allow_appdata_fallback: false,
                store_data_dir: None,
            },
        );
        assert_eq!(
            custom_res.mode,
            StorageMode::CustomDataDir {
                root: custom.clone()
            }
        );
        assert_eq!(custom_res.data_dir, custom);
        assert_eq!(
            custom_res.storage_args(),
            [
                "--data-dir".to_string(),
                custom.to_string_lossy().into_owned()
            ]
        );
        assert_eq!(custom_res.updates_dir, custom.join("Updates"));
        assert!(custom_res.portable_dir_readonly);

        let _ = fs::remove_file(&exe_file_as_dir);
        let _ = fs::remove_dir_all(&custom);
    }

    #[test]
    fn supports_spaces_and_unicode_portable_paths() {
        let dir =
            std::env::temp_dir().join(format!("GlassShell Тест Папка {}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(PORTABLE_MARKER_FILE), "portable=1\n").unwrap();

        let res = resolve_paths_for_exe_dir(&dir, &PathInitOptions::default());
        assert!(res.is_portable());
        assert_eq!(res.data_dir, dir.join("Data"));

        let theme = dir.join("Data").join("Themes").join("custom.toml");
        let norm = normalize_portable_path(&theme.to_string_lossy(), Some(&dir));
        assert_eq!(norm, r"%GLASSSHELL_DIR%\Data\Themes\custom.toml");
        assert_eq!(
            expand_portable_path(&norm, Some(&dir)),
            theme.to_string_lossy().to_string()
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_appdata_migration_copies_missing_preserves_existing_and_cleans_up() {
        let root = std::env::temp_dir().join(format!("glass_legacy_mig_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let legacy = root.join("GlassShell");
        let portable = root.join("PortableData");
        fs::create_dir_all(legacy.join("Backups")).unwrap();
        fs::create_dir_all(legacy.join("Themes")).unwrap();
        fs::create_dir_all(portable.join("Config")).unwrap();

        fs::write(legacy.join("config.toml"), b"legacy_cfg = true\n").unwrap();
        fs::write(legacy.join("spaces.toml"), b"spaces_v1 = 1\n").unwrap();
        fs::write(legacy.join("Backups").join("old.zip"), b"ZIPDATA123").unwrap();
        fs::write(legacy.join("Themes").join("rose.toml"), b"accent = 'rose'").unwrap();
        // Existing portable config must NOT be overwritten.
        fs::write(
            portable.join("Config").join("config.toml"),
            b"portable_cfg = true\n",
        )
        .unwrap();

        let (found_dir, found_bytes) =
            has_migratable_legacy_dir(&legacy, &portable).expect("should detect legacy dir");
        assert_eq!(found_dir, legacy);
        assert!(found_bytes > 0);

        // Equal directory & wrong folder name must be rejected.
        assert!(has_migratable_legacy_dir(&portable, &portable).is_none());
        assert!(migrate_and_cleanup_legacy_appdata(&portable, &root.join("Other")).is_err());

        let rep = migrate_and_cleanup_legacy_appdata(&legacy, &portable)
            .expect("migration should succeed");
        assert!(rep.removed_legacy_dir);
        assert!(!legacy.exists());
        assert!(!rep.imported_config);
        assert_eq!(rep.copied_files, 3);
        assert_eq!(
            fs::read(portable.join("Config").join("config.toml")).unwrap(),
            b"portable_cfg = true\n"
        );
        assert_eq!(
            fs::read(portable.join("spaces.toml")).unwrap(),
            b"spaces_v1 = 1\n"
        );
        // The older config is kept, not discarded.
        assert_eq!(rep.kept_conflicts, 1);
        assert_eq!(
            fs::read(portable.join(r"Backups\legacy-appdata\config.toml")).unwrap(),
            b"legacy_cfg = true\n"
        );
        assert_eq!(
            fs::read(portable.join("Backups").join("old.zip")).unwrap(),
            b"ZIPDATA123"
        );
        assert_eq!(
            fs::read(portable.join("Themes").join("rose.toml")).unwrap(),
            b"accent = 'rose'"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_migration_keeps_wallpapers_and_unknown_files() {
        let root = std::env::temp_dir().join(format!("glass_legacy_all_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let legacy = root.join("GlassShell");
        let portable = root.join("Data");
        for (rel, body) in [
            (r"Wallpapers\Custom\sea.jpg", "sea"),
            (r"Notes\mine.txt", "note"),
            ("config.toml", "old"),
            (r"Config\config.toml", "current"),
            (r"Config\spaces.toml", "stray"),
            ("spaces.toml", "live"),
            (r"Logs\glass_shell.log", "log"),
        ] {
            let p = legacy.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, body).unwrap();
        }

        let rep = migrate_and_cleanup_legacy_appdata(&legacy, &portable).unwrap();
        assert!(rep.removed_legacy_dir && rep.imported_config);
        let read = |rel: &str| fs::read_to_string(portable.join(rel)).unwrap();
        assert_eq!(read(r"Wallpapers\Custom\sea.jpg"), "sea");
        assert_eq!(read(r"Notes\mine.txt"), "note");
        assert_eq!(read(r"Config\config.toml"), "current");
        assert_eq!(read("spaces.toml"), "live");
        assert_eq!(read(r"Backups\legacy-appdata\config.toml"), "old");
        assert_eq!(read(r"Backups\legacy-appdata\Config\spaces.toml"), "stray");
        assert!(!portable.join("Logs").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rebase_path_prefix_matches_whole_folders_only() {
        let from = Path::new(r"C:\Users\Оля\AppData\Roaming\GlassShell");
        let to = Path::new(r"D:\Apps\Data");
        let rebase = |s: &str| rebase_path_prefix(s, from, to);
        assert_eq!(
            rebase(r"c:\users\Оля\appdata\Roaming\GlassShell\Wallpapers\a.jpg").as_deref(),
            Some(r"D:\Apps\Data\Wallpapers\a.jpg")
        );
        assert_eq!(
            rebase(r"C:\Users\Оля\AppData\Roaming\GlassShell2\a.jpg"),
            None
        );
        assert_eq!(rebase(r"C:\Pictures\a.jpg"), None);
        assert_eq!(rebase(""), None);
    }
}
