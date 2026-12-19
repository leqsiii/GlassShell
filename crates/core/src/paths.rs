//! Portable-first path resolution, directory scaffolding, and machine-independent path tokens.

use crate::meta::{APP_NAME, PORTABLE_MARKER_FILE};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageMode {
    Portable { root: PathBuf },
    CustomDataDir { root: PathBuf },
    AppDataFallback { roaming: PathBuf, local: PathBuf },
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

    pub fn mode_label(&self) -> &'static str {
        match &self.mode {
            StorageMode::Portable { .. } => "Portable",
            StorageMode::CustomDataDir { .. } => "Custom Data Directory",
            StorageMode::AppDataFallback { .. } => "AppData Fallback",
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

    pub fn topbar_modules_path(&self) -> PathBuf {
        self.config_dir().join("topbar_modules.json")
    }

    pub fn topbar_modules_backup_path(&self) -> PathBuf {
        self.config_dir().join("topbar_modules.bak.json")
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
    // Redact any C:\Users\<anything>\ patterns
    let mut result = String::with_capacity(out.len());
    let bytes = out.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if i + 9 < bytes.len()
            && bytes[i].is_ascii_alphabetic()
            && bytes[i + 1] == b':'
            && bytes[i + 2] == b'\\'
            && bytes.len() >= i + 9
            && bytes[i + 3..i + 9].eq_ignore_ascii_case(b"users\\")
        {
            let name_start = i + 9;
            if let Some(rel_end) = out[name_start..].find('\\') {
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
            },
        );
        assert_eq!(
            custom_res.mode,
            StorageMode::CustomDataDir {
                root: custom.clone()
            }
        );
        assert_eq!(custom_res.data_dir, custom);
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
}
