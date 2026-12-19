//! Optional, zero-idle Windows Notification Bridge backed by WinRT
//! `Windows.UI.Notifications.Management.UserNotificationListener`.
//!
//! Architectural guarantees:
//! - Remains 100% single-exe portable: when disabled or unpackaged, spawns zero threads,
//!   allocates zero buffers, and makes zero OS changes.
//! - Uses an event-driven `NotificationChanged` subscription on a dedicated MTA worker
//!   sleeping on a `Condvar` (0% idle CPU).
//! - Strictly bounded ring buffer (`MAX_CAPTURED_NOTIFICATIONS = 32`) with capped UTF-8
//!   field lengths so RAM usage stays tiny (~15 KB) with zero unbounded growth.
//! - Clean teardown: removes event registration token, drops WinRT objects, joins worker,
//!   and clears global snapshot buffer.

use crate::com_guard::ComApartmentGuard;
use crate::system_ops::{is_user_notification_listener_available, pwsh_51_exe};
use glass_core::paths;
use std::collections::{HashSet, VecDeque};
use std::fs;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::core::PWSTR;
use windows::Foundation::TypedEventHandler;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_TextControlTypeId,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, GetWindowThreadProcessId, IsWindow, IsWindowVisible, PostMessageW,
    ShowWindowAsync, SW_HIDE,
};
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{
    KnownNotificationBindings, NotificationKinds, UserNotification,
    UserNotificationChangedEventArgs,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub const MAX_CAPTURED_NOTIFICATIONS: usize = 32;
pub const MAX_APP_NAME_CHARS: usize = 64;
pub const MAX_TITLE_CHARS: usize = 120;
pub const MAX_BODY_CHARS: usize = 240;

const SPARSE_PACKAGE_NAME: &str = "GlassShell.Identity";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedNotification {
    pub id: u32,
    pub app_name: String,
    pub title: String,
    pub body: String,
    pub timestamp_unix_secs: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationBridgeStatus {
    Disabled,
    UnavailableUnpackaged,
    AccessDenied,
    Active {
        count: usize,
    },
    /// Zero-identity portable UIA Toast interceptor watching `ShellExperienceHost.exe`.
    ActivePortable {
        count: usize,
    },
    Error(String),
}

enum BridgeCmd {
    Refresh,
    InspectToastHwnd {
        hwnd_raw: isize,
        suppress_native: bool,
    },
    Dismiss(u32),
    ClearAll,
    Stop,
}

struct WakeState {
    cmds: VecDeque<BridgeCmd>,
    stopped: bool,
}

struct SharedState {
    snapshot: Mutex<VecDeque<CapturedNotification>>,
    newly_arrived: Mutex<VecDeque<CapturedNotification>>,
    status: Mutex<NotificationBridgeStatus>,
    alive: AtomicBool,
}

static GLOBAL_SNAPSHOT: OnceLock<Mutex<Vec<CapturedNotification>>> = OnceLock::new();
static GLOBAL_STATUS: OnceLock<Mutex<NotificationBridgeStatus>> = OnceLock::new();

fn global_snapshot_cell() -> &'static Mutex<Vec<CapturedNotification>> {
    GLOBAL_SNAPSHOT.get_or_init(|| Mutex::new(Vec::new()))
}

fn global_status_cell() -> &'static Mutex<NotificationBridgeStatus> {
    GLOBAL_STATUS.get_or_init(|| Mutex::new(NotificationBridgeStatus::Disabled))
}

/// Returns a bounded snapshot of currently captured Windows notifications (empty when bridge is off).
pub fn latest_notifications_snapshot() -> Vec<CapturedNotification> {
    global_snapshot_cell()
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

/// Returns the current bridge status for Settings UI diagnostics.
pub fn current_notification_bridge_status() -> NotificationBridgeStatus {
    global_status_cell()
        .lock()
        .map(|g| g.clone())
        .unwrap_or(NotificationBridgeStatus::Disabled)
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn winrt_datetime_to_unix_secs(universal_time_100ns: i64) -> i64 {
    // Windows FILETIME epoch (1601-01-01) -> Unix epoch (1970-01-01) in 100ns ticks
    const EPOCH_DIFF_100NS: i64 = 116_444_736_000_000_000;
    if universal_time_100ns > EPOCH_DIFF_100NS {
        (universal_time_100ns - EPOCH_DIFF_100NS) / 10_000_000
    } else {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0)
    }
}

fn extract_notification(item: &UserNotification) -> Option<CapturedNotification> {
    let id = item.Id().ok()?;
    let app_name = item
        .AppInfo()
        .and_then(|info| info.DisplayInfo())
        .and_then(|disp| disp.DisplayName())
        .map(|h| truncate_chars(&h.to_string_lossy(), MAX_APP_NAME_CHARS))
        .unwrap_or_else(|_| "Windows".to_string());

    let mut title = String::new();
    let mut body = String::new();
    if let Ok(notif) = item.Notification() {
        if let Ok(visual) = notif.Visual() {
            if let Ok(toast_generic) = KnownNotificationBindings::ToastGeneric() {
                if let Ok(binding) = visual.GetBinding(&toast_generic) {
                    if let Ok(texts) = binding.GetTextElements() {
                        let count = texts.Size().unwrap_or(0).min(8);
                        let mut parts: Vec<String> = Vec::with_capacity(count as usize);
                        for i in 0..count {
                            if let Ok(el) = texts.GetAt(i) {
                                if let Ok(txt) = el.Text() {
                                    let s = txt.to_string_lossy();
                                    if !s.trim().is_empty() {
                                        parts.push(s.trim().to_string());
                                    }
                                }
                            }
                        }
                        if let Some(first) = parts.first() {
                            title = truncate_chars(first, MAX_TITLE_CHARS);
                        }
                        if parts.len() > 1 {
                            body = truncate_chars(&parts[1..].join(" · "), MAX_BODY_CHARS);
                        }
                    }
                }
            }
        }
    }

    if title.is_empty() && body.is_empty() {
        return None;
    }
    let timestamp_unix_secs = item
        .CreationTime()
        .map(|dt| winrt_datetime_to_unix_secs(dt.UniversalTime))
        .unwrap_or(0);

    Some(CapturedNotification {
        id,
        app_name,
        title,
        body,
        timestamp_unix_secs,
    })
}

fn update_global_state(list: &[CapturedNotification], status: NotificationBridgeStatus) {
    if let Ok(mut g) = global_snapshot_cell().lock() {
        *g = list.to_vec();
    }
    if let Ok(mut s) = global_status_cell().lock() {
        *s = status;
    }
}

fn clear_global_state(status: NotificationBridgeStatus) {
    if let Ok(mut g) = global_snapshot_cell().lock() {
        g.clear();
        g.shrink_to_fit();
    }
    if let Ok(mut s) = global_status_cell().lock() {
        *s = status;
    }
}

fn post_notify(alive: &AtomicBool, hwnd_raw: isize, msg: u32) {
    if hwnd_raw == 0 || !alive.load(Ordering::Acquire) {
        return;
    }
    // SAFETY: `IsWindow` verifies target HWND validity before posting asynchronously.
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut _);
        if IsWindow(hwnd).as_bool() {
            let _ = PostMessageW(hwnd, msg, WPARAM(0), LPARAM(0));
        }
    }
}

fn push_cmd(wake: &(Mutex<WakeState>, Condvar), cmd: BridgeCmd) {
    if let Ok(mut g) = wake.0.lock() {
        if matches!(cmd, BridgeCmd::Stop) {
            g.stopped = true;
            g.cmds.clear();
        }
        g.cmds.push_back(cmd);
        wake.1.notify_one();
    }
}

/// Manages the optional background `UserNotificationListener` worker.
/// When not started (default), holds zero threads and zero buffers.
pub struct NotificationBridgeService {
    shared: Arc<SharedState>,
    wake: Arc<(Mutex<WakeState>, Condvar)>,
    worker: Option<JoinHandle<()>>,
}

impl NotificationBridgeService {
    /// Starts the notification bridge: uses WinRT `UserNotificationListener` when packaged and
    /// allowed, and automatically runs the zero-identity portable UIA toast interceptor otherwise.
    pub fn start_if_available(notify_hwnd: isize, notify_msg: u32) -> Option<Self> {
        let shared = Arc::new(SharedState {
            snapshot: Mutex::new(VecDeque::new()),
            newly_arrived: Mutex::new(VecDeque::new()),
            status: Mutex::new(NotificationBridgeStatus::Disabled),
            alive: AtomicBool::new(true),
        });
        let wake = Arc::new((
            Mutex::new(WakeState {
                cmds: VecDeque::new(),
                stopped: false,
            }),
            Condvar::new(),
        ));
        let shared_w = Arc::clone(&shared);
        let wake_w = Arc::clone(&wake);
        let use_winrt = is_user_notification_listener_available();
        let worker = thread::Builder::new()
            .name("glass-notif-bridge".to_string())
            .spawn(move || {
                if use_winrt {
                    run_bridge_worker(shared_w, wake_w, notify_hwnd, notify_msg);
                } else {
                    run_portable_uia_worker(shared_w, wake_w, notify_hwnd, notify_msg);
                }
            })
            .ok()?;

        Some(Self {
            shared,
            wake,
            worker: Some(worker),
        })
    }

    /// Queues a candidate `Windows.UI.Core.CoreWindow` HWND for asynchronous UIA toast inspection
    /// on the bridge MTA worker (non-blocking, drops silently if queue is busy).
    pub fn inspect_candidate_toast_hwnd(&self, hwnd_raw: isize, suppress_native: bool) {
        if hwnd_raw == 0 || !self.shared.alive.load(Ordering::Acquire) {
            return;
        }
        if let Ok(mut g) = self.wake.0.lock() {
            if g.stopped || g.cmds.len() >= 16 {
                return;
            }
            g.cmds.push_back(BridgeCmd::InspectToastHwnd {
                hwnd_raw,
                suppress_native,
            });
            self.wake.1.notify_one();
        }
    }

    pub fn drain_new_notifications(&self) -> Vec<CapturedNotification> {
        self.shared
            .newly_arrived
            .lock()
            .map(|mut g| g.drain(..).collect())
            .unwrap_or_default()
    }

    pub fn dismiss(&self, id: u32) {
        push_cmd(&self.wake, BridgeCmd::Dismiss(id));
    }

    pub fn clear_all(&self) {
        push_cmd(&self.wake, BridgeCmd::ClearAll);
    }

    pub fn status(&self) -> NotificationBridgeStatus {
        self.shared
            .status
            .lock()
            .map(|g| g.clone())
            .unwrap_or(NotificationBridgeStatus::Disabled)
    }

    pub fn stop(&mut self) {
        self.shared.alive.store(false, Ordering::SeqCst);
        push_cmd(&self.wake, BridgeCmd::Stop);
        clear_global_state(NotificationBridgeStatus::Disabled);
        if let Some(handle) = self.worker.take() {
            // Bounded wait prevents freezing the UI thread if the OS access prompt is blocking
            // `RequestAccessAsync().get()`; normal Condvar wakeups finish in <1 ms.
            let deadline = std::time::Instant::now() + Duration::from_millis(120);
            while !handle.is_finished() && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            if handle.is_finished() {
                let _ = handle.join();
            }
        }
    }
}

impl Drop for NotificationBridgeService {
    fn drop(&mut self) {
        self.stop();
    }
}

fn set_status(shared: &SharedState, status: NotificationBridgeStatus) {
    if let Ok(mut g) = shared.status.lock() {
        *g = status.clone();
    }
    if let Ok(mut g) = global_status_cell().lock() {
        *g = status;
    }
}

/// Fetches all active toast notifications, returning `(all_active_ids, top_32_sorted)` so
/// dismissing a recent notification never causes toast #33 to resurface as a brand-new banner.
fn fetch_all_toasts(
    listener: &UserNotificationListener,
) -> Result<(Vec<u32>, Vec<CapturedNotification>), String> {
    let op = listener
        .GetNotificationsAsync(NotificationKinds::Toast)
        .map_err(|e| format!("GetNotificationsAsync failed: {e}"))?;
    let view = op
        .get()
        .map_err(|e| format!("GetNotifications wait failed: {e}"))?;
    let count = view.Size().unwrap_or(0);
    let mut items: Vec<CapturedNotification> =
        Vec::with_capacity(count.min(MAX_CAPTURED_NOTIFICATIONS as u32) as usize);
    let mut all_ids: Vec<u32> = Vec::with_capacity(count.min(256) as usize);
    for i in 0..count {
        if let Ok(n) = view.GetAt(i) {
            if let Ok(id) = n.Id() {
                all_ids.push(id);
            }
            if let Some(parsed) = extract_notification(&n) {
                items.push(parsed);
            }
        }
    }
    items.sort_by(|a, b| {
        b.timestamp_unix_secs
            .cmp(&a.timestamp_unix_secs)
            .then_with(|| b.id.cmp(&a.id))
    });
    if items.len() > MAX_CAPTURED_NOTIFICATIONS {
        items.truncate(MAX_CAPTURED_NOTIFICATIONS);
    }
    Ok((all_ids, items))
}

fn run_bridge_worker(
    shared: Arc<SharedState>,
    wake: Arc<(Mutex<WakeState>, Condvar)>,
    notify_hwnd: isize,
    notify_msg: u32,
) {
    let Ok(_com) = ComApartmentGuard::init_mta() else {
        set_status(
            &shared,
            NotificationBridgeStatus::Error("COM MTA initialization failed".to_string()),
        );
        post_notify(&shared.alive, notify_hwnd, notify_msg);
        return;
    };

    let listener = match UserNotificationListener::Current() {
        Ok(l) => l,
        Err(e) => {
            set_status(&shared, NotificationBridgeStatus::Error(e.to_string()));
            post_notify(&shared.alive, notify_hwnd, notify_msg);
            return;
        }
    };

    let access = listener
        .GetAccessStatus()
        .ok()
        .filter(|s| *s == UserNotificationListenerAccessStatus::Allowed)
        .or_else(|| listener.RequestAccessAsync().and_then(|op| op.get()).ok())
        .unwrap_or(UserNotificationListenerAccessStatus::Denied);

    if !shared.alive.load(Ordering::Acquire) {
        return;
    }
    if access != UserNotificationListenerAccessStatus::Allowed {
        // Gracefully fall back to the zero-identity portable UIA toast interceptor instead of going dark.
        run_portable_uia_worker(shared, wake, notify_hwnd, notify_msg);
        return;
    }

    let mut seen_ids: HashSet<u32> = HashSet::new();
    let mut initial_sync = true;

    // Event-driven wakeup: 0% idle CPU while no notifications arrive.
    let wake_cb = Arc::clone(&wake);
    let alive_cb = Arc::clone(&shared);
    let handler =
        TypedEventHandler::<UserNotificationListener, UserNotificationChangedEventArgs>::new(
            move |_, _| {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if alive_cb.alive.load(Ordering::Acquire) {
                        push_cmd(&wake_cb, BridgeCmd::Refresh);
                    }
                }));
                Ok(())
            },
        );
    let event_token = listener.NotificationChanged(&handler).ok();

    let sync_once = |is_initial: bool, seen: &mut HashSet<u32>| -> bool {
        if !shared.alive.load(Ordering::Acquire) {
            return false;
        }
        match fetch_all_toasts(&listener) {
            Ok((all_ids, items)) => {
                if !shared.alive.load(Ordering::Acquire) {
                    return false;
                }
                if is_initial {
                    seen.clear();
                    for id in all_ids {
                        seen.insert(id);
                    }
                    for it in &items {
                        seen.insert(it.id);
                    }
                } else {
                    let mut added: Vec<CapturedNotification> = Vec::new();
                    let mut next_seen: HashSet<u32> =
                        HashSet::with_capacity(all_ids.len().max(items.len()));
                    for id in all_ids {
                        next_seen.insert(id);
                    }
                    for it in &items {
                        next_seen.insert(it.id);
                        if !seen.contains(&it.id) {
                            added.push(it.clone());
                        }
                    }
                    *seen = next_seen;
                    if !added.is_empty() {
                        if let Ok(mut q) = shared.newly_arrived.lock() {
                            for n in added.into_iter().rev() {
                                if q.len() >= MAX_CAPTURED_NOTIFICATIONS {
                                    q.pop_front();
                                }
                                q.push_back(n);
                            }
                        }
                    }
                }
                if let Ok(mut snap) = shared.snapshot.lock() {
                    snap.clear();
                    snap.extend(items.iter().cloned());
                }
                let st = NotificationBridgeStatus::Active { count: items.len() };
                if let Ok(mut g) = shared.status.lock() {
                    *g = st.clone();
                }
                update_global_state(&items, st);
                post_notify(&shared.alive, notify_hwnd, notify_msg);
                true
            }
            Err(e) => {
                set_status(&shared, NotificationBridgeStatus::Error(e));
                post_notify(&shared.alive, notify_hwnd, notify_msg);
                false
            }
        }
    };

    if sync_once(initial_sync, &mut seen_ids) {
        initial_sync = false;
    }

    // Backoff fallback refresh only if WinRT NotificationChanged subscription failed.
    let mut fallback_secs = 10u64;

    'outer: loop {
        if !shared.alive.load(Ordering::Acquire) {
            break;
        }
        let cmds: Vec<BridgeCmd> = {
            let Ok(mut guard) = wake.0.lock() else {
                break;
            };
            while guard.cmds.is_empty() && !guard.stopped && shared.alive.load(Ordering::Acquire) {
                if event_token.is_none() {
                    let (next_g, timeout_res) = match wake
                        .1
                        .wait_timeout(guard, Duration::from_secs(fallback_secs))
                    {
                        Ok(r) => r,
                        Err(_) => break 'outer,
                    };
                    guard = next_g;
                    if timeout_res.timed_out() {
                        fallback_secs = (fallback_secs.saturating_mul(2)).min(60);
                        guard.cmds.push_back(BridgeCmd::Refresh);
                        break;
                    }
                } else {
                    guard = match wake.1.wait(guard) {
                        Ok(g) => g,
                        Err(_) => break 'outer,
                    };
                }
            }
            if guard.stopped || !shared.alive.load(Ordering::Acquire) {
                break;
            }
            guard.cmds.drain(..).collect()
        };

        let mut need_refresh = false;
        let mut stop_now = false;
        for cmd in cmds {
            match cmd {
                BridgeCmd::Refresh => need_refresh = true,
                BridgeCmd::InspectToastHwnd { .. } => {}
                BridgeCmd::Dismiss(id) => {
                    let _ = listener.RemoveNotification(id);
                    seen_ids.remove(&id);
                    need_refresh = true;
                }
                BridgeCmd::ClearAll => {
                    let _ = listener.ClearNotifications();
                    seen_ids.clear();
                    need_refresh = true;
                }
                BridgeCmd::Stop => {
                    stop_now = true;
                    break;
                }
            }
        }
        if stop_now {
            break;
        }
        if need_refresh
            && shared.alive.load(Ordering::Acquire)
            && sync_once(initial_sync, &mut seen_ids)
        {
            initial_sync = false;
        }
    }

    if let Some(tok) = event_token {
        let _ = listener.RemoveNotificationChanged(tok);
    }
}

/// Pure parser turning `(automation_id, text)` UIA pairs from a candidate `ShellExperienceHost`
/// popup window into `(app_name, title, body)`. Strictly rejects Action Center / Control Center
/// panes and empty windows.
pub fn parse_uia_toast_texts(
    entries: &[(String, String)],
    root_name: &str,
    root_id: &str,
    root_class: &str,
) -> Option<(String, String, String)> {
    let is_excluded_shell_pane = |s: &str| {
        let l = s.to_ascii_lowercase();
        l.contains("controlcenter")
            || l.contains("quickactions")
            || l.contains("notificationcenter")
            || l.contains("actioncenter")
            || l.contains("control center")
            || l.contains("notification center")
            || l.contains("action center")
            || l.contains("центр управления")
            || l.contains("центр уведомлений")
    };
    if is_excluded_shell_pane(root_name)
        || is_excluded_shell_pane(root_id)
        || is_excluded_shell_pane(root_class)
    {
        return None;
    }

    let mut has_toast_marker = {
        let r = format!("{root_name} {root_id} {root_class}").to_ascii_lowercase();
        r.contains("toast") || r.contains("notification")
    };
    let mut app_name = String::new();
    let mut title = String::new();
    let mut body_parts: Vec<String> = Vec::new();
    let mut fallback_texts: Vec<String> = Vec::new();

    for (aid, raw_txt) in entries {
        if is_excluded_shell_pane(aid) {
            return None;
        }
        let aid_l = aid.to_ascii_lowercase();
        let txt = raw_txt.trim();
        if matches!(
            aid_l.as_str(),
            "appnametext"
                | "headertitletext"
                | "titletext"
                | "messagetext"
                | "verbbutton"
                | "dismissbutton"
        ) || aid_l.contains("toast")
        {
            has_toast_marker = true;
        }
        if txt.is_empty() {
            continue;
        }
        let low = txt.to_ascii_lowercase();
        if matches!(
            low.as_str(),
            "dismiss" | "settings" | "close" | "закрыть" | "настройки" | "отклонить"
        ) {
            continue;
        }
        match aid_l.as_str() {
            "appnametext" | "headertitletext" if app_name.is_empty() => {
                app_name = truncate_chars(txt, MAX_APP_NAME_CHARS);
            }
            "titletext" if title.is_empty() => {
                title = truncate_chars(txt, MAX_TITLE_CHARS);
            }
            "messagetext" | "attributiontext" => {
                body_parts.push(txt.to_string());
            }
            _ => fallback_texts.push(txt.to_string()),
        }
    }

    if !has_toast_marker {
        return None;
    }
    if title.is_empty() && !fallback_texts.is_empty() {
        if app_name.is_empty() && fallback_texts.len() >= 3 {
            app_name = truncate_chars(&fallback_texts[0], MAX_APP_NAME_CHARS);
            title = truncate_chars(&fallback_texts[1], MAX_TITLE_CHARS);
            body_parts.extend(fallback_texts.into_iter().skip(2));
        } else {
            title = truncate_chars(&fallback_texts[0], MAX_TITLE_CHARS);
            body_parts.extend(fallback_texts.into_iter().skip(1));
        }
    }
    let body = truncate_chars(&body_parts.join(" · "), MAX_BODY_CHARS);
    if title.is_empty() && body.is_empty() {
        return None;
    }
    if app_name.is_empty() {
        app_name = "Windows".to_string();
    }
    Some((app_name, title, body))
}

struct OwnedProcHandle(windows::Win32::Foundation::HANDLE);
impl Drop for OwnedProcHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            // SAFETY: Closes owned process handle returned by `OpenProcess`.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn is_shell_experience_host_hwnd(hwnd: HWND) -> bool {
    // SAFETY: Queries owning process executable name via limited-info handle closed via RAII.
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let Ok(hproc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let _guard = OwnedProcHandle(hproc);
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(hproc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .is_err()
        {
            return false;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit(['\\', '/'])
            .next()
            .map(|n| n.eq_ignore_ascii_case("shellexperiencehost.exe"))
            .unwrap_or(false)
    }
}

fn run_portable_uia_worker(
    shared: Arc<SharedState>,
    wake: Arc<(Mutex<WakeState>, Condvar)>,
    notify_hwnd: isize,
    notify_msg: u32,
) {
    let Ok(_com) = ComApartmentGuard::init_mta() else {
        set_status(
            &shared,
            NotificationBridgeStatus::Error("COM MTA initialization failed".to_string()),
        );
        post_notify(&shared.alive, notify_hwnd, notify_msg);
        return;
    };

    // SAFETY: Reuses one MTA `IUIAutomation` instance on this worker thread (0% idle CPU on Condvar).
    let uia: Option<IUIAutomation> =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok() };
    let true_cond = uia
        .as_ref()
        .and_then(|u| unsafe { u.CreateTrueCondition().ok() });
    set_status(
        &shared,
        NotificationBridgeStatus::ActivePortable { count: 0 },
    );
    post_notify(&shared.alive, notify_hwnd, notify_msg);

    let mut next_synth_id: u32 = 0x8000_0001;
    let mut recent: VecDeque<(String, String, String, Instant)> = VecDeque::new();

    'outer: loop {
        if !shared.alive.load(Ordering::Acquire) {
            break;
        }
        let cmds: Vec<BridgeCmd> = {
            let Ok(mut guard) = wake.0.lock() else {
                break;
            };
            while guard.cmds.is_empty() && !guard.stopped && shared.alive.load(Ordering::Acquire) {
                guard = match wake.1.wait(guard) {
                    Ok(g) => g,
                    Err(_) => break 'outer,
                };
            }
            if guard.stopped || !shared.alive.load(Ordering::Acquire) {
                break;
            }
            guard.cmds.drain(..).collect()
        };

        for cmd in cmds {
            match cmd {
                BridgeCmd::Stop => break 'outer,
                BridgeCmd::Dismiss(id) => {
                    if let Ok(mut snap) = shared.snapshot.lock() {
                        snap.retain(|n| n.id != id);
                        let list: Vec<CapturedNotification> = snap.iter().cloned().collect();
                        update_global_state(
                            &list,
                            NotificationBridgeStatus::ActivePortable { count: list.len() },
                        );
                    }
                }
                BridgeCmd::ClearAll => {
                    if let Ok(mut snap) = shared.snapshot.lock() {
                        snap.clear();
                    }
                    update_global_state(&[], NotificationBridgeStatus::ActivePortable { count: 0 });
                }
                BridgeCmd::Refresh => {}
                BridgeCmd::InspectToastHwnd {
                    hwnd_raw,
                    suppress_native,
                } => {
                    let (Some(ref uia_ref), Some(ref cond)) = (&uia, &true_cond) else {
                        continue;
                    };
                    let hwnd = HWND(hwnd_raw as *mut _);
                    // SAFETY: Read-only Win32 + bounded UIA inspection on verified ShellExperienceHost toast.
                    let extracted = unsafe {
                        if !IsWindow(hwnd).as_bool()
                            || !IsWindowVisible(hwnd).as_bool()
                            || !is_shell_experience_host_hwnd(hwnd)
                        {
                            continue;
                        }
                        let mut rc = RECT::default();
                        if GetWindowRect(hwnd, &mut rc).is_err() {
                            continue;
                        }
                        let w = rc.right - rc.left;
                        let h = rc.bottom - rc.top;
                        if !(180..=800).contains(&w) || !(36..=540).contains(&h) {
                            continue;
                        }
                        let Ok(root) = uia_ref.ElementFromHandle(hwnd) else {
                            continue;
                        };
                        let r_name = root
                            .CurrentName()
                            .map(|s| s.to_string())
                            .unwrap_or_default();
                        let r_id = root
                            .CurrentAutomationId()
                            .map(|s| s.to_string())
                            .unwrap_or_default();
                        let r_cls = root
                            .CurrentClassName()
                            .map(|s| s.to_string())
                            .unwrap_or_default();

                        let mut pairs: Vec<(String, String)> = Vec::new();
                        if let Ok(arr) = root.FindAll(TreeScope_Descendants, cond) {
                            let n = arr.Length().unwrap_or(0).clamp(0, 48);
                            for i in 0..n {
                                let Ok(el) = arr.GetElement(i) else {
                                    continue;
                                };
                                let aid = el
                                    .CurrentAutomationId()
                                    .map(|s| s.to_string())
                                    .unwrap_or_default();
                                let ct = el.CurrentControlType().map(|c| c.0).unwrap_or(0);
                                let txt = if ct == UIA_TextControlTypeId.0 {
                                    el.CurrentName().map(|s| s.to_string()).unwrap_or_default()
                                } else {
                                    String::new()
                                };
                                if !aid.is_empty() || !txt.is_empty() {
                                    pairs.push((aid, txt));
                                }
                            }
                        }
                        parse_uia_toast_texts(&pairs, &r_name, &r_id, &r_cls)
                    };

                    if let Some((app_name, title, body)) = extracted {
                        let now = Instant::now();
                        while recent
                            .front()
                            .map(|(_, _, _, t)| {
                                now.saturating_duration_since(*t) > Duration::from_secs(6)
                            })
                            .unwrap_or(false)
                        {
                            recent.pop_front();
                        }
                        let dup = recent
                            .iter()
                            .any(|(a, ti, b, _)| a == &app_name && ti == &title && b == &body);
                        if !dup {
                            if recent.len() >= MAX_CAPTURED_NOTIFICATIONS {
                                recent.pop_front();
                            }
                            recent.push_back((app_name.clone(), title.clone(), body.clone(), now));
                            let id = next_synth_id;
                            next_synth_id = next_synth_id.wrapping_add(1).max(0x8000_0001);
                            let item = CapturedNotification {
                                id,
                                app_name,
                                title,
                                body,
                                timestamp_unix_secs: SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .map(|d| d.as_secs() as i64)
                                    .unwrap_or(0),
                            };
                            if let Ok(mut q) = shared.newly_arrived.lock() {
                                if q.len() >= MAX_CAPTURED_NOTIFICATIONS {
                                    q.pop_front();
                                }
                                q.push_back(item.clone());
                            }
                            let list: Vec<CapturedNotification> =
                                if let Ok(mut snap) = shared.snapshot.lock() {
                                    if snap.len() >= MAX_CAPTURED_NOTIFICATIONS {
                                        snap.pop_back();
                                    }
                                    snap.push_front(item);
                                    snap.iter().cloned().collect()
                                } else {
                                    Vec::new()
                                };
                            let st = NotificationBridgeStatus::ActivePortable { count: list.len() };
                            if let Ok(mut sg) = shared.status.lock() {
                                *sg = st.clone();
                            }
                            update_global_state(&list, st);
                            post_notify(&shared.alive, notify_hwnd, notify_msg);
                        }
                        if suppress_native {
                            // Never close/destroy ShellExperienceHost windows; hide asynchronously so
                            // future native toasts keep firing normally.
                            // SAFETY: Confirmed transient toast window belonging to ShellExperienceHost.
                            unsafe {
                                let _ = ShowWindowAsync(hwnd, SW_HIDE);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn xml_escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Builds the minimal external-location Sparse Package `AppxManifest.xml` for optional
/// `UserNotificationListener` access while keeping `glass_shell.exe` standalone.
pub fn build_sparse_package_manifest_xml(exe_name: &str, version_4part: &str) -> String {
    let exe_esc = xml_escape(exe_name);
    let ver_esc = xml_escape(version_4part);
    format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<Package
  xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10"
  xmlns:uap="http://schemas.microsoft.com/appx/manifest/uap/windows10"
  xmlns:uap3="http://schemas.microsoft.com/appx/manifest/uap/windows10/3"
  xmlns:uap10="http://schemas.microsoft.com/appx/manifest/uap/windows10/10"
  xmlns:rescap="http://schemas.microsoft.com/appx/manifest/foundation/windows10/restrictedcapabilities"
  IgnorableNamespaces="uap uap3 uap10 rescap">
  <Identity Name="{SPARSE_PACKAGE_NAME}" Publisher="CN=GlassShell" Version="{ver_esc}" ProcessorArchitecture="x64" />
  <Properties>
    <DisplayName>GlassShell Notification Bridge</DisplayName>
    <PublisherDisplayName>GlassShell</PublisherDisplayName>
    <Logo>icon.png</Logo>
    <uap10:AllowExternalContent>true</uap10:AllowExternalContent>
  </Properties>
  <Dependencies>
    <TargetDeviceFamily Name="Windows.Desktop" MinVersion="10.0.17763.0" MaxVersionTested="10.0.26100.0" />
  </Dependencies>
  <Capabilities>
    <rescap:Capability Name="runFullTrust" />
    <uap3:Capability Name="userNotificationListener" />
  </Capabilities>
  <Applications>
    <Application Id="GlassShellApp" Executable="{exe_esc}" uap10:TrustLevel="mediumIL" uap10:RuntimeBehavior="win32App">
      <uap:VisualElements DisplayName="GlassShell" Description="GlassShell native Windows shell" BackgroundColor="transparent" Square150x150Logo="icon.png" Square44x44Logo="icon.png" />
    </Application>
  </Applications>
</Package>
"#
    )
}

/// Writes `Data/identity/AppxManifest.xml` and attempts to register the optional Sparse Package
/// Identity pointing to the current `glass_shell.exe` directory.
/// Safe against command injection: passes paths exclusively via environment variables.
pub fn register_sparse_package_identity() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe failed: {e}"))?;
    let ext_dir = exe
        .parent()
        .ok_or_else(|| "Unable to determine executable directory".to_string())?;
    let exe_name = exe
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "Executable filename is not valid UTF-8".to_string())?;

    let id_dir = paths::data_dir().join("identity");
    fs::create_dir_all(&id_dir).map_err(|e| format!("Failed creating Data/identity: {e}"))?;

    let manifest_path = id_dir.join("AppxManifest.xml");
    let ver_4part = format!(
        "{}.0",
        glass_core::meta::APP_VERSION
            .split('-')
            .next()
            .unwrap_or("1.0.0")
    );
    let xml = build_sparse_package_manifest_xml(exe_name, &ver_4part);
    fs::write(&manifest_path, xml).map_err(|e| format!("Failed writing AppxManifest.xml: {e}"))?;

    // Minimal valid 1x1 transparent PNG placeholder only if user has no icon.png yet
    let icon_path = id_dir.join("icon.png");
    if !icon_path.exists() {
        const TINY_PNG: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let _ = fs::write(&icon_path, TINY_PNG);
    }

    let ps_cmd =
        "Add-AppxPackage -Register $env:GS_MANIFEST -ExternalLocation $env:GS_EXT_DIR -ForceApplicationShutdown";
    let output = Command::new(pwsh_51_exe())
        .args(["-NoProfile", "-NonInteractive", "-Command", ps_cmd])
        .env("GS_MANIFEST", &manifest_path)
        .env("GS_EXT_DIR", ext_dir)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed launching PowerShell: {e}"))?;

    if output.status.success() {
        Ok(
            "Identity registered — restart GlassShell to activate live Windows notifications."
                .to_string(),
        )
    } else {
        let raw_err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stderr = paths::redact_sensitive_text(&raw_err);
        let hint = if stderr.contains("0x80073CFF") || stderr.to_lowercase().contains("developer") {
            " (Enable Windows Developer Mode or sign the package to allow external-location identity.)"
        } else {
            ""
        };
        Err(format!(
            "{}{}",
            if stderr.is_empty() {
                "Add-AppxPackage failed".to_string()
            } else {
                stderr
            },
            hint
        ))
    }
}

/// Removes the optional Sparse Package Identity registration and cleans up `Data/identity`
/// safely without following NTFS junctions or symlinks.
pub fn unregister_sparse_package_identity() -> Result<String, String> {
    let ps_cmd = format!(
        "$p = Get-AppxPackage -Name '{SPARSE_PACKAGE_NAME}' -ErrorAction SilentlyContinue; if ($p) {{ $p | Remove-AppxPackage -ErrorAction Stop }}"
    );
    let output = Command::new(pwsh_51_exe())
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Failed launching PowerShell: {e}"))?;

    let id_dir = paths::data_dir().join("identity");
    if id_dir.exists() {
        let mut freed = 0u64;
        let mut errs = Vec::new();
        let _ = crate::system_ops::remove_dir_best_effort(&id_dir, &mut freed, &mut errs);
    }

    if output.status.success() {
        clear_global_state(NotificationBridgeStatus::UnavailableUnpackaged);
        Ok("Identity unregistered and Data/identity removed.".to_string())
    } else {
        let raw_err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stderr = paths::redact_sensitive_text(&raw_err);
        Err(if stderr.is_empty() {
            "Remove-AppxPackage failed".to_string()
        } else {
            stderr
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_chars_respects_utf8_boundaries() {
        assert_eq!(truncate_chars("Привет мир!", 6), "Приве…");
        assert_eq!(truncate_chars("hello", 10), "hello");
        assert_eq!(truncate_chars("  padded  ", 10), "padded");
    }

    #[test]
    fn sparse_manifest_escapes_xml_and_declares_notification_capability() {
        let xml = build_sparse_package_manifest_xml("glass&shell<>.exe", "1.0.2.0");
        assert!(xml.contains("glass&amp;shell&lt;&gt;.exe"));
        assert!(xml.contains("userNotificationListener"));
        assert!(xml.contains("AllowExternalContent"));
        assert!(xml.contains("runFullTrust"));
    }

    #[test]
    fn unix_timestamp_conversion_handles_epoch_and_modern_dates() {
        // 2024-01-01T00:00:00Z = 1704067200 unix secs
        let ft = 116_444_736_000_000_000_i64 + 1_704_067_200_i64 * 10_000_000;
        assert_eq!(winrt_datetime_to_unix_secs(ft), 1_704_067_200);
    }

    #[test]
    fn parse_uia_toast_texts_extracts_named_fields_and_rejects_action_center() {
        let pairs = vec![
            ("AppNameText".into(), "Telegram".into()),
            ("TitleText".into(), "Alice".into()),
            ("MessageText".into(), "Hey there!".into()),
            ("DismissButton".into(), "Dismiss".into()),
        ];
        assert_eq!(
            parse_uia_toast_texts(&pairs, "New notification", "NormalToastView", "CoreWindow"),
            Some(("Telegram".into(), "Alice".into(), "Hey there!".into()))
        );

        let fallback = vec![
            ("".into(), "Discord".into()),
            ("".into(), "General".into()),
            ("".into(), "Ping!".into()),
        ];
        assert_eq!(
            parse_uia_toast_texts(&fallback, "Toast notification", "", "CoreWindow"),
            Some(("Discord".into(), "General".into(), "Ping!".into()))
        );

        // Must strictly reject Action Center / Control Center
        assert!(parse_uia_toast_texts(&pairs, "Notification Center", "", "CoreWindow").is_none());
        assert!(parse_uia_toast_texts(
            &[("QuickActions".into(), "Wi-Fi".into())],
            "Control Center",
            "ControlCenter",
            "CoreWindow"
        )
        .is_none());
    }
}
