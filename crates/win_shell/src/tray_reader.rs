use crate::icons::{extract_icon_from_hicon, extract_icon_from_path};
use crate::microphone::{OwnedEventHandle, OwnedRegKey};
use crate::taskbar::find_real_explorer_tray_hwnd;
use glass_core::logging::log_msg;
use glass_core::LogLevel;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegNotifyChangeKeyValue, RegOpenKeyExW, RegQueryValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_NOTIFY, KEY_READ, REG_DWORD, REG_EXPAND_SZ, REG_NOTIFY_CHANGE_LAST_SET,
    REG_NOTIFY_CHANGE_NAME, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, INFINITE, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{
    NIF_GUID, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_STATE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NIM_SETFOCUS, NIM_SETVERSION, NIS_HIDDEN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, EnumWindows, FindWindowExW, FindWindowW, GetMessageW,
    GetWindowThreadProcessId, IsWindow, KillTimer, MsgWaitForMultipleObjectsEx, PeekMessageW,
    PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SendMessageTimeoutW,
    SendNotifyMessageW, SetForegroundWindow, SetTimer, SetWindowPos, TranslateMessage, ASFW_ANY,
    CS_DBLCLKS, EVENT_SYSTEM_FOREGROUND, HMENU, HWND_BROADCAST, HWND_MESSAGE, HWND_TOPMOST, MSG,
    MSGFLT_ALLOW, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, SMTO_ABORTIFHUNG, SMTO_NORMAL,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WINEVENT_OUTOFCONTEXT, WM_APP, WM_CLOSE,
    WM_CONTEXTMENU, WM_COPYDATA, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_SYSCOMMAND, WM_TIMER, WM_USER, WNDCLASSEXW, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

const SHELL_TRAY_SIGNATURE: u32 = 0x3475_3423;
const SH_TRAY_NOTIFYICON: usize = 1;
const SH_TRAY_GETRECT: usize = 3;
const NIN_SELECT: u32 = WM_USER;
const NIN_POPUPOPEN: u32 = WM_USER + 6;
const NIN_POPUPCLOSE: u32 = WM_USER + 7;
const TIMER_TRAY_MAINT_ID: usize = 71;
const TIMER_BROADCAST_RETRY_ID: usize = 72;
const TIMER_BROADCAST_RETRY2_ID: usize = 73;
const TIMER_PLACE_CHECK_ID: usize = 74;
/// Explorer raises its own taskbar a moment after the active window changes, not at once.
const PLACE_CHECK_MS: u32 = 25;
const PLACE_CHECKS: u32 = 20;
/// All apps are asked to add their icons again at most this often.
const ASK_ALL_EVERY: Duration = Duration::from_secs(60);
const WM_APP_TRAY_SYNC_TIMER: u32 = WM_APP + 1;
/// Hard upper bound on tracked tray icons and icon rects to keep memory & pruning O(1).
pub const MAX_TRAY_ICONS: usize = 128;

static TRAY_MAINT_INTERVAL_MS: AtomicU32 = AtomicU32::new(3000);
static TRAY_READER_SUSPENDED: AtomicBool = AtomicBool::new(false);
/// The TopBar is the only place that shows the mirrored icons: while it is off, nothing polls.
static TRAY_BAR_OFF: AtomicBool = AtomicBool::new(false);
static TRAY_HOST_HWND: AtomicIsize = AtomicIsize::new(0);

/// Keeps the maintenance period sane without cutting the performance profiles' 15–30 s down.
fn clamp_tray_maint_interval_ms(ms: u32) -> u32 {
    ms.clamp(1_000, 60_000)
}

pub fn set_tray_maint_interval_ms(ms: u32) {
    let clamped = clamp_tray_maint_interval_ms(ms);
    let prev = TRAY_MAINT_INTERVAL_MS.swap(clamped, Ordering::Relaxed);
    if prev != clamped && !tray_maint_paused() {
        let raw = TRAY_HOST_HWND.load(Ordering::Acquire);
        if raw != 0 {
            unsafe {
                let h = HWND(raw as *mut _);
                if IsWindow(h).as_bool() {
                    let _ = PostMessageW(h, WM_APP_TRAY_SYNC_TIMER, WPARAM(0), LPARAM(0));
                }
            }
        }
    }
}

/// Suspends or resumes background `TIMER_TRAY_MAINT_ID` polling (e.g. during session lock or display-off)
/// so the tray proxy performs zero periodic timer/Z-order churn while the user is away.
pub fn set_tray_reader_suspended(paused: bool) {
    set_tray_pause_flag(&TRAY_READER_SUSPENDED, paused);
}

/// Stops the maintenance timer while the TopBar is turned off, and restarts it with the bar.
pub fn set_tray_reader_bar_enabled(enabled: bool) {
    set_tray_pause_flag(&TRAY_BAR_OFF, !enabled);
}

fn tray_maint_paused() -> bool {
    TRAY_READER_SUSPENDED.load(Ordering::Acquire) || TRAY_BAR_OFF.load(Ordering::Acquire)
}

fn set_tray_pause_flag(flag: &AtomicBool, paused: bool) {
    let prev = flag.swap(paused, Ordering::AcqRel);
    if prev != paused {
        let raw = TRAY_HOST_HWND.load(Ordering::Acquire);
        if raw != 0 {
            unsafe {
                let h = HWND(raw as *mut _);
                if IsWindow(h).as_bool() {
                    let _ = PostMessageW(h, WM_APP_TRAY_SYNC_TIMER, WPARAM(0), LPARAM(0));
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TrayIconKey {
    pub hwnd: isize,
    pub uid: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayMouseEvent {
    LeftDown,
    LeftUp,
    LeftDoubleClick,
    RightDown,
    RightUp,
    MiddleDown,
    MiddleUp,
    Move,
    /// The pointer came to the icon or left it: apps with a tooltip of their own show and hide it.
    HoverStart,
    HoverEnd,
}

#[derive(Debug, Clone)]
pub struct TrayAppIcon {
    pub key: TrayIconKey,
    pub stable_id: String,
    pub guid: Option<[u8; 16]>,
    pub callback_message: u32,
    pub version: u32,
    pub tooltip: String,
    pub name: String,
    pub exe_path: String,
    pub pid: u32,
    pub is_promoted: bool,
    pub is_hidden: bool,
    /// The app sent `NIM_ADD`, the only message that always tells where clicks go.
    pub is_registered: bool,
    /// `NIF_SHOWTIP`: the app wants the usual tooltip, although it knows version 4.
    pub shows_standard_tip: bool,
    pub icon_revision: u64,
    pub icon_rgba: Option<Arc<(u32, u32, Vec<u8>)>>,
}

impl PartialEq for TrayAppIcon {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
            && self.stable_id == other.stable_id
            && self.guid == other.guid
            && self.callback_message == other.callback_message
            && self.version == other.version
            && self.tooltip == other.tooltip
            && self.name == other.name
            && self.exe_path == other.exe_path
            && self.pid == other.pid
            && self.is_promoted == other.is_promoted
            && self.is_hidden == other.is_hidden
            && self.is_registered == other.is_registered
            && self.shows_standard_tip == other.shows_standard_tip
            && self.icon_revision == other.icon_revision
            && self.icon_rgba.is_some() == other.icon_rgba.is_some()
    }
}

impl Eq for TrayAppIcon {}

impl TrayAppIcon {
    /// As in Windows: a version 4 icon without `NIF_SHOWTIP` draws its own tooltip.
    pub fn draws_own_tip(&self) -> bool {
        self.version >= 4 && !self.shows_standard_tip
    }
}

struct PromotedSettings {
    by_guid: HashMap<String, bool>,
    by_exe_lower: HashMap<String, bool>,
}

struct TraySharedState {
    icons: Vec<TrayAppIcon>,
    icon_rects: HashMap<TrayIconKey, [i32; 4]>,
    chevron_rect: [i32; 4],
    pin_overrides: HashMap<String, bool>,
    win11_promoted: PromotedSettings,
    next_revision: u64,
    notify_hwnd: isize,
    notify_msg: u32,
    explorer_tray_hwnd: isize,
    wm_taskbar_created: u32,
}

impl TraySharedState {
    fn notify_ui(&self) {
        if self.notify_hwnd != 0 && self.notify_msg != 0 {
            unsafe {
                let _ = PostMessageW(
                    HWND(self.notify_hwnd as *mut _),
                    self.notify_msg,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    fn resolve_promoted(&self, stable_id: &str, guid: Option<[u8; 16]>, exe_path: &str) -> bool {
        if let Some(&pinned) = self.pin_overrides.get(stable_id) {
            return pinned;
        }
        if let Some(g) = guid {
            let gstr = format_guid_lower(&g);
            if let Some(&p) = self.win11_promoted.by_guid.get(&gstr) {
                return p;
            }
        }
        if let Some(file_lower) = extract_exe_filename_lower(exe_path) {
            if let Some(&p) = self.win11_promoted.by_exe_lower.get(&file_lower) {
                return p;
            }
        }
        false
    }

    /// Decides again which icons stand in the bar, and redraws it if that changed anything.
    fn resolve_all_promoted(&mut self) {
        let resolved: Vec<bool> = self
            .icons
            .iter()
            .map(|it| self.resolve_promoted(&it.stable_id, it.guid, &it.exe_path))
            .collect();
        let mut changed = false;
        for (it, promoted) in self.icons.iter_mut().zip(resolved) {
            changed |= it.is_promoted != promoted;
            it.is_promoted = promoted;
        }
        if changed {
            self.notify_ui();
        }
    }

    fn find_icon_index(&self, key: TrayIconKey, guid: Option<[u8; 16]>) -> Option<usize> {
        if let Some(g) = guid {
            if g != [0u8; 16] {
                if let Some(pos) = self.icons.iter().position(|it| it.guid == Some(g)) {
                    return Some(pos);
                }
            }
        }
        self.icons.iter().position(|it| it.key == key)
    }

    fn find_rect(&self, hwnd: isize, uid: u32, guid: Option<[u8; 16]>) -> Option<[i32; 4]> {
        let key = TrayIconKey { hwnd, uid };
        if let Some(&r) = self.icon_rects.get(&key) {
            return Some(r);
        }
        if let Some(g) = guid {
            if g != [0u8; 16] {
                if let Some(it) = self.icons.iter().find(|it| it.guid == Some(g)) {
                    if let Some(&r) = self.icon_rects.get(&it.key) {
                        return Some(r);
                    }
                }
            }
        }
        if self.chevron_rect != [0, 0, 0, 0] {
            return Some(self.chevron_rect);
        }
        None
    }
}

/// Real Windows 10/11 System Tray host (`Shell_TrayWnd` + `TrayNotifyWnd`).
///
/// Intercepts native `Shell_NotifyIconW` (`WM_COPYDATA`) calls directly from every running app,
/// extracts live `HICON` bitmaps and `szTip` tooltips, answers `Shell_NotifyIconGetRect`,
/// forwards everything cleanly to Explorer's real `Shell_TrayWnd` so Windows stays 100% in sync,
/// and dispatches genuine Win32 mouse/context-menu callbacks (`WM_LBUTTON*`, `WM_RBUTTON*`,
/// `WM_MBUTTON*`, `NIN_SELECT`, `WM_CONTEXTMENU`) directly to each application's tray window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TrayHostLifecycle {
    Starting,
    Running(isize),
    Exited,
}

struct TrayExitGuard(Arc<(Mutex<TrayHostLifecycle>, Condvar)>);

impl Drop for TrayExitGuard {
    fn drop(&mut self) {
        if let Ok(mut st) = self.0 .0.lock() {
            *st = TrayHostLifecycle::Exited;
            self.0 .1.notify_all();
        }
    }
}

/// Same lock order as the tray worker and `Drop`: cancel is published under the lifecycle mutex,
/// so a worker can never miss the stop request at start.
fn request_tray_host_stop(lifecycle: &(Mutex<TrayHostLifecycle>, Condvar), cancel: &AtomicBool) {
    let Ok(st) = lifecycle.0.lock() else {
        cancel.store(true, Ordering::SeqCst);
        return;
    };
    cancel.store(true, Ordering::SeqCst);
    lifecycle.1.notify_all();
    drop(st);
}

/// Stops the tray host: signals the worker, waits for startup, closes the proxy window and
/// joins it when the worker acknowledges the close within a short grace.
fn stop_tray_host(
    startup_cancel: &AtomicBool,
    lifecycle: &(Mutex<TrayHostLifecycle>, Condvar),
    host_hwnd: &AtomicIsize,
    worker: &mut Option<JoinHandle<()>>,
) {
    // Recording `startup_cancel` under the lifecycle lock closes the start/finish race:
    // a worker observes the flag before publishing Running, or after it.
    request_tray_host_stop(lifecycle, startup_cancel);

    let observed = lifecycle
        .0
        .lock()
        .map(|g| *g)
        .unwrap_or(TrayHostLifecycle::Exited);

    let hwnd_val = match observed {
        TrayHostLifecycle::Running(h) if h != 0 => h,
        _ => host_hwnd.swap(0, Ordering::SeqCst),
    };

    let mut can_join = matches!(observed, TrayHostLifecycle::Exited);
    if hwnd_val != 0 {
        // SAFETY: async `WM_CLOSE` to our own tray host window; no lock is held here.
        let posted = unsafe {
            PostMessageW(HWND(hwnd_val as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok()
        };
        let alive = unsafe { IsWindow(HWND(hwnd_val as *mut _)).as_bool() };
        if posted || !alive {
            can_join = true;
        }
    } else if matches!(observed, TrayHostLifecycle::Running(0))
        || matches!(observed, TrayHostLifecycle::Exited)
    {
        can_join = true;
    }

    if !can_join {
        // Give the worker a short grace to acknowledge the close, bounded so `suspend`/`Drop`
        // on the UI thread cannot hang if the worker is stuck in a system call.
        if let Ok(guard) = lifecycle.0.lock() {
            let res = lifecycle
                .1
                .wait_timeout_while(guard, Duration::from_secs(2), |st| {
                    matches!(*st, TrayHostLifecycle::Starting)
                });
            can_join = res.map(|(g, _)| *g).unwrap_or(TrayHostLifecycle::Starting)
                == TrayHostLifecycle::Exited;
        }
    }

    if let Some(handle) = worker.take() {
        if can_join {
            if let Err(e) = handle.join() {
                log_msg(
                    LogLevel::Warn,
                    "tray",
                    &format!("tray host worker panicked: {e:?}"),
                );
            }
        } else {
            // The worker has not acknowledged the close within the wait. Do not block the UI
            // thread longer; it was asked to exit and its join handle is released.
            log_msg(
                LogLevel::Warn,
                "tray",
                "tray host did not acknowledge close; the thread finishes on its own",
            );
            drop(handle);
        }
    }
}

fn spawn_tray_host_worker(
    shared: &Arc<Mutex<TraySharedState>>,
    host_hwnd: &Arc<AtomicIsize>,
    startup_cancel: &Arc<AtomicBool>,
    lifecycle: &Arc<(Mutex<TrayHostLifecycle>, Condvar)>,
) -> Option<JoinHandle<()>> {
    let shared_bg = Arc::clone(shared);
    let host_bg = Arc::clone(host_hwnd);
    let cancel_bg = Arc::clone(startup_cancel);
    let lifecycle_bg = Arc::clone(lifecycle);
    let worker = thread::Builder::new()
        .name("glass-tray-host".into())
        .spawn(move || run_tray_host_thread(shared_bg, host_bg, cancel_bg, lifecycle_bg))
        .map_err(|e| {
            log_msg(
                LogLevel::Warn,
                "tray",
                &format!("tray host worker could not start: {e}"),
            );
            e
        })
        .ok();
    if worker.is_none() {
        if let Ok(mut st) = lifecycle.0.lock() {
            *st = TrayHostLifecycle::Exited;
            lifecycle.1.notify_all();
        }
    }
    worker
}

pub struct SystemTrayMirror {
    shared: Arc<Mutex<TraySharedState>>,
    host_hwnd: Arc<AtomicIsize>,
    startup_cancel: Arc<AtomicBool>,
    lifecycle: Arc<(Mutex<TrayHostLifecycle>, Condvar)>,
    worker: std::sync::Mutex<Option<JoinHandle<()>>>,
    suspended: AtomicBool,
    stopped: AtomicBool,
}

impl SystemTrayMirror {
    pub fn start(
        notify_hwnd: isize,
        notify_msg: u32,
        pin_overrides: HashMap<String, bool>,
    ) -> Self {
        let explorer_hwnd = find_real_explorer_tray_hwnd()
            .map(|h| h.0 as isize)
            .unwrap_or(0);
        let win11_promoted = read_win11_promoted_settings();
        let wm_taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };

        let shared = Arc::new(Mutex::new(TraySharedState {
            icons: Vec::new(),
            icon_rects: HashMap::new(),
            chevron_rect: [0, 0, 0, 0],
            pin_overrides,
            win11_promoted,
            next_revision: 1,
            notify_hwnd,
            notify_msg,
            explorer_tray_hwnd: explorer_hwnd,
            wm_taskbar_created,
        }));
        let host_hwnd = Arc::new(AtomicIsize::new(0));
        let startup_cancel = Arc::new(AtomicBool::new(false));
        let lifecycle = Arc::new((Mutex::new(TrayHostLifecycle::Starting), Condvar::new()));

        let worker = spawn_tray_host_worker(&shared, &host_hwnd, &startup_cancel, &lifecycle);

        Self {
            shared,
            host_hwnd,
            startup_cancel,
            lifecycle,
            worker: std::sync::Mutex::new(worker),
            suspended: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
        }
    }

    /// Stops and joins the tray host worker and tears down its hidden proxy window.
    /// Idempotent; shared across bars through `Rc`.
    pub fn suspend(&self) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        if self.suspended.swap(true, Ordering::AcqRel) {
            return;
        }
        let mut worker = match self.worker.lock() {
            Ok(w) => w,
            Err(_) => {
                log_msg(LogLevel::Warn, "tray", "tray host lock is poisoned");
                return;
            }
        };
        stop_tray_host(
            &self.startup_cancel,
            &self.lifecycle,
            &self.host_hwnd,
            &mut worker,
        );
        // The snapshot is stale without a host: the icons vanish until the host is back.
        if let Ok(mut g) = self.shared.lock() {
            let had_icons = !g.icons.is_empty();
            g.icons.clear();
            g.icon_rects.clear();
            g.chevron_rect = [0, 0, 0, 0];
            if had_icons {
                g.notify_ui();
            }
        }
    }

    /// Starts a fresh tray host worker if one was suspended. Idempotent.
    pub fn resume(&self) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        if !self.suspended.swap(false, Ordering::AcqRel) {
            return;
        }
        let Ok(mut worker) = self.worker.lock() else {
            log_msg(LogLevel::Warn, "tray", "tray host lock is poisoned");
            return;
        };
        if worker.is_some() {
            return;
        }
        // The old thread is gone: reset the start gate for the new worker.
        match self.lifecycle.0.lock() {
            Ok(mut st) => {
                *st = TrayHostLifecycle::Starting;
                self.startup_cancel.store(false, Ordering::SeqCst);
            }
            Err(_) => {
                log_msg(
                    LogLevel::Warn,
                    "tray",
                    "tray host lifecycle lock is poisoned",
                );
                return;
            }
        }
        *worker = spawn_tray_host_worker(
            &self.shared,
            &self.host_hwnd,
            &self.startup_cancel,
            &self.lifecycle,
        );
    }

    pub fn request_refresh(&self) {
        // Live event-driven via WM_COPYDATA; also prune any dead windows opportunistically.
        self.prune_dead_icons();
    }

    /// Returns all currently visible (non-`NIS_HIDDEN`) live tray icons.
    pub fn snapshot(&self) -> Vec<TrayAppIcon> {
        self.shared
            .lock()
            .map(|g| g.icons.iter().filter(|it| !it.is_hidden).cloned().collect())
            .unwrap_or_default()
    }

    /// Updates user pin/unpin overrides from config.
    pub fn set_pin_overrides(&self, overrides: HashMap<String, bool>) {
        if let Ok(mut g) = self.shared.lock() {
            g.pin_overrides = overrides;
            g.resolve_all_promoted();
        }
    }

    /// Sets promoted (pinned to TopBar vs in `^` overflow) state for a tray icon and returns
    /// `(stable_id, new_is_promoted)` so the caller can persist it in `AppConfig`.
    pub fn set_icon_promoted(&self, key: TrayIconKey, promoted: bool) -> Option<(String, bool)> {
        let mut g = self.shared.lock().ok()?;
        let pos = g.icons.iter().position(|it| it.key == key)?;
        let stable_id = g.icons[pos].stable_id.clone();
        g.icons[pos].is_promoted = promoted;
        g.pin_overrides.insert(stable_id.clone(), promoted);
        g.notify_ui();
        Some((stable_id, promoted))
    }

    /// Updates the exact on-screen pixel rects of rendered tray icons and the `^` chevron
    /// so `Shell_NotifyIconGetRect` anchors app popups directly beneath their icon.
    pub fn update_icon_rects(&self, rects: &[(TrayIconKey, [i32; 4])], chevron_rect: [i32; 4]) {
        if let Ok(mut g) = self.shared.lock() {
            if chevron_rect != [0, 0, 0, 0] {
                g.chevron_rect = chevron_rect;
            }
            for &(k, r) in rects {
                g.icon_rects.insert(k, r);
            }
        }
    }

    /// Updates a single icon's screen rect right before dispatching a click from the overflow grid.
    pub fn set_single_icon_rect(&self, key: TrayIconKey, rect: [i32; 4]) {
        if let Ok(mut g) = self.shared.lock() {
            g.icon_rects.insert(key, rect);
        }
    }

    /// Dispatches a genuine Windows system tray mouse event (`WM_LBUTTON*`, `WM_RBUTTON*`,
    /// `WM_MBUTTON*`, `NIN_SELECT`, `WM_CONTEXTMENU`) directly to the application's tray window.
    pub fn dispatch_mouse_event(
        &self,
        key: TrayIconKey,
        event: TrayMouseEvent,
        screen_x: i32,
        screen_y: i32,
    ) {
        let target = {
            let Ok(g) = self.shared.lock() else { return };
            g.icons.iter().find(|it| it.key == key).map(|it| {
                (
                    it.key.hwnd,
                    it.key.uid,
                    it.callback_message,
                    it.version,
                    it.pid,
                    it.draws_own_tip(),
                )
            })
        };
        let Some((hwnd_raw, uid, cb_msg, version, pid, own_tip)) = target else {
            return;
        };
        let hover = matches!(
            event,
            TrayMouseEvent::Move | TrayMouseEvent::HoverStart | TrayMouseEvent::HoverEnd
        );
        if hwnd_raw == 0 || (hover && cb_msg == 0) {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        if cb_msg == 0 {
            log_msg(
                LogLevel::Warn,
                "tray",
                &format!("pid {pid} icon has no callback yet, asking again"),
            );
            let wm_tc = self.shared.lock().map(|g| g.wm_taskbar_created);
            ask_to_register_again(hwnd, wm_tc.unwrap_or(0));
            return;
        }
        unsafe {
            if !IsWindow(hwnd).as_bool() {
                self.prune_dead_icons();
                return;
            }
            // Grant foreground activation permission so the app can raise its window or TrackPopupMenu.
            if !hover {
                let _ = AllowSetForegroundWindow(if pid != 0 { pid } else { ASFW_ANY });
            }
            // On right-click release, activate the tray owner window just like Explorer does, so
            // TrackPopupMenu appears cleanly on top and auto-dismisses when clicking elsewhere.
            if matches!(event, TrayMouseEvent::RightUp) {
                let _ = SetForegroundWindow(hwnd);
            }

            let post_event = |msg_id: u32| {
                let (wp, lp) = pack_tray_callback_params(uid, version, msg_id, screen_x, screen_y);
                let sent = PostMessageW(hwnd, cb_msg, WPARAM(wp), LPARAM(lp));
                // An app that runs as administrator may refuse them: a line per mouse move would
                // fill the log.
                if let Some(e) = sent.err().filter(|_| !hover) {
                    log_msg(
                        LogLevel::Warn,
                        "tray",
                        &format!("click not delivered to pid {pid}: {e}"),
                    );
                }
            };

            match event {
                TrayMouseEvent::LeftDown => post_event(WM_LBUTTONDOWN),
                TrayMouseEvent::LeftUp => {
                    post_event(WM_LBUTTONUP);
                    if version >= 3 {
                        post_event(NIN_SELECT);
                    }
                }
                TrayMouseEvent::LeftDoubleClick => post_event(WM_LBUTTONDBLCLK),
                TrayMouseEvent::RightDown => post_event(WM_RBUTTONDOWN),
                TrayMouseEvent::RightUp => {
                    post_event(WM_RBUTTONUP);
                    if version >= 3 {
                        post_event(WM_CONTEXTMENU);
                    }
                }
                TrayMouseEvent::MiddleDown => post_event(WM_MBUTTONDOWN),
                TrayMouseEvent::MiddleUp => post_event(WM_MBUTTONUP),
                TrayMouseEvent::Move => post_event(WM_MOUSEMOVE),
                TrayMouseEvent::HoverStart if own_tip => post_event(NIN_POPUPOPEN),
                TrayMouseEvent::HoverEnd if own_tip => post_event(NIN_POPUPCLOSE),
                TrayMouseEvent::HoverStart | TrayMouseEvent::HoverEnd => {}
            }
        }
    }

    /// Dispatches a complete native Windows right-click (`RightDown` + `RightUp` + `WM_CONTEXTMENU`),
    /// used after closing the `^` overflow popup so the app's native context menu stays open cleanly.
    pub fn dispatch_right_click_sequence(
        &self,
        key: TrayIconKey,
        screen_x: i32,
        screen_y: i32,
        icon_rect: [i32; 4],
    ) {
        if icon_rect != [0, 0, 0, 0] {
            self.set_single_icon_rect(key, icon_rect);
        }
        self.dispatch_mouse_event(key, TrayMouseEvent::RightDown, screen_x, screen_y);
        self.dispatch_mouse_event(key, TrayMouseEvent::RightUp, screen_x, screen_y);
    }

    fn prune_dead_icons(&self) {
        let Ok(mut g) = self.shared.lock() else {
            return;
        };
        let before = g.icons.len();
        unsafe {
            g.icons
                .retain(|it| IsWindow(HWND(it.key.hwnd as *mut _)).as_bool());
        }
        if g.icons.len() != before {
            let alive_keys: std::collections::HashSet<TrayIconKey> =
                g.icons.iter().map(|it| it.key).collect();
            g.icon_rects.retain(|k, _| alive_keys.contains(k));
            g.notify_ui();
        }
    }
}

impl Drop for SystemTrayMirror {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        let mut worker = match self.worker.lock() {
            Ok(w) => w,
            Err(poisoned) => poisoned.into_inner(),
        };
        stop_tray_host(
            &self.startup_cancel,
            &self.lifecycle,
            &self.host_hwnd,
            &mut worker,
        );
    }
}

/// Packs `(wParam, lParam)` for a tray icon's `uCallbackMessage` following MSDN's exact
/// `NOTIFYICON_VERSION_4` vs legacy v0/v3 specification.
pub fn pack_tray_callback_params(
    uid: u32,
    version: u32,
    msg_id: u32,
    screen_x: i32,
    screen_y: i32,
) -> (usize, isize) {
    if version >= 4 {
        let wp = (screen_x as u16 as usize) | ((screen_y as u16 as usize) << 16);
        let lp = ((msg_id as u16 as u32) | ((uid as u16 as u32) << 16)) as isize;
        (wp, lp)
    } else {
        (uid as usize, msg_id as isize)
    }
}

/// Packs `(x, y)` into `MAKELONG(x, y)` as returned by `Shell_TrayWnd` for `Shell_NotifyIconGetRect`.
pub fn pack_tray_point_lresult(x: i32, y: i32) -> isize {
    ((x as u16 as u32) | ((y as u16 as u32) << 16)) as i32 as isize
}

/// Sign-extends a 32-bit Win32 kernel handle (`HWND`/`HICON`) serialized in `NOTIFYICONDATA32`
/// into a 64-bit `isize`.
#[inline]
pub fn sign_extend_win32_handle(raw: u32) -> isize {
    raw as i32 as isize
}

/// Parsed fields from an incoming `WM_COPYDATA` (`dwData == 1`) `SHELLTRAYDATA` packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedShellTrayPacket {
    pub message: u32,
    pub cb_size: u32,
    pub hwnd: isize,
    pub uid: u32,
    pub flags: u32,
    pub callback_message: u32,
    pub hicon: isize,
    pub tooltip: String,
    pub state: u32,
    pub state_mask: u32,
    pub version: u32,
    pub guid: Option<[u8; 16]>,
}

fn read_u32_le(bytes: &[u8], off: usize) -> Option<u32> {
    let slice = bytes.get(off..off + 4)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_utf16_z(bytes: &[u8], off: usize, max_chars: usize) -> String {
    let mut units = Vec::with_capacity(max_chars.min(128));
    for i in 0..max_chars {
        let bo = off + i * 2;
        if bo + 2 > bytes.len() {
            break;
        }
        let u = u16::from_le_bytes([bytes[bo], bytes[bo + 1]]);
        if u == 0 {
            break;
        }
        units.push(u);
    }
    String::from_utf16_lossy(&units)
}

/// Safely parses a raw `SHELLTRAYDATA` byte slice (`WM_COPYDATA` with `dwData == 1`),
/// validating the `0x34753423` magic signature and bounds-checking every V1/V2/V3/V4 field.
pub fn parse_shell_tray_packet(bytes: &[u8]) -> Option<ParsedShellTrayPacket> {
    // Header (8 bytes) + minimum NOTIFYICONDATA32 prefix (24 bytes: cbSize..hIcon)
    if bytes.len() < 32 {
        return None;
    }
    let sig = read_u32_le(bytes, 0)?;
    if sig != SHELL_TRAY_SIGNATURE {
        return None;
    }
    let message = read_u32_le(bytes, 4)?;
    let nid = &bytes[8..];

    let cb_size = read_u32_le(nid, 0)?;
    let hwnd = sign_extend_win32_handle(read_u32_le(nid, 4)?);
    let uid = read_u32_le(nid, 8)?;
    let flags = read_u32_le(nid, 12)?;
    let callback_message = read_u32_le(nid, 16)?;
    let hicon = sign_extend_win32_handle(read_u32_le(nid, 20)?);

    // V1 had 64 WCHARs (cbSize == 152), V2+ has 128 WCHARs (cbSize >= 936)
    let tip_max = if cb_size <= 152 { 64 } else { 128 };
    let tooltip = read_utf16_z(nid, 24, tip_max);

    let (state, state_mask, version) = if nid.len() >= 804 && cb_size >= 804 {
        (
            read_u32_le(nid, 280).unwrap_or(0),
            read_u32_le(nid, 284).unwrap_or(0),
            read_u32_le(nid, 800).unwrap_or(0),
        )
    } else {
        (0, 0, 0)
    };

    let guid = if nid.len() >= 952 && cb_size >= 952 {
        let mut g = [0u8; 16];
        g.copy_from_slice(&nid[936..952]);
        if g != [0u8; 16] {
            Some(g)
        } else {
            None
        }
    } else {
        None
    };

    Some(ParsedShellTrayPacket {
        message,
        cb_size,
        hwnd,
        uid,
        flags,
        callback_message,
        hicon,
        tooltip,
        state,
        state_mask,
        version,
        guid,
    })
}

/// Parsed fields from an incoming `WM_COPYDATA` (`dwData == 3`) `Shell_NotifyIconGetRect` packet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedGetRectPacket {
    pub command: u32,
    pub hwnd: isize,
    pub uid: u32,
    pub guid: Option<[u8; 16]>,
}

pub fn parse_get_rect_packet(bytes: &[u8]) -> Option<ParsedGetRectPacket> {
    if bytes.len() < 36 {
        return None;
    }
    let sig = read_u32_le(bytes, 0)?;
    if sig != SHELL_TRAY_SIGNATURE {
        return None;
    }
    let command = read_u32_le(bytes, 4)?;
    let hwnd = sign_extend_win32_handle(read_u32_le(bytes, 12)?);
    let uid = read_u32_le(bytes, 16)?;
    let mut g = [0u8; 16];
    g.copy_from_slice(&bytes[20..36]);
    let guid = if g != [0u8; 16] { Some(g) } else { None };
    Some(ParsedGetRectPacket {
        command,
        hwnd,
        uid,
        guid,
    })
}

fn format_guid_lower(g: &[u8; 16]) -> String {
    let d1 = u32::from_le_bytes([g[0], g[1], g[2], g[3]]);
    let d2 = u16::from_le_bytes([g[4], g[5]]);
    let d3 = u16::from_le_bytes([g[6], g[7]]);
    format!(
        "{{{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}}}",
        d1, d2, d3, g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15]
    )
}

fn build_stable_id(guid: Option<[u8; 16]>, exe_path: &str, uid: u32) -> String {
    if let Some(g) = guid {
        if g != [0u8; 16] {
            return format!("guid:{}", format_guid_lower(&g));
        }
    }
    if let Some(file_lower) = extract_exe_filename_lower(exe_path) {
        return format!("exe:{file_lower}#{uid}");
    }
    format!("uid:{uid}")
}

fn exe_path_for_pid(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok =
            QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut size);
        let _ = CloseHandle(h);
        if ok.is_ok() && size > 0 {
            Some(String::from_utf16_lossy(&buf[..size as usize]))
        } else {
            None
        }
    }
}

fn pretty_app_label(exe_path: &str, tooltip: &str) -> String {
    let tip = tooltip.trim();
    if !tip.is_empty() {
        let first_line = tip.lines().next().unwrap_or(tip).trim();
        if !first_line.is_empty() {
            return first_line.to_string();
        }
    }
    let stem = Path::new(exe_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("App");
    match stem.to_ascii_lowercase().as_str() {
        "telegram" => "Telegram".into(),
        "discord" => "Discord".into(),
        "steam" => "Steam".into(),
        "spotify" => "Spotify".into(),
        "antigravity" => "Antigravity".into(),
        "epicgameslauncher" => "Epic Games".into(),
        "onedrive" => "OneDrive".into(),
        "securityhealthsystray" => "Windows Security".into(),
        "qbittorrent" => "qBittorrent".into(),
        _ => stem.to_string(),
    }
}

/// Extracts lowercase `.exe` filename from a normal path or a KnownFolder `{GUID}\Subdir\app.exe` path.
pub fn extract_exe_filename_lower(raw_path: &str) -> Option<String> {
    let trimmed = raw_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    let file = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if file.ends_with(".exe") {
        Some(file)
    } else {
        None
    }
}

fn read_reg_string(hkey: HKEY, name: PCWSTR) -> Option<String> {
    unsafe {
        let mut vtype = REG_VALUE_TYPE(0);
        let mut size = 0u32;
        if RegQueryValueExW(hkey, name, None, Some(&mut vtype), None, Some(&mut size)).is_err()
            || size == 0
        {
            return None;
        }
        if vtype != REG_SZ && vtype != REG_EXPAND_SZ {
            return None;
        }
        let mut buf = vec![0u16; (size as usize / 2) + 1];
        if RegQueryValueExW(
            hkey,
            name,
            None,
            Some(&mut vtype),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        )
        .is_err()
        {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

fn read_reg_dword(hkey: HKEY, name: PCWSTR) -> Option<u32> {
    unsafe {
        let mut vtype = REG_VALUE_TYPE(0);
        let mut val = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        if RegQueryValueExW(
            hkey,
            name,
            None,
            Some(&mut vtype),
            Some(&mut val as *mut u32 as *mut u8),
            Some(&mut size),
        )
        .is_ok()
            && vtype == REG_DWORD
        {
            Some(val)
        } else {
            None
        }
    }
}

/// Reads Windows 11's native `HKCU\Control Panel\NotifyIconSettings` `IsPromoted` preferences
/// so pinned vs overflow icons match the user's real Windows taskbar settings out of the box.
fn read_win11_promoted_settings() -> PromotedSettings {
    let mut by_guid = HashMap::new();
    let mut by_exe_lower = HashMap::new();

    unsafe {
        let mut root = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\NotifyIconSettings"),
            0,
            KEY_READ,
            &mut root,
        )
        .is_err()
        {
            return PromotedSettings {
                by_guid,
                by_exe_lower,
            };
        }

        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 256];
            let mut name_len = name_buf.len() as u32;
            let res = RegEnumKeyExW(
                root,
                idx,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            );
            if res.is_err() {
                break;
            }
            idx += 1;
            if idx > 512 {
                break;
            }

            let mut sub = HKEY::default();
            if RegOpenKeyExW(root, PCWSTR(name_buf.as_ptr()), 0, KEY_READ, &mut sub).is_err() {
                continue;
            }
            let promoted = read_reg_dword(sub, w!("IsPromoted")).unwrap_or(0) != 0;
            let icon_guid = read_reg_string(sub, w!("IconGuid")).unwrap_or_default();
            let reg_exe = read_reg_string(sub, w!("ExecutablePath")).unwrap_or_default();
            let _ = RegCloseKey(sub);

            let g_clean = icon_guid.trim().to_ascii_lowercase();
            if !g_clean.is_empty() {
                by_guid.insert(g_clean, promoted);
            }
            if let Some(fl) = extract_exe_filename_lower(&reg_exe) {
                // If an exe has multiple entries, promote if any entry is promoted.
                let entry = by_exe_lower.entry(fl).or_insert(false);
                if promoted {
                    *entry = true;
                }
            }
        }
        let _ = RegCloseKey(root);
    }

    PromotedSettings {
        by_guid,
        by_exe_lower,
    }
}

/// Tells when Windows changed its list of tray icons, so an icon that the user turns on in the
/// Windows settings moves into the bar without a restart. Costs nothing between changes.
struct PromotedWatch {
    key: OwnedRegKey,
    changed: OwnedEventHandle,
}

impl PromotedWatch {
    fn start() -> Option<Self> {
        let mut key = HKEY::default();
        // Windows 10 has no such key.
        unsafe {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                w!("Control Panel\\NotifyIconSettings"),
                0,
                KEY_NOTIFY,
                &mut key,
            )
        }
        .ok()
        .ok()?;
        let watch = Self {
            key: OwnedRegKey(key),
            changed: OwnedEventHandle::create(false)?,
        };
        watch.arm();
        Some(watch)
    }

    fn arm(&self) {
        // SAFETY: both handles are owned by `self` and stay open as long as it does.
        let res = unsafe {
            RegNotifyChangeKeyValue(
                self.key.0,
                true,
                REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET,
                self.changed.raw(),
                true,
            )
        };
        if res.is_err() {
            log_msg(
                LogLevel::Warn,
                "tray",
                &format!("cannot follow the tray icon settings of Windows: {res:?}"),
            );
        }
    }

    /// Sleeps until this thread has a message. Handles changes of the Windows list meanwhile.
    /// `false` if waiting is not possible.
    fn wait_for_message(&self, shared: &Mutex<TraySharedState>) -> bool {
        loop {
            let woke = unsafe {
                MsgWaitForMultipleObjectsEx(
                    Some(&[self.changed.raw()]),
                    INFINITE,
                    QS_ALLINPUT,
                    MWMO_INPUTAVAILABLE,
                )
            };
            if woke != WAIT_OBJECT_0 {
                return woke.0 == WAIT_OBJECT_0.0 + 1;
            }
            // Armed again first, so nothing between here and the read is lost.
            self.arm();
            let promoted = read_win11_promoted_settings();
            if let Ok(mut g) = shared.lock() {
                g.win11_promoted = promoted;
                g.resolve_all_promoted();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Dedicated Win32 `Shell_TrayWnd` Host Thread
// ---------------------------------------------------------------------------

thread_local! {
    static HOST_SHARED: std::cell::RefCell<Option<Arc<Mutex<TraySharedState>>>> =
        const { std::cell::RefCell::new(None) };
    static HOST_MAINT_TIMER_STATE: std::cell::Cell<(bool, u32)> =
        const { std::cell::Cell::new((false, 0)) };
    static HOST_PLACE: std::cell::RefCell<PlaceWatch> =
        const { std::cell::RefCell::new(PlaceWatch { active_pid: 0, suspects: Vec::new(), checks_left: 0, ask_all: false, asked_all_at: None }) };
}

/// `Shell_NotifyIconW` talks to the topmost `Shell_TrayWnd`. While Explorer's one is on top, the
/// icon of an app that hides itself into the tray goes to Explorer only (RivaTuner sends it once).
struct PlaceWatch {
    active_pid: u32,
    /// Apps that were or became active since Explorer could have taken the place.
    suspects: Vec<u32>,
    checks_left: u32,
    /// Explorer was found on top between two maintenance ticks: nobody knows whose icon it took.
    ask_all: bool,
    asked_all_at: Option<Instant>,
}

impl PlaceWatch {
    /// `true` when all apps are to be asked now.
    fn maintain(&mut self, displaced: bool, now: Instant) -> bool {
        self.ask_all |= displaced;
        let waits = self
            .asked_all_at
            .is_some_and(|at| now.duration_since(at) < ASK_ALL_EVERY);
        if !self.ask_all || waits {
            return false;
        }
        self.ask_all = false;
        self.asked_all_at = Some(now);
        true
    }

    fn active_changed(&mut self, pid: u32) {
        for p in [std::mem::replace(&mut self.active_pid, pid), pid] {
            if p != 0 && !self.suspects.contains(&p) {
                self.suspects.push(p);
            }
        }
        self.checks_left = PLACE_CHECKS;
    }

    /// `false` after the last check.
    fn check_done(&mut self) -> bool {
        self.checks_left = self.checks_left.saturating_sub(1);
        if self.checks_left == 0 {
            self.suspects.clear();
        }
        self.checks_left > 0
    }
}

struct PlaceHook(HWINEVENTHOOK);

impl PlaceHook {
    fn install() -> Option<Self> {
        // SAFETY: the callback has the required signature; this thread has a message loop.
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(on_active_window_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.is_invalid() {
            log_msg(
                LogLevel::Warn,
                "tray",
                "no foreground hook: an icon added while Explorer is on top may be missed",
            );
            return None;
        }
        Some(Self(hook))
    }
}

impl Drop for PlaceHook {
    fn drop(&mut self) {
        // SAFETY: installed by this thread, removed once.
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

unsafe extern "system" fn on_active_window_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    // The state is only a list of process ids: a panic cannot leave it broken.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let host = HWND(TRAY_HOST_HWND.load(Ordering::Acquire) as *mut _);
        if host.0.is_null() || tray_maint_paused() {
            return;
        }
        let mut pid = 0u32;
        // SAFETY: plain queries and a timer on this thread's own window.
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            HOST_PLACE.with(|p| p.borrow_mut().active_changed(pid));
            if SetTimer(host, TIMER_PLACE_CHECK_ID, PLACE_CHECK_MS, None) == 0 {
                log_msg(LogLevel::Warn, "tray", "no timer to check the tray's place");
            }
        }
        keep_tray_place(host);
    }));
}

/// Takes the topmost place back from Explorer, and asks the apps whose icons may have gone there
/// to add them again.
fn keep_tray_place(host: HWND) {
    if !ensure_host_z_order(host) {
        return;
    }
    let suspects = HOST_PLACE.with(|p| p.borrow().suspects.clone());
    ask_apps_to_register_again(|pid| suspects.contains(&pid));
}

/// As `broadcast_taskbar_created`, for the windows of the chosen processes. Never for ours, which
/// would hide the taskbar anew, nor for Explorer.
fn ask_apps_to_register_again(chosen: impl Fn(u32) -> bool) {
    let known = HOST_SHARED.with(|c| {
        let shared = c.try_borrow().ok().and_then(|g| g.clone())?;
        let g = shared.lock().ok()?;
        Some((g.wm_taskbar_created, g.explorer_tray_hwnd))
    });
    let Some((wm_tc, explorer)) = known.filter(|k| k.0 != 0) else {
        return;
    };
    unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, alive for the whole enumeration. Push cannot unwind
        // except when memory is out, which aborts.
        unsafe { (*(list.0 as *mut Vec<HWND>)).push(hwnd) };
        true.into()
    }
    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: see `collect`; the rest are queries and posts to windows that may be gone by now.
    unsafe {
        if let Err(e) = EnumWindows(Some(collect), LPARAM(&mut windows as *mut _ as isize)) {
            log_msg(
                LogLevel::Warn,
                "tray",
                &format!("could not list windows: {e}"),
            );
        }
        let mut explorer_pid = 0u32;
        GetWindowThreadProcessId(HWND(explorer as *mut _), Some(&mut explorer_pid));
        let own_pid = std::process::id();
        let mut hwnd = HWND::default();
        while let Ok(next) = FindWindowExW(HWND_MESSAGE, hwnd, PCWSTR::null(), PCWSTR::null()) {
            windows.push(next);
            hwnd = next;
        }
        for hwnd in windows {
            let mut owner = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut owner));
            if owner != own_pid && owner != explorer_pid && chosen(owner) {
                // Most windows are not a tray icon's, so a refusal means nothing.
                let _ = PostMessageW(hwnd, wm_tc, WPARAM(0), LPARAM(0));
            }
        }
    }
}

unsafe fn sync_tray_maint_timer(hwnd: HWND) {
    let paused = tray_maint_paused();
    let desired = TRAY_MAINT_INTERVAL_MS.load(Ordering::Relaxed);
    let (running, cur_ms) = HOST_MAINT_TIMER_STATE.with(|s| s.get());
    if paused {
        if running {
            let _ = KillTimer(hwnd, TIMER_TRAY_MAINT_ID);
            HOST_MAINT_TIMER_STATE.with(|s| s.set((false, 0)));
        }
    } else if !running || cur_ms != desired {
        let _ = SetTimer(hwnd, TIMER_TRAY_MAINT_ID, desired, None);
        HOST_MAINT_TIMER_STATE.with(|s| s.set((true, desired)));
    }
}

fn forward_to_explorer(
    host_hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> Option<LRESULT> {
    let explorer_hwnd_raw = HOST_SHARED.with(|c| {
        c.try_borrow()
            .ok()
            .and_then(|g| {
                g.as_ref()
                    .and_then(|s| s.lock().ok().map(|st| st.explorer_tray_hwnd))
            })
            .unwrap_or(0)
    });

    let explorer = unsafe {
        let mut h = HWND(explorer_hwnd_raw as *mut _);
        if h.0.is_null() || h == host_hwnd || !IsWindow(h).as_bool() {
            {
                let fresh = find_real_explorer_tray_hwnd()?;
                h = fresh;
                HOST_SHARED.with(|c| {
                    if let Ok(guard) = c.try_borrow() {
                        if let Some(s) = guard.as_ref() {
                            if let Ok(mut g) = s.lock() {
                                g.explorer_tray_hwnd = fresh.0 as isize;
                            }
                        }
                    }
                });
            }
        }
        if h == host_hwnd {
            return None;
        }
        h
    };

    unsafe {
        let mut res: usize = 0;
        let ok = SendMessageTimeoutW(
            explorer,
            msg,
            wparam,
            lparam,
            SMTO_ABORTIFHUNG | SMTO_NORMAL,
            200,
            Some(&mut res),
        );
        if ok.0 != 0 {
            Some(LRESULT(res as isize))
        } else {
            None
        }
    }
}

/// Filters built-in Windows shell status/control icons (Volume, Network, Battery, Action Center,
/// Explorer shell host) that GlassShell already renders natively in the TopBar, while preserving
/// user apps and removable hardware eject prompts ("Safely Remove Hardware").
fn is_filtered_system_tray_icon(guid: Option<[u8; 16]>, exe_path: &str, tooltip: &str) -> bool {
    if let Some(g) = guid {
        if g != [0u8; 16] {
            let gl = format_guid_lower(&g);
            if matches!(
                gl.as_str(),
                "{7820ae73-23e3-4229-82c1-e41cb67d5b9c}" // Volume
                    | "{7820ae74-23e3-4229-82c1-e41cb67d5b9c}" // Network
                    | "{7820ae75-23e3-4229-82c1-e41cb67d5b9c}" // Power / Battery
                    | "{7820ae76-23e3-4229-82c1-e41cb67d5b9c}" // Action Center
            ) {
                return true;
            }
            // Everything else that names itself has no copy in the bar, such as Safely Remove
            // Hardware ({7820ae78-...}), whose tooltip is in the language of Windows.
            return false;
        }
    }

    let tip_l = tooltip.to_lowercase();
    if let Some(exe_l) = extract_exe_filename_lower(exe_path) {
        if matches!(
            exe_l.as_str(),
            "sndvolsso.exe"
                | "sndvol.exe"
                | "shellhost.exe"
                | "shellexperiencehost.exe"
                | "sihost.exe"
                | "systemsettings.exe"
        ) {
            return true;
        }
        if exe_l == "explorer.exe" {
            let is_usb_eject = tip_l.contains("safely remove")
                || tip_l.contains("eject")
                || tip_l.contains("безопасн")
                || tip_l.contains("извлеч")
                || tip_l.contains("usb");
            return !is_usb_eject;
        }
    }

    false
}

/// Broadcasts `TaskbarCreated` to both top-level desktop windows AND `HWND_MESSAGE` message-only
/// windows (e.g. Steam's `vguiPopupWindow`, Qt/Electron tray owners) which `HWND_BROADCAST` misses.
unsafe fn broadcast_taskbar_created(wm_tc: u32) {
    if wm_tc == 0 {
        return;
    }
    let _ = SendNotifyMessageW(HWND_BROADCAST, wm_tc, WPARAM(0), LPARAM(0));
    let mut msg_hwnd = HWND::default();
    loop {
        msg_hwnd = FindWindowExW(HWND_MESSAGE, msg_hwnd, PCWSTR::null(), PCWSTR::null())
            .unwrap_or_default();
        if msg_hwnd.0.is_null() {
            break;
        }
        let _ = PostMessageW(msg_hwnd, wm_tc, WPARAM(0), LPARAM(0));
    }
}

fn ask_to_register_again(hwnd: HWND, wm_taskbar_created: u32) {
    if wm_taskbar_created == 0 {
        return;
    }
    if let Err(e) = unsafe { PostMessageW(hwnd, wm_taskbar_created, WPARAM(0), LPARAM(0)) } {
        log_msg(
            LogLevel::Warn,
            "tray",
            &format!("could not ask an icon to register again: {e}"),
        );
    }
}

/// Returns what `Shell_NotifyIconW` must report to the caller. Like Explorer, a `NIM_MODIFY` fails
/// until the app has added the icon: only then does it add it again, with its callback message and
/// version. Windows Security never tells where its clicks go if a single early modify succeeds.
fn handle_notify_icon_packet(pkt: ParsedShellTrayPacket) -> bool {
    let my_pid = std::process::id();
    let mut pid = 0u32;
    if pkt.hwnd != 0 {
        unsafe {
            GetWindowThreadProcessId(HWND(pkt.hwnd as *mut _), Some(&mut pid));
        }
    }
    if pid == my_pid {
        return true;
    }

    let mut key = TrayIconKey {
        hwnd: pkt.hwnd,
        uid: pkt.uid,
    };
    let guid_opt = if (pkt.flags & NIF_GUID.0) != 0 {
        pkt.guid
    } else {
        None
    };

    // Synchronously extract live HICON pixels BEFORE WM_COPYDATA returns, because
    // the calling application is allowed to DestroyIcon(hIcon) immediately afterward!
    let mut live_icon_pixels = if (pkt.flags & NIF_ICON.0) != 0 && pkt.hicon != 0 {
        extract_icon_from_hicon(pkt.hicon, 32).map(Arc::new)
    } else {
        None
    };

    let shared_opt = HOST_SHARED.with(|c| c.try_borrow().ok().and_then(|g| g.clone()));
    let Some(shared) = shared_opt else {
        return true;
    };

    let needs_new_insert = {
        let Ok(mut g) = shared.lock() else {
            return true;
        };

        match pkt.message {
            m if m == NIM_DELETE.0 => {
                if let Some(pos) = g.find_icon_index(key, guid_opt) {
                    let removed = g.icons.remove(pos);
                    g.icon_rects.remove(&removed.key);
                    g.notify_ui();
                }
                false
            }
            m if m == NIM_SETVERSION.0 => {
                if let Some(pos) = g.find_icon_index(key, guid_opt) {
                    g.icons[pos].version = pkt.version;
                }
                false
            }
            m if m == NIM_SETFOCUS.0 => false,
            m if m == NIM_ADD.0 || m == NIM_MODIFY.0 => {
                if pkt.hwnd == 0 {
                    // The GUID alone names an icon too.
                    let known = guid_opt.and_then(|_| g.find_icon_index(key, guid_opt));
                    let Some(pos) = known else { return true };
                    key = g.icons[pos].key;
                }
                let alive = unsafe { IsWindow(HWND(key.hwnd as *mut _)).as_bool() };
                if !alive {
                    return true;
                }

                if let Some(pos) = g.find_icon_index(key, guid_opt) {
                    let mut changed = false;
                    let mut bumped_rev = None;
                    if live_icon_pixels.is_some() {
                        g.next_revision = g.next_revision.wrapping_add(1).max(1);
                        bumped_rev = Some(g.next_revision);
                    }
                    let icon = &mut g.icons[pos];
                    icon.is_registered |= m == NIM_ADD.0;
                    let registered = icon.is_registered;
                    let mut new_id = false;
                    // With a GUID the uid of an update means nothing: the app may leave it at 0.
                    if m == NIM_ADD.0 && icon.key != key {
                        icon.key = key;
                        changed = true;
                    }
                    if pid != 0 && icon.pid != pid {
                        icon.pid = pid;
                    }
                    if let Some(gd) = guid_opt {
                        if icon.guid != Some(gd) {
                            icon.guid = Some(gd);
                            icon.stable_id =
                                build_stable_id(icon.guid, &icon.exe_path, icon.key.uid);
                            new_id = true;
                            changed = true;
                        }
                    }
                    if (pkt.flags & NIF_MESSAGE.0) != 0 && pkt.callback_message != 0 {
                        icon.callback_message = pkt.callback_message;
                    }
                    if (pkt.flags & NIF_TIP.0) != 0 {
                        icon.shows_standard_tip = (pkt.flags & NIF_SHOWTIP.0) != 0;
                    }
                    if (pkt.flags & NIF_TIP.0) != 0 && icon.tooltip != pkt.tooltip {
                        icon.tooltip = pkt.tooltip.clone();
                        icon.name = pretty_app_label(&icon.exe_path, &icon.tooltip);
                        changed = true;
                    }
                    if (pkt.flags & NIF_STATE.0) != 0 && (pkt.state_mask & NIS_HIDDEN.0) != 0 {
                        let next_hidden = (pkt.state & NIS_HIDDEN.0) != 0;
                        if icon.is_hidden != next_hidden {
                            icon.is_hidden = next_hidden;
                            changed = true;
                        }
                    }
                    if let Some(px) = live_icon_pixels.take() {
                        icon.icon_rgba = Some(px);
                        if let Some(rev) = bumped_rev {
                            icon.icon_revision = rev;
                        }
                        changed = true;
                    }
                    if is_filtered_system_tray_icon(icon.guid, &icon.exe_path, &icon.tooltip) {
                        let removed = g.icons.remove(pos);
                        g.icon_rects.remove(&removed.key);
                        g.notify_ui();
                        return true;
                    }
                    if new_id {
                        g.resolve_all_promoted();
                    }
                    if changed {
                        g.notify_ui();
                    }
                    return registered;
                } else {
                    true
                }
            }
            _ => false,
        }
    };

    if !needs_new_insert {
        return true;
    }

    // Perform process query & STA COM icon extraction strictly OUTSIDE `shared.lock()`
    // so re-entrant `WM_COPYDATA` pumped by COM on this thread can never self-deadlock.
    let exe_path = exe_path_for_pid(pid).unwrap_or_default();
    let tooltip = if (pkt.flags & NIF_TIP.0) != 0 {
        pkt.tooltip
    } else {
        String::new()
    };
    if is_filtered_system_tray_icon(guid_opt, &exe_path, &tooltip) {
        // Never stored, so a failed modify would make Explorer register it again and again.
        return true;
    }
    // A modify-only icon lacks the NIM_SETVERSION (and often NIF_MESSAGE) data that clicks need.
    // `TaskbarCreated` to its window makes the app register it from scratch.
    let unknown_modify = pkt.message == NIM_MODIFY.0;
    if unknown_modify {
        let wm_tc = shared.lock().map(|g| g.wm_taskbar_created).unwrap_or(0);
        ask_to_register_again(HWND(pkt.hwnd as *mut _), wm_tc);
    }
    let stable_id = build_stable_id(guid_opt, &exe_path, pkt.uid);
    let name = pretty_app_label(&exe_path, &tooltip);
    let is_hidden = (pkt.flags & NIF_STATE.0) != 0
        && (pkt.state_mask & NIS_HIDDEN.0) != 0
        && (pkt.state & NIS_HIDDEN.0) != 0;
    let icon_rgba =
        live_icon_pixels.or_else(|| extract_icon_from_path(&exe_path, 32).map(Arc::new));

    let Ok(mut g) = shared.lock() else {
        return !unknown_modify;
    };
    if let Some(pos) = g.find_icon_index(key, guid_opt) {
        let mut changed = false;
        let bumped_rev = if icon_rgba.is_some() {
            g.next_revision = g.next_revision.wrapping_add(1).max(1);
            Some(g.next_revision)
        } else {
            None
        };
        let icon = &mut g.icons[pos];
        icon.is_registered |= !unknown_modify;
        if (pkt.flags & NIF_MESSAGE.0) != 0 && pkt.callback_message != 0 {
            icon.callback_message = pkt.callback_message;
        }
        if !tooltip.is_empty() && icon.tooltip != tooltip {
            icon.tooltip = tooltip;
            icon.name = name;
            changed = true;
        }
        if let Some(px) = icon_rgba {
            icon.icon_rgba = Some(px);
            if let Some(rev) = bumped_rev {
                icon.icon_revision = rev;
            }
            changed = true;
        }
        if changed {
            g.notify_ui();
        }
        return !unknown_modify;
    }

    let is_promoted = g.resolve_promoted(&stable_id, guid_opt, &exe_path);
    g.next_revision = g.next_revision.wrapping_add(1).max(1);
    let rev = g.next_revision;

    // Enforce hard cap (<= MAX_TRAY_ICONS): prune dead HWNDs first, then drop oldest hidden/excess entry.
    if g.icons.len() >= MAX_TRAY_ICONS {
        unsafe {
            g.icons
                .retain(|it| IsWindow(HWND(it.key.hwnd as *mut _)).as_bool());
        }
        if g.icons.len() >= MAX_TRAY_ICONS {
            if let Some(pos) = g.icons.iter().position(|it| it.is_hidden) {
                g.icons.remove(pos);
            } else {
                g.icons.remove(0);
            }
        }
        let alive: std::collections::HashSet<TrayIconKey> =
            g.icons.iter().map(|it| it.key).collect();
        g.icon_rects.retain(|k, _| alive.contains(k));
    }

    g.icons.push(TrayAppIcon {
        key,
        stable_id,
        guid: guid_opt,
        callback_message: if (pkt.flags & NIF_MESSAGE.0) != 0 {
            pkt.callback_message
        } else {
            0
        },
        version: 0,
        tooltip,
        name,
        exe_path,
        pid,
        is_promoted,
        is_hidden,
        is_registered: !unknown_modify,
        shows_standard_tip: (pkt.flags & NIF_SHOWTIP.0) != 0,
        icon_revision: rev,
        icon_rgba,
    });
    if g.icon_rects.len() > MAX_TRAY_ICONS {
        let alive: std::collections::HashSet<TrayIconKey> =
            g.icons.iter().map(|it| it.key).collect();
        g.icon_rects.retain(|k, _| alive.contains(k));
    }
    g.notify_ui();
    !unknown_modify
}

fn handle_get_rect_packet(pkt: ParsedGetRectPacket) -> Option<LRESULT> {
    HOST_SHARED.with(|c| {
        let shared = c.try_borrow().ok()?.clone()?;
        let g = shared.lock().ok()?;
        let rect = g.find_rect(pkt.hwnd, pkt.uid, pkt.guid)?;
        let width = (rect[2] - rect[0]).max(1);
        let height = (rect[3] - rect[1]).max(1);
        match pkt.command {
            1 => Some(LRESULT(pack_tray_point_lresult(rect[0], rect[1]))),
            2 => Some(LRESULT(pack_tray_point_lresult(width, height))),
            _ => None,
        }
    })
}

/// `true` if Explorer's taskbar was on top and the place had to be taken back.
fn ensure_host_z_order(host_hwnd: HWND) -> bool {
    unsafe {
        let current_first = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).unwrap_or_default();
        let displaced = current_first != host_hwnd;
        if displaced {
            if let Err(e) = SetWindowPos(
                host_hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            ) {
                log_msg(
                    LogLevel::Warn,
                    "tray",
                    &format!("could not take the tray's place back: {e}"),
                );
            }
        }
        displaced
    }
}

unsafe extern "system" fn tray_host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        tray_host_wnd_proc_inner(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

unsafe fn tray_host_wnd_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            let cds_ptr = lparam.0 as *const COPYDATASTRUCT;
            if cds_ptr.is_null() {
                return LRESULT(0);
            }
            let cds = &*cds_ptr;
            if cds.dwData == SH_TRAY_NOTIFYICON {
                let mut accepted = true;
                if !cds.lpData.is_null() && cds.cbData >= 32 {
                    let bytes =
                        std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                    if let Some(pkt) = parse_shell_tray_packet(bytes) {
                        accepted = handle_notify_icon_packet(pkt);
                    }
                }
                // Keep real Explorer taskbar in sync too
                let _ = forward_to_explorer(hwnd, msg, wparam, lparam);
                return LRESULT(isize::from(accepted));
            }
            if cds.dwData == SH_TRAY_GETRECT {
                if !cds.lpData.is_null() && cds.cbData >= 36 {
                    let bytes =
                        std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                    if let Some(pkt) = parse_get_rect_packet(bytes) {
                        if let Some(res) = handle_get_rect_packet(pkt) {
                            return res;
                        }
                    }
                }
                return forward_to_explorer(hwnd, msg, wparam, lparam).unwrap_or(LRESULT(0));
            }
            // Forward AppBar (dwData == 0) and any other shell COPYDATA messages straight to Explorer!
            forward_to_explorer(hwnd, msg, wparam, lparam).unwrap_or(LRESULT(0))
        }
        WM_SYSCOMMAND => {
            if let Some(res) = forward_to_explorer(hwnd, msg, wparam, lparam) {
                return res;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_APP_TRAY_SYNC_TIMER => {
            sync_tray_maint_timer(hwnd);
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_BROADCAST_RETRY_ID || wparam.0 == TIMER_BROADCAST_RETRY2_ID {
                let _ = KillTimer(hwnd, wparam.0);
                ensure_host_z_order(hwnd);
                let wm_tc = HOST_SHARED.with(|c| {
                    c.try_borrow()
                        .ok()
                        .and_then(|g| {
                            g.as_ref()
                                .and_then(|s| s.lock().ok().map(|st| st.wm_taskbar_created))
                        })
                        .unwrap_or(0)
                });
                broadcast_taskbar_created(wm_tc);
                crate::taskbar::enforce_taskbar_hidden();
            } else if wparam.0 == TIMER_PLACE_CHECK_ID {
                keep_tray_place(hwnd);
                if !HOST_PLACE.with(|p| p.borrow_mut().check_done()) {
                    let _ = KillTimer(hwnd, TIMER_PLACE_CHECK_ID);
                }
            } else if wparam.0 == TIMER_TRAY_MAINT_ID {
                if tray_maint_paused() {
                    sync_tray_maint_timer(hwnd);
                    return LRESULT(0);
                }
                let desired = TRAY_MAINT_INTERVAL_MS.load(Ordering::Relaxed);
                let (running, cur_ms) = HOST_MAINT_TIMER_STATE.with(|s| s.get());
                if !running || cur_ms != desired {
                    let _ = SetTimer(hwnd, TIMER_TRAY_MAINT_ID, desired, None);
                    HOST_MAINT_TIMER_STATE.with(|s| s.set((true, desired)));
                }
                let displaced = ensure_host_z_order(hwnd);
                if HOST_PLACE.with(|p| p.borrow_mut().maintain(displaced, Instant::now())) {
                    ask_apps_to_register_again(|_| true);
                }
                HOST_SHARED.with(|c| {
                    if let Some(shared) = c.try_borrow().ok().and_then(|g| g.clone()) {
                        if let Ok(mut g) = shared.lock() {
                            if g.icons.is_empty() && g.icon_rects.is_empty() {
                                return;
                            }
                            let before = g.icons.len();
                            g.icons
                                .retain(|it| IsWindow(HWND(it.key.hwnd as *mut _)).as_bool());
                            let over_rect_cap = g.icon_rects.len() > g.icons.len();
                            if g.icons.len() != before || over_rect_cap {
                                let alive: std::collections::HashSet<TrayIconKey> =
                                    g.icons.iter().map(|it| it.key).collect();
                                g.icon_rects.retain(|k, _| alive.contains(k));
                                if g.icons.len() != before {
                                    g.notify_ui();
                                }
                            }
                        }
                    }
                });
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = KillTimer(hwnd, TIMER_TRAY_MAINT_ID);
            let _ = KillTimer(hwnd, TIMER_BROADCAST_RETRY_ID);
            let _ = KillTimer(hwnd, TIMER_BROADCAST_RETRY2_ID);
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => {
            // If Explorer restarts and broadcasts TaskbarCreated, re-claim topmost Z-order
            let wm_tc = HOST_SHARED.with(|c| {
                c.try_borrow()
                    .ok()
                    .and_then(|g| {
                        g.as_ref()
                            .and_then(|s| s.lock().ok().map(|st| st.wm_taskbar_created))
                    })
                    .unwrap_or(0)
            });
            if wm_tc != 0 && msg == wm_tc {
                ensure_host_z_order(hwnd);
                crate::taskbar::enforce_taskbar_hidden();
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

unsafe extern "system" fn tray_notify_child_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }))
    .unwrap_or_else(|_| DefWindowProcW(hwnd, msg, wparam, lparam))
}

fn run_tray_host_thread(
    shared: Arc<Mutex<TraySharedState>>,
    host_hwnd_out: Arc<AtomicIsize>,
    startup_cancel: Arc<AtomicBool>,
    lifecycle: Arc<(Mutex<TrayHostLifecycle>, Condvar)>,
) {
    let _exit_guard = TrayExitGuard(Arc::clone(&lifecycle));
    if startup_cancel.load(Ordering::Acquire) {
        return;
    }

    HOST_SHARED.with(|c| *c.borrow_mut() = Some(Arc::clone(&shared)));

    unsafe {
        let Ok(hinstance) = GetModuleHandleW(None) else {
            HOST_SHARED.with(|c| *c.borrow_mut() = None);
            return;
        };

        let wc_tray = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DBLCLKS,
            lpfnWndProc: Some(tray_host_wnd_proc),
            hInstance: hinstance.into(),
            lpszClassName: w!("Shell_TrayWnd"),
            ..Default::default()
        };
        RegisterClassExW(&wc_tray);

        let wc_notify = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(tray_notify_child_proc),
            hInstance: hinstance.into(),
            lpszClassName: w!("TrayNotifyWnd"),
            ..Default::default()
        };
        RegisterClassExW(&wc_notify);

        if startup_cancel.load(Ordering::Acquire) {
            HOST_SHARED.with(|c| *c.borrow_mut() = None);
            return;
        }

        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("Shell_TrayWnd"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            HWND::default(),
            HMENU::default(),
            hinstance,
            None,
        ) else {
            HOST_SHARED.with(|c| *c.borrow_mut() = None);
            return;
        };

        // Legacy apps sometimes look for a child `TrayNotifyWnd` inside `Shell_TrayWnd`.
        let _ = CreateWindowExW(
            Default::default(),
            w!("TrayNotifyWnd"),
            w!(""),
            WS_CHILD,
            0,
            0,
            0,
            0,
            hwnd,
            HMENU::default(),
            hinstance,
            None,
        );

        let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );

        // Publish `Running(hwnd)` and check `startup_cancel` under the lifecycle mutex so
        // `Drop` can never lose `WM_CLOSE` or deadlock waiting in `handle.join()`.
        let cancelled = match lifecycle.0.lock() {
            Ok(mut st) => {
                if startup_cancel.load(Ordering::SeqCst) {
                    true
                } else {
                    host_hwnd_out.store(hwnd.0 as isize, Ordering::SeqCst);
                    TRAY_HOST_HWND.store(hwnd.0 as isize, Ordering::Release);
                    *st = TrayHostLifecycle::Running(hwnd.0 as isize);
                    lifecycle.1.notify_all();
                    false
                }
            }
            Err(_) => true,
        };
        if cancelled {
            let _ = DestroyWindow(hwnd);
            HOST_SHARED.with(|c| *c.borrow_mut() = None);
            return;
        }

        // Broadcast `TaskbarCreated` shortly after message loop starts (plus a delayed retry) so every
        // running app — including HWND_MESSAGE owners like Steam — re-registers its real tray icon.
        let _ = SetTimer(hwnd, TIMER_BROADCAST_RETRY_ID, 80, None);
        let _ = SetTimer(hwnd, TIMER_BROADCAST_RETRY2_ID, 1500, None);
        HOST_MAINT_TIMER_STATE.with(|s| s.set((false, 0)));
        sync_tray_maint_timer(hwnd);

        let _place_hook = PlaceHook::install();
        let mut watch = PromotedWatch::start();
        let mut msg = MSG::default();
        loop {
            if watch.as_ref().is_some_and(|w| !w.wait_for_message(&shared)) {
                log_msg(
                    LogLevel::Warn,
                    "tray",
                    "waiting for the tray icon settings of Windows failed; they apply after a restart",
                );
                watch = None;
            }
            if watch.is_none() {
                if GetMessageW(&mut msg, HWND::default(), 0, 0).0 <= 0 {
                    break;
                }
            } else if !PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                // Only a sent message, and the peek has already delivered it.
                continue;
            } else if msg.message == WM_QUIT {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = TRAY_HOST_HWND.compare_exchange(
            hwnd.0 as isize,
            0,
            Ordering::AcqRel,
            Ordering::Acquire,
        );
        HOST_MAINT_TIMER_STATE.with(|s| s.set((false, 0)));
        host_hwnd_out.store(0, Ordering::SeqCst);
    }

    HOST_SHARED.with(|c| *c.borrow_mut() = None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_that_hides_into_the_tray_is_asked_again_until_the_checks_end() {
        let mut place = PlaceWatch {
            active_pid: 7,
            suspects: Vec::new(),
            checks_left: 0,
            ask_all: false,
            asked_all_at: None,
        };
        place.active_changed(9);
        place.active_changed(9);
        assert_eq!(place.suspects, [7, 9]);
        for _ in 1..PLACE_CHECKS {
            assert!(place.check_done());
        }
        assert!(!place.check_done());
        assert!(place.suspects.is_empty());
        // The app that is active now is the next one that can hide.
        place.active_changed(3);
        assert_eq!(place.suspects, [9, 3]);

        // Taken without a change of the active window: all are asked, once a minute at most.
        let start = Instant::now();
        assert!(!place.maintain(false, start));
        assert!(place.maintain(true, start));
        assert!(!place.maintain(true, start + Duration::from_secs(30)));
        assert!(place.maintain(false, start + ASK_ALL_EVERY));
        assert!(!place.maintain(false, start + ASK_ALL_EVERY * 3));
    }

    #[test]
    fn modify_of_an_unknown_icon_fails_so_the_app_adds_it_again() {
        let shared = Arc::new(Mutex::new(TraySharedState {
            icons: Vec::new(),
            icon_rects: HashMap::new(),
            chevron_rect: [0; 4],
            pin_overrides: HashMap::new(),
            win11_promoted: PromotedSettings {
                by_guid: HashMap::new(),
                by_exe_lower: HashMap::new(),
            },
            next_revision: 0,
            notify_hwnd: 0,
            notify_msg: 0,
            explorer_tray_hwnd: 0,
            wm_taskbar_created: 0,
        }));
        HOST_SHARED.with(|c| *c.borrow_mut() = Some(shared));
        // Any live window of another process.
        let hwnd = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow() };
        let pkt = |message| ParsedShellTrayPacket {
            message,
            cb_size: 956,
            hwnd: hwnd.0 as isize,
            uid: 7,
            flags: 0,
            callback_message: 0,
            hicon: 0,
            tooltip: String::new(),
            state: 0,
            state_mask: 0,
            version: 0,
            guid: None,
        };
        assert!(!handle_notify_icon_packet(pkt(NIM_MODIFY.0)));
        // Still not added: Windows Security adds its icon only after a refusal.
        assert!(!handle_notify_icon_packet(pkt(NIM_MODIFY.0)));
        let add = ParsedShellTrayPacket {
            flags: NIF_MESSAGE.0,
            callback_message: 0x460,
            ..pkt(NIM_ADD.0)
        };
        assert!(handle_notify_icon_packet(add));
        assert!(handle_notify_icon_packet(pkt(NIM_MODIFY.0)));
        HOST_SHARED.with(|c| {
            let shared = c.borrow().clone().expect("set above");
            let icons = shared.lock().expect("not poisoned").icons.clone();
            assert_eq!(icons.len(), 1);
            assert_eq!(icons[0].callback_message, 0x460);
        });
        // The volume icon of Windows is not mirrored: refusing it would start an endless loop.
        let volume = ParsedShellTrayPacket {
            uid: 8,
            flags: NIF_GUID.0,
            guid: Some([
                0x73, 0xae, 0x20, 0x78, 0xe3, 0x23, 0x29, 0x42, 0x82, 0xc1, 0xe4, 0x1c, 0xb6, 0x7d,
                0x5b, 0x9c,
            ]),
            ..pkt(NIM_MODIFY.0)
        };
        assert!(handle_notify_icon_packet(volume));
        HOST_SHARED.with(|c| *c.borrow_mut() = None);
    }

    #[test]
    fn extracts_exe_name_from_both_plain_and_known_folder_guid_paths() {
        assert_eq!(
            extract_exe_filename_lower(
                r"C:\Users\User\AppData\Roaming\Telegram Desktop\Telegram.exe"
            ),
            Some("telegram.exe".to_string())
        );
        assert_eq!(
            extract_exe_filename_lower(r"{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}\Steam\steam.exe"),
            Some("steam.exe".to_string())
        );
        assert_eq!(extract_exe_filename_lower(""), None);
    }

    #[test]
    fn parses_v4_shell_tray_packet_correctly() {
        let mut buf = vec![0u8; 8 + 956];
        buf[0..4].copy_from_slice(&SHELL_TRAY_SIGNATURE.to_le_bytes());
        buf[4..8].copy_from_slice(&NIM_ADD.0.to_le_bytes());
        let nid = &mut buf[8..];
        nid[0..4].copy_from_slice(&956u32.to_le_bytes()); // cbSize
        nid[4..8].copy_from_slice(&0x0012_3456u32.to_le_bytes()); // hWnd
        nid[8..12].copy_from_slice(&42u32.to_le_bytes()); // uID
        nid[12..16].copy_from_slice(&(NIF_MESSAGE.0 | NIF_TIP.0 | NIF_GUID.0).to_le_bytes());
        nid[16..20].copy_from_slice(&(WM_USER + 7).to_le_bytes()); // uCallbackMessage
        nid[20..24].copy_from_slice(&0x00AB_CDEFu32.to_le_bytes()); // hIcon
        for (i, ch) in "Telegram Desktop".encode_utf16().enumerate() {
            nid[24 + i * 2..24 + i * 2 + 2].copy_from_slice(&ch.to_le_bytes());
        }
        nid[800..804].copy_from_slice(&4u32.to_le_bytes()); // uVersion
        let guid = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        nid[936..952].copy_from_slice(&guid);

        let parsed = parse_shell_tray_packet(&buf).expect("valid packet");
        assert_eq!(parsed.message, NIM_ADD.0);
        assert_eq!(parsed.hwnd, 0x0012_3456);
        assert_eq!(parsed.uid, 42);
        assert_eq!(parsed.callback_message, WM_USER + 7);
        assert_eq!(parsed.hicon, 0x00AB_CDEF);
        assert_eq!(parsed.tooltip, "Telegram Desktop");
        assert_eq!(parsed.version, 4);
        assert_eq!(parsed.guid, Some(guid));
    }

    #[test]
    fn packs_v4_and_legacy_tray_callback_params_per_msdn() {
        let (wp4, lp4) = pack_tray_callback_params(7, 4, WM_CONTEXTMENU, 1420, 22);
        assert_eq!(wp4 & 0xFFFF, 1420);
        assert_eq!((wp4 >> 16) & 0xFFFF, 22);
        assert_eq!((lp4 as u32) & 0xFFFF, WM_CONTEXTMENU);
        assert_eq!(((lp4 as u32) >> 16) & 0xFFFF, 7);

        let (wp0, lp0) = pack_tray_callback_params(7, 0, WM_RBUTTONUP, 1420, 22);
        assert_eq!(wp0, 7);
        assert_eq!(lp0, WM_RBUTTONUP as isize);
    }

    #[test]
    fn parses_get_rect_packet_and_packs_coords() {
        let mut buf = vec![0u8; 36];
        buf[0..4].copy_from_slice(&SHELL_TRAY_SIGNATURE.to_le_bytes());
        buf[4..8].copy_from_slice(&1u32.to_le_bytes()); // top-left
        buf[8..12].copy_from_slice(&28u32.to_le_bytes());
        buf[12..16].copy_from_slice(&0x1004u32.to_le_bytes());
        buf[16..20].copy_from_slice(&9u32.to_le_bytes());
        let pkt = parse_get_rect_packet(&buf).expect("valid getrect");
        assert_eq!(pkt.command, 1);
        assert_eq!(pkt.hwnd, 0x1004);
        assert_eq!(pkt.uid, 9);
        assert_eq!(pkt.guid, None);

        let packed = pack_tray_point_lresult(1680, 28) as u32;
        assert_eq!(packed & 0xFFFF, 1680);
        assert_eq!((packed >> 16) & 0xFFFF, 28);
    }

    #[test]
    fn real_shell32_notify_icon_and_get_rect_wire_format_roundtrip() {
        use windows::core::GUID;
        use windows::Win32::Foundation::RECT;
        use windows::Win32::UI::Shell::{
            Shell_NotifyIconGetRect, Shell_NotifyIconW, NOTIFYICONDATAW, NOTIFYICONIDENTIFIER,
            NOTIFYICON_VERSION_4,
        };
        use windows::Win32::UI::WindowsAndMessaging::{LoadIconW, IDI_APPLICATION};

        struct ProbeState {
            packets: Vec<ParsedShellTrayPacket>,
            get_rect_calls: Vec<ParsedGetRectPacket>,
            extracted_icon_ok: bool,
        }

        thread_local! {
            static PROBE: std::cell::RefCell<Option<ProbeState>> = const { std::cell::RefCell::new(None) };
        }

        unsafe extern "system" fn probe_proc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            if msg == WM_COPYDATA {
                let cds = &*(lparam.0 as *const COPYDATASTRUCT);
                let bytes =
                    std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize);
                if cds.dwData == SH_TRAY_NOTIFYICON {
                    if let Some(pkt) = parse_shell_tray_packet(bytes) {
                        let icon_ok = if (pkt.flags & NIF_ICON.0) != 0 && pkt.hicon != 0 {
                            extract_icon_from_hicon(pkt.hicon, 32).is_some()
                        } else {
                            false
                        };
                        PROBE.with(|p| {
                            if let Some(st) = p.borrow_mut().as_mut() {
                                if icon_ok {
                                    st.extracted_icon_ok = true;
                                }
                                st.packets.push(pkt);
                            }
                        });
                    }
                    return LRESULT(1);
                }
                if cds.dwData == SH_TRAY_GETRECT {
                    if let Some(pkt) = parse_get_rect_packet(bytes) {
                        let cmd = pkt.command;
                        PROBE.with(|p| {
                            if let Some(st) = p.borrow_mut().as_mut() {
                                st.get_rect_calls.push(pkt);
                            }
                        });
                        return match cmd {
                            1 => LRESULT(pack_tray_point_lresult(1400, 4)),
                            2 => LRESULT(pack_tray_point_lresult(24, 24)),
                            _ => LRESULT(0),
                        };
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        unsafe {
            PROBE.with(|p| {
                *p.borrow_mut() = Some(ProbeState {
                    packets: Vec::new(),
                    get_rect_calls: Vec::new(),
                    extracted_icon_ok: false,
                });
            });
            let hinst = GetModuleHandleW(None).unwrap();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(probe_proc),
                hInstance: hinst.into(),
                lpszClassName: w!("Shell_TrayWnd"),
                ..Default::default()
            };
            RegisterClassExW(&wc);
            let host = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("Shell_TrayWnd"),
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                HWND::default(),
                HMENU::default(),
                hinst,
                None,
            )
            .unwrap();
            let _ = SetWindowPos(
                host,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );

            // Create a dummy owner window for our test icon
            let wc_own = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(tray_notify_child_proc),
                hInstance: hinst.into(),
                lpszClassName: w!("GlassTrayTestOwner"),
                ..Default::default()
            };
            RegisterClassExW(&wc_own);
            let owner = CreateWindowExW(
                Default::default(),
                w!("GlassTrayTestOwner"),
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                HWND::default(),
                HMENU::default(),
                hinst,
                None,
            )
            .unwrap();

            let test_guid = GUID::from_u128(0x11223344_5566_7788_99AA_BBCCDDEEFF01);
            let hicon = LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
            let mut nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: owner,
                uID: 77,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_GUID,
                uCallbackMessage: WM_USER + 99,
                hIcon: hicon,
                guidItem: test_guid,
                ..Default::default()
            };
            for (i, ch) in "GlassShell Real Tray Test".encode_utf16().enumerate() {
                nid.szTip[i] = ch;
            }

            let added = Shell_NotifyIconW(NIM_ADD, &nid).as_bool();
            nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let setver = Shell_NotifyIconW(NIM_SETVERSION, &nid).as_bool();

            let ident = NOTIFYICONIDENTIFIER {
                cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
                hWnd: owner,
                uID: 77,
                guidItem: test_guid,
            };
            let rect_res: windows::core::Result<RECT> = Shell_NotifyIconGetRect(&ident);

            let deleted = Shell_NotifyIconW(NIM_DELETE, &nid).as_bool();

            let _ = DestroyWindow(owner);
            let _ = DestroyWindow(host);

            let state = PROBE.with(|p| p.borrow_mut().take()).unwrap();
            assert!(added, "Shell_NotifyIconW(NIM_ADD) must succeed");
            assert!(setver, "Shell_NotifyIconW(NIM_SETVERSION) must succeed");
            assert!(deleted, "Shell_NotifyIconW(NIM_DELETE) must succeed");

            // Verify real shell32.dll sent our exact expected packets
            assert!(
                state.packets.len() >= 3,
                "expected ADD + SETVERSION + DELETE, got {:?}",
                state.packets
            );
            let p_add = &state.packets[0];
            assert_eq!(p_add.message, NIM_ADD.0);
            assert_eq!(p_add.hwnd, owner.0 as isize);
            assert_eq!(p_add.uid, 77);
            assert_eq!(p_add.callback_message, WM_USER + 99);
            assert_eq!(p_add.tooltip, "GlassShell Real Tray Test");
            assert!(p_add.guid.is_some());
            assert!(
                state.extracted_icon_ok,
                "live HICON pixel extraction must succeed"
            );

            let p_ver = &state.packets[1];
            assert_eq!(p_ver.message, NIM_SETVERSION.0);
            assert_eq!(p_ver.version, NOTIFYICON_VERSION_4);

            let p_del = state.packets.last().unwrap();
            assert_eq!(p_del.message, NIM_DELETE.0);

            // Verify real Shell_NotifyIconGetRect decoded our exact rect!
            let rect = rect_res.expect("Shell_NotifyIconGetRect must succeed");
            assert_eq!(
                (rect.left, rect.top, rect.right, rect.bottom),
                (1400, 4, 1424, 28)
            );
            assert_eq!(state.get_rect_calls.len(), 2);
        }
    }

    #[test]
    fn filters_builtin_shell_and_explorer_tray_icons_but_keeps_steam_and_usb_eject() {
        // Known Windows 11 Volume & Action Center GUIDs (LE encoding of {7820ae73-23e3-4229-82c1-e41cb67d5b9c})
        let vol_guid = [
            0x73, 0xae, 0x20, 0x78, 0xe3, 0x23, 0x29, 0x42, 0x82, 0xc1, 0xe4, 0x1c, 0xb6, 0x7d,
            0x5b, 0x9c,
        ];
        assert!(is_filtered_system_tray_icon(
            Some(vol_guid),
            r"C:\Windows\System32\sndvolsso.dll",
            "Speakers: 50%"
        ));
        assert!(is_filtered_system_tray_icon(
            None,
            r"C:\Windows\explorer.exe",
            ""
        ));
        assert!(is_filtered_system_tray_icon(
            None,
            r"C:\Windows\explorer.exe",
            "Program Manager"
        ));
        assert!(!is_filtered_system_tray_icon(
            None,
            r"C:\Windows\explorer.exe",
            "Safely Remove Hardware and Eject Media"
        ));
        let mut eject_guid = vol_guid;
        eject_guid[0] = 0x78;
        assert!(!is_filtered_system_tray_icon(
            Some(eject_guid),
            r"C:\Windows\explorer.exe",
            "Безпечне видалення пристроїв"
        ));
        assert!(!is_filtered_system_tray_icon(
            None,
            r"C:\Program Files (x86)\Steam\steam.exe",
            "Steam"
        ));
    }

    #[test]
    fn tray_maint_interval_honours_every_performance_profile() {
        use glass_core::PerformanceProfile as Profile;
        for profile in [
            Profile::LowResource,
            Profile::Balanced,
            Profile::HighQuality,
        ] {
            let ms = profile.tray_maint_interval_ms();
            assert_eq!(clamp_tray_maint_interval_ms(ms), ms);
        }
        assert_eq!(clamp_tray_maint_interval_ms(0), 1_000);
        assert_eq!(clamp_tray_maint_interval_ms(u32::MAX), 60_000);
    }
}
