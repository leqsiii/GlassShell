//! File search for the Start menu: the Windows Search index when its service answers, and a
//! bounded walk of the user's own folders when it doesn't (stopped or disabled `WSearch`).
//!
//! Everything here blocks: call it from a worker thread that has initialized COM.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use glass_core::logging::log_msg;
use glass_core::LogLevel;
use windows::core::{w, Result, BSTR, GUID, PCWSTR, VARIANT};
use windows::Win32::System::Com::{
    CLSIDFromProgID, CoCreateInstance, CoTaskMemFree, IDispatch, CLSCTX_INPROC_SERVER,
    DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPPARAMS,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music,
    FOLDERID_Pictures, FOLDERID_Videos, IEnumShellItems, IShellItem, SHCreateItemFromParsingName,
    SHGetKnownFolderPath, SHParseDisplayName, ShellExecuteExW, KF_FLAG_DEFAULT, SEE_MASK_IDLIST,
    SHELLEXECUTEINFOW, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// Upper bound on entries kept by the fallback walk, so it can't grow with the disk.
const MAX_SCANNED: usize = 40_000;
const MAX_DEPTH: usize = 6;
const SCAN_BUDGET: Duration = Duration::from_secs(4);
const FILE_ATTRIBUTE_HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
const FILE_ATTRIBUTE_REPARSE: u32 = 0x400;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHit {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsTask {
    pub name: String,
    pub id: String,
}

/// Splits a query into the words both search paths match on.
fn query_words(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| !c.is_control() && !matches!(c, '"' | '*' | '%'))
                .collect::<String>()
                .to_lowercase()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

fn index_sql(words: &[String], limit: usize) -> String {
    let terms = words
        .iter()
        .map(|w| format!("\"{}*\"", w.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(" AND ");
    format!(
        "SELECT TOP {limit} System.ItemNameDisplay, System.ItemPathDisplay, System.ItemType \
         FROM SystemIndex WHERE SCOPE='file:' AND CONTAINS(System.ItemNameDisplay, '{terms}') \
         ORDER BY System.DateModified DESC"
    )
}

unsafe fn invoke(
    obj: &IDispatch,
    name: PCWSTR,
    flags: DISPATCH_FLAGS,
    args: &mut [VARIANT],
) -> Result<VARIANT> {
    let mut id = 0i32;
    obj.GetIDsOfNames(&GUID::zeroed(), &name, 1, 0, &mut id)?;
    let params = DISPPARAMS {
        rgvarg: args.as_mut_ptr(),
        cArgs: args.len() as u32,
        ..Default::default()
    };
    let mut result = VARIANT::default();
    obj.Invoke(
        id,
        &GUID::zeroed(),
        0,
        flags,
        &params,
        Some(&mut result),
        None,
        None,
    )?;
    Ok(result)
}

unsafe fn get(obj: &IDispatch, name: PCWSTR) -> Result<VARIANT> {
    invoke(obj, name, DISPATCH_PROPERTYGET, &mut [])
}

/// A connection to the Windows Search OLE DB provider.
pub struct SearchIndex(IDispatch);

impl SearchIndex {
    /// `None` when the index can't be queried (service stopped, disabled or broken).
    pub fn open() -> Option<Self> {
        let open = || -> Result<IDispatch> {
            unsafe {
                let clsid = CLSIDFromProgID(w!("ADODB.Connection"))?;
                let conn: IDispatch = CoCreateInstance(&clsid, None, CLSCTX_INPROC_SERVER)?;
                let mut args = [VARIANT::from(BSTR::from(
                    "Provider=Search.CollatorDSO;Extended Properties='Application=Windows';",
                ))];
                invoke(&conn, w!("Open"), DISPATCH_METHOD, &mut args)?;
                Ok(conn)
            }
        };
        let conn = open();
        let index = match conn {
            Ok(c) => Self(c),
            Err(e) => {
                log_msg(
                    LogLevel::Warn,
                    "file_search",
                    &format!("Windows Search unavailable: {e}"),
                );
                return None;
            }
        };
        // `Open` succeeds with the service stopped; only a query tells.
        match index.run(&["probe".to_string()], 1) {
            Ok(_) => Some(index),
            Err(e) => {
                log_msg(
                    LogLevel::Warn,
                    "file_search",
                    &format!("Windows Search index not answering, scanning folders instead: {e}"),
                );
                None
            }
        }
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<FileHit> {
        let words = query_words(query);
        if words.is_empty() {
            return Vec::new();
        }
        self.run(&words, limit).unwrap_or_else(|e| {
            log_msg(
                LogLevel::Warn,
                "file_search",
                &format!("Windows Search query failed: {e}"),
            );
            Vec::new()
        })
    }

    fn run(&self, words: &[String], limit: usize) -> Result<Vec<FileHit>> {
        unsafe {
            let mut args = [VARIANT::from(BSTR::from(index_sql(words, limit).as_str()))];
            let rs =
                IDispatch::try_from(&invoke(&self.0, w!("Execute"), DISPATCH_METHOD, &mut args)?)?;
            let mut hits = Vec::new();
            while hits.len() < limit && !bool::try_from(&get(&rs, w!("EOF"))?)? {
                let fields = IDispatch::try_from(&get(&rs, w!("Fields"))?)?;
                let column = |i: i32| -> Result<String> {
                    let field = IDispatch::try_from(&invoke(
                        &fields,
                        w!("Item"),
                        DISPATCH_METHOD | DISPATCH_PROPERTYGET,
                        &mut [VARIANT::from(i)],
                    )?)?;
                    // A NULL column is an empty string.
                    Ok(BSTR::try_from(&get(&field, w!("Value"))?)
                        .map(|s| s.to_string())
                        .unwrap_or_default())
                };
                let (name, path, kind) = (column(0)?, column(1)?, column(2)?);
                if !path.is_empty() {
                    hits.push(FileHit {
                        name,
                        path,
                        is_dir: kind.eq_ignore_ascii_case("Directory"),
                    });
                }
                invoke(&rs, w!("MoveNext"), DISPATCH_METHOD, &mut [])?;
            }
            Ok(hits)
        }
    }
}

fn user_folders() -> Vec<PathBuf> {
    [
        &FOLDERID_Desktop,
        &FOLDERID_Documents,
        &FOLDERID_Downloads,
        &FOLDERID_Pictures,
        &FOLDERID_Music,
        &FOLDERID_Videos,
    ]
    .iter()
    .filter_map(|id| unsafe {
        let raw = SHGetKnownFolderPath(*id, KF_FLAG_DEFAULT, None).ok()?;
        let path = raw.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(raw.0 as *const _));
        path
    })
    .collect()
}

/// Names under the user's folders, breadth-first so shallow files are kept when a cap hits.
pub struct FolderScan(Vec<(String, FileHit)>);

impl FolderScan {
    pub fn of_user_folders() -> Self {
        Self::of(user_folders())
    }

    fn of(roots: Vec<PathBuf>) -> Self {
        let start = Instant::now();
        let mut queue: std::collections::VecDeque<(PathBuf, usize)> =
            roots.into_iter().map(|p| (p, 0)).collect();
        let mut out = Vec::new();
        while let Some((dir, depth)) = queue.pop_front() {
            if out.len() >= MAX_SCANNED || start.elapsed() > SCAN_BUDGET {
                break;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                use std::os::windows::fs::MetadataExt;
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                let attrs = meta.file_attributes();
                let name = entry.file_name().to_string_lossy().into_owned();
                if attrs & FILE_ATTRIBUTE_HIDDEN_OR_SYSTEM != 0 || name.starts_with('.') {
                    continue;
                }
                let is_dir = meta.is_dir();
                if is_dir
                    && depth + 1 < MAX_DEPTH
                    && attrs & FILE_ATTRIBUTE_REPARSE == 0
                    && !is_build_output(&name)
                {
                    queue.push_back((entry.path(), depth + 1));
                }
                out.push((
                    name.to_lowercase(),
                    FileHit {
                        name,
                        path: entry.path().to_string_lossy().into_owned(),
                        is_dir,
                    },
                ));
                if out.len() >= MAX_SCANNED {
                    break;
                }
            }
        }
        Self(out)
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<FileHit> {
        let words = query_words(query);
        if words.is_empty() {
            return Vec::new();
        }
        let mut hits: Vec<(bool, &FileHit)> = self
            .0
            .iter()
            .filter(|(lower, _)| words.iter().all(|w| lower.contains(w.as_str())))
            .map(|(lower, hit)| (!lower.starts_with(words[0].as_str()), hit))
            .collect();
        hits.sort_by_key(|(not_prefix, hit)| (*not_prefix, hit.name.len()));
        hits.into_iter()
            .take(limit)
            .map(|(_, h)| h.clone())
            .collect()
    }
}

fn is_build_output(name: &str) -> bool {
    matches!(name, "node_modules" | "target" | "__pycache__")
}

/// The folder a hit lives in, for display under its name.
pub fn parent_folder(path: &str) -> String {
    Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Every task of the classic Control Panel ("All Tasks"), already named in the Windows display
/// language: the settings part of the Start menu search.
pub fn list_settings_tasks() -> Vec<SettingsTask> {
    let collect = || -> Result<Vec<SettingsTask>> {
        unsafe {
            let folder: IShellItem = SHCreateItemFromParsingName(
                w!("shell:::{ED7BA470-8E54-465E-825C-99712043E01C}"),
                None,
            )?;
            let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            let text = |item: &IShellItem, kind| -> Result<String> {
                let raw = item.GetDisplayName(kind)?;
                let value = raw.to_string().unwrap_or_default();
                CoTaskMemFree(Some(raw.0 as *const _));
                Ok(value)
            };
            let mut out = Vec::new();
            loop {
                let mut next = [None];
                let mut fetched = 0;
                items.Next(&mut next, Some(&mut fetched))?;
                let Some(item) = next[0].take().filter(|_| fetched == 1) else {
                    break;
                };
                let name = text(&item, SIGDN_NORMALDISPLAY)?;
                let id = text(&item, SIGDN_DESKTOPABSOLUTEPARSING)?;
                if !name.is_empty() && !id.is_empty() {
                    out.push(SettingsTask { name, id });
                }
            }
            Ok(out)
        }
    };
    collect().unwrap_or_else(|e| {
        log_msg(
            LogLevel::Warn,
            "file_search",
            &format!("Cannot list Control Panel tasks: {e}"),
        );
        Vec::new()
    })
}

/// Opens an entry of [`list_settings_tasks`].
pub fn open_settings_task(id: &str) {
    let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
    let opened = unsafe {
        let mut pidl = std::ptr::null_mut();
        SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, None).and_then(|()| {
            let mut info = SHELLEXECUTEINFOW {
                cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_IDLIST,
                lpIDList: pidl.cast(),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            let result = ShellExecuteExW(&mut info);
            CoTaskMemFree(Some(pidl as *const _));
            result
        })
    };
    if let Err(e) = opened {
        log_msg(
            LogLevel::Warn,
            "file_search",
            &format!("Cannot open a Control Panel task: {e}"),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_words_cannot_break_out_of_the_sql_string() {
        let words = query_words("o'brien \"x* 100%");
        assert_eq!(words, ["o'brien", "x", "100"]);
        let sql = index_sql(&words, 5);
        assert!(sql.contains("'\"o''brien*\" AND \"x*\" AND \"100*\"'"));
    }

    #[test]
    fn folder_scan_matches_all_words_and_puts_prefixes_first() {
        let dir = std::env::temp_dir().join(format!("gs-scan-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub").join("annual report.txt"), b"x").unwrap();
        std::fs::write(dir.join("report annual.txt"), b"x").unwrap();
        std::fs::write(dir.join("other.txt"), b"x").unwrap();
        let hits = FolderScan::of(vec![dir.clone()]).search("annual report", 10);
        let names: Vec<_> = hits.iter().map(|h| h.name.as_str()).collect();
        assert_eq!(names, ["annual report.txt", "report annual.txt"]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
