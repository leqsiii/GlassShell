//! Event-driven Windows file transfer & download progress monitor (`0%` idle CPU).
//!
//! Tracks two native OS sources:
//! 1. Windows Explorer `OperationStatusWindow` progress dialogs (copy/move/delete exact `%`),
//!    woken instantaneously from the shell `SetWinEventHook` via [`FileTransferMonitor::wake_explorer_check`].
//! 2. Active partial downloads (`.crdownload`, `.part`, `.opdownload`, `.download`) inside
//!    `FOLDERID_Downloads`, watched via `FindFirstChangeNotificationW` (`INFINITE` kernel sleep
//!    whenever no transfer is active).

use crate::com_guard::ComApartmentGuard;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, BOOL, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_SIZE,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects};
use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowTextW, IsWindowVisible,
};

const ACTIVE_POLL_MS: u32 = 550;
const COMPLETE_HOLD: Duration = Duration::from_millis(2_500);
const INFINITE_WAIT: u32 = 0xFFFF_FFFF;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeTransferKind {
    Copy,
    Download,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeTransferInfo {
    pub kind: NativeTransferKind,
    pub title: String,
    pub subtitle: String,
    pub percent: Option<u8>,
    pub bytes_done: u64,
    pub speed_bps: Option<u64>,
    pub source_hwnd: isize,
    /// The partial file of a download.
    pub path: Option<PathBuf>,
    pub completed: bool,
}

pub type TransferCallback = Arc<dyn Fn(Option<NativeTransferInfo>) + Send + Sync>;

static LATEST_TRANSFER: OnceLock<Mutex<Option<NativeTransferInfo>>> = OnceLock::new();

fn transfer_cell() -> &'static Mutex<Option<NativeTransferInfo>> {
    LATEST_TRANSFER.get_or_init(|| Mutex::new(None))
}

/// Returns the latest active (or briefly completed) native copy/download snapshot.
pub fn current_native_transfer() -> Option<NativeTransferInfo> {
    transfer_cell().lock().ok().and_then(|g| g.clone())
}

/// Shows what is being transferred: the progress window of Explorer, or the downloaded file in its
/// folder. Not under a `RefCell` borrow: both can pump messages.
pub fn open_native_transfer() {
    let Some(transfer) = current_native_transfer() else {
        return;
    };
    if let Some(partial) = transfer.path {
        crate::system_ops::reveal_file_in_explorer(&downloaded_file(&partial, &transfer.title));
    } else if !transfer.completed {
        crate::windows_tracker::restore_and_focus_window(transfer.source_hwnd);
    }
}

/// The partial file while it is there, then the file the browser renamed it to.
fn downloaded_file(partial: &Path, final_name: &str) -> PathBuf {
    if partial.exists() {
        partial.to_path_buf()
    } else {
        partial.with_file_name(final_name)
    }
}

/// Parses an integer percentage (`0..=100`) immediately preceding `'%'` from an Explorer
/// `OperationStatusWindow` caption in any Windows locale (e.g. `"42% complete"`, `"Выполнено 42%"`).
pub fn parse_explorer_progress_percent(title: &str) -> Option<u8> {
    let bytes = title.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b != b'%' {
            continue;
        }
        let mut end = idx;
        while end > 0 && bytes[end - 1].is_ascii_whitespace() {
            end -= 1;
        }
        let mut start = end;
        while start > 0 && bytes[start - 1].is_ascii_digit() {
            start -= 1;
        }
        if start < end {
            if let Ok(s) = std::str::from_utf8(&bytes[start..end]) {
                if let Ok(val) = s.parse::<u32>() {
                    if val <= 100 {
                        return Some(val as u8);
                    }
                }
            }
        }
    }
    None
}

/// Recognizes browser partial download filenames and returns the clean target display name.
pub fn classify_partial_download_name(file_name: &str) -> Option<String> {
    let lower = file_name.to_ascii_lowercase();
    for ext in [".crdownload", ".part", ".opdownload", ".download"] {
        if lower.ends_with(ext) && file_name.len() > ext.len() {
            let trimmed = &file_name[..file_name.len() - ext.len()];
            let clean = trimmed.trim().trim_end_matches('.');
            if !clean.is_empty() {
                return Some(clean.to_string());
            }
            return Some(file_name.to_string());
        }
    }
    None
}

/// Formats byte counts cleanly (`"42.3 MB"`, `"812 KB"`).
pub fn format_transfer_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Formats transfer speed cleanly (`"14.2 MB/s"`, `"640 KB/s"`).
pub fn format_transfer_speed(bps: u64) -> String {
    format!("{}/s", format_transfer_bytes(bps))
}

#[derive(Default)]
struct ExplorerProbeResult {
    found: Option<(isize, String, Option<u8>)>,
}

unsafe extern "system" fn enum_explorer_progress_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        if lparam.0 == 0 || !IsWindowVisible(hwnd).as_bool() {
            return;
        }
        let mut cls_buf = [0u16; 64];
        let cls_len = GetClassNameW(hwnd, &mut cls_buf);
        if cls_len <= 0 {
            return;
        }
        let cls = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
        if cls != "OperationStatusWindow" {
            return;
        }
        let mut title_buf = [0u16; 256];
        let title_len = GetWindowTextW(hwnd, &mut title_buf);
        let title = if title_len > 0 {
            String::from_utf16_lossy(&title_buf[..title_len as usize])
        } else {
            String::new()
        };
        let pct = parse_explorer_progress_percent(&title);
        let out = &mut *(lparam.0 as *mut ExplorerProbeResult);
        if out.found.is_none() || pct.is_some() {
            out.found = Some((hwnd.0 as isize, title, pct));
        }
    }));
    BOOL(1)
}

fn probe_explorer_copy_window() -> Option<NativeTransferInfo> {
    let mut res = ExplorerProbeResult::default();
    unsafe {
        let _ = EnumWindows(
            Some(enum_explorer_progress_proc),
            LPARAM(&mut res as *mut ExplorerProbeResult as isize),
        );
    }
    let (hwnd_raw, raw_title, percent) = res.found?;
    let clean_title = raw_title.trim().to_string();
    let subtitle = if let Some(p) = percent {
        format!("{p}%")
    } else if !clean_title.is_empty() {
        clean_title.clone()
    } else {
        String::new()
    };
    Some(NativeTransferInfo {
        kind: NativeTransferKind::Copy,
        title: if clean_title.is_empty() {
            "File operation".into()
        } else {
            clean_title
        },
        subtitle,
        percent,
        bytes_done: 0,
        speed_bps: None,
        source_hwnd: hwnd_raw,
        path: None,
        completed: false,
    })
}

fn downloads_folder_path() -> Option<PathBuf> {
    let _com = ComApartmentGuard::ensure_any().ok()?;
    unsafe {
        let pw = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let s = pw.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(pw.0 as *mut _));
        s.map(PathBuf::from)
    }
}

fn scan_partial_downloads(
    dir: &Path,
    prev_sizes: &mut HashMap<PathBuf, (u64, Instant)>,
) -> Option<NativeTransferInfo> {
    let entries = fs::read_dir(dir).ok()?;
    let now = Instant::now();
    let mut seen_keys = Vec::new();
    let mut best: Option<(Instant, PathBuf, String, u64, Option<u64>)> = None;

    for ent in entries.flatten().take(256) {
        let path = ent.path();
        let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(display_name) = classify_partial_download_name(fname) else {
            continue;
        };
        let Ok(meta) = ent.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let size = meta.len();
        let speed = if let Some(&(prev_sz, prev_at)) = prev_sizes.get(&path) {
            let dt = now.duration_since(prev_at).as_secs_f64();
            if dt >= 0.25 && size >= prev_sz {
                Some(((size - prev_sz) as f64 / dt).round() as u64)
            } else {
                None
            }
        } else {
            None
        };
        prev_sizes.insert(path.clone(), (size, now));
        seen_keys.push(path.clone());
        let mtime = now;
        if best
            .as_ref()
            .map(|b| size > b.3 || (size == b.3 && mtime >= b.0))
            .unwrap_or(true)
        {
            best = Some((mtime, path, display_name, size, speed));
        }
    }
    prev_sizes.retain(|k, _| seen_keys.contains(k));

    let (_, path, display_name, bytes_done, speed_bps) = best?;
    let subtitle = match speed_bps {
        Some(bps) if bps > 0 => format!(
            "{} · {}",
            format_transfer_bytes(bytes_done),
            format_transfer_speed(bps)
        ),
        _ => format_transfer_bytes(bytes_done),
    };
    Some(NativeTransferInfo {
        kind: NativeTransferKind::Download,
        title: display_name,
        subtitle,
        percent: None,
        bytes_done,
        speed_bps,
        source_hwnd: 0,
        path: Some(path),
        completed: false,
    })
}

struct OwnedHandle(HANDLE);
unsafe impl Send for OwnedHandle {}
unsafe impl Sync for OwnedHandle {}
impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Event-driven background monitor for Explorer copy/move/delete progress and `Downloads` partial files.
/// Sleeps in `WaitForMultipleObjects(..., INFINITE)` (`0%` CPU) when idle.
pub struct FileTransferMonitor {
    stop_flag: Arc<AtomicBool>,
    stop_event: Arc<OwnedHandle>,
    explorer_event: Arc<OwnedHandle>,
    worker: Option<JoinHandle<()>>,
}

impl FileTransferMonitor {
    pub fn start(callback: TransferCallback) -> Option<Self> {
        let stop_raw = unsafe { CreateEventW(None, true, false, PCWSTR::null()).ok()? };
        let exp_raw = unsafe { CreateEventW(None, false, false, PCWSTR::null()).ok() };
        let Some(exp_raw) = exp_raw else {
            unsafe {
                let _ = CloseHandle(stop_raw);
            }
            return None;
        };
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_event = Arc::new(OwnedHandle(stop_raw));
        let explorer_event = Arc::new(OwnedHandle(exp_raw));

        let tf_stop_flag = Arc::clone(&stop_flag);
        let tf_stop_ev = stop_raw.0 as isize;
        let tf_exp_ev = exp_raw.0 as isize;
        let worker = thread::Builder::new()
            .name("glass-file-transfers".into())
            .spawn(move || {
                monitor_worker_main(tf_stop_flag, tf_stop_ev, tf_exp_ev, callback);
            })
            .ok()?;

        Some(Self {
            stop_flag,
            stop_event,
            explorer_event,
            worker: Some(worker),
        })
    }

    /// Signals the monitor to check for a newly visible Explorer `OperationStatusWindow`.
    pub fn wake_explorer_check(&self) {
        if !self.explorer_event.0.is_invalid() && !self.explorer_event.0 .0.is_null() {
            unsafe {
                let _ = SetEvent(self.explorer_event.0);
            }
        }
    }
}

impl Drop for FileTransferMonitor {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if !self.stop_event.0.is_invalid() && !self.stop_event.0 .0.is_null() {
            unsafe {
                let _ = SetEvent(self.stop_event.0);
            }
        }
        if let Some(jh) = self.worker.take() {
            let _ = jh.join();
        }
        if let Ok(mut g) = transfer_cell().lock() {
            *g = None;
        }
    }
}

fn publish_transfer(next: Option<NativeTransferInfo>, cb: &TransferCallback) {
    let changed = if let Ok(mut g) = transfer_cell().lock() {
        if *g != next {
            *g = next.clone();
            true
        } else {
            false
        }
    } else {
        false
    };
    if changed {
        cb(next);
    }
}

fn monitor_worker_main(
    stop_flag: Arc<AtomicBool>,
    stop_ev_raw: isize,
    exp_ev_raw: isize,
    cb: TransferCallback,
) {
    let downloads_dir = downloads_folder_path();
    let change_handle = downloads_dir.as_ref().and_then(|dir| {
        let wide: Vec<u16> = dir
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            FindFirstChangeNotificationW(
                PCWSTR(wide.as_ptr()),
                false,
                FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE,
            )
            .ok()
        }
    });

    struct ChangeGuard(Option<HANDLE>);
    impl Drop for ChangeGuard {
        fn drop(&mut self) {
            if let Some(h) = self.0.take() {
                unsafe {
                    let _ = FindCloseChangeNotification(h);
                }
            }
        }
    }
    let _change_guard = ChangeGuard(change_handle);

    let stop_h = HANDLE(stop_ev_raw as *mut _);
    let exp_h = HANDLE(exp_ev_raw as *mut _);
    let mut prev_sizes: HashMap<PathBuf, (u64, Instant)> = HashMap::new();
    let mut last_active: Option<NativeTransferInfo> = None;
    let mut complete_until: Option<Instant> = None;

    // Initial check in case a download/copy is already running when monitor starts.
    loop {
        if stop_flag.load(Ordering::Acquire) {
            break;
        }
        let exp = probe_explorer_copy_window();
        let dl = if exp.is_none() {
            downloads_dir
                .as_ref()
                .and_then(|d| scan_partial_downloads(d, &mut prev_sizes))
        } else {
            None
        };
        let active = exp.or(dl);

        let wait_ms = if let Some(info) = active {
            complete_until = None;
            last_active = Some(info.clone());
            publish_transfer(Some(info), &cb);
            ACTIVE_POLL_MS
        } else if let Some(prev) = last_active.take() {
            let until = Instant::now() + COMPLETE_HOLD;
            complete_until = Some(until);
            let done = NativeTransferInfo {
                percent: Some(100),
                completed: true,
                speed_bps: None,
                ..prev
            };
            publish_transfer(Some(done), &cb);
            COMPLETE_HOLD.as_millis() as u32
        } else if let Some(until) = complete_until {
            let now = Instant::now();
            if now >= until {
                complete_until = None;
                publish_transfer(None, &cb);
                INFINITE_WAIT
            } else {
                until.duration_since(now).as_millis().clamp(50, 2_500) as u32
            }
        } else {
            INFINITE_WAIT
        };

        let mut handles = Vec::with_capacity(3);
        handles.push(stop_h);
        handles.push(exp_h);
        if let Some(ch) = change_handle {
            handles.push(ch);
        }
        let res = unsafe { WaitForMultipleObjects(&handles, false, wait_ms) };
        if res == WAIT_OBJECT_0 {
            break;
        }
        if let Some(ch) = change_handle {
            if res.0 == WAIT_OBJECT_0.0 + 2 {
                unsafe {
                    let _ = FindNextChangeNotification(ch);
                }
            }
        }
        if res == WAIT_TIMEOUT {
            continue;
        }
    }
    publish_transfer(None, &cb);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_explorer_progress_across_locales() {
        assert_eq!(parse_explorer_progress_percent("42% complete"), Some(42));
        assert_eq!(parse_explorer_progress_percent("Выполнено 78%"), Some(78));
        assert_eq!(parse_explorer_progress_percent("100 %"), Some(100));
        assert_eq!(parse_explorer_progress_percent("0%"), Some(0));
        assert_eq!(parse_explorer_progress_percent("120% invalid"), None);
        assert_eq!(parse_explorer_progress_percent("Copying items..."), None);
    }

    #[test]
    fn classifies_partial_download_extensions() {
        assert_eq!(
            classify_partial_download_name("setup.exe.crdownload"),
            Some("setup.exe".into())
        );
        assert_eq!(
            classify_partial_download_name("archive.zip.part"),
            Some("archive.zip".into())
        );
        assert_eq!(
            classify_partial_download_name("movie.mp4.opdownload"),
            Some("movie.mp4".into())
        );
        assert_eq!(classify_partial_download_name(".crdownload"), None);
        assert_eq!(classify_partial_download_name("notes.txt"), None);
    }

    #[test]
    fn a_download_is_found_before_and_after_its_rename() {
        let dir = std::env::temp_dir().join(format!("gs-transfer-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let partial = dir.join("setup.zip.crdownload");
        fs::write(&partial, b"x").unwrap();

        let running = scan_partial_downloads(&dir, &mut HashMap::new()).unwrap();
        assert_eq!(running.path.as_deref(), Some(partial.as_path()));
        assert_eq!(downloaded_file(&partial, &running.title), partial);

        fs::rename(&partial, dir.join("setup.zip")).unwrap();
        assert_eq!(
            downloaded_file(&partial, &running.title),
            dir.join("setup.zip")
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn formats_bytes_and_speed_cleanly() {
        assert_eq!(format_transfer_bytes(512), "512 B");
        assert_eq!(format_transfer_bytes(2048), "2 KB");
        assert_eq!(format_transfer_bytes(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(format_transfer_speed(2 * 1024 * 1024), "2.0 MB/s");
    }
}
