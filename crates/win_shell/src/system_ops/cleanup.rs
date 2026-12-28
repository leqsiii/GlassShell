//! Safe removal of our own data on uninstall.

use super::*;

#[derive(Debug, Clone)]
pub struct CleanupOptions {
    pub clear_cache: bool,
    pub clear_logs: bool,
    pub clear_updates: bool,
    pub remove_config_and_data: bool,
    pub remove_legacy_appdata: bool,
    pub remove_verified_registry: bool,
    pub preserve_registry_backup: bool,
    pub registry_backup_dir: Option<PathBuf>,
    pub export_backup_first: Option<PathBuf>,
    pub delete_exe: bool,
}

impl Default for CleanupOptions {
    fn default() -> Self {
        Self {
            clear_cache: false,
            clear_logs: false,
            clear_updates: false,
            remove_config_and_data: false,
            remove_legacy_appdata: false,
            remove_verified_registry: false,
            preserve_registry_backup: true,
            registry_backup_dir: None,
            export_backup_first: None,
            delete_exe: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CleanupReport {
    pub removed_items: Vec<String>,
    pub preserved_items: Vec<String>,
    pub registry_removed: Vec<String>,
    pub registry_backup_path: Option<PathBuf>,
    pub bytes_freed: u64,
    pub failures: Vec<String>,
    pub exe_deletion_scheduled: bool,
}

pub(super) fn choose_surviving_registry_backup_dir(
    opts: &CleanupOptions,
    paths: &glass_core::paths::ResolvedPaths,
) -> PathBuf {
    if let Some(dir) = &opts.registry_backup_dir {
        return dir.clone();
    }
    if opts.remove_config_and_data {
        if let Some(export_dest) = &opts.export_backup_first {
            if let Some(parent) = export_dest.parent() {
                if !parent.as_os_str().is_empty()
                    && !parent.starts_with(&paths.data_dir)
                    && glass_core::paths::is_dir_writable(parent)
                {
                    return parent.to_path_buf();
                }
            }
        }
        if !opts.delete_exe {
            let sibling = paths.exe_dir.join("GlassShell-Registry-Backup");
            if !sibling.starts_with(&paths.data_dir) && glass_core::paths::is_dir_writable(&sibling)
            {
                return sibling;
            }
        }
        return std::env::temp_dir().join("GlassShell-Registry-Backup");
    }
    paths.backups_dir()
}

pub(super) fn write_registry_backup_file(
    autostart_val: &str,
    opts: &CleanupOptions,
    paths: &glass_core::paths::ResolvedPaths,
) -> Option<PathBuf> {
    let bak_dir = choose_surviving_registry_backup_dir(opts, paths);
    if fs::create_dir_all(&bak_dir).is_err() {
        return None;
    }
    let dest = bak_dir.join("GlassShell-registry-backup.reg");
    let escaped = autostart_val.replace('\\', "\\\\").replace('"', "\\\"");
    let content = format!(
        "Windows Registry Editor Version 5.00\r\n\r\n\
         ; Preserved verified GlassShell registry entries before cleanup\r\n\
         [HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run]\r\n\
         \"GlassShell\"=\"{escaped}\"\r\n\r\n\
         ; Optional metadata key (re-created only if used)\r\n\
         ; [HKEY_CURRENT_USER\\Software\\GlassShell]\r\n"
    );
    fs::write(&dest, content).ok().map(|_| dest)
}

pub(super) const MAX_CLEANUP_WALK_DEPTH: usize = 64;

#[cfg(windows)]
pub(super) fn is_reparse_directory_attrs(attrs: u32) -> bool {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0010;
    (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 && (attrs & FILE_ATTRIBUTE_DIRECTORY) != 0
}

pub(super) fn is_symlink_or_junction(meta: &fs::Metadata) -> bool {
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

pub(super) fn is_dir_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0010;
        (meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_dir()
    }
}

pub(super) fn unlink_symlink_or_junction(
    path: &Path,
    meta: &fs::Metadata,
    failures: &mut Vec<String>,
) -> bool {
    let res = if is_dir_link(meta) {
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    };
    if let Err(e) = res {
        failures.push(format!("{}: {e}", path.display()));
        false
    } else {
        true
    }
}

pub(crate) fn remove_dir_best_effort(
    dir: &Path,
    bytes_freed: &mut u64,
    failures: &mut Vec<String>,
) -> bool {
    remove_dir_best_effort_inner(dir, bytes_freed, failures, 0)
}

pub(super) fn remove_dir_best_effort_inner(
    dir: &Path,
    bytes_freed: &mut u64,
    failures: &mut Vec<String>,
    depth: usize,
) -> bool {
    if depth > MAX_CLEANUP_WALK_DEPTH {
        failures.push(format!(
            "{}: maximum directory depth exceeded",
            dir.display()
        ));
        return false;
    }
    let meta = match fs::symlink_metadata(dir) {
        Ok(m) => m,
        Err(e) => {
            failures.push(format!("{}: {e}", dir.display()));
            return false;
        }
    };
    if is_symlink_or_junction(&meta) {
        return unlink_symlink_or_junction(dir, &meta, failures);
    }
    if !meta.is_dir() {
        return match fs::remove_file(dir) {
            Ok(()) => {
                *bytes_freed = bytes_freed.saturating_add(meta.len());
                true
            }
            Err(e) => {
                failures.push(format!("{}: {e}", dir.display()));
                false
            }
        };
    }

    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => {
            failures.push(format!("{}: {e}", dir.display()));
            return false;
        }
    };

    let mut all_ok = true;
    for entry in rd.flatten() {
        let p = entry.path();
        let em = match fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(e) => {
                all_ok = false;
                failures.push(format!("{}: {e}", p.display()));
                continue;
            }
        };
        if is_symlink_or_junction(&em) {
            if !unlink_symlink_or_junction(&p, &em, failures) {
                all_ok = false;
            }
        } else if em.is_dir() {
            if !remove_dir_best_effort_inner(&p, bytes_freed, failures, depth + 1) {
                all_ok = false;
            }
        } else {
            let sz = em.len();
            match fs::remove_file(&p) {
                Ok(()) => *bytes_freed = bytes_freed.saturating_add(sz),
                Err(e) => {
                    all_ok = false;
                    failures.push(format!("{}: {e}", p.display()));
                }
            }
        }
    }
    if all_ok {
        if let Err(e) = fs::remove_dir(dir) {
            all_ok = false;
            failures.push(format!("{}: {e}", dir.display()));
        }
    }
    all_ok
}

/// Folders GlassShell creates inside its data folder, children before parents.
pub(super) const OWNED_DATA_SUBDIRS: &[&str] = &[
    "Config",
    "Backups",
    "Logs",
    "Cache",
    "clips",
    "Updates",
    "Wallpapers/Custom",
    "Wallpapers",
    "Themes",
    "Profiles",
];

/// Whether `name` in the data subfolder `dir` ("" is the root) is something GlassShell writes.
pub(super) fn is_owned_data_entry(dir: &str, name: &str, is_dir: bool) -> bool {
    let n = name.to_ascii_lowercase();
    if is_dir {
        return match dir {
            "Cache" => matches!(n.as_str(), "wallpaper_fx" | "wallpaper_thumbs"),
            "Backups" => n.starts_with("legacy-appdata"),
            "Updates" => matches!(n.as_str(), "staging" | "rollback"),
            _ => false,
        };
    }
    match dir {
        "" => {
            matches!(
                n.as_str(),
                "clipboard.dat"
                    | "clipboard.dat.tmp"
                    | "spaces.toml"
                    | "spaces.tmp"
                    | "spaces.corrupt.toml"
            ) || n.starts_with(".glass_write_test_")
                || n.starts_with("glass_shell_recovery_")
                || n.starts_with("clipboard.unreadable-")
        }
        "Config" => {
            n.starts_with("config.") && (n.ends_with(".toml") || n.ends_with(".toml.tmp"))
                || n.starts_with("topbar_modules.")
                || matches!(
                    n.as_str(),
                    "update_history.toml"
                        | "spaces.toml"
                        | "manifest.toml"
                        | "manifest.tmp"
                        | "manifest.toml.tmp"
                        | "battery_history.toml"
                        | "battery_history.tmp"
                        | "device_names.toml"
                        | "device_names.tmp"
                        | "clock_state.txt"
                        | "clock_state.tmp"
                )
        }
        "Backups" => {
            glass_core::backup::parse_glass_backup_ts(name).is_some()
                || n == "glassshell-registry-backup.reg"
        }
        "Logs" => n.starts_with("glass_shell.log"),
        "Cache" => n.starts_with("apps_index.v") || n == "battery-report.html",
        "clips" => n.ends_with(".bin"),
        "Updates" => {
            n.starts_with("glassshell-") && (n.ends_with(".zip") || n.ends_with(".zip.part"))
        }
        _ => false,
    }
}

/// Cleans `target`, which is `root` or a folder inside it, when the user chose `root` with
/// `--data-dir`. The folder may hold other files, so only entries GlassShell writes are removed,
/// then folders left empty. Returns `true` if `target` is gone.
pub(super) fn remove_owned_data(
    root: &Path,
    target: &Path,
    bytes_freed: &mut u64,
    failures: &mut Vec<String>,
) -> bool {
    for sub in OWNED_DATA_SUBDIRS.iter().copied().chain([""]) {
        let dir = if sub.is_empty() {
            root.to_path_buf()
        } else {
            root.join(sub)
        };
        if !dir.starts_with(target) {
            continue;
        }
        // A linked folder leads outside the data folder: leave it alone.
        match fs::symlink_metadata(&dir) {
            Ok(m) if m.is_dir() && !is_symlink_or_junction(&m) => {}
            _ => continue,
        }
        let entries = match fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(e) => {
                failures.push(format!("{}: {e}", dir.display()));
                continue;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            let name = entry.file_name();
            if !is_symlink_or_junction(&meta)
                && is_owned_data_entry(sub, &name.to_string_lossy(), meta.is_dir())
            {
                remove_dir_best_effort(&path, bytes_freed, failures);
            }
        }
        let is_empty = fs::read_dir(&dir).is_ok_and(|mut rd| rd.next().is_none());
        if is_empty {
            if let Err(e) = fs::remove_dir(&dir) {
                failures.push(format!("{}: {e}", dir.display()));
            }
        }
    }
    !target.exists()
}

pub(super) fn build_self_delete_command(exe: &Path, pid: u32) -> Command {
    let mut cmd = Command::new(pwsh_51_exe());
    cmd.env("GLASS_SELF_EXE", exe)
        .env("GLASS_SELF_PID", pid.to_string())
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            "$p = $env:GLASS_SELF_EXE; if (-not $p) { exit 0 }; $pidNum = 0; if ([int]::TryParse($env:GLASS_SELF_PID, [ref]$pidNum) -and $pidNum -gt 0) { try { Wait-Process -Id $pidNum -Timeout 10 -ErrorAction SilentlyContinue } catch {} }; for ($i = 0; $i -lt 10; $i++) { if (-not (Test-Path -LiteralPath $p)) { exit 0 }; try { Remove-Item -LiteralPath $p -Force -ErrorAction Stop; exit 0 } catch { Start-Sleep -Milliseconds 400 } }",
        ])
        .creation_flags(CREATE_NO_WINDOW.0);
    cmd
}

pub fn perform_safe_cleanup(
    opts: &CleanupOptions,
    current_cfg: Option<&AppConfig>,
) -> CleanupReport {
    let paths = glass_core::paths::current_paths();
    perform_safe_cleanup_with_paths(opts, current_cfg, &paths, true)
}

pub fn perform_safe_cleanup_with_paths(
    opts: &CleanupOptions,
    current_cfg: Option<&AppConfig>,
    paths: &glass_core::paths::ResolvedPaths,
    apply_live_os_ops: bool,
) -> CleanupReport {
    perform_safe_cleanup_internal(opts, current_cfg, paths, apply_live_os_ops, None)
}

pub(super) fn perform_safe_cleanup_internal(
    opts: &CleanupOptions,
    current_cfg: Option<&AppConfig>,
    paths: &glass_core::paths::ResolvedPaths,
    apply_live_os_ops: bool,
    simulated_autostart_val: Option<&str>,
) -> CleanupReport {
    let mut rep = CleanupReport::default();

    if let Some(dest) = &opts.export_backup_first {
        if let Some(cfg) = current_cfg {
            match glass_core::backup::create_backup_zip(cfg, dest, "pre-cleanup") {
                Ok(()) => rep
                    .preserved_items
                    .push(format!("Backup exported: {}", dest.display())),
                Err(e) => {
                    rep.failures.push(format!("Backup export failed: {e}"));
                    // The user asked for a copy first: without it, delete nothing.
                    if opts.remove_config_and_data {
                        return rep;
                    }
                }
            }
        }
    }

    // In a package these entries belong to a portable copy on the same PC.
    if opts.remove_verified_registry && !crate::package::is_packaged() {
        let found_val = simulated_autostart_val.map(|s| s.to_string()).or_else(|| {
            if apply_live_os_ops {
                read_run_autostart_value()
            } else {
                None
            }
        });

        if let Some(val) = found_val {
            if is_owned_autostart_value(&val) {
                if opts.preserve_registry_backup {
                    if let Some(rb) = write_registry_backup_file(&val, opts, paths) {
                        rep.preserved_items
                            .push(format!("Registry backup preserved: {}", rb.display()));
                        rep.registry_backup_path = Some(rb);
                    }
                }
                if apply_live_os_ops {
                    unsafe {
                        let mut hkey = HKEY::default();
                        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_WRITE, &mut hkey)
                            .is_ok()
                        {
                            if RegDeleteValueW(hkey, RUN_VALUE_NAME).is_ok() {
                                rep.registry_removed.push(
                                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run\GlassShell"
                                        .into(),
                                );
                            }
                            let _ = RegCloseKey(hkey);
                        }
                    }
                } else {
                    rep.registry_removed.push(
                        r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run\GlassShell".into(),
                    );
                }
            } else {
                rep.preserved_items.push(
                    "Preserved Run\\GlassShell registry value (did not match glass_shell.exe)"
                        .into(),
                );
            }
        }

        if apply_live_os_ops {
            unsafe {
                let mut hkey = HKEY::default();
                if RegOpenKeyExW(HKEY_CURRENT_USER, APP_REG_SUBKEY, 0, KEY_READ, &mut hkey).is_ok()
                {
                    let _ = RegCloseKey(hkey);
                    if RegDeleteTreeW(HKEY_CURRENT_USER, APP_REG_SUBKEY).is_ok() {
                        rep.registry_removed
                            .push(r"HKCU\Software\GlassShell".into());
                    }
                }
                let mut h_sa = HKEY::default();
                if RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    STARTUP_APPROVED_RUN_SUBKEY,
                    0,
                    KEY_WRITE,
                    &mut h_sa,
                )
                .is_ok()
                {
                    if RegDeleteValueW(h_sa, RUN_VALUE_NAME).is_ok() {
                        rep.registry_removed.push(
                            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run\GlassShell"
                                .into(),
                        );
                    }
                    let _ = RegCloseKey(h_sa);
                }
                let mut h_ctx = HKEY::default();
                if RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    DESKTOP_CTX_SUBKEY,
                    0,
                    KEY_READ,
                    &mut h_ctx,
                )
                .is_ok()
                {
                    let _ = RegCloseKey(h_ctx);
                    if RegDeleteTreeW(HKEY_CURRENT_USER, DESKTOP_CTX_SUBKEY).is_ok() {
                        rep.registry_removed.push(
                            r"HKCU\Software\Classes\DesktopBackground\Shell\GlassShellSettings"
                                .into(),
                        );
                    }
                }
            }
        }
    }

    if opts.remove_config_and_data && apply_live_os_ops {
        AppConfig::mark_uninstalling();
        force_restore_taskbar();
        restore_all_monitor_work_areas();
    }

    let mut targets: Vec<(&str, PathBuf)> = Vec::new();
    if opts.remove_config_and_data {
        targets.push(("Portable Data directory", paths.data_dir.clone()));
        targets.push(("Updates directory", paths.updates_dir.clone()));
    } else {
        if opts.clear_cache {
            targets.push(("Cache", paths.cache_dir.clone()));
        }
        if opts.clear_logs {
            targets.push(("Logs", paths.logs_dir()));
        }
        if opts.clear_updates {
            targets.push(("Updates", paths.updates_dir.clone()));
        }
    }
    if opts.remove_legacy_appdata && apply_live_os_ops {
        let legacy_roaming = glass_core::paths::ResolvedPaths::legacy_appdata_dir();
        if legacy_roaming.exists()
            && legacy_roaming.ends_with("GlassShell")
            && legacy_roaming != paths.data_dir
        {
            targets.push(("Legacy %APPDATA%\\GlassShell", legacy_roaming));
        }
        let legacy_local = glass_core::paths::ResolvedPaths::legacy_localdata_dir();
        if legacy_local.exists()
            && legacy_local.ends_with("GlassShell")
            && legacy_local != paths.data_dir
        {
            targets.push(("Legacy %LOCALAPPDATA%\\GlassShell", legacy_local));
        }
    }

    for (label, dir) in targets {
        if !dir.exists() {
            continue;
        }
        let mut freed_here = 0u64;
        let user_chosen_root = match &paths.mode {
            glass_core::paths::StorageMode::CustomDataDir { root } if dir.starts_with(root) => {
                Some(root)
            }
            _ => None,
        };
        let removed = match user_chosen_root {
            Some(root) => remove_owned_data(root, &dir, &mut freed_here, &mut rep.failures),
            None => remove_dir_best_effort(&dir, &mut freed_here, &mut rep.failures),
        };
        if user_chosen_root.is_some() && !removed {
            rep.preserved_items.push(format!(
                "Files not created by GlassShell were kept: {}",
                dir.display()
            ));
        }
        if removed {
            rep.bytes_freed = rep.bytes_freed.saturating_add(freed_here);
            rep.removed_items
                .push(format!("{label}: {}", dir.display()));
        } else {
            rep.bytes_freed = rep.bytes_freed.saturating_add(freed_here);
            if freed_here > 0 {
                rep.removed_items
                    .push(format!("{label} (partial): {}", dir.display()));
            }
        }
    }

    if !opts.remove_config_and_data && paths.config_path().exists() {
        rep.preserved_items.push(format!(
            "Config preserved: {}",
            paths.config_path().display()
        ));
    }

    if opts.remove_config_and_data && opts.delete_exe && apply_live_os_ops {
        let marker = paths.marker_file_path();
        if marker.exists() {
            let sz = fs::symlink_metadata(&marker).map(|m| m.len()).unwrap_or(0);
            if fs::remove_file(&marker).is_ok() {
                rep.bytes_freed = rep.bytes_freed.saturating_add(sz);
                rep.removed_items
                    .push(format!("Portable marker: {}", marker.display()));
            }
        }
    }

    if opts.delete_exe && apply_live_os_ops && !crate::package::is_packaged() {
        if let Ok(exe) = std::env::current_exe() {
            rep.exe_deletion_scheduled = build_self_delete_command(&exe, std::process::id())
                .spawn()
                .is_ok();
        }
    }

    rep
}
