use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::{Interface, BSTR, GUID, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyStore, SHGetPropertyStoreFromParsingName, GPS_DEFAULT, GPS_FASTPROPERTIESONLY,
    PROPERTYKEY,
};
use windows::Win32::UI::Shell::{
    IShellItem, IShellLinkW, SHCreateItemFromParsingName, ShellLink, SIGDN_NORMALDISPLAY,
};

/// `System.AppUserModel.ID` (`{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}`, pid 5).
pub(crate) const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};
/// `System.AppUserModel.RelaunchCommand` (`{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}`, pid 2).
pub(crate) const PKEY_APP_USER_MODEL_RELAUNCH_COMMAND: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 2,
};
/// `System.AppUserModel.RelaunchIconResource` (`{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}`, pid 3).
pub(crate) const PKEY_APP_USER_MODEL_RELAUNCH_ICON_RESOURCE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 3,
};
/// `System.AppUserModel.RelaunchDisplayNameResource` (`{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}`, pid 4).
pub(crate) const PKEY_APP_USER_MODEL_RELAUNCH_DISPLAY_NAME_RESOURCE: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 4,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedDropItem {
    pub name: String,
    pub path: String,
    pub args: String,
    pub icon_path: Option<String>,
    pub aumid: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ResolvedLnkMetadata {
    pub target: String,
    pub args: String,
    pub icon_path: Option<String>,
    pub aumid: Option<String>,
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn from_wide_buf(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

/// Safely extracts a non-empty trimmed string property from a Windows Shell `IPropertyStore`.
pub(crate) fn prop_store_string(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
    // SAFETY: `GetValue` returns an owned `PROPVARIANT` (which invokes `PropVariantClear` on
    // drop), and `BSTR::try_from` safely validates/converts via `PropVariantToBSTR`.
    unsafe {
        let pv = store.GetValue(key).ok()?;
        if pv.is_empty() {
            return None;
        }
        let val = BSTR::try_from(&pv).ok()?.to_string();
        let trimmed = val.trim();
        (!trimmed.is_empty() && !trimmed.chars().any(|c| c.is_control()))
            .then(|| trimmed.to_string())
    }
}

/// Reads `PKEY_AppUserModel_ID` from a local `.lnk` shortcut or `shell:AppsFolder\` parsing path.
pub fn read_shortcut_aumid(path: &str) -> Option<String> {
    let trimmed = path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    let low = trimmed.to_ascii_lowercase();
    if let Some(suffix) = low.strip_prefix("shell:appsfolder\\") {
        let raw_suffix = &trimmed["shell:appsfolder\\".len()..];
        let s = raw_suffix.trim();
        if !suffix.trim().is_empty() && !s.chars().any(|c| c.is_control()) {
            return Some(s.to_string());
        }
        return None;
    }
    if crate::icons::is_blocked_icon_path_lexical(trimmed) {
        return None;
    }
    let _com = crate::com_guard::ComApartmentGuard::ensure_sta();
    let wide = to_wide(trimmed);
    // SAFETY: `wide` is NUL-terminated UTF-16; `SHGetPropertyStoreFromParsingName` returns a
    // read-only COM `IPropertyStore` released on drop. Prefer `GPS_FASTPROPERTIESONLY` to avoid
    // slow third-party shell property handlers, falling back to `GPS_DEFAULT` only on error.
    unsafe {
        let store: IPropertyStore =
            SHGetPropertyStoreFromParsingName(PCWSTR(wide.as_ptr()), None, GPS_FASTPROPERTIESONLY)
                .or_else(|_| {
                    SHGetPropertyStoreFromParsingName(PCWSTR(wide.as_ptr()), None, GPS_DEFAULT)
                })
                .ok()?;
        prop_store_string(&store, &PKEY_APP_USER_MODEL_ID)
    }
}

/// The name the Start menu shows for a `shell:AppsFolder\` app.
fn shell_display_name(path: &str) -> Option<String> {
    let _com = crate::com_guard::ComApartmentGuard::ensure_sta();
    let wide = to_wide(path);
    // SAFETY: `wide` is NUL-terminated; the returned name is freed once.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
        let raw = item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?;
        let name = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        name.filter(|n| !n.trim().is_empty())
    }
}

/// Expands `%VAR%` environment placeholders in command/shortcut paths (single-pass, bounded) so
/// `%LOCALAPPDATA%\...` or `%ProgramFiles%\...` in `RelaunchCommand` match resolved `.exe` paths.
pub fn expand_cmd_env_vars(input: &str) -> String {
    if !input.contains('%') || input.len() > 2048 {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        if let Some(end) = after.find('%') {
            let var_name = &after[..end];
            if !var_name.is_empty()
                && var_name.len() <= 64
                && var_name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '(' | ')'))
            {
                if let Ok(val) = std::env::var(var_name) {
                    if !val.is_empty() && !val.chars().any(|c| c.is_control()) {
                        out.push_str(&val);
                        rest = &after[end + 1..];
                        continue;
                    }
                }
            }
            out.push('%');
            out.push_str(var_name);
            out.push('%');
            rest = &after[end + 1..];
        } else {
            out.push('%');
            out.push_str(after);
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// Splits a command-line string into tokens respecting double quotes.
pub fn split_cmd_tokens(args: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in args.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Parses a Windows `RelaunchCommand` / shortcut command line into `(exe_path, args)` without
/// hitting the filesystem (handles quoted paths and unquoted paths containing spaces).
pub fn parse_command_line_exe_and_args(cmd: &str) -> Option<(String, String)> {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(after_q) = trimmed.strip_prefix('"') {
        let end_q = after_q.find('"')?;
        let exe = expand_cmd_env_vars(after_q[..end_q].trim());
        let rest = after_q[end_q + 1..].trim();
        if exe.to_ascii_lowercase().ends_with(".exe") {
            return Some((exe, rest.to_string()));
        }
        return None;
    }
    let low = trimmed.to_ascii_lowercase();
    let mut search_from = 0usize;
    while let Some(rel_idx) = low[search_from..].find(".exe") {
        let end = search_from + rel_idx + 4;
        let next_ch = trimmed[end..].chars().next();
        if next_ch.is_none() || next_ch.is_some_and(|c| c.is_whitespace()) {
            let exe = expand_cmd_env_vars(trimmed[..end].trim());
            let rest = trimmed[end..].trim();
            if !exe.is_empty() {
                return Some((exe, rest.to_string()));
            }
        }
        search_from = end;
    }
    None
}

/// Extracts `<target>.exe` filename (lowercased) from Squirrel/wrapper args such as
/// `--processStart Discord.exe` or `--processStart "My App.exe"`.
pub fn extract_process_start_exe(args: &str) -> Option<String> {
    let tokens = split_cmd_tokens(args);
    let mut i = 0;
    while i < tokens.len() {
        let low = tokens[i].trim().to_ascii_lowercase();
        if low == "--processstart" || low == "--process-start" || low == "-processstart" {
            if let Some(next) = tokens.get(i + 1) {
                let exe = next.trim().to_ascii_lowercase();
                if exe.ends_with(".exe") {
                    let fname = Path::new(&exe)
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or(&exe);
                    return Some(fname.to_string());
                }
            }
        } else if let Some(val) = low
            .strip_prefix("--processstart=")
            .or_else(|| low.strip_prefix("--process-start="))
            .or_else(|| low.strip_prefix("-processstart="))
        {
            let exe = val.trim();
            if exe.ends_with(".exe") {
                let fname = Path::new(exe)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(exe);
                return Some(fname.to_string());
            }
        }
        i += 1;
    }
    None
}

/// Returns `true` for arguments that scope a browser executable to a distinct web app/profile.
pub fn has_browser_scoping_args(args_lower: &str) -> bool {
    args_lower.contains("--app-id=")
        || args_lower.contains("--app=")
        || args_lower.contains("--profile-directory=")
}

/// Returns `true` for arguments that ask a store client executable to launch a specific game.
pub fn has_store_game_launch_args(args_lower: &str) -> bool {
    let has_flag = split_cmd_tokens(args_lower).iter().any(|tok| {
        matches!(
            tok.as_str(),
            "-applaunch" | "--applaunch" | "-rungameid" | "--rungameid"
        )
    });
    has_flag
        || args_lower.contains("steam://")
        || args_lower.contains("com.epicgames.launcher://")
        || args_lower.contains("uplay://")
        || args_lower.contains("battlenet://")
        || args_lower.contains("origin://")
        || args_lower.contains("origin2://")
        || args_lower.contains("gog://")
        || args_lower.contains("goggalaxy://")
        || args_lower.contains("riotclient://")
        || args_lower.contains("--launch-product=")
        || args_lower.contains("--launch-app-id=")
        || args_lower.contains("--launch-patchline=")
}

/// Returns `true` when `args` scopes a shared host executable to a separate app identity
/// (browser PWAs/profiles or store-launcher game shortcuts).
pub fn has_scoping_launch_args(args: &str) -> bool {
    let low = args.trim().to_ascii_lowercase();
    has_browser_scoping_args(&low) || has_store_game_launch_args(&low)
}

/// Returns `true` for shared script/proxy/launcher hosts whose bare filename cannot uniquely
/// identify an application.
pub fn is_generic_launcher_exe_name(exe_name_lower: &str) -> bool {
    matches!(
        exe_name_lower,
        "update.exe"
            | "cmd.exe"
            | "powershell.exe"
            | "pwsh.exe"
            | "wscript.exe"
            | "cscript.exe"
            | "java.exe"
            | "javaw.exe"
            | "python.exe"
            | "pythonw.exe"
            | "msedge_proxy.exe"
            | "chrome_proxy.exe"
            | "rundll32.exe"
    )
}

/// Resolves a Windows `.lnk` shortcut via COM `IShellLinkW` + `IPersistFile` and reads its
/// `PKEY_AppUserModel_ID` property when present.
pub(crate) fn resolve_lnk_shortcut_full(lnk_path: &str) -> Option<ResolvedLnkMetadata> {
    if crate::icons::is_blocked_icon_path_lexical(lnk_path) {
        return None;
    }
    let _com = crate::com_guard::ComApartmentGuard::ensure_sta();
    // SAFETY: STA/MTA COM is ensured on the current thread; all buffers are fixed-size stack
    // arrays and COM pointers drop before `_com`.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        let wide = to_wide(lnk_path);
        persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;

        let mut target_buf = [0u16; 1024];
        let _ = link.GetPath(&mut target_buf, std::ptr::null_mut(), 0);
        let target = expand_cmd_env_vars(&from_wide_buf(&target_buf));

        let mut args_buf = [0u16; 1024];
        let _ = link.GetArguments(&mut args_buf);
        let args = from_wide_buf(&args_buf);

        let mut icon_buf = [0u16; 1024];
        let mut icon_idx: i32 = 0;
        let _ = link.GetIconLocation(&mut icon_buf, &mut icon_idx);
        let icon_raw = expand_cmd_env_vars(&from_wide_buf(&icon_buf));
        let icon_path = if !icon_raw.is_empty() && Path::new(&icon_raw).exists() {
            let lower = icon_raw.to_ascii_lowercase();
            if lower.ends_with(".ico") || (icon_idx == 0 && lower.ends_with(".exe")) {
                Some(icon_raw)
            } else {
                Some(lnk_path.to_string())
            }
        } else {
            None
        };

        // Read directly from the already-loaded `IShellLinkW`'s embedded `IPropertyStore`;
        // only fall back to `read_shortcut_aumid` if `cast::<IPropertyStore>()` itself failed
        // (avoids re-opening every AUMID-less Start Menu `.lnk` a second time).
        let aumid = match link.cast::<IPropertyStore>() {
            Ok(store) => prop_store_string(&store, &PKEY_APP_USER_MODEL_ID),
            Err(_) => read_shortcut_aumid(lnk_path),
        };

        Some(ResolvedLnkMetadata {
            target,
            args,
            icon_path,
            aumid,
        })
    }
}

/// Resolves a Windows `.lnk` shortcut via COM `IShellLinkW` + `IPersistFile`.
/// Returns `(target_path, arguments, custom_icon_path)`.
#[allow(dead_code)]
pub(crate) fn resolve_lnk_shortcut(lnk_path: &str) -> Option<(String, String, Option<String>)> {
    let meta = resolve_lnk_shortcut_full(lnk_path)?;
    Some((meta.target, meta.args, meta.icon_path))
}

/// Converts any file, folder, `.exe`, `.lnk`, `.url`, or `shell:AppsFolder\` entry dropped from
/// the Desktop / Explorer / Launchpad into a clean Dock `ResolvedDropItem` preserving its AUMID.
pub fn resolve_dropped_path(raw_path: &str) -> Option<ResolvedDropItem> {
    let trimmed = raw_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    if trimmed
        .to_ascii_lowercase()
        .starts_with("shell:appsfolder\\")
    {
        let aumid = read_shortcut_aumid(trimmed)?;
        let display_name = shell_display_name(trimmed).unwrap_or_else(|| {
            aumid
                .rsplit(['!', '.'])
                .find(|s| !s.trim().is_empty())
                .unwrap_or(&aumid)
                .to_string()
        });
        return Some(ResolvedDropItem {
            name: display_name,
            path: trimmed.to_string(),
            args: String::new(),
            icon_path: Some(trimmed.to_string()),
            aumid: Some(aumid),
        });
    }
    let path = Path::new(trimmed);
    if !path.exists() {
        return None;
    }

    let display_name = path
        .file_stem()
        .or_else(|| path.file_name())
        .and_then(|s| s.to_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| trimmed.to_string());

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();

    if ext == "lnk" {
        if let Some(meta) = resolve_lnk_shortcut_full(trimmed) {
            if !meta.target.is_empty() && Path::new(&meta.target).exists() {
                let t_ext = Path::new(&meta.target)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .unwrap_or_default();
                if t_ext == "exe" {
                    return Some(ResolvedDropItem {
                        name: display_name,
                        path: meta.target,
                        args: meta.args,
                        icon_path: meta.icon_path.or_else(|| Some(trimmed.to_string())),
                        aumid: meta.aumid,
                    });
                }
            }
            return Some(ResolvedDropItem {
                name: display_name,
                path: trimmed.to_string(),
                args: String::new(),
                icon_path: Some(trimmed.to_string()),
                aumid: meta.aumid,
            });
        }
        return Some(ResolvedDropItem {
            name: display_name,
            path: trimmed.to_string(),
            args: String::new(),
            icon_path: Some(trimmed.to_string()),
            aumid: read_shortcut_aumid(trimmed),
        });
    }

    Some(ResolvedDropItem {
        name: display_name,
        path: trimmed.to_string(),
        args: String::new(),
        icon_path: None,
        aumid: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com_guard::ComApartmentGuard;
    use windows::Win32::System::Com::STGM_CREATE;
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows_core::PROPVARIANT;

    #[test]
    fn resolves_existing_exe_drop_cleanly() {
        let notepad = r"C:\Windows\System32\notepad.exe";
        if Path::new(notepad).exists() {
            let item = resolve_dropped_path(notepad).expect("notepad should resolve");
            assert_eq!(item.name.to_lowercase(), "notepad");
            assert_eq!(item.path, notepad);
        }
        assert!(resolve_dropped_path(r"C:\NonExistent\fake_app_9999.exe").is_none());
    }

    #[test]
    fn parses_quoted_and_unquoted_command_lines_and_scoping_args() {
        assert_eq!(
            parse_command_line_exe_and_args(r#""C:\Program Files (x86)\Steam\steam.exe" -silent"#),
            Some((
                r"C:\Program Files (x86)\Steam\steam.exe".to_string(),
                "-silent".to_string()
            ))
        );
        assert_eq!(
            parse_command_line_exe_and_args(r"C:\Program Files\My App\app.exe --app-id=xyz123"),
            Some((
                r"C:\Program Files\My App\app.exe".to_string(),
                "--app-id=xyz123".to_string()
            ))
        );
        assert_eq!(
            parse_command_line_exe_and_args(r"C:\Apps\OnlyExe.exe"),
            Some((r"C:\Apps\OnlyExe.exe".to_string(), String::new()))
        );
        assert_eq!(parse_command_line_exe_and_args("not-an-exe --flag"), None);
        assert_eq!(
            extract_process_start_exe(r#"--processStart "Discord.exe""#),
            Some("discord.exe".to_string())
        );
        assert!(has_scoping_launch_args("--app-id=abc"));
        assert!(has_scoping_launch_args("-applaunch 730"));
        assert!(!has_scoping_launch_args("-silent"));
        if let Ok(sys_root) = std::env::var("SystemRoot") {
            let cmd = r#""%SystemRoot%\explorer.exe" /n"#;
            let (exe, args) = parse_command_line_exe_and_args(cmd).expect("env-expanded exe");
            assert_eq!(
                exe.to_ascii_lowercase(),
                format!(r"{sys_root}\explorer.exe").to_ascii_lowercase()
            );
            assert_eq!(args, "/n");
        }
    }

    #[test]
    fn reads_real_lnk_target_args_and_aumid_via_shell_property_store() {
        let _com = ComApartmentGuard::init_sta().expect("STA COM");
        let tmp_dir = std::env::temp_dir().join(format!(
            "glass_shell_lnk_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let lnk_path = tmp_dir.join("TestApp.lnk");
        let lnk_str = lnk_path.to_string_lossy().to_string();
        let target = r"C:\Windows\System32\notepad.exe";
        if Path::new(target).exists() {
            // Create a real .lnk shortcut with explicit PKEY_AppUserModel_ID.
            unsafe {
                let link: IShellLinkW =
                    CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).expect("ShellLink");
                let target_w = to_wide(target);
                let args_w = to_wide("--custom-flag 42");
                link.SetPath(PCWSTR(target_w.as_ptr())).expect("SetPath");
                link.SetArguments(PCWSTR(args_w.as_ptr()))
                    .expect("SetArguments");
                let store: IPropertyStore = link.cast().expect("IPropertyStore");
                let pv = PROPVARIANT::from("GlassShell.Test.AppId");
                store
                    .SetValue(&PKEY_APP_USER_MODEL_ID, &pv)
                    .expect("SetValue");
                store.Commit().expect("Commit");
                let persist: IPersistFile = link.cast().expect("IPersistFile");
                let lnk_w = to_wide(&lnk_str);
                persist
                    .Save(PCWSTR(lnk_w.as_ptr()), STGM_CREATE.0 != 0)
                    .expect("Save");
            }

            let resolved = resolve_dropped_path(&lnk_str).expect("resolve .lnk");
            assert_eq!(
                resolved.path.to_ascii_lowercase(),
                target.to_ascii_lowercase()
            );
            assert_eq!(resolved.args, "--custom-flag 42");
            assert_eq!(resolved.aumid.as_deref(), Some("GlassShell.Test.AppId"));
        }
        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
