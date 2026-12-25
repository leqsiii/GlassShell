//! Recent documents of one app, the list Windows keeps for its Jump List. Read only: GlassShell
//! keeps no history of its own, and the list is empty when Windows is told not to remember.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Mutex, PoisonError};

use glass_core::logging::log_msg;
use glass_core::LogLevel;
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER,
};
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};
use windows::Win32::UI::Shell::{
    ApplicationActivationManager, ApplicationDocumentLists, IApplicationActivationManager,
    IApplicationDocumentLists, IShellItem, IShellItemArray, IShellLinkW,
    SHCreateItemFromParsingName, SHCreateShellItemArrayFromShellItem, ADLT_RECENT,
    SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
};

use crate::com_guard::ComApartmentGuard;

pub const MAX_RECENT_DOCS: usize = 5;
/// More than shown: some entries point at files that are gone.
const ASKED: u32 = 20;

/// `System.Title`, the name a stored shortcut shows in a Jump List.
const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY {
    fmtid: windows::core::GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9),
    pid: 2,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentDoc {
    pub name: String,
    /// The document, or the target of the shortcut the app stored.
    pub path: String,
    /// Arguments of a stored shortcut; empty for a document.
    pub args: String,
}

/// One query at a time: a shell handler that hangs must not collect threads.
static BUSY: AtomicBool = AtomicBool::new(false);

struct Release;

impl Drop for Release {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::Release);
    }
}

/// The app a list was asked for ahead of its menu, and where the list arrives.
type Prepared = Option<(String, Receiver<Vec<RecentDoc>>)>;

static PREPARED: Mutex<Prepared> = Mutex::new(None);

/// Asks for the list when the button goes down, so it is there when the menu opens. `on_ready` runs
/// on the thread of the query once the list can be taken.
pub fn prepare_recent_documents(aumid: &str, on_ready: impl FnOnce() + Send + 'static) {
    let list = start_query(aumid, on_ready).map(|rx| (aumid.to_string(), rx));
    *PREPARED.lock().unwrap_or_else(PoisonError::into_inner) = list;
}

fn take_prepared(slot: &mut Prepared, aumid: &str) -> Option<Receiver<Vec<RecentDoc>>> {
    slot.take().filter(|(id, _)| id == aumid).map(|(_, rx)| rx)
}

/// The newest documents of the app with this `AppUserModelId`, at most [`MAX_RECENT_DOCS`], as soon
/// as they arrive. Never waits. Call [`prepare_recent_documents`] earlier.
///
/// shortcut: `None` while the list of another app is still being read, queue the second one if that
/// happens on real machines.
pub fn recent_documents(
    aumid: &str,
    on_ready: impl FnOnce() + Send + 'static,
) -> Option<Receiver<Vec<RecentDoc>>> {
    let prepared = take_prepared(
        &mut PREPARED.lock().unwrap_or_else(PoisonError::into_inner),
        aumid,
    );
    prepared.or_else(|| start_query(aumid, on_ready))
}

fn start_query(
    aumid: &str,
    on_ready: impl FnOnce() + Send + 'static,
) -> Option<Receiver<Vec<RecentDoc>>> {
    if aumid.is_empty() || BUSY.swap(true, Ordering::AcqRel) {
        return None;
    }
    let release = Release;
    let id = aumid.to_string();
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("glass-recent".into())
        .spawn(move || {
            let docs = query(&id).unwrap_or_else(|e| {
                log_msg(LogLevel::Debug, "recent", &format!("no list: {e}"));
                Vec::new()
            });
            drop(release);
            // A menu that is closed by now has dropped the other end.
            if tx.send(docs).is_ok() {
                on_ready();
            }
        });
    if let Err(e) = spawned {
        log_msg(LogLevel::Warn, "recent", &format!("no thread: {e}"));
        return None;
    }
    Some(rx)
}

fn query(aumid: &str) -> windows::core::Result<Vec<RecentDoc>> {
    let _com = ComApartmentGuard::ensure_sta()?;
    let wide = to_wide(aumid);
    let mut docs = Vec::new();
    // SAFETY: `wide` is NUL-terminated and outlives the calls; COM is initialized above and the
    // guard is dropped after every interface.
    unsafe {
        let lists: IApplicationDocumentLists =
            CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER)?;
        lists.SetAppID(PCWSTR(wide.as_ptr()))?;
        let items: IObjectArray = lists.GetList(ADLT_RECENT, ASKED)?;
        for index in 0..items.GetCount()? {
            let doc = match items.GetAt::<IShellItem>(index) {
                Ok(item) => read_item(&item),
                Err(_) => items
                    .GetAt::<IShellLinkW>(index)
                    .ok()
                    .and_then(|link| read_link(&link)),
            };
            if let Some(doc) = doc.filter(|d| !is_gone(&d.path)) {
                docs.push(doc);
                if docs.len() == MAX_RECENT_DOCS {
                    break;
                }
            }
        }
    }
    Ok(docs)
}

unsafe fn take_string(raw: windows::core::Result<PWSTR>) -> Option<String> {
    let raw = raw.ok()?;
    let text = raw.to_string().ok();
    CoTaskMemFree(Some(raw.0 as *const _));
    text.filter(|t| !t.is_empty())
}

/// `None` for what is not a file or a folder: a page or a virtual item.
unsafe fn read_item(item: &IShellItem) -> Option<RecentDoc> {
    let path = take_string(item.GetDisplayName(SIGDN_FILESYSPATH))?;
    let name = take_string(item.GetDisplayName(SIGDN_NORMALDISPLAY))?;
    Some(RecentDoc {
        name,
        path,
        args: String::new(),
    })
}

unsafe fn read_link(link: &IShellLinkW) -> Option<RecentDoc> {
    let mut path = [0u16; 1024];
    link.GetPath(&mut path, std::ptr::null_mut(), 0).ok()?;
    let path = from_wide(&path);
    if path.is_empty() {
        return None;
    }
    let mut args = [0u16; 2048];
    link.GetArguments(&mut args).ok()?;
    let title = link
        .cast::<IPropertyStore>()
        .ok()
        .and_then(|store| crate::shortcut::prop_store_string(&store, &PKEY_TITLE));
    let name = title.or_else(|| file_name(&path))?;
    Some(RecentDoc {
        name,
        path,
        args: from_wide(&args),
    })
}

/// A network path is not checked: a server that is away would hold the whole list back.
fn is_gone(path: &str) -> bool {
    crate::icons::is_on_local_drive(path) && !Path::new(path).exists()
}

/// Opens the document in the app whose menu it was picked from. `app_exe` is the program of that
/// Dock item when it can take a file as its argument. With no way into the app the file is shown in
/// its folder.
pub fn open_recent_document(doc: &RecentDoc, aumid: &str, app_exe: Option<&str>) {
    // Activation is answered by another process: never on the UI thread.
    let (doc, aumid) = (doc.clone(), aumid.to_string());
    let app_exe = app_exe.map(str::to_string);
    let spawned = std::thread::Builder::new()
        .name("glass-open-recent".into())
        .spawn(move || open_now(&doc, &aumid, app_exe.as_deref()));
    if let Err(e) = spawned {
        log_msg(LogLevel::Warn, "recent", &format!("no thread: {e}"));
    }
}

/// Windows drops the arguments given to a shortcut, so its target is started instead. `None`
/// for a shortcut with arguments of its own: a launcher, not the program.
fn program_for_file(app_exe: &str) -> Option<String> {
    if !app_exe.to_ascii_lowercase().ends_with(".lnk") {
        return Some(app_exe.to_string());
    }
    let (target, args, _) = crate::shortcut::resolve_lnk_shortcut(app_exe)?;
    (args.trim().is_empty() && target.to_ascii_lowercase().ends_with(".exe")).then_some(target)
}

fn open_now(doc: &RecentDoc, aumid: &str, app_exe: Option<&str>) {
    let _com = ComApartmentGuard::ensure_sta();
    if !doc.args.is_empty() {
        crate::launch_app(&doc.path, &doc.args);
        return;
    }
    // A packaged app has no program we may start with a file.
    if aumid.contains('!') {
        match activate_for_file(aumid, &doc.path) {
            Ok(()) => return,
            Err(e) => log_msg(LogLevel::Warn, "recent", &format!("activation failed: {e}")),
        }
    } else if let Some(exe) = app_exe.and_then(program_for_file) {
        crate::launch_app(&exe, &quoted(&doc.path));
        return;
    }
    // Not the default "open": for a script or a program in the list that would run it.
    crate::open_file_location(&doc.path);
}

fn activate_for_file(aumid: &str, path: &str) -> windows::core::Result<()> {
    let _com = ComApartmentGuard::ensure_sta()?;
    let aumid = to_wide(aumid);
    let path = to_wide(path);
    // SAFETY: both strings are NUL-terminated and outlive the calls; the guard is dropped after
    // every interface.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None)?;
        let array: IShellItemArray = SHCreateShellItemArrayFromShellItem(&item)?;
        let manager: IApplicationActivationManager =
            CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
        manager.ActivateForFile(PCWSTR(aumid.as_ptr()), &array, windows::core::w!("open"))?;
    }
    Ok(())
}

/// One command line argument. A backslash before the closing quote would escape it.
fn quoted(path: &str) -> String {
    let tail = if path.ends_with('\\') { "\\" } else { "" };
    format!("\"{path}{tail}\"")
}

fn file_name(path: &str) -> Option<String> {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prepared_list_goes_only_to_the_menu_of_its_app() {
        let slot = || Some(("a".to_string(), mpsc::channel().1));
        assert!(take_prepared(&mut slot(), "a").is_some());
        let mut other = slot();
        assert!(take_prepared(&mut other, "b").is_none());
        assert!(
            other.is_none(),
            "an old list does not wait for a later menu"
        );
    }

    #[test]
    fn a_path_stays_one_argument() {
        assert_eq!(quoted(r"C:\My Files\a.txt"), r#""C:\My Files\a.txt""#);
        assert_eq!(quoted(r"D:\"), r#""D:\\""#);
    }

    #[test]
    fn a_network_path_is_never_reported_gone() {
        assert!(!is_gone(r"\\nowhere\share\a.txt"));
    }

    /// Prints only how many entries each app of `GS_PROBE_IDS` (one id per line) has, never the
    /// names of the files.
    /// `cargo test -p glass_win_shell probe_recent -- --ignored --nocapture`
    #[test]
    #[ignore = "reads the Jump Lists of this PC"]
    fn probe_recent() {
        let ids = std::env::var("GS_PROBE_IDS").unwrap_or_default();
        for id in ids.lines().filter(|l| !l.is_empty()) {
            let started = std::time::Instant::now();
            match query(id) {
                Ok(docs) if docs.is_empty() => {}
                Ok(docs) => println!(
                    "{id}: {} ({} shortcuts) in {:?}",
                    docs.len(),
                    docs.iter().filter(|d| !d.args.is_empty()).count(),
                    started.elapsed()
                ),
                Err(e) => println!("{id}: {e} in {:?}", started.elapsed()),
            }
        }
    }
}
