//! Reads the files of an OLE drag or a `WM_DROPFILES` message (`CF_HDROP`), and the apps of a drag
//! from the Start menu, which are shell items without a file.

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{ReleaseStgMedium, CF_HDROP};
use windows::Win32::UI::Shell::{
    DragQueryFileW, IShellItem, IShellItemArray, SHCreateShellItemArrayFromDataObject,
    CFSTR_SHELLIDLIST, HDROP, SIGDN_DESKTOPABSOLUTEPARSING,
};

/// `FOLDERID_AppsFolder` as it stands in the parsing name of an app.
const APPS_FOLDER: &str = "::{4234d49b-0245-4df3-b780-3893943456e1}\\";

/// The name the rest of the shell knows an app or a file by; `None` for other shell items.
fn drop_path_of(parsing_name: &str) -> Option<String> {
    let lower = parsing_name.to_ascii_lowercase();
    if let Some(at) = lower.find(APPS_FOLDER) {
        let id = &parsing_name[at + APPS_FOLDER.len()..];
        return (!id.is_empty()).then(|| format!("shell:AppsFolder\\{id}"));
    }
    // An app that was looked up by its `shell:AppsFolder` name answers with the bare id.
    if !parsing_name.is_empty() && !parsing_name.contains(':') && !parsing_name.starts_with('\\') {
        return Some(format!("shell:AppsFolder\\{parsing_name}"));
    }
    (!parsing_name.starts_with("::")).then(|| parsing_name.to_string())
}

/// The dragged apps and files by their shell items, up to and including the first one `more` is
/// false for. Empty for a drag with file names only: asking for those can make an archiver unpack
/// its files, so this is safe while the drag still hovers.
pub fn shell_items_from_data_object(
    data: &IDataObject,
    more: impl Fn(&str) -> bool,
) -> Vec<String> {
    // SAFETY: registers a constant name, which every process may do any number of times.
    let id_list = unsafe { RegisterClipboardFormatW(CFSTR_SHELLIDLIST) };
    if !data_object_has(data, id_list as u16) {
        return Vec::new();
    }
    // SAFETY: COM calls on a live data object; each returned name is freed once.
    unsafe {
        let Ok(items) = SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(data) else {
            return Vec::new();
        };
        let all = (0..items.GetCount().unwrap_or(0)).filter_map(|i| {
            let item: IShellItem = items.GetItemAt(i).ok()?;
            let raw = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok()?;
            let name = raw.to_string().ok();
            CoTaskMemFree(Some(raw.0 as *const _));
            drop_path_of(&name?)
        });
        let mut paths = Vec::new();
        for path in all {
            let go_on = more(&path);
            paths.push(path);
            if !go_on {
                break;
            }
        }
        paths
    }
}

/// Extracts all file/folder/shortcut paths from a Win32 `HDROP` handle.
pub fn extract_paths_from_hdrop(hdrop: HDROP) -> Vec<String> {
    let mut paths = Vec::new();
    if hdrop.0.is_null() {
        return paths;
    }
    // SAFETY: Caller verified `hdrop` is a non-null locked `TYMED_HGLOBAL` `DROPFILES` handle.
    unsafe {
        let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
        for i in 0..count {
            let len = DragQueryFileW(hdrop, i, None);
            if len == 0 {
                continue;
            }
            let mut buf = vec![0u16; (len + 1) as usize];
            let copied = DragQueryFileW(hdrop, i, Some(&mut buf));
            if copied > 0 {
                paths.push(String::from_utf16_lossy(&buf[..copied as usize]));
            }
        }
    }
    paths
}

pub fn data_object_has_hdrop(data: &IDataObject) -> bool {
    data_object_has(data, CF_HDROP.0)
}

/// Asks without making the source produce the data.
fn data_object_has(data: &IDataObject, format: u16) -> bool {
    let fmt = FORMATETC {
        cfFormat: format,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: `fmt` is a valid stack `FORMATETC`.
    unsafe { data.QueryGetData(&fmt).is_ok() }
}

/// The dragged paths, or nothing when the drag carries no files.
pub fn extract_paths_from_data_object(data: &IDataObject) -> Vec<String> {
    let fmt = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: Checks `medium.tymed == TYMED_HGLOBAL` before touching `medium.u.hGlobal`,
    // unlocks only when `GlobalLock` succeeded, and always releases the `STGMEDIUM`.
    unsafe {
        let Ok(mut medium) = data.GetData(&fmt) else {
            return Vec::new();
        };
        let paths = if medium.tymed == TYMED_HGLOBAL.0 as u32 {
            let hglobal = medium.u.hGlobal;
            if !hglobal.0.is_null() {
                let ptr = GlobalLock(hglobal);
                if !ptr.is_null() {
                    let res = extract_paths_from_hdrop(HDROP(hglobal.0));
                    let _ = GlobalUnlock(hglobal);
                    res
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            }
        } else {
            Vec::new()
        };
        ReleaseStgMedium(&mut medium);
        paths
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_dragged_from_start_keeps_its_id() {
        assert_eq!(
            drop_path_of("::{4234D49B-0245-4DF3-B780-3893943456E1}\\Microsoft.Paint_8wek!App"),
            Some("shell:AppsFolder\\Microsoft.Paint_8wek!App".to_string())
        );
        assert_eq!(
            drop_path_of("C:\\Apps\\a.lnk"),
            Some("C:\\Apps\\a.lnk".to_string())
        );
        assert_eq!(
            drop_path_of("Microsoft.WindowsCamera_8wek!App"),
            Some("shell:AppsFolder\\Microsoft.WindowsCamera_8wek!App".to_string())
        );
        // The Recycle Bin.
        assert_eq!(
            drop_path_of("::{645FF040-5081-101B-9F08-00AA002F954E}"),
            None
        );
    }
}
