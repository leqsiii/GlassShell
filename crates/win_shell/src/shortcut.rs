use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::core::{Interface, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedDropItem {
    pub name: String,
    pub path: String,
    pub args: String,
    pub icon_path: Option<String>,
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn from_wide_buf(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

/// Resolves a Windows `.lnk` shortcut via COM `IShellLinkW` + `IPersistFile`.
/// Returns `(target_path, arguments, custom_icon_path)`.
pub(crate) fn resolve_lnk_shortcut(lnk_path: &str) -> Option<(String, String, Option<String>)> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        let wide = to_wide(lnk_path);
        persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;

        let mut target_buf = [0u16; 1024];
        let _ = link.GetPath(&mut target_buf, std::ptr::null_mut(), 0);
        let target = from_wide_buf(&target_buf);

        let mut args_buf = [0u16; 1024];
        let _ = link.GetArguments(&mut args_buf);
        let args = from_wide_buf(&args_buf);

        let mut icon_buf = [0u16; 1024];
        let mut icon_idx: i32 = 0;
        let _ = link.GetIconLocation(&mut icon_buf, &mut icon_idx);
        let icon_raw = from_wide_buf(&icon_buf);
        let icon_path = if !icon_raw.is_empty() && Path::new(&icon_raw).exists() {
            // Only use icon_path directly when it's an .ico or standalone image/exe;
            // otherwise keep the .lnk itself as icon source so Shell Jumbo picks the exact index.
            let lower = icon_raw.to_ascii_lowercase();
            if lower.ends_with(".ico") || (icon_idx == 0 && lower.ends_with(".exe")) {
                Some(icon_raw)
            } else {
                Some(lnk_path.to_string())
            }
        } else {
            None
        };

        Some((target, args, icon_path))
    }
}

/// Converts any file, folder, `.exe`, `.lnk`, or `.url` dropped from the Desktop / Explorer
/// into a clean Dock `ResolvedDropItem`.
pub fn resolve_dropped_path(raw_path: &str) -> Option<ResolvedDropItem> {
    let trimmed = raw_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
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
        if let Some((target, args, icon_path)) = resolve_lnk_shortcut(trimmed) {
            if !target.is_empty() && Path::new(&target).exists() {
                // If target is an .exe, pin the real .exe so running windows attach to this Dock icon!
                let t_ext = Path::new(&target)
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase())
                    .unwrap_or_default();
                if t_ext == "exe" {
                    return Some(ResolvedDropItem {
                        name: display_name,
                        path: target,
                        args,
                        icon_path: icon_path.or_else(|| Some(trimmed.to_string())),
                    });
                }
            }
        }
        // Fallback for UWP/Store/MSI/special shortcuts: pin the .lnk itself
        return Some(ResolvedDropItem {
            name: display_name,
            path: trimmed.to_string(),
            args: String::new(),
            icon_path: Some(trimmed.to_string()),
        });
    }

    Some(ResolvedDropItem {
        name: display_name,
        path: trimmed.to_string(),
        args: String::new(),
        icon_path: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
