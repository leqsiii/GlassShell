//! What we register in Windows: autostart, the desktop menu, and their removal.

use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutostartStatus {
    Disabled,
    Enabled,
    DisabledByTaskManager,
    PathMissing(String),
    PathMismatch { registered: String, current: String },
}

/// Extracts the executable path from a Windows `HKCU\...\Run` command line,
/// supporting both quoted (`"C:\Dir Name\app.exe" --flag`) and unquoted forms.
pub fn parse_autostart_exe_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let exe_str = if let Some(rest) = trimmed.strip_prefix('"') {
        let end = rest.find('"')?;
        &rest[..end]
    } else {
        let lower = trimmed.to_ascii_lowercase();
        if let Some(pos) = lower.find(".exe") {
            &trimmed[..pos + 4]
        } else {
            trimmed.split_whitespace().next()?
        }
    };
    let exe_str = exe_str.trim();
    (!exe_str.is_empty()).then(|| PathBuf::from(exe_str))
}

/// Evaluates a Windows `StartupApproved\Run` `REG_BINARY` blob.
/// Missing/empty blobs mean enabled; even first byte (`0x02`, `0x06`, `0x00`) = enabled,
/// odd first byte (`0x03`, `0x01`, `0x07`, ...) = disabled in Task Manager / Settings.
pub fn is_startup_approved_enabled(bytes: &[u8]) -> bool {
    bytes.is_empty() || (bytes[0] & 1) == 0
}

pub(super) fn normalize_win_path_key(p: &Path) -> String {
    let raw = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let s = raw.to_string_lossy();
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    stripped.replace('/', "\\").to_ascii_lowercase()
}

pub fn paths_match_exe(registered: &Path, current: &Path) -> bool {
    normalize_win_path_key(registered) == normalize_win_path_key(current)
}

pub(super) fn read_startup_approved_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            STARTUP_APPROVED_RUN_SUBKEY,
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return true;
        }
        let mut buf = [0u8; 32];
        let mut sz = buf.len() as u32;
        let ok = RegQueryValueExW(
            hkey,
            RUN_VALUE_NAME,
            None,
            None,
            Some(buf.as_mut_ptr()),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok {
            let len = (sz as usize).min(buf.len());
            is_startup_approved_enabled(&buf[..len])
        } else {
            true
        }
    }
}

pub(super) fn write_startup_approved_state(enabled: bool) {
    unsafe {
        let mut hkey = HKEY::default();
        if enabled {
            let mut disp = Default::default();
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                STARTUP_APPROVED_RUN_SUBKEY,
                0,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hkey,
                Some(&mut disp),
            )
            .is_ok()
            {
                let blob: [u8; 12] = [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
                let _ = RegSetValueExW(hkey, RUN_VALUE_NAME, 0, REG_BINARY, Some(&blob));
                let _ = RegCloseKey(hkey);
            }
        } else if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            STARTUP_APPROVED_RUN_SUBKEY,
            0,
            KEY_WRITE,
            &mut hkey,
        )
        .is_ok()
        {
            let _ = RegDeleteValueW(hkey, RUN_VALUE_NAME);
            let _ = RegCloseKey(hkey);
        }
    }
}

/// Inspects `HKCU\...\Run\GlassShell`, `StartupApproved\Run`, file existence, and path match
/// against the running executable so the UI never shows a false-positive enabled state.
pub fn diagnose_autostart_status() -> AutostartStatus {
    if crate::package::is_packaged() {
        return crate::package::startup_task_status().unwrap_or_else(|e| {
            glass_core::logging::log_msg(glass_core::LogLevel::Warn, "autostart", &e);
            AutostartStatus::Disabled
        });
    }
    let Some(raw) = read_run_autostart_value() else {
        return AutostartStatus::Disabled;
    };
    if !is_owned_autostart_value(&raw) {
        return AutostartStatus::Disabled;
    }
    let Some(reg_path) = parse_autostart_exe_path(&raw) else {
        return AutostartStatus::PathMissing(raw);
    };
    if !reg_path.exists() {
        return AutostartStatus::PathMissing(reg_path.display().to_string());
    }
    if let Ok(cur_exe) = std::env::current_exe() {
        if !paths_match_exe(&reg_path, &cur_exe) {
            return AutostartStatus::PathMismatch {
                registered: reg_path.display().to_string(),
                current: cur_exe.display().to_string(),
            };
        }
    }
    if !read_startup_approved_enabled() {
        return AutostartStatus::DisabledByTaskManager;
    }
    AutostartStatus::Enabled
}

pub fn is_autostart_enabled() -> bool {
    matches!(diagnose_autostart_status(), AutostartStatus::Enabled)
}

/// Run-key command. The data folder flags go last, quoted for `CommandLineToArgvW`.
pub(super) fn autostart_command_line(exe: &Path, storage_args: &[String]) -> String {
    let mut line = format!("\"{}\" --autostart", exe.display());
    for arg in storage_args {
        // Backslashes before the closing quote must be doubled (`D:\` would escape it).
        let tail = arg.len() - arg.trim_end_matches('\\').len();
        line.push_str(&format!(" \"{arg}{}\"", "\\".repeat(tail)));
    }
    line
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    if crate::package::is_packaged() {
        return crate::package::set_startup_task(enabled);
    }
    let exe_opt = if enabled {
        Some(std::env::current_exe().map_err(|e| e.to_string())?)
    } else {
        None
    };
    unsafe {
        let mut hkey = HKEY::default();
        RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_WRITE, &mut hkey)
            .ok()
            .map_err(|e| format!("RegOpenKeyExW failed: {e}"))?;

        let result = if let Some(exe) = exe_opt {
            let cmdline =
                autostart_command_line(&exe, &glass_core::paths::current_paths().storage_args());
            let wide = to_wide(&cmdline);
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            RegSetValueExW(hkey, RUN_VALUE_NAME, 0, REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| format!("RegSetValueExW failed: {e}"))
        } else {
            let _ = RegDeleteValueW(hkey, RUN_VALUE_NAME);
            Ok(())
        };

        let _ = RegCloseKey(hkey);
        if result.is_ok() {
            write_startup_approved_state(enabled);
        }
        result
    }
}

pub fn is_owned_autostart_value(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }
    trimmed.to_ascii_lowercase().contains("glass_shell.exe")
}

/// Formats the HKCU Desktop context menu shell command invoking GlassShell Settings.
pub fn format_desktop_context_menu_command(exe: &Path) -> String {
    format!("\"{}\" --open-settings", exe.display())
}

/// Formats the HKCU Desktop context menu icon reference pointing to the standalone exe icon.
pub fn format_desktop_context_menu_icon(exe: &Path) -> String {
    format!("\"{}\",0", exe.display())
}

pub(super) struct OwnedRegKey(HKEY);

impl Drop for OwnedRegKey {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Key handle is owned exclusively by this guard.
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

pub(super) fn write_reg_sz(hkey: HKEY, name: Option<PCWSTR>, value: &str) -> Result<(), String> {
    let wide = to_wide(value);
    // SAFETY: `wide` is null-terminated UTF-16 and lives for the duration of `RegSetValueExW`.
    unsafe {
        let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
        RegSetValueExW(hkey, name.unwrap_or(PCWSTR::null()), 0, REG_SZ, Some(bytes))
            .ok()
            .map_err(|e| format!("RegSetValueExW failed: {e}"))
    }
}

/// Returns `true` when the per-user HKCU Desktop right-click menu entry for GlassShell Settings
/// exists and points to a `glass_shell.exe --open-settings` command.
pub fn is_desktop_context_menu_enabled() -> bool {
    desktop_context_menu_command().is_some()
}

/// For the switch in Settings: an entry of another copy counts as off, so switching it on takes the
/// entry over. The same as `is_autostart_enabled`.
pub fn is_desktop_context_menu_ours() -> bool {
    is_desktop_context_menu_enabled() && desktop_context_menu_other_copy().is_none()
}

/// The program that a registered desktop menu command starts.
pub(super) fn desktop_menu_exe(command: &str) -> Option<PathBuf> {
    parse_autostart_exe_path(command)
}

/// Points the autostart and desktop menu entries at this copy when the one they start is gone, for
/// example after the portable folder was moved. An entry of another copy that still exists is left
/// alone: which of the two starts is for the user to choose. Returns the repaired entries.
pub fn repair_dead_startup_entries() -> Vec<&'static str> {
    let mut repaired = Vec::new();
    // The package has no entries of its own, and those of a portable copy are not ours.
    if crate::package::is_packaged() {
        return repaired;
    }
    // A run with its own data folder is a guest: it must not take over the system entries.
    if matches!(
        glass_core::paths::current_paths().mode,
        glass_core::paths::StorageMode::CustomDataDir { .. }
    ) {
        return repaired;
    }
    let mut note = |name: &'static str, result: Result<(), String>| match result {
        Ok(()) => repaired.push(name),
        Err(e) => glass_core::logging::log_msg(
            glass_core::LogLevel::Warn,
            "startup",
            &format!("{name}: cannot repair the entry: {e}"),
        ),
    };
    // Only the path is dead: an autostart that the user switched off in Task Manager stays off.
    if matches!(diagnose_autostart_status(), AutostartStatus::PathMissing(_))
        && read_startup_approved_enabled()
    {
        note("autostart", set_autostart(true));
    }
    let menu_is_dead = desktop_context_menu_command()
        .and_then(|command| desktop_menu_exe(&command))
        .is_some_and(|exe| !exe.exists());
    if menu_is_dead {
        note("desktop_menu", set_desktop_context_menu_enabled(true));
    }
    repaired
}

/// The registered command when it starts a GlassShell other than this one.
pub fn desktop_context_menu_other_copy() -> Option<String> {
    let registered = desktop_context_menu_command()?;
    let current = format_desktop_context_menu_command(&std::env::current_exe().ok()?);
    (!registered.eq_ignore_ascii_case(&current)).then_some(registered)
}

pub(super) fn desktop_context_menu_command() -> Option<String> {
    // SAFETY: Read-only HKCU probe; handle always released by `OwnedRegKey`.
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            DESKTOP_CTX_CMD_SUBKEY,
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let _guard = OwnedRegKey(hkey);
        let mut buf = vec![0u16; 520];
        let mut sz = (buf.len() * 2) as u32;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR::null(),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        if !ok || sz < 2 {
            return None;
        }
        let end = (sz as usize / 2).min(buf.len());
        let val = String::from_utf16_lossy(&buf[..end]);
        let trimmed = val.trim_matches('\0');
        (is_owned_autostart_value(trimmed) && trimmed.contains("--open-settings"))
            .then(|| trimmed.to_string())
    }
}

/// Registers or removes the per-user `GlassShell Settings` entry in the Windows Desktop
/// background right-click menu (`HKCU\Software\Classes\DesktopBackground\Shell\...`, zero admin).
pub fn set_desktop_context_menu_enabled(enabled: bool) -> Result<(), String> {
    if crate::package::blocks_registry_write("Desktop menu entry") {
        return Err("The Store package has no desktop menu entry".into());
    }
    if !enabled {
        // SAFETY: Deletes only GlassShell's own HKCU desktop shell subkey tree.
        unsafe {
            let status = RegDeleteTreeW(HKEY_CURRENT_USER, DESKTOP_CTX_SUBKEY);
            if status == ERROR_SUCCESS || status == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND
            {
                return Ok(());
            }
            return Err(format!("RegDeleteTreeW failed: {status:?}"));
        }
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let icon = format_desktop_context_menu_icon(&exe);
    let cmd = format_desktop_context_menu_command(&exe);
    // SAFETY: Creates only GlassShell's own HKCU subkeys; guards close every handle on all paths.
    unsafe {
        let mut root_key = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            DESKTOP_CTX_SUBKEY,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut root_key,
            None,
        )
        .ok()
        .map_err(|e| format!("RegCreateKeyExW root failed: {e}"))?;
        let _root_guard = OwnedRegKey(root_key);
        write_reg_sz(root_key, None, "GlassShell Settings")?;
        write_reg_sz(root_key, Some(w!("Icon")), &icon)?;
        write_reg_sz(root_key, Some(w!("Position")), "Bottom")?;

        let mut cmd_key = HKEY::default();
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            DESKTOP_CTX_CMD_SUBKEY,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut cmd_key,
            None,
        )
        .ok()
        .map_err(|e| format!("RegCreateKeyExW command failed: {e}"))?;
        let _cmd_guard = OwnedRegKey(cmd_key);
        write_reg_sz(cmd_key, None, &cmd)?;
        Ok(())
    }
}

pub(super) fn read_run_autostart_value() -> Option<String> {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut buf = vec![0u16; 520];
        let mut sz = (buf.len() * 2) as u32;
        let ok = RegQueryValueExW(
            hkey,
            RUN_VALUE_NAME,
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut sz),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok && sz >= 2 {
            let end = (sz as usize / 2).min(buf.len());
            let s = String::from_utf16_lossy(&buf[..end])
                .trim_matches('\0')
                .to_string();
            (!s.is_empty()).then_some(s)
        } else {
            None
        }
    }
}

pub fn remove_all_registry_entries() {
    unsafe {
        if let Some(val) = read_run_autostart_value() {
            if is_owned_autostart_value(&val) {
                let mut hkey = HKEY::default();
                if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_SUBKEY, 0, KEY_WRITE, &mut hkey).is_ok() {
                    let _ = RegDeleteValueW(hkey, RUN_VALUE_NAME);
                    let _ = RegCloseKey(hkey);
                }
                write_startup_approved_state(false);
            }
        }
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, APP_REG_SUBKEY);
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, DESKTOP_CTX_SUBKEY);
    }
}

/// Complete, zero-trace uninstaller:
/// - Restores Windows Taskbar & Desktop WorkArea
/// - Removes autostart & all GlassShell registry keys
/// - Deletes `%APPDATA%\GlassShell` and `%LOCALAPPDATA%\GlassShell`
/// - Optionally schedules clean self-deletion of the executable after exit
#[derive(Debug, Clone)]
pub struct UninstallReport {
    pub taskbar_restored: bool,
    pub work_area_reset: bool,
    pub registry_cleaned: bool,
    pub appdata_removed: bool,
    pub local_data_removed: bool,
    pub exe_deletion_scheduled: bool,
}

pub fn clean_uninstall(delete_exe: bool) -> UninstallReport {
    let rep = perform_safe_cleanup(
        &CleanupOptions {
            clear_cache: true,
            clear_logs: true,
            clear_updates: true,
            remove_config_and_data: true,
            remove_legacy_appdata: true,
            remove_verified_registry: true,
            preserve_registry_backup: true,
            registry_backup_dir: None,
            export_backup_first: None,
            delete_exe,
        },
        None,
    );
    UninstallReport {
        taskbar_restored: true,
        work_area_reset: true,
        registry_cleaned: rep.failures.is_empty(),
        appdata_removed: rep.failures.is_empty(),
        local_data_removed: rep.failures.is_empty(),
        exe_deletion_scheduled: rep.exe_deletion_scheduled,
    }
}
